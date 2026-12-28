//! Accounts: sign-in, editing, ordering and removal.

use tauri::{AppHandle, State};
use tauri_plugin_opener::OpenerExt;

use super::{GMAIL_IMAP_HOST, MICROSOFT_IMAP_HOST, MICROSOFT_SMTP_HOST, MICROSOFT_WORK_SMTP_HOST};
use crate::cache::CacheStore;
use crate::error::{AppError, AppResult, invalid, sign_in};
use crate::forget::{ForgetAccount, forget_everywhere};
use crate::identities::IdentityStore;
use crate::imap::Credential;
use crate::language::Language;
use crate::logging::Stage;
use crate::model::{
    Account, AccountUpdate, AuthMethod, MicrosoftKind, NewPasswordAccount, Security, ServerConfig,
};
use crate::oauth::{self, GoogleClient, MicrosoftClient};
use crate::rules::RuleStore;
use crate::shell::NotificationTargets;
use crate::signatures::SignatureStore;
use crate::state::AppState;
use crate::undo_move::UndoHistory;
use crate::watch::Watchers;

#[tauri::command]
pub async fn list_accounts(state: State<'_, AppState>) -> AppResult<Vec<Account>> {
    Ok(state.accounts().await)
}

#[tauri::command]
pub fn google_sign_in_available() -> bool {
    GoogleClient::from_env().is_ok()
}

#[tauri::command]
pub fn microsoft_sign_in_available() -> bool {
    MicrosoftClient::from_env().is_ok()
}

/// Looks up IMAP/SMTP settings for an address. Sends no credentials.
#[tauri::command]
pub async fn discover_mail_settings(
    email: String,
) -> AppResult<Option<crate::autodiscover::Discovered>> {
    crate::autodiscover::discover(&email).await
}

#[tauri::command]
pub async fn add_password_account(
    app: AppHandle,
    state: State<'_, AppState>,
    watchers: State<'_, Watchers>,
    input: NewPasswordAccount,
) -> AppResult<Account> {
    let email = input.email.trim().to_string();
    let account = Account {
        id: uuid::Uuid::new_v4().to_string(),
        display_name: input.display_name.trim().to_string(),
        username: input
            .username
            .as_deref()
            .map(str::trim)
            .filter(|u| !u.is_empty())
            .unwrap_or(&email)
            .to_string(),
        email,
        imap: input.imap.trimmed(),
        smtp: input.smtp.trimmed(),
        auth: AuthMethod::Password,
        check_minutes: None,
        special_folders: Default::default(),
        credential_version: 0,
        authserv_id: None,
    };
    crate::store::validate_new(&state.accounts().await, &account)?;
    if input.password.is_empty() {
        return Err(AppError::rejected(
            invalid::PASSWORD_REQUIRED,
            "Password is required",
        ));
    }
    // Sign in before saving anything, so only working accounts are kept.
    let session = state
        .connect_with(&account, &Credential::Password(input.password.clone()))
        .await?;
    state.add_account(account.clone(), &input.password).await?;
    state.cache_session(&account.id, session).await;
    watchers.start(&app, &account.id);
    Ok(account)
}

/// Opens a sign-in's consent URL in the user's default browser.
fn open_consent(app: &AppHandle, url: &str) -> AppResult<()> {
    app.opener()
        .open_url(url, None::<&str>)
        .map_err(|_| AppError::rejected(invalid::BROWSER_OPEN, "Could not open the browser"))
}

#[tauri::command]
pub async fn add_google_account(
    app: AppHandle,
    state: State<'_, AppState>,
    watchers: State<'_, Watchers>,
    language: State<'_, Language>,
    login_hint: Option<String>,
) -> AppResult<Account> {
    let client = GoogleClient::from_env()?;
    let hint = login_hint
        .as_deref()
        .map(str::trim)
        .filter(|h| !h.is_empty());
    let mut cancel = state.begin_sign_in();
    let signed_in = oauth::sign_in(&client, hint, language.read(), &mut cancel, |url| {
        open_consent(&app, url)
    })
    .await?;
    ensure_not_cancelled(&cancel)?;

    let account = Account {
        id: uuid::Uuid::new_v4().to_string(),
        display_name: signed_in
            .name
            .clone()
            .filter(|n| !n.trim().is_empty())
            .unwrap_or_else(|| signed_in.email.clone()),
        email: signed_in.email.clone(),
        username: signed_in.email.clone(),
        imap: ServerConfig {
            host: GMAIL_IMAP_HOST.into(),
            port: 993,
            security: Security::Tls,
        },
        smtp: ServerConfig {
            host: "smtp.gmail.com".into(),
            port: 465,
            security: Security::Tls,
        },
        auth: AuthMethod::GoogleOauth,
        check_minutes: None,
        special_folders: Default::default(),
        credential_version: 0,
        authserv_id: None,
    };
    crate::store::validate_new(&state.accounts().await, &account)?;
    let session = state
        .connect_with(
            &account,
            &Credential::Bearer(signed_in.access.token.clone()),
        )
        .await?;
    state
        .add_account(account.clone(), &signed_in.refresh_token)
        .await?;
    state.cache_token(&account.id, signed_in.access).await;
    state.cache_session(&account.id, session).await;
    watchers.start(&app, &account.id);
    Ok(account)
}

#[tauri::command]
pub async fn add_microsoft_account(
    app: AppHandle,
    state: State<'_, AppState>,
    watchers: State<'_, Watchers>,
    language: State<'_, Language>,
    login_hint: Option<String>,
    kind: Option<MicrosoftKind>,
) -> AppResult<Account> {
    let kind = kind.unwrap_or_default();
    let client = MicrosoftClient::from_env()?;
    let hint = login_hint
        .as_deref()
        .map(str::trim)
        .filter(|h| !h.is_empty());
    let mut cancel = state.begin_sign_in();
    let signed_in =
        oauth::sign_in_microsoft(&client, hint, kind, language.read(), &mut cancel, |url| {
            open_consent(&app, url)
        })
        .await?;
    ensure_not_cancelled(&cancel)?;

    let (smtp_host, auth) = match kind {
        MicrosoftKind::Personal => (MICROSOFT_SMTP_HOST, AuthMethod::MicrosoftOauth),
        MicrosoftKind::Work => (MICROSOFT_WORK_SMTP_HOST, AuthMethod::MicrosoftWorkOauth),
    };
    let account = Account {
        id: uuid::Uuid::new_v4().to_string(),
        display_name: signed_in
            .name
            .clone()
            .filter(|n| !n.trim().is_empty())
            .unwrap_or_else(|| signed_in.email.clone()),
        email: signed_in.email.clone(),
        username: signed_in.email.clone(),
        imap: ServerConfig {
            host: MICROSOFT_IMAP_HOST.into(),
            port: 993,
            security: Security::Tls,
        },
        smtp: ServerConfig {
            host: smtp_host.into(),
            port: 587,
            security: Security::StartTls,
        },
        auth,
        check_minutes: None,
        special_folders: Default::default(),
        credential_version: 0,
        authserv_id: None,
    };
    crate::store::validate_new(&state.accounts().await, &account)?;
    let session = state
        .connect_with(
            &account,
            &Credential::Bearer(signed_in.access.token.clone()),
        )
        .await?;
    state
        .add_account(account.clone(), &signed_in.refresh_token)
        .await?;
    state.cache_token(&account.id, signed_in.access).await;
    state.cache_session(&account.id, session).await;
    watchers.start(&app, &account.id);
    Ok(account)
}

/// Signs an OAuth account in again (Google or Microsoft), with its own address
/// as the hint. The new sign-in must be that same account; its refresh token
/// replaces the stored one. Settings, rules, signatures, identities and the local
/// index are kept, and the watcher restarts.
#[tauri::command]
pub async fn reauth_account(
    app: AppHandle,
    state: State<'_, AppState>,
    watchers: State<'_, Watchers>,
    language: State<'_, Language>,
    account_id: String,
) -> AppResult<()> {
    let account = state.account(&account_id).await?;
    let mut cancel = state.begin_sign_in();
    let locale = language.read();
    let open = |url: &str| open_consent(&app, url);
    let (email, refresh_token, access) = match account.auth {
        AuthMethod::GoogleOauth => {
            let client = GoogleClient::from_env()?;
            let signed = oauth::sign_in(
                &client,
                Some(account.email.as_str()),
                locale,
                &mut cancel,
                open,
            )
            .await?;
            (signed.email, signed.refresh_token, signed.access)
        }
        AuthMethod::MicrosoftOauth | AuthMethod::MicrosoftWorkOauth => {
            let kind = if account.auth == AuthMethod::MicrosoftWorkOauth {
                MicrosoftKind::Work
            } else {
                MicrosoftKind::Personal
            };
            let client = MicrosoftClient::from_env()?;
            let signed = oauth::sign_in_microsoft(
                &client,
                Some(account.email.as_str()),
                kind,
                locale,
                &mut cancel,
                open,
            )
            .await?;
            (signed.email, signed.refresh_token, signed.access)
        }
        AuthMethod::Password => {
            return Err(AppError::Invalid(
                "this account does not sign in with OAuth".into(),
            ));
        }
    };
    check_same_account(&account.email, &email)?;
    // The pause would refuse the check below, and the new token is what it tests.
    state.clear_auth_paused(&account.id);
    let session = state
        .connect_with(&account, &Credential::Bearer(access.token.clone()))
        .await?;
    ensure_not_cancelled(&cancel)?;
    state
        .replace_refresh_token(&account.id, &refresh_token)
        .await?;
    state.cache_token(&account.id, access).await;
    state.cache_session(&account.id, session).await;
    watchers.start(&app, &account.id);
    Ok(())
}

/// A sign-in cancelled (or replaced by a newer one) after the browser step
/// must not add the account or replace its token.
fn ensure_not_cancelled(cancel: &tokio::sync::watch::Receiver<bool>) -> AppResult<()> {
    if *cancel.borrow() || cancel.has_changed().is_err() {
        return Err(AppError::sign_in(
            sign_in::CANCELLED,
            "the sign-in was cancelled",
        ));
    }
    Ok(())
}

/// The re-authenticated address must be the account's own, ignoring case.
fn check_same_account(expected: &str, signed_in: &str) -> AppResult<()> {
    if expected.trim().eq_ignore_ascii_case(signed_in.trim()) {
        Ok(())
    } else {
        Err(AppError::sign_in(
            sign_in::ACCOUNT_MISMATCH,
            "signed in with another account",
        ))
    }
}

/// Ends the sign-in in progress (adding an account or signing in again), if any.
#[tauri::command]
pub fn cancel_sign_in(state: State<'_, AppState>) {
    state.cancel_sign_in();
}

/// The ids of the accounts whose credentials were rejected and that wait for a
/// new sign-in or a retry.
#[tauri::command]
pub async fn auth_paused_accounts(state: State<'_, AppState>) -> AppResult<Vec<String>> {
    Ok(state
        .accounts()
        .await
        .into_iter()
        .filter(|account| state.is_auth_paused(&account.id))
        .map(|account| account.id)
        .collect())
}

/// Accounts currently rate-limited by their mail provider, mapped to the Unix
/// epoch timestamp (milliseconds) when the real HostGuard backoff ends.
#[tauri::command]
pub async fn rate_limited_accounts(
    state: State<'_, AppState>,
) -> AppResult<std::collections::HashMap<String, u64>> {
    Ok(state.rate_limited_accounts())
}

/// Chooses how often an account looks for new mail (`None` = automatic,
/// instant) and restarts its watcher so the change applies immediately.
#[tauri::command]
pub async fn set_check_interval(
    app: AppHandle,
    state: State<'_, AppState>,
    watchers: State<'_, Watchers>,
    account_id: String,
    minutes: Option<u32>,
) -> AppResult<()> {
    state.set_check_minutes(&account_id, minutes).await?;
    watchers.start(&app, &account_id);
    Ok(())
}

/// Edits an account. A changed server, username or password is tested with a
/// real sign-in before anything is saved; the account's watcher then restarts
/// and its cached sessions are dropped so the new settings take effect.
#[tauri::command]
pub async fn update_account(
    app: AppHandle,
    state: State<'_, AppState>,
    watchers: State<'_, Watchers>,
    input: AccountUpdate,
) -> AppResult<Account> {
    let st: &AppState = &state;
    let password_given = input.password.as_deref().is_some_and(|p| !p.is_empty());
    let account = st
        .update_account(input, |before, account, credential| async move {
            let mut session = st.connect_with(&account, &credential).await?;
            let _ = session.logout().await;
            if crate::store::needs_smtp_test(&before, &account, password_given) {
                st.smtp_attempt(
                    &account,
                    crate::smtp::test_connection(&account, &credential),
                )
                .await?;
            }
            Ok(())
        })
        .await?;
    watchers.start(&app, &account.id);
    Ok(account)
}

/// Explicitly retries an auth-paused account with a single interactive sign-in
/// probe. On success, wakes watchers so the account's INBOX watcher resumes;
/// if credentials are rejected again, the account stays auth-paused.
#[tauri::command]
pub async fn retry_account(
    state: State<'_, AppState>,
    watchers: State<'_, Watchers>,
    account_id: String,
) -> AppResult<()> {
    state.retry_account(&account_id).await?;
    watchers.check_now();
    Ok(())
}

/// Saves the order of the accounts (sidebar, unified lists, pickers).
#[tauri::command]
pub async fn reorder_accounts(
    state: State<'_, AppState>,
    ids: Vec<String>,
) -> AppResult<Vec<Account>> {
    state.reorder_accounts(&ids).await
}

#[allow(clippy::too_many_arguments)]
#[tauri::command]
pub async fn remove_account(
    state: State<'_, AppState>,
    signatures: State<'_, SignatureStore>,
    identities: State<'_, IdentityStore>,
    rules: State<'_, RuleStore>,
    watchers: State<'_, Watchers>,
    targets: State<'_, NotificationTargets>,
    cache: State<'_, CacheStore>,
    undo_history: State<'_, UndoHistory>,
    account_id: String,
) -> AppResult<()> {
    state.remove_account(&account_id).await?;
    watchers.stop(&account_id);
    targets.forget_account(&account_id);
    undo_history.clear_account(&account_id);
    // Every per-account store is called once, in this order. A failure is logged
    // and the rest still run: the account is already gone, and a stale entry is harmless.
    let stores: [&dyn ForgetAccount; 3] = [&*rules, &*signatures, &*identities];
    for e in forget_everywhere(&stores, &account_id) {
        crate::logging::log_error(&account_id, Stage::RemoveAccount, &e);
    }
    // The account is already gone; only the leftover index file is reported.
    cache.remove_account(&account_id).map_err(|e| {
        crate::logging::log_error(&account_id, Stage::RemoveAccount, &e);
        AppError::Storage(format!("The account was removed, but {e}"))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn signing_in_again_needs_the_same_address_in_any_case() {
        assert!(check_same_account("Ana@Gmail.com", "ana@gmail.com").is_ok());
        let err = check_same_account("ana@gmail.com", "bea@gmail.com").unwrap_err();
        assert_eq!(err.detail().as_deref(), Some("account_mismatch"));
        assert!(err.to_string().contains("another account"));
    }

    #[test]
    fn a_cancelled_or_replaced_sign_in_stores_nothing() {
        let (live, receiver) = tokio::sync::watch::channel(false);
        assert!(ensure_not_cancelled(&receiver).is_ok());
        live.send(true).unwrap();
        let err = ensure_not_cancelled(&receiver).unwrap_err();
        assert_eq!(err.detail().as_deref(), Some(sign_in::CANCELLED));
        // A newer sign-in replaces (drops) the sender of this one.
        let (replaced, receiver) = tokio::sync::watch::channel(false);
        drop(replaced);
        let err = ensure_not_cancelled(&receiver).unwrap_err();
        assert_eq!(err.detail().as_deref(), Some(sign_in::CANCELLED));
    }
}
