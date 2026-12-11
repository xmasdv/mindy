//! Shared backend state: accounts, credentials, and live IMAP sessions.
//!
//! Everything here lives in memory. Only account settings are written to
//! disk, through [`AccountStore`].

use std::collections::HashMap;
use std::sync::Arc;
use std::time::Duration;

use futures::future::BoxFuture;
use tokio::sync::Mutex;

use crate::error::{AppError, AppResult};
use crate::host_guard::{self, HostGuard};
use crate::imap::{self, Credential, ImapSession};
use crate::model::{Account, AuthMethod};
use crate::oauth::{self, AccessToken, GoogleClient};
use crate::keychain::SecretStore;
use crate::store::AccountStore;

/// A whole connect (TCP, TLS, login) that takes longer counts as no answer.
const CONNECT_LIMIT: Duration = Duration::from_secs(45);

type SessionSlot = Arc<Mutex<Option<ImapSession>>>;

pub struct AppState {
    store: AccountStore,
    accounts: Mutex<Vec<Account>>,
    secret_store: Arc<dyn SecretStore>,
    sessions: std::sync::Mutex<HashMap<String, SessionSlot>>,
    tokens: Mutex<HashMap<String, AccessToken>>,
    guard: HostGuard,
}

/// Errors after which a cached session is broken. Server refusals (NO/BAD)
/// arrive on a working connection and are not among them.
pub(crate) fn is_connection_error(err: &AppError) -> bool {
    matches!(err, AppError::Network(_))
}

/// Whether an operation may run again after its connection broke.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Replay {
    /// Reads and idempotent changes: retried once on a fresh session.
    Allowed,
    /// Operations that must not happen twice (COPY+EXPUNGE, APPEND): the
    /// cached session is checked before starting, and a failure after the
    /// operation began is returned, never repeated.
    Never,
}

/// Runs `op` on the session in `slot`, opening one with `connect` when
/// there is none. A session that breaks is dropped.
async fn run_on_session<'c, S, T, C, P, F>(
    slot: &mut Option<S>,
    mut connect: C,
    mut probe: P,
    mut op: F,
    replay: Replay,
) -> AppResult<T>
where
    C: FnMut() -> BoxFuture<'c, AppResult<S>>,
    P: for<'s> FnMut(&'s mut S) -> BoxFuture<'s, AppResult<()>>,
    F: for<'s> FnMut(&'s mut S) -> BoxFuture<'s, AppResult<T>>,
{
    if replay == Replay::Never {
        if let Some(session) = slot.as_mut() {
            if probe(session).await.is_err() {
                *slot = None;
            }
        }
    }
    let mut retried = false;
    loop {
        let session = match slot.as_mut() {
            Some(session) => session,
            None => slot.insert(connect().await?),
        };
        match op(session).await {
            Ok(value) => return Ok(value),
            Err(err) if is_connection_error(&err) => {
                *slot = None;
                if retried || replay == Replay::Never {
                    return Err(err);
                }
                retried = true;
            }
            Err(err) => return Err(err),
        }
    }
}

impl AppState {
    pub fn new(store: AccountStore, accounts: Vec<Account>, secret_store: Arc<dyn SecretStore>) -> Self {
        Self {
            store,
            accounts: Mutex::new(accounts),
            secret_store,
            sessions: Default::default(),
            tokens: Default::default(),
            guard: HostGuard::default(),
        }
    }

    pub async fn accounts(&self) -> Vec<Account> {
        self.accounts.lock().await.clone()
    }

    pub async fn account(&self, account_id: &str) -> AppResult<Account> {
        self.accounts
            .lock()
            .await
            .iter()
            .find(|a| a.id == account_id)
            .cloned()
            .ok_or(AppError::AccountNotFound)
    }

    /// Saves a new account: the secret goes to the credential store first,
    /// then the settings. A failure leaves neither behind.
    pub async fn add_account(&self, account: Account, secret: &str) -> AppResult<()> {
        let mut accounts = self.accounts.lock().await;
        crate::store::validate_new(&accounts, &account)?;
        self.secret_store.set(&account.id, secret)?;
        let mut next = accounts.clone();
        next.push(account.clone());
        if let Err(e) = self.store.save(&next) {
            let _ = self.secret_store.delete(&account.id);
            return Err(e);
        }
        *accounts = next;
        Ok(())
    }

    /// Saves how often an account looks for new mail (`None` = automatic).
    /// An unsupported value or a failed save leaves the setting unchanged.
    pub async fn set_check_minutes(&self, account_id: &str, minutes: Option<u32>) -> AppResult<()> {
        if let Some(m) = minutes {
            if !crate::model::CHECK_CHOICES.contains(&m) {
                return Err(AppError::Invalid("Choose 1, 3, 5 or 10 minutes".into()));
            }
        }
        let mut accounts = self.accounts.lock().await;
        let mut next = accounts.clone();
        next.iter_mut().find(|a| a.id == account_id).ok_or(AppError::AccountNotFound)?.check_minutes = minutes;
        self.store.save(&next)?;
        *accounts = next;
        Ok(())
    }

    /// Saves the account's manual special-folder mapping (`None` per role =
    /// automatic). Unknown accounts are refused and nothing is written.
    pub async fn set_special_folders(&self, account_id: &str, mapping: crate::model::SpecialFolders) -> AppResult<()> {
        let mut accounts = self.accounts.lock().await;
        let mut next = accounts.clone();
        next.iter_mut().find(|a| a.id == account_id).ok_or(AppError::AccountNotFound)?.special_folders = mapping;
        self.store.save(&next)?;
        *accounts = next;
        Ok(())
    }

    /// Removes an account's credential, settings, token, and session. The
    /// credential goes first: if it cannot be deleted the account stays, so
    /// no secret is left behind without an account to remove it from.
    pub async fn remove_account(&self, account_id: &str) -> AppResult<()> {
        {
            let mut accounts = self.accounts.lock().await;
            if !accounts.iter().any(|a| a.id == account_id) {
                return Err(AppError::AccountNotFound);
            }
            let previous = self.secret_store.get(account_id).ok().flatten();
            self.secret_store.delete(account_id)?;
            let next: Vec<Account> = accounts.iter().filter(|a| a.id != account_id).cloned().collect();
            if let Err(e) = self.store.save(&next) {
                // Keep the account usable when its settings could not change.
                if let Some(secret) = previous {
                    let _ = self.secret_store.set(account_id, &secret);
                }
                return Err(e);
            }
            *accounts = next;
        }
        self.tokens.lock().await.remove(account_id);
        let slot = self.sessions.lock().unwrap().remove(account_id);
        if let Some(slot) = slot {
            if let Some(mut session) = slot.lock().await.take() {
                let _ = session.logout().await;
            }
        }
        Ok(())
    }

    /// Keeps an already signed-in session for an account, such as the one
    /// opened while adding it.
    pub async fn cache_session(&self, account_id: &str, session: ImapSession) {
        *self.slot(account_id).lock().await = Some(session);
    }

    /// Keeps a fresh access token, such as the one from a Google sign-in.
    pub async fn cache_token(&self, account_id: &str, token: AccessToken) {
        self.tokens.lock().await.insert(account_id.to_string(), token);
    }

    /// Resolves what an account signs in with. Google access tokens are
    /// refreshed when they expire.
    pub async fn credential(&self, account: &Account) -> AppResult<Credential> {
        let secret = self.secret_store.get(&account.id)?;
        match account.auth {
            AuthMethod::Password => secret.map(Credential::Password).ok_or_else(|| {
                AppError::Auth("No saved password; remove the account and add it again".into())
            }),
            AuthMethod::GoogleOauth => {
                let mut tokens = self.tokens.lock().await;
                if let Some(token) = tokens.get(&account.id).filter(|t| t.is_valid()) {
                    return Ok(Credential::Bearer(token.token.clone()));
                }
                let refresh_token = secret.ok_or_else(|| {
                    AppError::Auth("Google sign-in expired; remove the account and add it again".into())
                })?;
                let token = oauth::refresh(&GoogleClient::from_env()?, &refresh_token).await?;
                let bearer = token.token.clone();
                tokens.insert(account.id.clone(), token);
                Ok(Credential::Bearer(bearer))
            }
        }
    }

    fn slot(&self, account_id: &str) -> SessionSlot {
        self.sessions
            .lock()
            .unwrap()
            .entry(account_id.to_string())
            .or_default()
            .clone()
    }

    /// Opens a new, independent IMAP session (never the shared cached one).
    /// Background watchers use this so they cannot block commands.
    pub async fn connect(&self, account: &Account) -> AppResult<ImapSession> {
        let credential = self.credential(account).await?;
        self.connect_with(account, &credential).await
    }

    /// The server's identity for connection limits: its first resolved
    /// address, so accounts on different names of one server share limits.
    async fn host_key(account: &Account) -> String {
        let host = account.imap.host.to_lowercase();
        let lookup = tokio::net::lookup_host((host.clone(), account.imap.port));
        let resolved = match tokio::time::timeout(Duration::from_secs(5), lookup).await {
            Ok(Ok(addrs)) => addrs.map(|a| a.ip().to_string()).min(),
            _ => None,
        };
        resolved.unwrap_or(host)
    }

    /// How long Mindy will not open connections for this account's server.
    pub async fn host_wait(&self, account: &Account) -> Option<Duration> {
        self.guard.wait(&Self::host_key(account).await)
    }

    /// Every new IMAP connection goes through here: it is counted against
    /// the host's hourly budget and backs the whole host off when the server
    /// does not answer.
    pub async fn connect_with(&self, account: &Account, credential: &Credential) -> AppResult<ImapSession> {
        let key = Self::host_key(account).await;
        let attempt = async {
            tokio::time::timeout(CONNECT_LIMIT, imap::connect(account, credential))
                .await
                .unwrap_or_else(|_| {
                    Err(AppError::Network(format!("{} {}", account.imap.host, host_guard::NO_ANSWER)))
                })
        };
        let result = self.guard.run(&key, &account.imap.host, attempt).await;
        if matches!(result, Err(AppError::Auth(_))) {
            // A rejected access token must not be reused.
            self.tokens.lock().await.remove(&account.id);
        }
        result
    }

    /// Runs a read or idempotent operation on the account's IMAP session. A
    /// broken session is dropped, reopened once, and the operation retried
    /// once.
    pub async fn with_session<T, F>(&self, account_id: &str, op: F) -> AppResult<T>
    where
        F: for<'s> FnMut(&'s mut ImapSession) -> BoxFuture<'s, AppResult<T>>,
    {
        self.run(account_id, op, Replay::Allowed).await
    }

    /// Runs an operation that must not happen twice, such as a move, delete,
    /// or append. A cached session that no longer answers is replaced before
    /// starting; once the operation has begun it is never repeated.
    pub async fn with_session_once<T, F>(&self, account_id: &str, op: F) -> AppResult<T>
    where
        F: for<'s> FnMut(&'s mut ImapSession) -> BoxFuture<'s, AppResult<T>>,
    {
        self.run(account_id, op, Replay::Never).await
    }

    async fn run<T, F>(&self, account_id: &str, op: F, replay: Replay) -> AppResult<T>
    where
        F: for<'s> FnMut(&'s mut ImapSession) -> BoxFuture<'s, AppResult<T>>,
    {
        let account = self.account(account_id).await?;
        let slot = self.slot(account_id);
        let mut guard = slot.lock().await;
        run_on_session(
            &mut guard,
            || Box::pin(self.connect(&account)),
            |s| Box::pin(async move { s.noop().await.map_err(AppError::from) }),
            op,
            replay,
        )
        .await
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{Security, ServerConfig};
    use std::sync::atomic::{AtomicUsize, Ordering};
    use crate::keychain::MemoryStore;

    struct TempDir(std::path::PathBuf);

    impl TempDir {
        fn new() -> Self {
            let dir = std::env::temp_dir().join(format!("mindy-test-{}", uuid::Uuid::new_v4()));
            std::fs::create_dir_all(&dir).unwrap();
            Self(dir)
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn account(id: &str, email: &str) -> Account {
        Account {
            id: id.into(),
            display_name: "Ana".into(),
            email: email.into(),
            username: email.into(),
            imap: ServerConfig { host: "imap.example.com".into(), port: 993, security: Security::Tls },
            smtp: ServerConfig { host: "smtp.example.com".into(), port: 465, security: Security::Tls },
            auth: AuthMethod::Password,
            check_minutes: None, special_folders: Default::default(),
        }
    }

    fn state(dir: &TempDir) -> (AppState, Arc<MemoryStore>) {
        let memory = Arc::new(MemoryStore::default());
        let state = AppState::new(AccountStore::new(&dir.0), Vec::new(), memory.clone());
        (state, memory)
    }

    #[tokio::test]
    async fn adding_and_removing_an_account_keeps_store_and_keychain_in_step() {
        let dir = TempDir::new();
        let (state, memory) = state(&dir);
        state.add_account(account("a1", "ana@example.com"), "pw").await.unwrap();
        assert_eq!(memory.get("a1").unwrap().as_deref(), Some("pw"));
        assert_eq!(AccountStore::new(&dir.0).load().unwrap().len(), 1);
        match state.credential(&account("a1", "ana@example.com")).await.unwrap() {
            Credential::Password(p) => assert_eq!(p, "pw"),
            Credential::Bearer(_) => panic!("expected a password"),
        }

        state.remove_account("a1").await.unwrap();
        assert_eq!(memory.get("a1").unwrap(), None);
        assert!(AccountStore::new(&dir.0).load().unwrap().is_empty());
        assert!(state.accounts().await.is_empty());
    }

    #[tokio::test]
    async fn duplicate_account_is_rejected_without_side_effects() {
        let dir = TempDir::new();
        let (state, memory) = state(&dir);
        state.add_account(account("a1", "ana@example.com"), "pw").await.unwrap();
        let before = std::fs::read(dir.0.join("accounts.json")).unwrap();

        let err = state.add_account(account("a2", "Ana@Example.com"), "other").await.unwrap_err();
        assert_eq!(err.to_string(), "Ana@Example.com is already added");
        assert_eq!(memory.get("a2").unwrap(), None);
        assert_eq!(std::fs::read(dir.0.join("accounts.json")).unwrap(), before);
        assert_eq!(state.accounts().await.len(), 1);
    }

    #[tokio::test]
    async fn the_check_interval_is_saved_per_account_and_validated() {
        let dir = TempDir::new();
        let (state, _) = state(&dir);
        state.add_account(account("a1", "ana@example.com"), "pw").await.unwrap();
        state.add_account(account("a2", "bob@example.com"), "pw").await.unwrap();

        state.set_check_minutes("a1", Some(3)).await.unwrap();
        let saved = AccountStore::new(&dir.0).load().unwrap();
        assert_eq!(saved[0].check_minutes, Some(3));
        assert_eq!(saved[1].check_minutes, None);
        assert_eq!(state.account("a1").await.unwrap().check_minutes, Some(3));

        let before = std::fs::read(dir.0.join("accounts.json")).unwrap();
        let err = state.set_check_minutes("a1", Some(2)).await.unwrap_err();
        assert_eq!(err.to_string(), "Choose 1, 3, 5 or 10 minutes");
        assert!(matches!(state.set_check_minutes("zz", Some(1)).await, Err(AppError::AccountNotFound)));
        assert_eq!(std::fs::read(dir.0.join("accounts.json")).unwrap(), before);
        assert_eq!(state.account("a1").await.unwrap().check_minutes, Some(3));

        state.set_check_minutes("a1", None).await.unwrap();
        assert_eq!(state.account("a1").await.unwrap().check_minutes, None);
    }

    #[tokio::test]
    async fn special_folder_mapping_persists_and_unknown_account_changes_nothing() {
        let dir = TempDir::new();
        let (state, _memory) = state(&dir);
        state.add_account(account("a1", "ana@example.com"), "pw").await.unwrap();
        let mut mapping = crate::model::SpecialFolders::default();
        assert!(mapping.set("trash", Some("Basura".into())));
        state.set_special_folders("a1", mapping.clone()).await.unwrap();
        assert_eq!(state.account("a1").await.unwrap().special_folders, mapping);
        assert_eq!(AccountStore::new(&dir.0).load().unwrap()[0].special_folders, mapping);
        let before = std::fs::read(dir.0.join("accounts.json")).unwrap();
        assert!(matches!(state.set_special_folders("zz", Default::default()).await, Err(AppError::AccountNotFound)));
        assert_eq!(std::fs::read(dir.0.join("accounts.json")).unwrap(), before);
    }

    #[test]
    fn server_refusals_are_not_connection_errors() {
        assert!(!is_connection_error(&AppError::Imap("over quota".into())));
        assert!(is_connection_error(&AppError::Network("reset".into())));
    }

    /// A credential store whose deletions fail.
    #[derive(Default)]
    struct StuckStore(MemoryStore);

    impl SecretStore for StuckStore {
        fn get(&self, account_id: &str) -> AppResult<Option<String>> {
            self.0.get(account_id)
        }
        fn set(&self, account_id: &str, secret: &str) -> AppResult<()> {
            self.0.set(account_id, secret)
        }
        fn delete(&self, _account_id: &str) -> AppResult<()> {
            Err(AppError::Secret("locked".into()))
        }
    }

    #[tokio::test]
    async fn failed_credential_deletion_keeps_the_account() {
        let dir = TempDir::new();
        let stuck = Arc::new(StuckStore::default());
        let state = AppState::new(AccountStore::new(&dir.0), Vec::new(), stuck.clone());
        state.add_account(account("a1", "ana@example.com"), "pw").await.unwrap();
        let before = std::fs::read(dir.0.join("accounts.json")).unwrap();

        let err = state.remove_account("a1").await.unwrap_err();
        assert_eq!(err.to_string(), "Credential store error: locked");
        assert_eq!(std::fs::read(dir.0.join("accounts.json")).unwrap(), before);
        assert_eq!(state.accounts().await.len(), 1);
        assert_eq!(stuck.get("a1").unwrap().as_deref(), Some("pw"));
    }

    #[tokio::test]
    async fn removing_an_account_forgets_its_token_and_session_slot() {
        let dir = TempDir::new();
        let (state, _) = state(&dir);
        state.add_account(account("a1", "ana@example.com"), "pw").await.unwrap();
        let token = AccessToken {
            token: "tok".into(),
            expires_at: std::time::Instant::now() + std::time::Duration::from_secs(600),
        };
        state.cache_token("a1", token).await;
        let _ = state.slot("a1");

        state.remove_account("a1").await.unwrap();
        assert!(state.tokens.lock().await.get("a1").is_none());
        assert!(!state.sessions.lock().unwrap().contains_key("a1"));
    }

    /// A stand-in IMAP session: `alive` decides whether its NOOP succeeds.
    struct FakeSession {
        alive: bool,
    }

    struct Counters {
        connects: AtomicUsize,
        runs: AtomicUsize,
    }

    async fn run_fake(
        slot: &mut Option<FakeSession>,
        replay: Replay,
        counters: &Counters,
        results: &std::sync::Mutex<Vec<AppResult<u32>>>,
    ) -> AppResult<u32> {
        run_on_session(
            slot,
            || {
                counters.connects.fetch_add(1, Ordering::SeqCst);
                Box::pin(async { Ok(FakeSession { alive: true }) })
            },
            |s| {
                let alive = s.alive;
                Box::pin(async move {
                    if alive { Ok(()) } else { Err(AppError::Network("closed".into())) }
                })
            },
            |_s| {
                counters.runs.fetch_add(1, Ordering::SeqCst);
                let next = results.lock().unwrap().remove(0);
                Box::pin(async move { next })
            },
            replay,
        )
        .await
    }

    fn counters() -> Counters {
        Counters { connects: AtomicUsize::new(0), runs: AtomicUsize::new(0) }
    }

    #[tokio::test]
    async fn reads_are_retried_once_on_a_fresh_session_after_a_dropped_connection() {
        let c = counters();
        let results = std::sync::Mutex::new(vec![Err(AppError::Network("reset".into())), Ok(7)]);
        let mut slot = Some(FakeSession { alive: true });
        assert_eq!(run_fake(&mut slot, Replay::Allowed, &c, &results).await.unwrap(), 7);
        assert_eq!(c.runs.load(Ordering::SeqCst), 2);
        assert_eq!(c.connects.load(Ordering::SeqCst), 1);
    }

    #[tokio::test]
    async fn non_idempotent_operations_are_never_replayed() {
        let c = counters();
        let results = std::sync::Mutex::new(vec![Err(AppError::Network("reset".into())), Ok(7)]);
        let mut slot = Some(FakeSession { alive: true });
        let err = run_fake(&mut slot, Replay::Never, &c, &results).await.unwrap_err();
        assert_eq!(err.to_string(), "Could not reach the server: reset");
        assert_eq!(c.runs.load(Ordering::SeqCst), 1);
        assert_eq!(c.connects.load(Ordering::SeqCst), 0);
        assert!(slot.is_none(), "the broken session is dropped");
    }

    #[tokio::test]
    async fn non_idempotent_operations_reconnect_a_dead_session_before_starting() {
        let c = counters();
        let results = std::sync::Mutex::new(vec![Ok(7)]);
        let mut slot = Some(FakeSession { alive: false });
        assert_eq!(run_fake(&mut slot, Replay::Never, &c, &results).await.unwrap(), 7);
        assert_eq!(c.runs.load(Ordering::SeqCst), 1);
        assert_eq!(c.connects.load(Ordering::SeqCst), 1);
    }

    #[tokio::test]
    async fn on_demand_operations_reuse_the_live_session_without_connecting() {
        let c = counters();
        let results = std::sync::Mutex::new(vec![Ok(1), Ok(2), Ok(3)]);
        let mut slot = Some(FakeSession { alive: true });
        for replay in [Replay::Allowed, Replay::Never, Replay::Allowed] {
            run_fake(&mut slot, replay, &c, &results).await.unwrap();
        }
        assert_eq!(c.connects.load(Ordering::SeqCst), 0, "the account's one session serves every operation");
    }

    #[tokio::test]
    async fn server_refusals_are_neither_retried_nor_drop_the_session() {
        let c = counters();
        let results = std::sync::Mutex::new(vec![Err(AppError::Imap("over quota".into())), Ok(7)]);
        let mut slot = Some(FakeSession { alive: true });
        let err = run_fake(&mut slot, Replay::Allowed, &c, &results).await.unwrap_err();
        assert_eq!(err.to_string(), "Mail server error: over quota");
        assert_eq!(c.runs.load(Ordering::SeqCst), 1);
        assert_eq!(c.connects.load(Ordering::SeqCst), 0);
        assert!(slot.is_some());
    }

    #[tokio::test]
    async fn unknown_account_is_reported() {
        let dir = TempDir::new();
        let (state, _) = state(&dir);
        assert_eq!(state.remove_account("nope").await.unwrap_err().to_string(), "Account not found");
        let err = state
            .with_session("nope", |s| Box::pin(imap::list_folders(s)))
            .await
            .unwrap_err();
        assert_eq!(err.to_string(), "Account not found");
        let err = state
            .with_session_once("nope", |s| Box::pin(imap::list_folders(s)))
            .await
            .unwrap_err();
        assert_eq!(err.to_string(), "Account not found");
    }
}
