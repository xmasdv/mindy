//! Shared backend state: accounts, credentials, and live IMAP sessions.
//!
//! Everything here lives in memory. Only account settings are written to
//! disk, through [`AccountStore`].

use std::collections::HashMap;
use std::sync::Arc;
use std::time::Duration;

use futures::future::BoxFuture;
use tokio::sync::Mutex;

use crate::error::{AppError, AppResult, NetCause, invalid, sign_in};
use crate::host_guard::{
    HostGuard, Outcome, Priority, SessionPermit, host_connection_cap, host_paused_error,
};
use crate::imap::{self, Capabilities, Credential, ImapSession, Stream};
use crate::keychain::SecretStore;
use crate::model::{Account, AccountUpdate, AuthMethod, Folder, MicrosoftKind};
use crate::oauth::{self, AccessToken, GoogleClient, MicrosoftClient};
use crate::store::AccountStore;

/// A whole connect (TCP, TLS, login) that takes longer counts as no answer.
const CONNECT_LIMIT: Duration = Duration::from_secs(45);

/// The default limit for waiting on an account's session slot and, separately,
/// for running the operation (and any reconnect) once the slot is acquired.
/// When the operation runs out of time the session is evicted (see
/// [`run_bounded`]); callers with slower or faster work pass their own limit
/// through `with_session_for` / `with_session_once_for`.
pub const OP_TIMEOUT: Duration = Duration::from_secs(60);

/// Idle cached command sessions unused for at least this long are logged out
/// and dropped so steady-state connections per host stay at N (watchers only).
pub const IDLE_SESSION_TTL: Duration = Duration::from_secs(60);
const LOGOUT_TIMEOUT: Duration = Duration::from_secs(2);
const KEEPALIVE_TICK: Duration = Duration::from_secs(30);

/// Locks a std mutex, taking the data back if a panicking holder poisoned it:
/// the data these mutexes guard (maps, counters) stays consistent between
/// statements, so poisoning must not turn into a second panic. The one helper
/// used everywhere instead of `lock().unwrap()`.
pub fn lock<T>(mutex: &std::sync::Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(|e| e.into_inner())
}

/// An open IMAP session paired with its RAII per-host concurrency permit.
pub struct PermittedSession {
    pub session: ImapSession,
    /// Read once when this connection was opened (`imap::connect`), after sign-in.
    pub caps: Capabilities,
    _permit: SessionPermit,
    host_key: String,
}

impl PermittedSession {
    pub fn into_parts(self) -> (ImapSession, Capabilities, SessionPermit) {
        (self.session, self.caps, self._permit)
    }
}

impl std::ops::Deref for PermittedSession {
    type Target = ImapSession;

    fn deref(&self) -> &Self::Target {
        &self.session
    }
}

impl std::ops::DerefMut for PermittedSession {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.session
    }
}

struct TimedSession<S> {
    session: S,
    caps: Capabilities,
    _permit: Option<SessionPermit>,
    host_key: String,
    last_used: tokio::time::Instant,
}

impl From<PermittedSession> for TimedSession<ImapSession> {
    fn from(p: PermittedSession) -> Self {
        Self {
            session: p.session,
            caps: p.caps,
            _permit: Some(p._permit),
            host_key: p.host_key,
            last_used: tokio::time::Instant::now(),
        }
    }
}

async fn evict_idle_slot<S: Stream>(
    slot: &Mutex<Option<TimedSession<async_imap::Session<S>>>>,
    ttl: Duration,
) {
    let Ok(mut guard) = slot.try_lock() else {
        return;
    };
    let Some(cached) = guard.as_ref() else {
        return;
    };
    if cached.last_used.elapsed() < ttl {
        return;
    }
    if let Some(mut evicted) = guard.take() {
        drop(guard);
        let _ = tokio::time::timeout(LOGOUT_TIMEOUT, evicted.session.logout()).await;
    }
}

type TimedSlot<S> = Arc<Mutex<Option<TimedSession<async_imap::Session<S>>>>>;

async fn evict_one_idle_from<S: Stream>(slots: Vec<TimedSlot<S>>, host_key: &str) -> bool {
    let mut candidates: Vec<(usize, tokio::time::Instant)> = Vec::new();
    for (idx, slot) in slots.iter().enumerate() {
        let Ok(guard) = slot.try_lock() else {
            continue;
        };
        if let Some(s) = guard.as_ref()
            && s.host_key == host_key
        {
            candidates.push((idx, s.last_used));
        }
    }
    candidates.sort_by_key(|&(_, last_used)| last_used);
    for (idx, _) in candidates {
        let Ok(mut guard) = slots[idx].try_lock() else {
            continue;
        };
        if guard.as_ref().is_some_and(|s| s.host_key == host_key)
            && let Some(mut evicted) = guard.take()
        {
            drop(guard);
            let _ = tokio::time::timeout(LOGOUT_TIMEOUT, evicted.session.logout()).await;
            return true;
        }
    }
    false
}

/// Background reaper task that periodically logs out and drops idle cached
/// command sessions so steady-state connections per host stay at N (watchers only).
pub struct Keepalive {
    stop: tokio::sync::watch::Sender<bool>,
}

impl Keepalive {
    pub fn spawn(app: tauri::AppHandle) -> Self {
        use tauri::Manager;
        let (stop, mut cancel) = tokio::sync::watch::channel(false);
        tauri::async_runtime::spawn(async move {
            loop {
                tokio::select! {
                    _ = tokio::time::sleep(KEEPALIVE_TICK) => {}
                    _ = cancel.changed() => return,
                }
                if *cancel.borrow() {
                    return;
                }
                app.state::<AppState>()
                    .keepalive_pass(IDLE_SESSION_TTL)
                    .await;
            }
        });
        Self { stop }
    }

    pub fn stop(&self) {
        let _ = self.stop.send(true);
    }
}

type SessionSlot = Arc<Mutex<Option<TimedSession<ImapSession>>>>;
type RateLimitListener = Arc<dyn Fn(&str, Option<u64>) + Send + Sync>;

fn retry_at_ms(wait: Duration) -> u64 {
    let now_ms = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis();
    let wait_ms = wait.as_millis();
    u64::try_from(now_ms.saturating_add(wait_ms)).unwrap_or(u64::MAX)
}

pub struct AppState {
    store: AccountStore,
    accounts: Mutex<Vec<Account>>,
    secret_store: Arc<dyn SecretStore>,
    sessions: std::sync::Mutex<HashMap<String, SessionSlot>>,
    tokens: Mutex<HashMap<String, AccessToken>>,
    /// One lock per account so concurrent callers share a single token refresh.
    refreshing: std::sync::Mutex<HashMap<String, Arc<Mutex<()>>>>,
    guard: HostGuard,
    /// Each account's folders as last listed, roles resolved with its mapping:
    /// what judging a message's folder (Junk or not) reads instead of asking the
    /// server again. Dropped whenever the folders or the mapping may change.
    folders: std::sync::Mutex<HashMap<String, Arc<Vec<Folder>>>>,
    /// Accounts whose credentials were rejected (IMAP or SMTP). All automatic
    /// and session paths (`run`, `connect_for`, `connect_with_priority`,
    /// `smtp_attempt`) fail fast with `AppError::Auth` without touching DNS,
    /// `HostGuard`, or the network — including unified refreshes and opening
    /// the account's own folder. Only explicit user actions lift the pause:
    /// `update_account`, `remove_account`, `retry_account`, or a manual
    /// watcher retry. The boolean records whether the pause came from a
    /// bare-NO password rejection (`true`, so the watcher may re-probe on a
    /// slow 5/15/60-min backoff) or an explicit auth failure (`false`, parked).
    auth_paused: std::sync::Mutex<HashMap<String, bool>>,
    /// Accounts currently throttled/rate-limited by their provider, mapped to the
    /// Unix epoch timestamp (milliseconds) when the real HostGuard backoff ends.
    rate_limited: std::sync::Mutex<HashMap<String, u64>>,
    /// Optional listener notified when an account enters or exits rate-limiting.
    rate_limit_listener: std::sync::Mutex<Option<RateLimitListener>>,
    /// Cancels the sign-in in progress (the sender of its receiver).
    sign_in_cancel: std::sync::Mutex<Option<tokio::sync::watch::Sender<bool>>>,
}

fn auth_paused_error(retryable: bool) -> AppError {
    let msg = "Authentication paused after rejected credentials".to_owned();
    if retryable {
        AppError::AuthRetryable(msg)
    } else {
        AppError::Auth(msg)
    }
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
    if replay == Replay::Never
        && let Some(session) = slot.as_mut()
        && probe(session).await.is_err()
    {
        *slot = None;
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

/// [`run_on_session`] under the central time limit: acquiring the slot may
/// take at most `limit`, and once acquired the operation (and any reconnect)
/// gets its own full `limit` budget. When the operation runs out of time while
/// holding the session the session is EVICTED (the slot is emptied), because
/// the operation was cut off in the middle of an exchange and the stream may
/// hold half-read responses that would desynchronise the next command; the next
/// operation reconnects. Failing to get the slot in time evicts nothing
/// (somebody else owns that session).
async fn run_bounded<'c, S, T, C, P, F>(
    slot: &Mutex<Option<S>>,
    limit: Duration,
    connect: C,
    probe: P,
    op: F,
    replay: Replay,
) -> AppResult<T>
where
    C: FnMut() -> BoxFuture<'c, AppResult<S>>,
    P: for<'s> FnMut(&'s mut S) -> BoxFuture<'s, AppResult<()>>,
    F: for<'s> FnMut(&'s mut S) -> BoxFuture<'s, AppResult<T>>,
{
    struct EvictOnCancel<'a, 'b, S> {
        guard: &'a mut tokio::sync::MutexGuard<'b, Option<S>>,
        armed: bool,
    }
    impl<S> EvictOnCancel<'_, '_, S> {
        fn disarm(&mut self) {
            self.armed = false;
        }
    }
    impl<S> Drop for EvictOnCancel<'_, '_, S> {
        fn drop(&mut self) {
            if self.armed {
                **self.guard = None;
            }
        }
    }

    let Ok(mut guard) = tokio::time::timeout(limit, slot.lock()).await else {
        return Err(AppError::Timeout);
    };
    let mut evict = EvictOnCancel {
        guard: &mut guard,
        armed: true,
    };
    let outcome = tokio::time::timeout(
        limit,
        run_on_session(evict.guard, connect, probe, op, replay),
    )
    .await;
    match outcome {
        Ok(result) => {
            evict.disarm();
            result
        }
        Err(_) => Err(AppError::Timeout),
    }
}

impl AppState {
    pub fn new(
        store: AccountStore,
        accounts: Vec<Account>,
        secret_store: Arc<dyn SecretStore>,
    ) -> Self {
        Self {
            store,
            accounts: Mutex::new(accounts),
            secret_store,
            sessions: Default::default(),
            tokens: Default::default(),
            refreshing: Default::default(),
            guard: HostGuard::default(),
            folders: Default::default(),
            auth_paused: Default::default(),
            rate_limited: Default::default(),
            rate_limit_listener: Default::default(),
            sign_in_cancel: Default::default(),
        }
    }

    pub fn set_rate_limit_listener(
        &self,
        listener: impl Fn(&str, Option<u64>) + Send + Sync + 'static,
    ) {
        *lock(&self.rate_limit_listener) = Some(Arc::new(listener));
    }

    fn notify_rate_limit(&self, account_id: &str, retry_at: Option<u64>) {
        let listener = lock(&self.rate_limit_listener).clone();
        if let Some(listener) = listener {
            listener(account_id, retry_at);
        }
    }

    pub fn rate_limit_until(&self, account_id: &str) -> Option<u64> {
        lock(&self.rate_limited).get(account_id).copied()
    }

    pub fn rate_limited_accounts(&self) -> HashMap<String, u64> {
        lock(&self.rate_limited).clone()
    }

    pub fn set_rate_limited(&self, account_id: &str, wait: Duration) -> u64 {
        let until = retry_at_ms(wait);
        lock(&self.rate_limited).insert(account_id.to_owned(), until);
        self.notify_rate_limit(account_id, Some(until));
        until
    }

    pub fn clear_rate_limited(&self, account_id: &str) {
        if lock(&self.rate_limited).remove(account_id).is_some() {
            self.notify_rate_limit(account_id, None);
        }
    }

    /// Records a throttling response observed on an already-open session and
    /// updates both the shared [`HostGuard`] backoff and the account's cooldown.
    pub fn record_command_rate_limit(&self, account_id: &str, host_key: &str) -> u64 {
        let wait = self.guard.report_rate_limit(host_key);
        self.set_rate_limited(account_id, wait)
    }

    /// Clears the account's rate-limit state (and the host's rate-limit backoff,
    /// if active) after a successful IMAP command.
    pub fn clear_rate_limit_for(&self, account_id: &str, host_key: &str) {
        if self.guard.rate_limit_wait(host_key).is_some() {
            self.guard.report(host_key, Outcome::Reached);
        }
        self.clear_rate_limited(account_id);
    }

    /// Records a throttling response for `account` (for example from a dedicated
    /// watcher session), reusing the active [`HostGuard`] backoff if already set.
    pub async fn report_rate_limit_for_account(&self, account: &Account) -> u64 {
        let key = Self::host_key(&account.imap.host, account.imap.port).await;
        let wait = self
            .guard
            .rate_limit_wait(&key)
            .unwrap_or_else(|| self.guard.report_rate_limit(&key));
        self.set_rate_limited(&account.id, wait)
    }

    pub fn is_auth_paused(&self, account_id: &str) -> bool {
        lock(&self.auth_paused).contains_key(account_id)
    }

    pub fn is_auth_paused_retryable(&self, account_id: &str) -> Option<bool> {
        lock(&self.auth_paused).get(account_id).copied()
    }

    pub fn mark_auth_paused(&self, account_id: &str) {
        self.mark_auth_paused_with(account_id, false);
    }

    pub fn mark_auth_paused_with(&self, account_id: &str, retryable: bool) {
        lock(&self.auth_paused).insert(account_id.to_owned(), retryable);
    }

    pub fn clear_auth_paused(&self, account_id: &str) {
        lock(&self.auth_paused).remove(account_id);
    }

    /// Starts a sign-in that [`cancel_sign_in`](Self::cancel_sign_in) can end.
    /// Starting another one ends the previous one as cancelled.
    pub fn begin_sign_in(&self) -> tokio::sync::watch::Receiver<bool> {
        let (cancel, receiver) = tokio::sync::watch::channel(false);
        *lock(&self.sign_in_cancel) = Some(cancel);
        receiver
    }

    /// Cancels the sign-in in progress, if there is one.
    pub fn cancel_sign_in(&self) {
        if let Some(cancel) = lock(&self.sign_in_cancel).as_ref() {
            let _ = cancel.send(true);
        }
    }

    /// Keeps the folder list an account just got from its server. Ignores
    /// accounts that have since been removed.
    pub async fn remember_folders(&self, account_id: &str, folders: &[Folder]) {
        let accounts = self.accounts.lock().await;
        if accounts.iter().any(|a| a.id == account_id) {
            lock(&self.folders).insert(account_id.to_owned(), Arc::new(folders.to_vec()));
        }
    }

    /// Forgets the account's folder list (a folder was created, renamed or
    /// deleted, or the mapping changed): the next reader lists again.
    pub fn forget_folders(&self, account_id: &str) {
        lock(&self.folders).remove(account_id);
    }

    /// How listings and reads of `account` judge their senders: its authserv-id,
    /// its mapping and, when known, its folders (so no LIST is needed to tell Junk).
    pub fn judge(&self, account: &Account) -> imap::Judge {
        imap::Judge::of(account, lock(&self.folders).get(&account.id).cloned())
    }

    /// The account's folders: as last listed, or listed once now and kept.
    pub async fn folders(&self, account: &Account) -> AppResult<Arc<Vec<Folder>>> {
        if let Some(known) = lock(&self.folders).get(&account.id).cloned() {
            return Ok(known);
        }
        let mapping = account.special_folders.clone();
        let listed = self
            .with_session(&account.id, |s, caps| {
                let mapping = mapping.clone();
                Box::pin(async move { imap::list_folders_mapped(s, caps, &mapping).await })
            })
            .await?;
        self.remember_folders(&account.id, &listed).await;
        Ok(Arc::new(listed))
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
        let key = account.secret_key();
        self.secret_store.set(&key, secret)?;
        let mut next = accounts.clone();
        next.push(account.clone());
        if let Err(e) = self.store.save(&next) {
            let _ = self.secret_store.delete(&key);
            return Err(e);
        }
        *accounts = next;
        Ok(())
    }

    /// Saves how often an account looks for new mail (`None` = automatic).
    /// An unsupported value or a failed save leaves the setting unchanged.
    pub async fn set_check_minutes(&self, account_id: &str, minutes: Option<u32>) -> AppResult<()> {
        if let Some(m) = minutes
            && !crate::model::CHECK_CHOICES.contains(&m)
        {
            return Err(AppError::rejected(
                invalid::CHECK_MINUTES,
                "Choose 1, 3, 5 or 10 minutes",
            ));
        }
        let mut accounts = self.accounts.lock().await;
        let mut next = accounts.clone();
        next.iter_mut()
            .find(|a| a.id == account_id)
            .ok_or(AppError::AccountNotFound)?
            .check_minutes = minutes;
        self.store.save(&next)?;
        *accounts = next;
        Ok(())
    }

    /// Adopts the authserv-id the watcher learned (see `trusted::AuthservLearner`),
    /// unless one is already known. `listed` is the account as the listing saw
    /// it: when its mail server has been edited since, the id belongs to the old
    /// server and is dropped.
    pub async fn learn_authserv(&self, listed: &Account, authserv: &str) -> AppResult<()> {
        let mut accounts = self.accounts.lock().await;
        let mut next = accounts.clone();
        let account = next
            .iter_mut()
            .find(|a| a.id == listed.id)
            .ok_or(AppError::AccountNotFound)?;
        if account.authserv_id.is_some() || account.imap != listed.imap {
            return Ok(());
        }
        account.authserv_id = Some(authserv.to_owned());
        self.store.save(&next)?;
        *accounts = next;
        Ok(())
    }

    /// Saves the account's manual special-folder mapping (`None` per role =
    /// automatic). Unknown accounts are refused and nothing is written.
    pub async fn set_special_folders(
        &self,
        account_id: &str,
        mapping: crate::model::SpecialFolders,
    ) -> AppResult<()> {
        mapping.ensure_distinct()?;
        let mut accounts = self.accounts.lock().await;
        let mut next = accounts.clone();
        next.iter_mut()
            .find(|a| a.id == account_id)
            .ok_or(AppError::AccountNotFound)?
            .special_folders = mapping;
        self.store.save(&next)?;
        *accounts = next;
        self.forget_folders(account_id);
        Ok(())
    }

    /// Applies an edit to an account. When anything a login depends on
    /// changes, `verify` (a real connection test with the new settings and
    /// the new or stored password) must succeed first; if it fails, neither
    /// the settings file nor the credential store is touched. A blank
    /// password keeps the stored one. Google accounts only take a new name.
    /// `verify` receives the account as it was when the edit began, the edited
    /// account and the credential. If the stored login settings or credential
    /// version changed meanwhile (another edit saved first), the edit is
    /// rejected as stale without writing anything.
    pub async fn update_account<F, Fut>(
        &self,
        update: AccountUpdate,
        verify: F,
    ) -> AppResult<Account>
    where
        F: FnOnce(Account, Account, Credential) -> Fut,
        Fut: std::future::Future<Output = AppResult<()>>,
    {
        let old = self.account(&update.id).await?;
        let password = update.password.clone().filter(|p| !p.is_empty());
        let mut updated = old.clone();
        updated.display_name = update.display_name.trim().to_string();
        if old.auth == AuthMethod::Password {
            updated.username = update.username.trim().to_string();
            updated.imap = update.imap.trimmed();
            updated.smtp = update.smtp.trimmed();
        } else if password.is_some() {
            return match old.auth {
                AuthMethod::GoogleOauth => Err(AppError::rejected(
                    invalid::GOOGLE_SIGN_IN,
                    "Google accounts sign in with Google",
                )),
                AuthMethod::MicrosoftOauth | AuthMethod::MicrosoftWorkOauth => {
                    Err(AppError::rejected(
                        invalid::MICROSOFT_SIGN_IN,
                        "Microsoft accounts sign in with Microsoft",
                    ))
                }
                AuthMethod::Password => unreachable!(),
            };
        }
        crate::store::validate_update(&self.accounts().await, &updated)?;
        // Pointing an account at another server must not send the stored
        // password there: it has to be typed again. Checked before the stored
        // secret is read or any connection is opened.
        if password.is_none() && crate::store::server_host_changed(&old, &updated) {
            return Err(AppError::rejected(
                invalid::PASSWORD_AGAIN,
                "Enter the password again to use a different server",
            ));
        }

        if crate::store::needs_connection_test(&old, &updated, password.is_some()) {
            let credential = match &password {
                Some(p) => Credential::Password(p.clone()),
                None => self.credential(&old).await?,
            };
            let was_paused = self.is_auth_paused(&old.id);
            self.clear_auth_paused(&old.id);
            if let Err(e) = verify(old.clone(), updated.clone(), credential).await {
                if was_paused {
                    self.mark_auth_paused(&old.id);
                }
                return Err(e);
            }
        }

        // Commit. The new secret is written under the next credential version
        // first, then the settings (which name that version) are saved
        // atomically, then the old entry is removed. At every boundary the
        // saved settings point at a secret that exists.
        let (saved, stale_key) = {
            let mut accounts = self.accounts.lock().await;
            let slot = accounts
                .iter()
                .position(|a| a.id == updated.id)
                .ok_or(AppError::AccountNotFound)?;
            let current = accounts[slot].clone();
            if crate::store::login_settings_changed(&old, &current) {
                return Err(AppError::rejected(
                    invalid::ACCOUNT_CHANGED,
                    "This account was changed meanwhile; review and save again",
                ));
            }
            updated.credential_version = current.credential_version;
            updated.check_minutes = current.check_minutes;
            updated.special_folders = current.special_folders.clone();
            // The id names the old mail server's own header; another server needs learning again.
            updated.authserv_id = current
                .authserv_id
                .clone()
                .filter(|_| updated.imap == current.imap);
            let mut new_key = None;
            if let Some(new_secret) = &password {
                updated.credential_version = current.credential_version + 1;
                let key = updated.secret_key();
                self.secret_store.set(&key, new_secret)?;
                new_key = Some(key);
            }
            let mut next = accounts.clone();
            next[slot] = updated.clone();
            if let Err(e) = self.store.save(&next) {
                if let Some(key) = new_key {
                    let _ = self.secret_store.delete(&key);
                }
                return Err(e);
            }
            *accounts = next;
            (updated.clone(), new_key.map(|_| current.secret_key()))
        };
        if let Some(key) = stale_key {
            // The settings already use the new entry; a leftover old one is harmless.
            if let Err(e) = self.secret_store.delete(&key) {
                crate::logging::log_error(&saved.id, crate::logging::Stage::Credentials, &e);
            }
        }
        self.clear_auth_paused(&saved.id);
        self.drop_connections(&saved.id).await;
        Ok(saved)
    }

    /// Persists a new account order. `ids` must list every account once.
    pub async fn reorder_accounts(&self, ids: &[String]) -> AppResult<Vec<Account>> {
        let mut accounts = self.accounts.lock().await;
        let next = crate::store::reordered(&accounts, ids)?;
        self.store.save(&next)?;
        *accounts = next.clone();
        Ok(next)
    }

    /// Forgets an account's cached token and session so the next use signs
    /// in again with its current settings.
    async fn drop_connections(&self, account_id: &str) {
        self.tokens.lock().await.remove(account_id);
        lock(&self.refreshing).remove(account_id);
        self.forget_folders(account_id);
        let slot = lock(&self.sessions).remove(account_id);
        if let Some(slot) = slot
            && let Some(mut cached) = slot.lock().await.take()
        {
            let _ = cached.session.logout().await;
        }
    }

    /// Drains every cached IMAP session and sends `LOGOUT` concurrently so a
    /// clean app exit does not leave open sessions hanging on the server.
    pub async fn logout_all_sessions(&self) {
        let slots: Vec<SessionSlot> = lock(&self.sessions).drain().map(|(_, s)| s).collect();
        futures::future::join_all(slots.into_iter().map(|slot| async move {
            let mut guard = slot.lock().await;
            if let Some(mut cached) = guard.take() {
                let _ = cached.session.logout().await;
            }
        }))
        .await;
    }

    /// Removes an account's credential, settings, token, and session. The
    /// credential goes first: if it cannot be deleted the account stays, so
    /// no secret is left behind without an account to remove it from.
    pub async fn remove_account(&self, account_id: &str) -> AppResult<()> {
        {
            let mut accounts = self.accounts.lock().await;
            let account = accounts
                .iter()
                .find(|a| a.id == account_id)
                .cloned()
                .ok_or(AppError::AccountNotFound)?;
            let key = account.secret_key();
            let previous = self.secret_store.get(&key).ok().flatten();
            self.secret_store.delete(&key)?;
            let next: Vec<Account> = accounts
                .iter()
                .filter(|a| a.id != account_id)
                .cloned()
                .collect();
            if let Err(e) = self.store.save(&next) {
                // Keep the account usable when its settings could not change.
                if let Some(secret) = previous {
                    let _ = self.secret_store.set(&key, &secret);
                }
                return Err(e);
            }
            *accounts = next;
            if account.credential_version > 0 {
                // Best effort: the legacy entry normally is gone already.
                let _ = self.secret_store.delete(&account.secret_key_at(0));
            }
        }
        self.clear_auth_paused(account_id);
        self.clear_rate_limited(account_id);
        self.drop_connections(account_id).await;
        Ok(())
    }

    /// Keeps an already signed-in session for an account, such as the one
    /// opened while adding it.
    pub async fn cache_session(&self, account_id: &str, session: PermittedSession) {
        *self.slot(account_id).lock().await = Some(TimedSession::from(session));
    }

    /// Stores the refresh token of a fresh sign-in for an OAuth account and drops
    /// its old access token and session and the auth pause. The account, its
    /// settings and its local index are untouched.
    pub async fn replace_refresh_token(
        &self,
        account_id: &str,
        refresh_token: &str,
    ) -> AppResult<()> {
        let account = self.account(account_id).await?;
        self.secret_store
            .set(&account.secret_key(), refresh_token)?;
        self.clear_auth_paused(account_id);
        self.clear_rate_limited(account_id);
        self.drop_connections(account_id).await;
        Ok(())
    }

    /// Keeps a fresh access token, such as the one from a Google sign-in.
    pub async fn cache_token(&self, account_id: &str, token: AccessToken) {
        self.tokens
            .lock()
            .await
            .insert(account_id.to_string(), token);
    }

    /// Resolves what an account signs in with. OAuth access tokens are
    /// refreshed when they expire.
    pub async fn credential(&self, account: &Account) -> AppResult<Credential> {
        Ok(self.credential_with_origin(account).await?.0)
    }

    /// Resolves what an account signs in with and whether the credential came
    /// from the in-memory OAuth access-token cache (`true`) rather than a fresh
    /// token refresh or saved password (`false`).
    pub async fn credential_with_origin(&self, account: &Account) -> AppResult<(Credential, bool)> {
        let secret = self.secret_store.get(&account.secret_key())?;
        match account.auth {
            AuthMethod::Password => secret
                .map(|pw| (Credential::Password(pw), false))
                .ok_or_else(|| {
                    AppError::Auth("No saved password; remove the account and add it again".into())
                }),
            AuthMethod::GoogleOauth => {
                let (bearer, from_cache) = self
                    .bearer_with_origin(&account.id, || async move {
                        let refresh_token = secret.ok_or_else(|| {
                            AppError::sign_in(sign_in::EXPIRED, "Google sign-in expired")
                        })?;
                        oauth::refresh(&GoogleClient::from_env()?, &refresh_token).await
                    })
                    .await?;
                Ok((Credential::Bearer(bearer), from_cache))
            }
            AuthMethod::MicrosoftOauth | AuthMethod::MicrosoftWorkOauth => {
                let kind = if account.auth == AuthMethod::MicrosoftWorkOauth {
                    MicrosoftKind::Work
                } else {
                    MicrosoftKind::Personal
                };
                let key = account.secret_key();
                let account_id = account.id.clone();
                let (bearer, from_cache) = self
                    .bearer_with_origin(&account.id, || async move {
                        let refresh_token = secret.ok_or_else(|| {
                            AppError::Auth(
                                "Microsoft sign-in expired; remove the account and add it again"
                                    .into(),
                            )
                        })?;
                        let refreshed = oauth::refresh_microsoft(
                            &MicrosoftClient::from_env()?,
                            &refresh_token,
                            kind,
                        )
                        .await?;
                        if let Some(rotated) = refreshed
                            .refresh_token
                            .filter(|next| !next.is_empty() && next != &refresh_token)
                            && let Err(e) = self.secret_store.set(&key, &rotated)
                        {
                            crate::logging::log_error(
                                &account_id,
                                crate::logging::Stage::Credentials,
                                &e,
                            );
                        }
                        Ok(refreshed.access)
                    })
                    .await?;
                Ok((Credential::Bearer(bearer), from_cache))
            }
        }
    }

    /// Evicts `account_id`'s cached access token only if it still matches the
    /// rejected bearer string, so a concurrent refresh is never wiped.
    async fn evict_cached_token_if_matches(&self, account_id: &str, rejected: &Credential) {
        if let Credential::Bearer(bearer) = rejected {
            let mut tokens = self.tokens.lock().await;
            if tokens.get(account_id).is_some_and(|t| t.token == *bearer) {
                tokens.remove(account_id);
            }
        }
    }

    /// The account's valid access token, calling `refresh` only when there is
    /// none. The refresh is single-flight per account (callers that arrive
    /// meanwhile wait for it and reuse its token) and the shared `tokens` map
    /// is NOT locked while it runs, so one slow token endpoint never stalls
    /// the other accounts.
    #[cfg(test)]
    async fn bearer<F, Fut>(&self, account_id: &str, refresh: F) -> AppResult<String>
    where
        F: FnOnce() -> Fut,
        Fut: std::future::Future<Output = AppResult<AccessToken>>,
    {
        Ok(self.bearer_with_origin(account_id, refresh).await?.0)
    }

    /// Like `bearer`, also reporting whether the token came from the in-memory
    /// cache (`true`) or was freshly refreshed by this call (`false`).
    async fn bearer_with_origin<F, Fut>(
        &self,
        account_id: &str,
        refresh: F,
    ) -> AppResult<(String, bool)>
    where
        F: FnOnce() -> Fut,
        Fut: std::future::Future<Output = AppResult<AccessToken>>,
    {
        if let Some(token) = self
            .tokens
            .lock()
            .await
            .get(account_id)
            .filter(|t| t.is_valid())
        {
            return Ok((token.token.clone(), true));
        }
        let flight = lock(&self.refreshing)
            .entry(account_id.to_string())
            .or_default()
            .clone();
        let _single = flight.lock().await;
        // Another caller may have refreshed while this one waited its turn.
        if let Some(token) = self
            .tokens
            .lock()
            .await
            .get(account_id)
            .filter(|t| t.is_valid())
        {
            return Ok((token.token.clone(), true));
        }
        let token = refresh().await?;
        let bearer = token.token.clone();
        self.tokens
            .lock()
            .await
            .insert(account_id.to_string(), token);
        Ok((bearer, false))
    }

    fn slot(&self, account_id: &str) -> SessionSlot {
        lock(&self.sessions)
            .entry(account_id.to_string())
            .or_default()
            .clone()
    }

    /// Opens a new, independent IMAP session (never the shared cached one).
    /// Background watchers use this so they cannot block commands, and wait
    /// behind interactive connects at the per-host gate.
    pub async fn connect(&self, account: &Account) -> AppResult<PermittedSession> {
        self.connect_for(account, Priority::Background).await
    }

    /// Opens a new, independent IMAP session with interactive priority, used
    /// for a single manual retry probe when an account is auth-paused.
    pub async fn connect_interactive(&self, account: &Account) -> AppResult<PermittedSession> {
        self.connect_for(account, Priority::Interactive).await
    }

    /// Explicitly lifts an account's auth pause and runs ONE interactive
    /// sign-in probe. If the attempt fails (with `AppError::Auth` or any other
    /// error while previously paused), `auth_paused` is immediately re-armed so
    /// subsequent automatic calls make zero network attempts.
    pub async fn retry_account(&self, account_id: &str) -> AppResult<()> {
        let account = self.account(account_id).await?;
        let prev_retryable = self.is_auth_paused_retryable(&account.id);
        self.clear_auth_paused(&account.id);
        match self.connect_interactive(&account).await {
            Ok(session) => {
                self.cache_session(&account.id, session).await;
                Ok(())
            }
            Err(e) => {
                if e.is_auth() {
                    self.mark_auth_paused_with(&account.id, e.is_auth_retryable());
                } else if let Some(retryable) = prev_retryable {
                    self.mark_auth_paused_with(&account.id, retryable);
                }
                Err(e)
            }
        }
    }

    /// Probes a background connection for an account whose auth pause was
    /// scheduled for automatic retry (bare-NO password rejection). Re-arms the
    /// pause on failure so other callers stay quiet, preserving the previous
    /// retryable flag if the re-probe fails with a non-auth error.
    pub async fn connect_for_auth_retry(&self, account: &Account) -> AppResult<PermittedSession> {
        let prev_retryable = self.is_auth_paused_retryable(&account.id);
        self.clear_auth_paused(&account.id);
        match self.connect(account).await {
            Ok(session) => Ok(session),
            Err(e) => {
                if e.is_auth() {
                    self.mark_auth_paused_with(&account.id, e.is_auth_retryable());
                } else if let Some(retryable) = prev_retryable {
                    self.mark_auth_paused_with(&account.id, retryable);
                }
                Err(e)
            }
        }
    }

    /// Probes a background connection and caches the session on success, for
    /// polling watchers recovering from a retryable auth pause.
    pub async fn retry_auth_pause_background(&self, account_id: &str) -> AppResult<()> {
        let account = self.account(account_id).await?;
        let session = self.connect_for_auth_retry(&account).await?;
        self.cache_session(&account.id, session).await;
        Ok(())
    }

    async fn connect_for(
        &self,
        account: &Account,
        priority: Priority,
    ) -> AppResult<PermittedSession> {
        if let Some(retryable) = self.is_auth_paused_retryable(&account.id) {
            return Err(auth_paused_error(retryable));
        }
        let (credential, from_cache) = match self.credential_with_origin(account).await {
            Ok(resolved) => resolved,
            Err(e) => {
                if e.is_auth() {
                    self.mark_auth_paused_with(&account.id, e.is_auth_retryable());
                }
                return Err(e);
            }
        };
        match self
            .connect_with_priority_inner(account, &credential, priority, !from_cache)
            .await
        {
            Ok(session) => Ok(session),
            Err(err) if from_cache && err.is_auth() => {
                // A cached OAuth token may have expired (for example after
                // sleep/hibernation). Refresh once and retry before pausing.
                let (fresh, _) = match self.credential_with_origin(account).await {
                    Ok(resolved) => resolved,
                    Err(refresh_err) => {
                        if refresh_err.is_auth() {
                            self.mark_auth_paused_with(
                                &account.id,
                                refresh_err.is_auth_retryable(),
                            );
                        }
                        return Err(refresh_err);
                    }
                };
                self.connect_with_priority_inner(account, &fresh, priority, true)
                    .await
            }
            Err(err) => Err(err),
        }
    }

    /// The server's identity for connection limits: its first resolved
    /// address, so accounts on different names of one server share limits.
    async fn host_key(host: &str, port: u16) -> String {
        let host = host.trim().to_lowercase();
        let lookup = tokio::net::lookup_host((host.clone(), port));
        let resolved = match tokio::time::timeout(Duration::from_secs(5), lookup).await {
            Ok(Ok(addrs)) => addrs.map(|a| a.ip().to_string()).min(),
            _ => None,
        };
        resolved.unwrap_or(host)
    }

    /// How long Mindy will not open connections for this account's server.
    pub async fn host_wait(&self, account: &Account) -> Option<Duration> {
        self.guard
            .wait(&Self::host_key(&account.imap.host, account.imap.port).await)
    }

    /// Runs one SMTP attempt (connect, sign in, send or test) as a counted
    /// attempt on the SMTP server's own limits: a server that does not answer
    /// backs its host off, and a paused host is not contacted at all. The key
    /// is separate from the IMAP one, so sending never uses up the IMAP budget.
    pub async fn smtp_attempt<T>(
        &self,
        account: &Account,
        attempt: impl std::future::Future<Output = AppResult<T>>,
    ) -> AppResult<T> {
        self.smtp_attempt_inner(account, None, true, attempt).await
    }

    /// Like [`smtp_attempt`](Self::smtp_attempt), but when `pause_on_auth` is
    /// `false` (first attempt with a cached OAuth bearer token), an auth
    /// rejection evicts the matching stale token without pausing the account so
    /// the caller can transparently refresh and retry once.
    pub async fn smtp_attempt_with_pause<T>(
        &self,
        account: &Account,
        credential: &Credential,
        pause_on_auth: bool,
        attempt: impl std::future::Future<Output = AppResult<T>>,
    ) -> AppResult<T> {
        self.smtp_attempt_inner(account, Some(credential), pause_on_auth, attempt)
            .await
    }

    async fn smtp_attempt_inner<T>(
        &self,
        account: &Account,
        credential: Option<&Credential>,
        pause_on_auth: bool,
        attempt: impl std::future::Future<Output = AppResult<T>>,
    ) -> AppResult<T> {
        if let Some(retryable) = self.is_auth_paused_retryable(&account.id) {
            return Err(auth_paused_error(retryable));
        }
        let host = account.smtp.host.trim();
        let key = format!("smtp:{}", Self::host_key(host, account.smtp.port).await);
        let result = self.guard.run(&key, host, attempt).await;
        match &result {
            Ok(_) => self.clear_auth_paused(&account.id),
            Err(e) if e.is_auth() => {
                // A rejected access token must not be reused, as on the IMAP path.
                if let Some(cred) = credential {
                    self.evict_cached_token_if_matches(&account.id, cred).await;
                } else {
                    self.tokens.lock().await.remove(&account.id);
                }
                if pause_on_auth {
                    self.mark_auth_paused_with(&account.id, e.is_auth_retryable());
                }
            }
            Err(_) => {}
        }
        result
    }

    /// Every new IMAP connection goes through here: it is counted against
    /// the host's budgets and backs the whole host off when the server does
    /// not answer. Direct callers (such as account verification) run with
    /// interactive priority.
    pub async fn connect_with(
        &self,
        account: &Account,
        credential: &Credential,
    ) -> AppResult<PermittedSession> {
        self.connect_with_priority(account, credential, Priority::Interactive)
            .await
    }

    async fn evict_one_idle_session(&self, host_key: &str) -> bool {
        let slots: Vec<SessionSlot> = lock(&self.sessions).values().cloned().collect();
        evict_one_idle_from(slots, host_key).await
    }

    /// Logs out and drops any unlocked cached command session idle for at least
    /// `min_idle`, releasing its [`SessionPermit`].
    pub async fn keepalive_pass(&self, min_idle: Duration) {
        let slots: Vec<SessionSlot> = lock(&self.sessions).values().cloned().collect();
        for slot in slots {
            evict_idle_slot(&slot, min_idle).await;
        }
    }

    async fn connect_with_priority(
        &self,
        account: &Account,
        credential: &Credential,
        priority: Priority,
    ) -> AppResult<PermittedSession> {
        self.connect_with_priority_inner(account, credential, priority, true)
            .await
    }

    async fn connect_with_priority_inner(
        &self,
        account: &Account,
        credential: &Credential,
        priority: Priority,
        pause_on_auth: bool,
    ) -> AppResult<PermittedSession> {
        if let Some(retryable) = self.is_auth_paused_retryable(&account.id) {
            return Err(auth_paused_error(retryable));
        }
        let key = Self::host_key(&account.imap.host, account.imap.port).await;
        let target_host = account.imap.host.trim();
        let snapshot: Vec<(String, u16)> = self
            .accounts
            .lock()
            .await
            .iter()
            .map(|a| (a.imap.host.trim().to_string(), a.imap.port))
            .collect();
        let mut resolved_keys: HashMap<(String, u16), String> = HashMap::new();
        for (host, port) in &snapshot {
            if !host.eq_ignore_ascii_case(target_host) {
                let pair = (host.to_ascii_lowercase(), *port);
                if let std::collections::hash_map::Entry::Vacant(e) = resolved_keys.entry(pair) {
                    e.insert(Self::host_key(host, *port).await);
                }
            }
        }
        let accounts_on_host = snapshot
            .iter()
            .filter(|(host, port)| {
                host.eq_ignore_ascii_case(target_host)
                    || resolved_keys
                        .get(&(host.to_ascii_lowercase(), *port))
                        .is_some_and(|k| k == &key)
            })
            .count()
            .max(1);
        let cap = host_connection_cap(accounts_on_host);
        let _gate = self.guard.enter_gate(&key, priority).await;
        let mut permit = self.guard.try_acquire_session(&key, cap);
        if permit.is_none() {
            while self.evict_one_idle_session(&key).await {
                if let Some(p) = self.guard.try_acquire_session(&key, cap) {
                    permit = Some(p);
                    break;
                }
            }
        }
        let permit =
            permit.ok_or_else(|| host_paused_error(&account.imap.host, Duration::from_secs(5)))?;
        let attempt = async {
            tokio::time::timeout(CONNECT_LIMIT, imap::connect(account, credential))
                .await
                .unwrap_or_else(|_| {
                    Err(AppError::network(
                        NetCause::NoAnswer,
                        format!("{} did not answer", account.imap.host),
                    ))
                })
        };
        let result = self
            .guard
            .run_after_gate_with_budget(
                &key,
                &account.imap.host,
                accounts_on_host,
                priority,
                &_gate,
                attempt,
            )
            .await;
        match result {
            Ok((session, caps)) => {
                self.clear_auth_paused(&account.id);
                self.clear_rate_limited(&account.id);
                Ok(PermittedSession {
                    session,
                    caps,
                    _permit: permit,
                    host_key: key,
                })
            }
            Err(err) => {
                if matches!(err, AppError::Busy(_) | AppError::HostPaused { .. })
                    && let Some(wait) = self.guard.rate_limit_wait(&key)
                {
                    self.set_rate_limited(&account.id, wait);
                }
                if err.is_auth() {
                    // A rejected access token must not be reused.
                    if pause_on_auth {
                        self.tokens.lock().await.remove(&account.id);
                        self.mark_auth_paused_with(&account.id, err.is_auth_retryable());
                    } else {
                        self.evict_cached_token_if_matches(&account.id, credential)
                            .await;
                    }
                }
                Err(err)
            }
        }
    }

    /// Runs a read or idempotent operation on the account's IMAP session. A
    /// broken session is dropped, reopened once, and the operation retried
    /// once. Bounded by [`OP_TIMEOUT`].
    pub async fn with_session<T, F>(&self, account_id: &str, op: F) -> AppResult<T>
    where
        F: for<'s> FnMut(&'s mut ImapSession, &'s Capabilities) -> BoxFuture<'s, AppResult<T>>,
    {
        self.run(
            account_id,
            op,
            Replay::Allowed,
            OP_TIMEOUT,
            Priority::Interactive,
        )
        .await
    }

    /// Like [`with_session`](Self::with_session), reusing the same single
    /// session slot per account, but reconnects queue at [`Priority::Background`]
    /// at the per-host gate so background polling never delays interactive work.
    pub async fn with_background_session<T, F>(&self, account_id: &str, op: F) -> AppResult<T>
    where
        F: for<'s> FnMut(&'s mut ImapSession, &'s Capabilities) -> BoxFuture<'s, AppResult<T>>,
    {
        self.run(
            account_id,
            op,
            Replay::Allowed,
            OP_TIMEOUT,
            Priority::Background,
        )
        .await
    }

    /// [`with_session`](Self::with_session) with another time limit.
    pub async fn with_session_for<T, F>(
        &self,
        account_id: &str,
        limit: Duration,
        op: F,
    ) -> AppResult<T>
    where
        F: for<'s> FnMut(&'s mut ImapSession, &'s Capabilities) -> BoxFuture<'s, AppResult<T>>,
    {
        self.run(
            account_id,
            op,
            Replay::Allowed,
            limit,
            Priority::Interactive,
        )
        .await
    }

    /// Runs an operation that must not happen twice, such as a move, delete,
    /// or append. A cached session that no longer answers is replaced before
    /// starting; once the operation has begun it is never repeated. Bounded by
    /// [`OP_TIMEOUT`].
    pub async fn with_session_once<T, F>(&self, account_id: &str, op: F) -> AppResult<T>
    where
        F: for<'s> FnMut(&'s mut ImapSession, &'s Capabilities) -> BoxFuture<'s, AppResult<T>>,
    {
        self.run(
            account_id,
            op,
            Replay::Never,
            OP_TIMEOUT,
            Priority::Interactive,
        )
        .await
    }

    /// [`with_session_once`](Self::with_session_once) with another time limit.
    pub async fn with_session_once_for<T, F>(
        &self,
        account_id: &str,
        limit: Duration,
        op: F,
    ) -> AppResult<T>
    where
        F: for<'s> FnMut(&'s mut ImapSession, &'s Capabilities) -> BoxFuture<'s, AppResult<T>>,
    {
        self.run(account_id, op, Replay::Never, limit, Priority::Interactive)
            .await
    }

    async fn run<T, F>(
        &self,
        account_id: &str,
        mut op: F,
        replay: Replay,
        limit: Duration,
        priority: Priority,
    ) -> AppResult<T>
    where
        F: for<'s> FnMut(&'s mut ImapSession, &'s Capabilities) -> BoxFuture<'s, AppResult<T>>,
    {
        let account = self.account(account_id).await?;
        if let Some(retryable) = self.is_auth_paused_retryable(&account.id) {
            return Err(auth_paused_error(retryable));
        }
        let slot = self.slot(account_id);
        let account_id_ref = account.id.as_str();
        run_bounded(
            &*slot,
            limit,
            || {
                Box::pin(async {
                    let permitted = self.connect_for(&account, priority).await?;
                    Ok(TimedSession::from(permitted))
                })
            },
            |s| Box::pin(async move { s.session.noop().await.map_err(AppError::from) }),
            |s| {
                s.last_used = tokio::time::Instant::now();
                let host_key = s.host_key.clone();
                let fut = op(&mut s.session, &s.caps);
                Box::pin(async move {
                    let res = fut.await;
                    match &res {
                        Ok(_) => self.clear_rate_limit_for(account_id_ref, &host_key),
                        Err(AppError::Busy(_)) => {
                            self.record_command_rate_limit(account_id_ref, &host_key);
                        }
                        Err(_) => {}
                    }
                    res
                })
            },
            replay,
        )
        .await
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::keychain::MemoryStore;
    use crate::model::{Security, ServerConfig};
    use crate::test_support::TempDir;
    use std::sync::atomic::{AtomicUsize, Ordering};

    fn account(id: &str, email: &str) -> Account {
        Account {
            id: id.into(),
            display_name: "Ana".into(),
            email: email.into(),
            username: email.into(),
            imap: ServerConfig {
                host: "imap.example.com".into(),
                port: 993,
                security: Security::Tls,
            },
            smtp: ServerConfig {
                host: "smtp.example.com".into(),
                port: 465,
                security: Security::Tls,
            },
            auth: AuthMethod::Password,
            check_minutes: None,
            special_folders: Default::default(),
            credential_version: 0,
            authserv_id: None,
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
        state
            .add_account(account("a1", "ana@example.com"), "pw")
            .await
            .unwrap();
        assert_eq!(memory.get("a1").unwrap().as_deref(), Some("pw"));
        assert_eq!(AccountStore::new(&dir.0).load().unwrap().len(), 1);
        match state
            .credential(&account("a1", "ana@example.com"))
            .await
            .unwrap()
        {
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
        state
            .add_account(account("a1", "ana@example.com"), "pw")
            .await
            .unwrap();
        let before = std::fs::read(dir.0.join("accounts.json")).unwrap();

        let err = state
            .add_account(account("a2", "Ana@Example.com"), "other")
            .await
            .unwrap_err();
        assert_eq!(err.to_string(), "Ana@Example.com is already added");
        assert_eq!(memory.get("a2").unwrap(), None);
        assert_eq!(std::fs::read(dir.0.join("accounts.json")).unwrap(), before);
        assert_eq!(state.accounts().await.len(), 1);
    }

    #[tokio::test]
    async fn a_learned_authserv_id_is_saved_once_and_only_for_the_server_it_was_learned_from() {
        let dir = TempDir::new();
        let (state, _) = state(&dir);
        let listed = account("a1", "ana@example.com");
        state.add_account(listed.clone(), "pw").await.unwrap();
        assert_eq!(state.account("a1").await.unwrap().authserv_id, None);

        state
            .learn_authserv(&listed, "mx.mailhost.test")
            .await
            .unwrap();
        assert_eq!(
            state.account("a1").await.unwrap().authserv_id.as_deref(),
            Some("mx.mailhost.test")
        );
        assert_eq!(
            AccountStore::new(&dir.0).load().unwrap()[0]
                .authserv_id
                .as_deref(),
            Some("mx.mailhost.test")
        );
        // A known id is never replaced.
        state.learn_authserv(&listed, "other.test").await.unwrap();
        assert_eq!(
            state.account("a1").await.unwrap().authserv_id.as_deref(),
            Some("mx.mailhost.test")
        );
        // An unknown account saves nothing.
        let ghost = account("zz", "zz@example.com");
        assert!(matches!(
            state.learn_authserv(&ghost, "x").await,
            Err(AppError::AccountNotFound)
        ));
    }

    #[tokio::test]
    async fn an_id_learned_from_a_server_since_edited_is_dropped() {
        let dir = TempDir::new();
        let (state, _) = state(&dir);
        let mut moved = account("a1", "ana@example.com");
        state.add_account(moved.clone(), "pw").await.unwrap();
        // The listing saw another IMAP host than the one now saved.
        moved.imap.host = "imap.elsewhere.test".into();
        state.learn_authserv(&moved, "mx.old.test").await.unwrap();
        assert_eq!(state.account("a1").await.unwrap().authserv_id, None);
    }

    #[tokio::test]
    async fn the_check_interval_is_saved_per_account_and_validated() {
        let dir = TempDir::new();
        let (state, _) = state(&dir);
        state
            .add_account(account("a1", "ana@example.com"), "pw")
            .await
            .unwrap();
        state
            .add_account(account("a2", "bob@example.com"), "pw")
            .await
            .unwrap();

        state.set_check_minutes("a1", Some(3)).await.unwrap();
        let saved = AccountStore::new(&dir.0).load().unwrap();
        assert_eq!(saved[0].check_minutes, Some(3));
        assert_eq!(saved[1].check_minutes, None);
        assert_eq!(state.account("a1").await.unwrap().check_minutes, Some(3));

        let before = std::fs::read(dir.0.join("accounts.json")).unwrap();
        let err = state.set_check_minutes("a1", Some(2)).await.unwrap_err();
        assert!(
            matches!(
                err,
                AppError::Rejected {
                    code: invalid::CHECK_MINUTES,
                    ..
                }
            ),
            "{err}"
        );
        assert!(matches!(
            state.set_check_minutes("zz", Some(1)).await,
            Err(AppError::AccountNotFound)
        ));
        assert_eq!(std::fs::read(dir.0.join("accounts.json")).unwrap(), before);
        assert_eq!(state.account("a1").await.unwrap().check_minutes, Some(3));

        state.set_check_minutes("a1", None).await.unwrap();
        assert_eq!(state.account("a1").await.unwrap().check_minutes, None);
    }

    #[tokio::test]
    async fn special_folder_mapping_persists_and_unknown_account_changes_nothing() {
        let dir = TempDir::new();
        let (state, _memory) = state(&dir);
        state
            .add_account(account("a1", "ana@example.com"), "pw")
            .await
            .unwrap();
        let mut mapping = crate::model::SpecialFolders::default();
        assert!(mapping.set(crate::model::SpecialRole::Trash, Some("Basura".into())));
        state
            .set_special_folders("a1", mapping.clone())
            .await
            .unwrap();
        assert_eq!(state.account("a1").await.unwrap().special_folders, mapping);
        assert_eq!(
            AccountStore::new(&dir.0).load().unwrap()[0].special_folders,
            mapping
        );
        let before = std::fs::read(dir.0.join("accounts.json")).unwrap();
        assert!(matches!(
            state.set_special_folders("zz", Default::default()).await,
            Err(AppError::AccountNotFound)
        ));
        // One folder for two roles is refused and the stored mapping stays as it was.
        let mut twice = mapping.clone();
        assert!(twice.set(crate::model::SpecialRole::Drafts, Some("Basura".into())));
        let err = state.set_special_folders("a1", twice).await.unwrap_err();
        assert!(
            matches!(err, AppError::Rejected { code: invalid::SPECIAL_FOLDER_DUPLICATE, ref message } if message.contains("Basura") && message.contains("more than one role")),
            "{err}"
        );
        assert_eq!(state.account("a1").await.unwrap().special_folders, mapping);
        assert_eq!(std::fs::read(dir.0.join("accounts.json")).unwrap(), before);
    }

    fn edit(id: &str) -> AccountUpdate {
        let a = account(id, "ana@example.com");
        AccountUpdate {
            id: id.into(),
            display_name: a.display_name,
            username: a.username,
            password: None,
            imap: a.imap,
            smtp: a.smtp,
        }
    }

    async fn ok_verify(_: Account, _: Account, _: Credential) -> AppResult<()> {
        Ok(())
    }

    async fn failing_verify(_: Account, _: Account, _: Credential) -> AppResult<()> {
        Err(AppError::Auth("rejected".into()))
    }

    #[tokio::test]
    async fn update_persists_validates_and_keeps_the_stored_password() {
        let dir = TempDir::new();
        let (state, memory) = state(&dir);
        state
            .add_account(account("a1", "ana@example.com"), "pw")
            .await
            .unwrap();

        // Name-only edit: no connection test (a failing verifier is never called).
        let mut rename = edit("a1");
        rename.display_name = "  Ana Maria ".into();
        let saved = state.update_account(rename, failing_verify).await.unwrap();
        assert_eq!(saved.display_name, "Ana Maria");

        // Port edit with a blank password keeps the stored one and is tested with it.
        let mut moved = edit("a1");
        moved.password = Some(String::new());
        moved.smtp.port = 587;
        // An update is a full replacement of the editable fields.
        moved.display_name = "Ana Maria".into();
        let seen = std::sync::Mutex::new(None);
        state
            .update_account(moved, |_, acc, cred| {
                *seen.lock().unwrap() = Some((
                    acc.smtp.port,
                    matches!(&cred, Credential::Password(p) if p == "pw"),
                ));
                async { Ok(()) }
            })
            .await
            .unwrap();
        assert_eq!(seen.lock().unwrap().clone(), Some((587, true)));
        assert_eq!(memory.get("a1").unwrap().as_deref(), Some("pw"));
        let on_disk = AccountStore::new(&dir.0).load().unwrap();
        assert_eq!(on_disk[0].smtp.port, 587);
        assert_eq!(on_disk[0].credential_version, 0);
        assert_eq!(on_disk[0].display_name, "Ana Maria");
        assert_eq!(on_disk[0].email, "ana@example.com");

        // A new password goes to the next credential version; the old entry is removed.
        let mut pw = edit("a1");
        pw.smtp.port = 587;
        pw.display_name = "Ana Maria".into();
        pw.password = Some("new".into());
        state.update_account(pw, ok_verify).await.unwrap();
        assert_eq!(memory.get("a1#v1").unwrap().as_deref(), Some("new"));
        assert_eq!(memory.get("a1").unwrap(), None);
        assert_eq!(
            AccountStore::new(&dir.0).load().unwrap()[0].credential_version,
            1
        );
        assert_eq!(password_of(&state, "a1").await, "new");

        // Invalid input is rejected and nothing changes.
        let before = std::fs::read(dir.0.join("accounts.json")).unwrap();
        let mut bad = edit("a1");
        bad.display_name = " ".into();
        assert_eq!(
            state
                .update_account(bad, ok_verify)
                .await
                .unwrap_err()
                .to_string(),
            "Display name is required"
        );
        assert!(matches!(
            state.update_account(edit("zz"), ok_verify).await,
            Err(AppError::AccountNotFound)
        ));
        assert_eq!(std::fs::read(dir.0.join("accounts.json")).unwrap(), before);
    }

    #[tokio::test]
    async fn failed_connection_test_leaves_file_and_keychain_untouched() {
        let dir = TempDir::new();
        let (state, memory) = state(&dir);
        state
            .add_account(account("a1", "ana@example.com"), "pw")
            .await
            .unwrap();
        let before = std::fs::read(dir.0.join("accounts.json")).unwrap();

        let mut change = edit("a1");
        change.imap.host = "other.example.com".into();
        change.password = Some("new".into());
        let err = state
            .update_account(change, failing_verify)
            .await
            .unwrap_err();
        assert_eq!(err.to_string(), "Sign-in failed: rejected");
        assert_eq!(std::fs::read(dir.0.join("accounts.json")).unwrap(), before);
        assert_eq!(memory.get("a1").unwrap().as_deref(), Some("pw"));
        assert_eq!(
            state.account("a1").await.unwrap().imap.host,
            "imap.example.com"
        );
    }

    #[tokio::test]
    async fn host_change_without_a_password_is_rejected_before_anything_runs() {
        for (imap_host, smtp_host) in [
            (Some("other.example.com"), None),
            (None, Some("smtp2.example.com")),
        ] {
            let dir = TempDir::new();
            let (state, memory) = state(&dir);
            state
                .add_account(account("a1", "ana@example.com"), "pw")
                .await
                .unwrap();
            let before = std::fs::read(dir.0.join("accounts.json")).unwrap();

            let mut change = edit("a1");
            if let Some(h) = imap_host {
                change.imap.host = h.into();
            }
            if let Some(h) = smtp_host {
                change.smtp.host = h.into();
            }
            for blank in [None, Some(String::new())] {
                change.password = blank;
                let called = std::sync::atomic::AtomicBool::new(false);
                let err = state
                    .update_account(change.clone(), |_, _, _| {
                        called.store(true, Ordering::SeqCst);
                        async { Ok(()) }
                    })
                    .await
                    .unwrap_err();
                assert_eq!(
                    err.to_string(),
                    "Enter the password again to use a different server"
                );
                assert!(!called.load(Ordering::SeqCst), "the verifier must not run");
                assert_eq!(std::fs::read(dir.0.join("accounts.json")).unwrap(), before);
                assert_eq!(memory.get("a1").unwrap().as_deref(), Some("pw"));
                assert_eq!(memory.get("a1#v1").unwrap(), None);
            }

            // With the password typed again the change goes through.
            change.password = Some("pw2".into());
            state.update_account(change, ok_verify).await.unwrap();
            assert_eq!(memory.get("a1#v1").unwrap().as_deref(), Some("pw2"));
        }
    }

    /// A fresh state over the same files and keychain, as after a restart.
    fn restarted(dir: &TempDir, store: Arc<dyn SecretStore>) -> AppState {
        let accounts = AccountStore::new(&dir.0).load().unwrap();
        AppState::new(AccountStore::new(&dir.0), accounts, store)
    }

    async fn password_of(state: &AppState, id: &str) -> String {
        match state
            .credential(&state.account(id).await.unwrap())
            .await
            .unwrap()
        {
            Credential::Password(p) => p,
            Credential::Bearer(_) => panic!("expected a password"),
        }
    }

    #[tokio::test]
    async fn crash_after_keychain_write_before_file_save_keeps_the_old_password() {
        let dir = TempDir::new();
        let (state, memory) = state(&dir);
        state
            .add_account(account("a1", "ana@example.com"), "pw")
            .await
            .unwrap();
        // The new version was written, then the app died before saving the settings.
        memory.set("a1#v1", "new").unwrap();
        let after_restart = restarted(&dir, memory.clone());
        assert_eq!(password_of(&after_restart, "a1").await, "pw");
        // The next password change reuses that version safely.
        let mut change = edit("a1");
        change.password = Some("newer".into());
        after_restart
            .update_account(change, ok_verify)
            .await
            .unwrap();
        assert_eq!(password_of(&after_restart, "a1").await, "newer");
    }

    #[tokio::test]
    async fn crash_after_file_save_before_old_key_delete_uses_the_new_password() {
        let dir = TempDir::new();
        let stuck = Arc::new(StuckStore::default());
        let state = AppState::new(AccountStore::new(&dir.0), Vec::new(), stuck.clone());
        state
            .add_account(account("a1", "ana@example.com"), "pw")
            .await
            .unwrap();
        let mut change = edit("a1");
        change.password = Some("new".into());
        // Deleting the old entry fails (as if the app died right there): the update still succeeds.
        state.update_account(change, ok_verify).await.unwrap();
        assert_eq!(
            stuck.get("a1").unwrap().as_deref(),
            Some("pw"),
            "the old entry is left behind"
        );
        assert_eq!(password_of(&state, "a1").await, "new");
        let after_restart = restarted(&dir, stuck.clone());
        assert_eq!(password_of(&after_restart, "a1").await, "new");
    }

    #[tokio::test]
    async fn removing_a_versioned_account_deletes_the_active_and_legacy_keys() {
        let dir = TempDir::new();
        let (state, memory) = state(&dir);
        state
            .add_account(account("a1", "ana@example.com"), "pw")
            .await
            .unwrap();
        let mut change = edit("a1");
        change.password = Some("new".into());
        state.update_account(change, ok_verify).await.unwrap();
        memory.set("a1", "leftover").unwrap();
        state.remove_account("a1").await.unwrap();
        assert_eq!(memory.get("a1#v1").unwrap(), None);
        assert_eq!(memory.get("a1").unwrap(), None);
    }

    #[tokio::test]
    async fn stale_port_edit_cannot_pair_old_host_with_new_password() {
        let dir = TempDir::new();
        let (state, memory) = state(&dir);
        state
            .add_account(account("a1", "ana@example.com"), "old-pw")
            .await
            .unwrap();

        let (started_tx, started_rx) = tokio::sync::oneshot::channel::<()>();
        let (resume_tx, resume_rx) = tokio::sync::oneshot::channel::<()>();

        // First edit: blank password, port only. It pauses inside verification.
        let mut port_edit = edit("a1");
        port_edit.smtp.port = 587;
        let first = state.update_account(port_edit, |_, _, _| async move {
            started_tx.send(()).unwrap();
            resume_rx.await.unwrap();
            Ok(())
        });

        // Second edit: new host and new password, saved while the first waits.
        let second = async {
            started_rx.await.unwrap();
            let mut host_edit = edit("a1");
            host_edit.imap.host = "new.example.com".into();
            host_edit.password = Some("new-pw".into());
            state.update_account(host_edit, ok_verify).await.unwrap();
            resume_tx.send(()).unwrap();
        };

        let (first_result, ()) = tokio::join!(first, second);
        let err = first_result.unwrap_err();
        assert_eq!(
            err.to_string(),
            "This account was changed meanwhile; review and save again"
        );

        // Only the second commit is on disk, and it survives a restart intact.
        let after_second = std::fs::read(dir.0.join("accounts.json")).unwrap();
        let reloaded = AccountStore::new(&dir.0).load().unwrap();
        assert_eq!(reloaded[0].imap.host, "new.example.com");
        assert_eq!(reloaded[0].smtp.port, 465);
        assert_eq!(reloaded[0].credential_version, 1);
        let after_restart = restarted(&dir, memory.clone());
        assert_eq!(
            after_restart.account("a1").await.unwrap().imap.host,
            "new.example.com"
        );
        assert_eq!(password_of(&after_restart, "a1").await, "new-pw");
        assert_eq!(
            std::fs::read(dir.0.join("accounts.json")).unwrap(),
            after_second
        );
        assert_eq!(
            memory.get("a1#v2").unwrap(),
            None,
            "the stale edit staged no key"
        );
    }

    #[tokio::test]
    async fn google_accounts_only_take_a_new_name() {
        let dir = TempDir::new();
        let (state, _) = state(&dir);
        let mut g = account("g1", "g@gmail.com");
        g.auth = AuthMethod::GoogleOauth;
        state.add_account(g, "refresh").await.unwrap();
        let mut change = edit("g1");
        change.display_name = "Work".into();
        change.imap.host = "evil.example.com".into();
        let saved = state.update_account(change, failing_verify).await.unwrap();
        assert_eq!(saved.display_name, "Work");
        assert_eq!(saved.imap.host, "imap.example.com");
        let mut with_pw = edit("g1");
        with_pw.password = Some("x".into());
        assert!(state.update_account(with_pw, ok_verify).await.is_err());
    }

    #[tokio::test]
    async fn reorder_persists_and_rejects_bad_lists() {
        let dir = TempDir::new();
        let (state, _) = state(&dir);
        state
            .add_account(account("a", "a@example.com"), "pw")
            .await
            .unwrap();
        state
            .add_account(account("b", "b@example.com"), "pw")
            .await
            .unwrap();
        let ids = |v: &[&str]| v.iter().map(|s| s.to_string()).collect::<Vec<_>>();

        state.reorder_accounts(&ids(&["b", "a"])).await.unwrap();
        let saved: Vec<_> = AccountStore::new(&dir.0)
            .load()
            .unwrap()
            .into_iter()
            .map(|a| a.id)
            .collect();
        assert_eq!(saved, vec!["b", "a"]);
        let live: Vec<_> = state.accounts().await.into_iter().map(|a| a.id).collect();
        assert_eq!(live, vec!["b", "a"]);

        let before = std::fs::read(dir.0.join("accounts.json")).unwrap();
        assert!(state.reorder_accounts(&ids(&["a", "a"])).await.is_err());
        assert!(state.reorder_accounts(&ids(&["a", "x"])).await.is_err());
        assert_eq!(std::fs::read(dir.0.join("accounts.json")).unwrap(), before);
    }

    #[test]
    fn server_refusals_are_not_connection_errors() {
        assert!(!is_connection_error(&AppError::Imap("over quota".into())));
        assert!(is_connection_error(&AppError::network(
            crate::error::NetCause::Reset,
            "reset"
        )));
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
        state
            .add_account(account("a1", "ana@example.com"), "pw")
            .await
            .unwrap();
        let before = std::fs::read(dir.0.join("accounts.json")).unwrap();

        let err = state.remove_account("a1").await.unwrap_err();
        assert_eq!(err.to_string(), "Credential store error: locked");
        assert_eq!(std::fs::read(dir.0.join("accounts.json")).unwrap(), before);
        assert_eq!(state.accounts().await.len(), 1);
        assert_eq!(stuck.get("a1").unwrap().as_deref(), Some("pw"));
    }

    #[tokio::test]
    async fn signing_in_again_replaces_the_refresh_token_and_lifts_the_pause() {
        let dir = TempDir::new();
        let (state, memory) = state(&dir);
        let mut g = account("g1", "g@gmail.com");
        g.auth = AuthMethod::GoogleOauth;
        state.add_account(g.clone(), "old-refresh").await.unwrap();
        state.mark_auth_paused("g1");
        let stale = AccessToken::with_ttl("stale".into(), std::time::Duration::from_secs(600));
        state.cache_token("g1", stale).await;

        state
            .replace_refresh_token("g1", "new-refresh")
            .await
            .unwrap();

        assert_eq!(
            memory.get(&g.secret_key()).unwrap().as_deref(),
            Some("new-refresh")
        );
        assert!(!state.is_auth_paused("g1"));
        assert!(state.tokens.lock().await.get("g1").is_none());
        assert_eq!(state.account("g1").await.unwrap().email, "g@gmail.com");
    }

    #[tokio::test]
    async fn cancelling_the_sign_in_in_progress_wakes_its_receiver() {
        let dir = TempDir::new();
        let (state, _) = state(&dir);
        let mut receiver = state.begin_sign_in();
        state.cancel_sign_in();
        assert!(receiver.changed().await.is_ok());
        assert!(*receiver.borrow());
    }

    #[tokio::test]
    async fn a_rejected_smtp_login_drops_the_cached_token_and_pauses_the_account() {
        let dir = TempDir::new();
        let (state, _) = state(&dir);
        let mut g = account("g1", "g@gmail.com");
        g.auth = AuthMethod::GoogleOauth;
        state.add_account(g.clone(), "refresh").await.unwrap();
        let token = AccessToken::with_ttl("rejected".into(), std::time::Duration::from_secs(600));
        state.cache_token("g1", token).await;

        let result = state
            .smtp_attempt(&g, async {
                Err::<(), _>(AppError::Auth("535 rejected".into()))
            })
            .await;

        assert!(matches!(result, Err(AppError::Auth(_))));
        assert!(state.is_auth_paused("g1"));
        assert!(state.tokens.lock().await.get("g1").is_none());
    }

    #[tokio::test]
    async fn removing_an_account_forgets_its_token_and_session_slot() {
        let dir = TempDir::new();
        let (state, _) = state(&dir);
        state
            .add_account(account("a1", "ana@example.com"), "pw")
            .await
            .unwrap();
        let token = AccessToken::with_ttl("tok".into(), std::time::Duration::from_secs(600));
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
                    if alive {
                        Ok(())
                    } else {
                        Err(AppError::network(crate::error::NetCause::Reset, "closed"))
                    }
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
        Counters {
            connects: AtomicUsize::new(0),
            runs: AtomicUsize::new(0),
        }
    }

    #[tokio::test]
    async fn reads_are_retried_once_on_a_fresh_session_after_a_dropped_connection() {
        let c = counters();
        let results = std::sync::Mutex::new(vec![
            Err(AppError::network(crate::error::NetCause::Reset, "reset")),
            Ok(7),
        ]);
        let mut slot = Some(FakeSession { alive: true });
        assert_eq!(
            run_fake(&mut slot, Replay::Allowed, &c, &results)
                .await
                .unwrap(),
            7
        );
        assert_eq!(c.runs.load(Ordering::SeqCst), 2);
        assert_eq!(c.connects.load(Ordering::SeqCst), 1);
    }

    #[tokio::test]
    async fn non_idempotent_operations_are_never_replayed() {
        let c = counters();
        let results = std::sync::Mutex::new(vec![
            Err(AppError::network(crate::error::NetCause::Reset, "reset")),
            Ok(7),
        ]);
        let mut slot = Some(FakeSession { alive: true });
        let err = run_fake(&mut slot, Replay::Never, &c, &results)
            .await
            .unwrap_err();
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
        assert_eq!(
            run_fake(&mut slot, Replay::Never, &c, &results)
                .await
                .unwrap(),
            7
        );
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
        assert_eq!(
            c.connects.load(Ordering::SeqCst),
            0,
            "the account's one session serves every operation"
        );
    }

    #[tokio::test]
    async fn server_refusals_are_neither_retried_nor_drop_the_session() {
        let c = counters();
        let results = std::sync::Mutex::new(vec![Err(AppError::Imap("over quota".into())), Ok(7)]);
        let mut slot = Some(FakeSession { alive: true });
        let err = run_fake(&mut slot, Replay::Allowed, &c, &results)
            .await
            .unwrap_err();
        assert_eq!(err.to_string(), "Mail server error: over quota");
        assert_eq!(c.runs.load(Ordering::SeqCst), 1);
        assert_eq!(c.connects.load(Ordering::SeqCst), 0);
        assert!(slot.is_some());
    }

    #[test]
    fn operations_have_a_central_default_limit_of_one_minute() {
        assert_eq!(OP_TIMEOUT, Duration::from_secs(60));
    }

    #[tokio::test(start_paused = true)]
    async fn a_hung_operation_times_out_evicts_the_session_and_the_next_one_reconnects() {
        let c = counters();
        let slot = Mutex::new(Some(FakeSession { alive: true }));
        // The server stops answering in the middle of an exchange.
        let hung: AppResult<u32> = run_bounded(
            &slot,
            OP_TIMEOUT,
            || {
                c.connects.fetch_add(1, Ordering::SeqCst);
                Box::pin(async { Ok(FakeSession { alive: true }) })
            },
            |_s| Box::pin(async { Ok(()) }),
            |_s| Box::pin(std::future::pending()),
            Replay::Allowed,
        )
        .await;
        assert!(matches!(hung, Err(AppError::Timeout)), "{hung:?}");
        assert_eq!(hung.unwrap_err().kind(), crate::error::ErrorKind::Timeout);
        assert!(
            slot.lock().await.is_none(),
            "the half-read session must not be reused"
        );
        assert_eq!(c.connects.load(Ordering::SeqCst), 0);
        // The next operation opens a fresh session and works.
        let next: AppResult<u32> = run_bounded(
            &slot,
            OP_TIMEOUT,
            || {
                c.connects.fetch_add(1, Ordering::SeqCst);
                Box::pin(async { Ok(FakeSession { alive: true }) })
            },
            |_s| Box::pin(async { Ok(()) }),
            |_s| Box::pin(async { Ok(7) }),
            Replay::Allowed,
        )
        .await;
        assert_eq!(next.unwrap(), 7);
        assert_eq!(c.connects.load(Ordering::SeqCst), 1);
        assert!(slot.lock().await.is_some());
    }

    #[tokio::test(start_paused = true)]
    async fn waiting_too_long_for_a_busy_session_times_out_without_evicting_it() {
        let slot = Mutex::new(Some(FakeSession { alive: true }));
        let busy = slot.lock().await; // another operation owns the session
        let waited: AppResult<u32> = run_bounded(
            &slot,
            Duration::from_secs(5),
            || Box::pin(async { Ok(FakeSession { alive: true }) }),
            |_s| Box::pin(async { Ok(()) }),
            |_s| Box::pin(async { Ok(1) }),
            Replay::Allowed,
        )
        .await;
        assert!(matches!(waited, Err(AppError::Timeout)), "{waited:?}");
        drop(busy);
        assert!(
            slot.lock().await.is_some(),
            "the owner's session is untouched"
        );
    }

    #[tokio::test(start_paused = true)]
    async fn waiting_for_the_slot_does_not_consume_the_operation_timeout_budget() {
        let slot = Arc::new(Mutex::new(Some(FakeSession { alive: true })));
        let limit = Duration::from_secs(10);

        let holder = tokio::spawn({
            let slot = Arc::clone(&slot);
            async move {
                let _guard = slot.lock().await;
                // Hold the slot for 8 s (80% of `limit`), then release it.
                tokio::time::sleep(Duration::from_secs(8)).await;
            }
        });
        tokio::task::yield_now().await;

        // Waiter spends 8 s waiting for the slot, then runs an op that takes 7 s.
        // Total wall time is 15 s (> 10 s), but both the lock wait (8 s) and
        // the post-lock op (7 s) fit inside `limit` (10 s) individually.
        let result: AppResult<u32> = run_bounded(
            &slot,
            limit,
            || Box::pin(async { Ok(FakeSession { alive: true }) }),
            |_s| Box::pin(async { Ok(()) }),
            |_s| {
                Box::pin(async {
                    tokio::time::sleep(Duration::from_secs(7)).await;
                    Ok(42)
                })
            },
            Replay::Allowed,
        )
        .await;
        holder.await.unwrap();
        assert_eq!(result.unwrap(), 42);
        assert!(slot.lock().await.is_some());
    }

    #[tokio::test]
    async fn cancelling_run_bounded_mid_operation_evicts_the_half_read_session() {
        let slot = Arc::new(Mutex::new(Some(FakeSession { alive: true })));
        let (entered_tx, entered_rx) = tokio::sync::oneshot::channel::<()>();
        let entered_tx = Arc::new(std::sync::Mutex::new(Some(entered_tx)));
        {
            let fut = run_bounded(
                &slot,
                OP_TIMEOUT,
                || Box::pin(async { Ok(FakeSession { alive: true }) }),
                |_s| Box::pin(async { Ok(()) }),
                move |_s| {
                    let entered_tx = Arc::clone(&entered_tx);
                    Box::pin(async move {
                        if let Some(tx) = entered_tx.lock().unwrap().take() {
                            let _ = tx.send(());
                        }
                        std::future::pending::<AppResult<u32>>().await
                    })
                },
                Replay::Allowed,
            );
            tokio::pin!(fut);
            tokio::select! {
                _ = &mut fut => panic!("operation should stay pending until cancelled"),
                _ = entered_rx => {}
            }
        }
        assert!(
            slot.lock().await.is_none(),
            "cancelled mid-operation session must be evicted"
        );
    }

    #[tokio::test]
    async fn the_token_refresh_does_not_hold_the_tokens_lock_and_is_single_flight() {
        let dir = TempDir::new();
        let (state, _) = state(&dir);
        let calls = AtomicUsize::new(0);
        let refresh = || {
            calls.fetch_add(1, Ordering::SeqCst);
            let state = &state;
            async move {
                // The shared map stays free while the (slow) network call runs.
                assert!(
                    state.tokens.try_lock().is_ok(),
                    "tokens locked during the refresh"
                );
                tokio::task::yield_now().await;
                Ok(AccessToken::with_ttl(
                    "fresh".into(),
                    Duration::from_secs(600),
                ))
            }
        };
        let (a, b) = tokio::join!(state.bearer("a1", refresh), state.bearer("a1", refresh));
        assert_eq!(
            (a.unwrap().as_str(), b.unwrap().as_str()),
            ("fresh", "fresh")
        );
        assert_eq!(
            calls.load(Ordering::SeqCst),
            1,
            "the second caller reused the first one's token"
        );
        // A valid cached token needs no refresh at all.
        assert_eq!(
            state
                .bearer("a1", || async { panic!("must not refresh") })
                .await
                .unwrap(),
            "fresh"
        );
    }

    #[tokio::test]
    async fn unknown_account_is_reported() {
        let dir = TempDir::new();
        let (state, _) = state(&dir);
        assert_eq!(
            state.remove_account("nope").await.unwrap_err().to_string(),
            "Account not found"
        );
        let err = state
            .with_session("nope", |s, caps| Box::pin(imap::list_folders(s, caps)))
            .await
            .unwrap_err();
        assert_eq!(err.to_string(), "Account not found");
        let err = state
            .with_session_once("nope", |s, caps| Box::pin(imap::list_folders(s, caps)))
            .await
            .unwrap_err();
        assert_eq!(err.to_string(), "Account not found");
    }

    #[tokio::test]
    async fn remember_folders_ignores_unknown_and_removed_accounts() {
        let dir = TempDir::new();
        let (state, _) = state(&dir);
        let sample = vec![Folder {
            path: "INBOX".into(),
            name: "INBOX".into(),
            delimiter: Some("/".into()),
            role: Some(crate::model::SpecialRole::Inbox),
            selectable: true,
        }];

        state.remember_folders("ghost", &sample).await;
        assert!(!lock(&state.folders).contains_key("ghost"));

        state
            .add_account(account("a1", "ana@example.com"), "pw")
            .await
            .unwrap();
        state.remember_folders("a1", &sample).await;
        assert_eq!(lock(&state.folders).get("a1").map(|f| f.len()), Some(1));

        state.remove_account("a1").await.unwrap();
        assert!(!lock(&state.folders).contains_key("a1"));
        state.remember_folders("a1", &sample).await;
        assert!(!lock(&state.folders).contains_key("a1"));
    }

    #[tokio::test]
    async fn auth_pause_halts_all_automatic_connects_until_retry_or_update() {
        let dir = TempDir::new();
        let (state, memory) = state(&dir);
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let accepted = Arc::new(AtomicUsize::new(0));
        let accepted_bg = Arc::clone(&accepted);
        let accept_task = tokio::spawn(async move {
            while let Ok((_stream, _)) = listener.accept().await {
                accepted_bg.fetch_add(1, Ordering::SeqCst);
            }
        });

        let mut acc = account("a1", "ana@example.com");
        acc.imap.host = "127.0.0.1".into();
        acc.imap.port = port;
        acc.smtp.host = "127.0.0.1".into();
        acc.smtp.port = port;
        state.add_account(acc.clone(), "secret").await.unwrap();

        // SMTP auth rejection pauses the account across all IMAP and SMTP paths.
        let smtp_err = state
            .smtp_attempt(&acc, async {
                Err::<(), _>(AppError::Auth("bad password".into()))
            })
            .await
            .unwrap_err();
        assert!(matches!(smtp_err, AppError::Auth(_)));
        assert!(state.is_auth_paused("a1"));

        // 10 automatic `with_session_for` calls (simulating unified inbox / mailChanged
        // refreshes), plus watcher `connect`, `with_background_session` (`folder_status`),
        // and `smtp_attempt` all fail fast with zero network attempts.
        for _ in 0..10 {
            assert!(matches!(
                state
                    .with_session_for("a1", Duration::from_secs(5), |_, _| Box::pin(async {
                        Ok(())
                    }))
                    .await,
                Err(AppError::Auth(_))
            ));
        }
        assert!(matches!(state.connect(&acc).await, Err(AppError::Auth(_))));
        assert!(matches!(
            state
                .with_background_session("a1", |_, _| Box::pin(async { Ok(()) }))
                .await,
            Err(AppError::Auth(_))
        ));
        assert!(matches!(
            state.smtp_attempt(&acc, async { Ok(()) }).await,
            Err(AppError::Auth(_))
        ));
        tokio::task::yield_now().await;
        assert_eq!(
            accepted.load(Ordering::SeqCst),
            0,
            "automatic and session paths must not open a TCP connection while auth-paused"
        );
        assert_eq!(state.guard.wait("127.0.0.1"), None);

        // Explicit `retry_account` makes exactly ONE probe attempt and immediately re-arms
        // `auth_paused` when it fails, so 10 more `with_session_for` calls make 0 attempts.
        assert!(state.retry_account("a1").await.is_err());
        tokio::task::yield_now().await;
        assert_eq!(
            accepted.load(Ordering::SeqCst),
            1,
            "retry_account must make exactly one connect attempt"
        );
        assert!(
            state.is_auth_paused("a1"),
            "failed retry_account must immediately re-arm auth_paused"
        );
        for _ in 0..10 {
            assert!(matches!(
                state
                    .with_session_for("a1", Duration::from_secs(5), |_, _| Box::pin(async {
                        Ok(())
                    }))
                    .await,
                Err(AppError::Auth(_))
            ));
        }
        tokio::task::yield_now().await;
        assert_eq!(
            accepted.load(Ordering::SeqCst),
            1,
            "subsequent automatic refreshes must still make 0 additional attempts"
        );

        // Explicit `retry_account` failing with `AppError::Auth` (rejected/missing credential)
        // also re-arms `auth_paused` and blocks subsequent automatic calls.
        memory.delete("a1").unwrap();
        assert!(matches!(
            state.retry_account("a1").await,
            Err(AppError::Auth(_))
        ));
        assert!(state.is_auth_paused("a1"));
        for _ in 0..10 {
            assert!(matches!(
                state
                    .with_session_for("a1", Duration::from_secs(5), |_, _| Box::pin(async {
                        Ok(())
                    }))
                    .await,
                Err(AppError::Auth(_))
            ));
        }
        assert_eq!(accepted.load(Ordering::SeqCst), 1);
        memory.set("a1", "secret").unwrap();

        // Updating the account with a failing verification keeps `auth_paused` armed.
        let mut pw_edit = AccountUpdate {
            id: "a1".into(),
            display_name: "Ana Updated".into(),
            username: acc.username.clone(),
            password: Some("still-wrong".into()),
            imap: acc.imap.clone(),
            smtp: acc.smtp.clone(),
        };
        assert!(matches!(
            state
                .update_account(pw_edit.clone(), |_, _, _| async {
                    Err(AppError::Auth("rejected".into()))
                })
                .await,
            Err(AppError::Auth(_))
        ));
        assert!(state.is_auth_paused("a1"));

        // Updating the account with a passing verification lifts `auth_paused`.
        pw_edit.password = Some("fixed-password".into());
        state
            .update_account(pw_edit, |_, _, _| async { Ok(()) })
            .await
            .unwrap();
        assert!(!state.is_auth_paused("a1"));

        // Removing the account clears `auth_paused` too.
        state.mark_auth_paused("a1");
        state.remove_account("a1").await.unwrap();
        assert!(!state.is_auth_paused("a1"));

        accept_task.abort();
    }

    #[tokio::test]
    async fn retryable_auth_pause_survives_interactive_pause_and_transient_reprobe_errors() {
        let dir = TempDir::new();
        let mut acc = account("a1", "ana@example.com");
        acc.imap = ServerConfig {
            host: "127.0.0.1".into(),
            port: 1,
            security: Security::StartTls,
        };
        let (state, _) = state(&dir);
        state.add_account(acc.clone(), "pw").await.unwrap();

        // Interactive bare-NO pauses with retryable = true so the watcher still schedules re-probes.
        state.mark_auth_paused_with("a1", true);
        assert_eq!(state.is_auth_paused_retryable("a1"), Some(true));
        let err = state.connect(&acc).await.err().expect("paused");
        assert!(err.is_auth());
        assert!(err.is_auth_retryable());

        // A transient non-auth error during a scheduled re-probe keeps retryable = true.
        let _ = state.connect_for_auth_retry(&acc).await;
        assert_eq!(state.is_auth_paused_retryable("a1"), Some(true));

        // Explicit non-retryable auth failure flips the flag to false.
        state.mark_auth_paused_with("a1", false);
        let err = state.connect(&acc).await.err().expect("paused");
        assert!(err.is_auth());
        assert!(!err.is_auth_retryable());
    }

    #[tokio::test(start_paused = true)]
    async fn keepalive_sends_noop_when_idle_skips_recent_and_busy_and_evicts_dead() {
        use async_imap::Client;
        use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};

        async fn spawn_imap(
            hang_noop: bool,
            fail_noop: bool,
        ) -> (
            async_imap::Session<tokio::io::DuplexStream>,
            tokio::task::JoinHandle<Vec<String>>,
        ) {
            let (client, server) = tokio::io::duplex(8192);
            let handle = tokio::spawn(async move {
                let (read, mut write) = tokio::io::split(server);
                let mut read = BufReader::new(read);
                let mut commands = Vec::new();
                loop {
                    let mut line = String::new();
                    if read.read_line(&mut line).await.unwrap() == 0 {
                        break;
                    }
                    let line = line.trim_end();
                    let Some((tag, cmd)) = line.split_once(' ') else {
                        break;
                    };
                    commands.push(cmd.to_string());
                    if cmd == "LOGOUT" {
                        if hang_noop {
                            continue;
                        }
                        if fail_noop {
                            break;
                        }
                    }
                    let reply = if cmd == "LOGOUT" {
                        format!("* BYE bye\r\n{tag} OK logout\r\n")
                    } else {
                        format!("{tag} OK ok\r\n")
                    };
                    if write.write_all(reply.as_bytes()).await.is_err() {
                        break;
                    }
                }
                commands
            });
            let session = Client::new(client).login("u", "p").await.unwrap();
            (session, handle)
        }

        let guard = HostGuard::default();

        // 1. Recently used slot is skipped; idle slot (>= IDLE_SESSION_TTL) logs out and drops.
        let (session, handle) = spawn_imap(false, false).await;
        let permit = guard.try_acquire_session("1.2.3.4", 2).unwrap();
        let slot = Mutex::new(Some(TimedSession {
            session,
            caps: Capabilities::default(),
            _permit: Some(permit),
            host_key: "1.2.3.4".into(),
            last_used: tokio::time::Instant::now(),
        }));
        tokio::time::advance(Duration::from_secs(30)).await;
        evict_idle_slot(&slot, IDLE_SESSION_TTL).await;
        assert!(slot.lock().await.is_some());
        assert_eq!(guard.active_sessions("1.2.3.4"), 1);

        tokio::time::advance(IDLE_SESSION_TTL).await;
        evict_idle_slot(&slot, IDLE_SESSION_TTL).await;
        assert!(slot.lock().await.is_none());
        assert_eq!(guard.active_sessions("1.2.3.4"), 0);
        let cmds = handle.await.unwrap();
        assert_eq!(cmds.iter().filter(|c| *c == "NOOP").count(), 0, "{cmds:?}");
        assert_eq!(
            cmds.iter().filter(|c| *c == "LOGOUT").count(),
            1,
            "{cmds:?}"
        );

        // 2. Busy (locked) slot is skipped without blocking.
        let (session, _handle) = spawn_imap(false, false).await;
        let permit = guard.try_acquire_session("1.2.3.4", 2).unwrap();
        let slot = Mutex::new(Some(TimedSession {
            session,
            caps: Capabilities::default(),
            _permit: Some(permit),
            host_key: "1.2.3.4".into(),
            last_used: tokio::time::Instant::now() - IDLE_SESSION_TTL,
        }));
        let held = slot.lock().await;
        tokio::time::timeout(
            Duration::from_millis(50),
            evict_idle_slot(&slot, IDLE_SESSION_TTL),
        )
        .await
        .expect("evict_idle_slot must not block on a busy slot");
        drop(held);
        drop(slot);

        // 3. Timed-out LOGOUT still evicts the slot and releases its SessionPermit.
        let (session, _handle) = spawn_imap(true, false).await;
        let permit = guard.try_acquire_session("1.2.3.4", 2).unwrap();
        let slot = Mutex::new(Some(TimedSession {
            session,
            caps: Capabilities::default(),
            _permit: Some(permit),
            host_key: "1.2.3.4".into(),
            last_used: tokio::time::Instant::now() - IDLE_SESSION_TTL,
        }));
        assert_eq!(guard.active_sessions("1.2.3.4"), 1);
        evict_idle_slot(&slot, IDLE_SESSION_TTL).await;
        assert!(slot.lock().await.is_none());
        assert_eq!(guard.active_sessions("1.2.3.4"), 0);
    }

    #[tokio::test(start_paused = true)]
    async fn evict_one_idle_picks_oldest_last_used_lru_slot() {
        use async_imap::Client;
        use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};

        async fn spawn_ok() -> async_imap::Session<tokio::io::DuplexStream> {
            let (client, server) = tokio::io::duplex(8192);
            tokio::spawn(async move {
                let (read, mut write) = tokio::io::split(server);
                let mut read = BufReader::new(read);
                loop {
                    let mut line = String::new();
                    if read.read_line(&mut line).await.unwrap() == 0 {
                        break;
                    }
                    let Some((tag, cmd)) = line.trim_end().split_once(' ') else {
                        break;
                    };
                    let reply = if cmd == "LOGOUT" {
                        format!("* BYE bye\r\n{tag} OK logout\r\n")
                    } else {
                        format!("{tag} OK ok\r\n")
                    };
                    if write.write_all(reply.as_bytes()).await.is_err() {
                        break;
                    }
                }
            });
            Client::new(client).login("u", "p").await.unwrap()
        }

        let guard = HostGuard::default();
        let cap = 2;
        let p_newer = guard.try_acquire_session("1.2.3.4", cap).unwrap();
        let p_older = guard.try_acquire_session("1.2.3.4", cap).unwrap();

        let now = tokio::time::Instant::now();
        let slot_newer = Arc::new(Mutex::new(Some(TimedSession {
            session: spawn_ok().await,
            caps: Capabilities::default(),
            _permit: Some(p_newer),
            host_key: "1.2.3.4".into(),
            last_used: now - Duration::from_secs(10),
        })));
        let slot_older = Arc::new(Mutex::new(Some(TimedSession {
            session: spawn_ok().await,
            caps: Capabilities::default(),
            _permit: Some(p_older),
            host_key: "1.2.3.4".into(),
            last_used: now - Duration::from_secs(45),
        })));

        let evicted =
            evict_one_idle_from(vec![slot_newer.clone(), slot_older.clone()], "1.2.3.4").await;
        assert!(evicted);
        assert!(slot_newer.lock().await.is_some());
        assert!(slot_older.lock().await.is_none());
        assert_eq!(guard.active_sessions("1.2.3.4"), 1);
    }

    #[tokio::test]
    async fn evict_one_idle_frees_permit_on_same_host_and_skips_busy_or_other_hosts() {
        use async_imap::Client;
        use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};

        async fn spawn_ok() -> async_imap::Session<tokio::io::DuplexStream> {
            let (client, server) = tokio::io::duplex(8192);
            tokio::spawn(async move {
                let (read, mut write) = tokio::io::split(server);
                let mut read = BufReader::new(read);
                loop {
                    let mut line = String::new();
                    if read.read_line(&mut line).await.unwrap() == 0 {
                        break;
                    }
                    let Some((tag, cmd)) = line.trim_end().split_once(' ') else {
                        break;
                    };
                    let reply = if cmd == "LOGOUT" {
                        format!("* BYE bye\r\n{tag} OK logout\r\n")
                    } else {
                        format!("{tag} OK ok\r\n")
                    };
                    if write.write_all(reply.as_bytes()).await.is_err() {
                        break;
                    }
                }
            });
            Client::new(client).login("u", "p").await.unwrap()
        }

        let guard = HostGuard::default();
        let cap = 2;
        let p_other = guard.try_acquire_session("5.6.7.8", cap).unwrap();
        let p_busy = guard.try_acquire_session("1.2.3.4", cap).unwrap();
        let p_idle = guard.try_acquire_session("1.2.3.4", cap).unwrap();
        assert!(guard.try_acquire_session("1.2.3.4", cap).is_none());

        let slot_other = Arc::new(Mutex::new(Some(TimedSession {
            session: spawn_ok().await,
            caps: Capabilities::default(),
            _permit: Some(p_other),
            host_key: "5.6.7.8".into(),
            last_used: tokio::time::Instant::now(),
        })));
        let slot_busy = Arc::new(Mutex::new(Some(TimedSession {
            session: spawn_ok().await,
            caps: Capabilities::default(),
            _permit: Some(p_busy),
            host_key: "1.2.3.4".into(),
            last_used: tokio::time::Instant::now(),
        })));
        let slot_idle = Arc::new(Mutex::new(Some(TimedSession {
            session: spawn_ok().await,
            caps: Capabilities::default(),
            _permit: Some(p_idle),
            host_key: "1.2.3.4".into(),
            last_used: tokio::time::Instant::now(),
        })));

        let _held_busy = slot_busy.lock().await;
        let evicted = evict_one_idle_from(
            vec![slot_other.clone(), slot_busy.clone(), slot_idle.clone()],
            "1.2.3.4",
        )
        .await;
        assert!(evicted);
        assert!(slot_other.lock().await.is_some());
        assert!(slot_idle.lock().await.is_none());
        assert_eq!(guard.active_sessions("1.2.3.4"), 1);
        assert!(guard.try_acquire_session("1.2.3.4", cap).is_some());
    }

    #[tokio::test]
    async fn accounts_with_distinct_domain_hostnames_on_one_resolved_ip_share_scaled_cap() {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let closed_port = listener.local_addr().unwrap().port();
        drop(listener);

        let dir = TempDir::new();
        let memory = Arc::new(MemoryStore::default());
        memory.set("a1", "pw1").unwrap();
        memory.set("a2", "pw2").unwrap();

        let mut a1 = account("a1", "a1@example.com");
        a1.imap.host = "127.0.0.1".into();
        a1.imap.port = closed_port;

        let mut a2 = account("a2", "a2@example.com");
        a2.imap.host = "localhost".into();
        a2.imap.port = closed_port;

        let state = AppState::new(AccountStore::new(&dir.0), vec![a1.clone(), a2], memory);

        let _w1 = state.guard.try_acquire_session("127.0.0.1", 4).unwrap();
        let _w2 = state.guard.try_acquire_session("127.0.0.1", 4).unwrap();

        let err = match state.connect(&a1).await {
            Ok(_) => panic!("closed port must not connect"),
            Err(err) => err,
        };
        assert!(
            !matches!(err, AppError::HostPaused { .. }),
            "2 accounts resolving to 127.0.0.1 must share cap 4, got {err:?}"
        );
    }

    #[tokio::test]
    async fn bearer_with_origin_distinguishes_fresh_and_cached_tokens() {
        let dir = TempDir::new();
        let (state, _) = state(&dir);
        let (first, from_cache_first) = state
            .bearer_with_origin("g1", || async {
                Ok(AccessToken::with_ttl(
                    "tok-1".into(),
                    Duration::from_secs(600),
                ))
            })
            .await
            .unwrap();
        assert_eq!(first, "tok-1");
        assert!(!from_cache_first);

        let (second, from_cache_second) = state
            .bearer_with_origin("g1", || async {
                panic!("cached valid token must not trigger refresh");
            })
            .await
            .unwrap();
        assert_eq!(second, "tok-1");
        assert!(from_cache_second);
    }

    #[tokio::test]
    async fn evict_cached_token_if_matches_preserves_newer_concurrent_token() {
        let dir = TempDir::new();
        let (state, _) = state(&dir);
        state
            .cache_token(
                "g1",
                AccessToken::with_ttl("newer".into(), Duration::from_secs(600)),
            )
            .await;
        // Stale bearer rejection must NOT wipe a fresher token cached meanwhile.
        state
            .evict_cached_token_if_matches("g1", &Credential::Bearer("stale".into()))
            .await;
        assert_eq!(
            state
                .tokens
                .lock()
                .await
                .get("g1")
                .map(|t| t.token.as_str()),
            Some("newer")
        );
        // Matching bearer is evicted.
        state
            .evict_cached_token_if_matches("g1", &Credential::Bearer("newer".into()))
            .await;
        assert!(state.tokens.lock().await.get("g1").is_none());
    }

    #[tokio::test]
    async fn smtp_attempt_with_pause_false_evicts_matching_stale_token_without_pausing() {
        let dir = TempDir::new();
        let (state, _) = state(&dir);
        let mut g = account("g1", "g@gmail.com");
        g.auth = AuthMethod::GoogleOauth;
        state.add_account(g.clone(), "refresh").await.unwrap();
        state
            .cache_token(
                "g1",
                AccessToken::with_ttl("stale".into(), Duration::from_secs(600)),
            )
            .await;

        let stale = Credential::Bearer("stale".into());
        let first = state
            .smtp_attempt_with_pause(&g, &stale, false, async {
                Err::<(), _>(AppError::Auth("535 expired token".into()))
            })
            .await;
        assert!(matches!(first, Err(AppError::Auth(_))));
        assert!(
            !state.is_auth_paused("g1"),
            "first rejected cached token must not pause before retry"
        );
        assert!(
            state.tokens.lock().await.get("g1").is_none(),
            "rejected cached token must be evicted"
        );

        let fresh = Credential::Bearer("fresh".into());
        let second = state
            .smtp_attempt_with_pause(&g, &fresh, true, async {
                Err::<(), _>(AppError::Auth("535 still rejected".into()))
            })
            .await;
        assert!(matches!(second, Err(AppError::Auth(_))));
        assert!(
            state.is_auth_paused("g1"),
            "rejected fresh token must pause the account"
        );
    }

    #[tokio::test]
    async fn rate_limit_tracks_real_backoff_emits_updates_and_clears_on_success() {
        let dir = TempDir::new("state-rate-limit");
        let store = AccountStore::new(&dir.0);
        let a = account("a1", "ana@gmail.com");
        let state = AppState::new(store, vec![a], Arc::new(MemoryStore::default()));

        let events: Arc<std::sync::Mutex<Vec<(String, Option<u64>)>>> =
            Arc::new(std::sync::Mutex::new(Vec::new()));
        let sink = Arc::clone(&events);
        state.set_rate_limit_listener(move |id, until| {
            sink.lock().unwrap().push((id.to_string(), until));
        });

        let first_until = state.record_command_rate_limit("a1", "imap.gmail.com:993");
        assert_eq!(state.rate_limit_until("a1"), Some(first_until));
        assert!(state.guard.rate_limit_wait("imap.gmail.com:993").is_some());

        // Successful IMAP command clears both the account's rate-limit banner state
        // and the host's rate-limit backoff.
        state.clear_rate_limit_for("a1", "imap.gmail.com:993");
        assert_eq!(state.rate_limit_until("a1"), None);
        assert_eq!(state.guard.rate_limit_wait("imap.gmail.com:993"), None);

        let recorded = events.lock().unwrap().clone();
        assert_eq!(recorded.len(), 2);
        assert_eq!(recorded[0], ("a1".to_string(), Some(first_until)));
        assert_eq!(recorded[1], ("a1".to_string(), None));
    }
}
