//! Tauri commands called by the interface. Every mailbox operation goes to
//! the IMAP server; nothing fetched is written to disk except an attachment
//! the user explicitly saves and the message headers kept in the encrypted
//! local index (`cache.rs`), which can be switched off and erased.

use tauri::{AppHandle, Manager, State};
use tauri_plugin_dialog::DialogExt;
use tauri_plugin_opener::OpenerExt;

use crate::cache::{CacheStore, CachedPage};
use crate::compose;
use crate::cross_move::{self, MoveResult};
use crate::drafts::{self, DraftDetail, DraftSaved};
use crate::error::{AppError, AppResult};
use crate::imap::{self, Credential};
use crate::identities::{Identity, IdentityStore};
use crate::model::{
    Account, AccountUpdate, AttachmentFile, AuthMethod, DraftRef, Folder, FolderSnapshot, FolderStatus, MessageDetail, MessagePage,
    NewPasswordAccount,
    OutgoingMessage, Security, ServerConfig, SpecialFolders, SpecialFoldersInfo, SPECIAL_ROLES,
};
use crate::notifications::NotificationSettings;
use crate::language::Language;
use crate::oauth::{self, GoogleClient};
use crate::rules::{ApplyResult, Rule, RuleList, RuleStore};
use crate::signature_images::{self, ImageFailure, LocalImage};
use crate::signatures::{DefaultScope, OptimizeSummary, Signature, SignatureStore, Signatures};
use crate::smtp;
use crate::state::AppState;
use crate::trusted::TrustedSenders;
use crate::search::{build_criteria, merge_hits, SearchFilters, SearchScope, MAX_RESULTS};
use crate::unified::{self, AccountPage, Criterion, Cursor, UnifiedFailure, UnifiedPage};
use crate::watch::Watchers;

const GMAIL_IMAP_HOST: &str = "imap.gmail.com";
const SEARCH_LIMIT: usize = 100;
const MAX_PAGE_SIZE: u32 = 200;
/// Searching every folder of an account takes longer than reading one INBOX page.
const SEARCH_ALL_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(60);
/// One unreachable account must not stall the whole unified inbox.
const UNIFIED_ACCOUNT_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(30);

#[tauri::command]
pub async fn list_accounts(state: State<'_, AppState>) -> AppResult<Vec<Account>> {
    Ok(state.accounts().await)
}

#[tauri::command]
pub fn google_sign_in_available() -> bool {
    GoogleClient::from_env().is_ok()
}

/// Looks up IMAP/SMTP settings for an address. Sends no credentials.
#[tauri::command]
pub async fn discover_mail_settings(email: String) -> AppResult<Option<crate::autodiscover::Discovered>> {
    crate::autodiscover::discover(&email).await
}

fn trimmed_server(server: ServerConfig) -> ServerConfig {
    ServerConfig { host: server.host.trim().to_string(), ..server }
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
        imap: trimmed_server(input.imap),
        smtp: trimmed_server(input.smtp),
        auth: AuthMethod::Password,
        check_minutes: None, special_folders: Default::default(), credential_version: 0,
    };
    crate::store::validate_new(&state.accounts().await, &account)?;
    if input.password.is_empty() {
        return Err(AppError::Invalid("Password is required".into()));
    }
    // Sign in before saving anything, so only working accounts are kept.
    let session = state.connect_with(&account, &Credential::Password(input.password.clone())).await?;
    state.add_account(account.clone(), &input.password).await?;
    state.cache_session(&account.id, session).await;
    watchers.start(&app, &account.id);
    Ok(account)
}

#[tauri::command]
pub async fn add_google_account(
    app: AppHandle,
    state: State<'_, AppState>,
    watchers: State<'_, Watchers>,
    login_hint: Option<String>,
) -> AppResult<Account> {
    let client = GoogleClient::from_env()?;
    let hint = login_hint.as_deref().map(str::trim).filter(|h| !h.is_empty());
    let signed_in = oauth::sign_in(&client, hint, |url| {
        app.opener()
            .open_url(url, None::<&str>)
            .map_err(|e| AppError::Auth(format!("Could not open the browser: {e}")))
    })
    .await?;

    let account = Account {
        id: uuid::Uuid::new_v4().to_string(),
        display_name: signed_in
            .name
            .clone()
            .filter(|n| !n.trim().is_empty())
            .unwrap_or_else(|| signed_in.email.clone()),
        email: signed_in.email.clone(),
        username: signed_in.email.clone(),
        imap: ServerConfig { host: GMAIL_IMAP_HOST.into(), port: 993, security: Security::Tls },
        smtp: ServerConfig { host: "smtp.gmail.com".into(), port: 465, security: Security::Tls },
        auth: AuthMethod::GoogleOauth,
        check_minutes: None, special_folders: Default::default(), credential_version: 0,
    };
    crate::store::validate_new(&state.accounts().await, &account)?;
    let session =
        state.connect_with(&account, &Credential::Bearer(signed_in.access.token.clone())).await?;
    state.add_account(account.clone(), &signed_in.refresh_token).await?;
    state.cache_token(&account.id, signed_in.access).await;
    state.cache_session(&account.id, session).await;
    watchers.start(&app, &account.id);
    Ok(account)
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
                crate::smtp::test_connection(&account, &credential).await?;
            }
            Ok(())
        })
        .await?;
    watchers.start(&app, &account.id);
    Ok(account)
}

/// Saves the order of the accounts (sidebar, unified lists, pickers).
#[tauri::command]
pub async fn reorder_accounts(state: State<'_, AppState>, ids: Vec<String>) -> AppResult<Vec<Account>> {
    state.reorder_accounts(&ids).await
}

#[tauri::command]
pub async fn remove_account(
    state: State<'_, AppState>,
    signatures: State<'_, SignatureStore>,
    identities: State<'_, IdentityStore>,
    rules: State<'_, RuleStore>,
    watchers: State<'_, Watchers>,
    cache: State<'_, CacheStore>,
    account_id: String,
) -> AppResult<()> {
    state.remove_account(&account_id).await?;
    watchers.stop(&account_id);
    if let Err(e) = rules.forget_account(&account_id) {
        eprintln!("mindy: could not clear account rules: {e}");
    }
    if let Err(e) = signatures.forget_account(&account_id) {
        // The account is already gone; a stale default is harmless.
        eprintln!("mindy: could not clear the signature default: {e}");
    }
    if let Err(e) = identities.forget_account(&account_id) {
        eprintln!("mindy: could not clear account identities: {e}");
    }
    // The account is already gone; only the leftover index file is reported.
    cache.remove_account(&account_id).map_err(|e| {
        eprintln!("mindy: {e}");
        AppError::Storage(format!("The account was removed, but {e}"))
    })
}

#[tauri::command]
pub async fn list_folders(state: State<'_, AppState>, account_id: String) -> AppResult<Vec<Folder>> {
    let mapping = state.account(&account_id).await?.special_folders;
    state
        .with_session(&account_id, |s| {
            let mapping = mapping.clone();
            Box::pin(async move { imap::list_folders_mapped(s, &mapping).await })
        })
        .await
}

/// The saved manual special-folder mapping and what automatic detection finds
/// without it (to label "Automático (…)" choices).
#[tauri::command]
pub async fn get_special_folders(state: State<'_, AppState>, account_id: String) -> AppResult<SpecialFoldersInfo> {
    let mapping = state.account(&account_id).await?.special_folders;
    let folders = state.with_session(&account_id, |s| Box::pin(imap::list_folders(s))).await?;
    let mut detected = SpecialFolders::default();
    for role in SPECIAL_ROLES {
        let found = folders.iter().find(|f| f.role.as_deref() == Some(role) && f.selectable);
        detected.set(role, found.map(|f| f.path.clone()));
    }
    Ok(SpecialFoldersInfo { mapping, detected })
}

/// Saves the mapping. Every chosen path must be a selectable folder of the
/// account; otherwise nothing is saved. A missing role means automatic.
#[tauri::command]
pub async fn set_special_folders(state: State<'_, AppState>, account_id: String, mapping: SpecialFolders) -> AppResult<()> {
    state.account(&account_id).await?;
    mapping.ensure_distinct()?;
    if !mapping.is_empty() {
        let folders = state.with_session(&account_id, |s| Box::pin(imap::list_folders(s))).await?;
        for role in SPECIAL_ROLES {
            if let Some(path) = mapping.get(role) {
                if !folders.iter().any(|f| f.path == path && f.selectable && f.role.as_deref() != Some("inbox")) {
                    return Err(AppError::Invalid(format!("“{path}” is not a folder of this account")));
                }
            }
        }
    }
    state.set_special_folders(&account_id, mapping).await
}

#[tauri::command]
pub async fn create_folder(state: State<'_, AppState>, account_id: String, name: String) -> AppResult<()> {
    let mapping = state.account(&account_id).await?.special_folders;
    state.with_session_once(&account_id, |s| {
        let (name, mapping) = (name.clone(), mapping.clone());
        Box::pin(async move { imap::mutate_folder(s, crate::folder_management::Mutation::Create(&name), &mapping).await })
    }).await
}

#[tauri::command]
pub async fn rename_folder(state: State<'_, AppState>, account_id: String, folder: String, name: String) -> AppResult<()> {
    let mapping = state.account(&account_id).await?.special_folders;
    state.with_session_once(&account_id, |s| {
        let (folder, name, mapping) = (folder.clone(), name.clone(), mapping.clone());
        Box::pin(async move { imap::mutate_folder(s, crate::folder_management::Mutation::Rename(&folder, &name), &mapping).await })
    }).await
}

#[tauri::command]
pub async fn delete_folder(state: State<'_, AppState>, account_id: String, folder: String) -> AppResult<()> {
    let mapping = state.account(&account_id).await?.special_folders;
    state.with_session_once(&account_id, |s| {
        let (folder, mapping) = (folder.clone(), mapping.clone());
        Box::pin(async move { imap::mutate_folder(s, crate::folder_management::Mutation::Delete(&folder), &mapping).await })
    }).await
}

#[tauri::command]
pub async fn move_folder(state: State<'_, AppState>, account_id: String, folder: String, parent: Option<String>) -> AppResult<()> {
    let mapping = state.account(&account_id).await?.special_folders;
    state.with_session_once(&account_id, |s| {
        let (folder, parent, mapping) = (folder.clone(), parent.clone(), mapping.clone());
        Box::pin(async move { imap::move_folder(s, &folder, parent.as_deref(), &mapping).await })
    }).await
}

/// The message count and UIDVALIDITY the "empty folder" confirmation is bound to.
#[tauri::command]
pub async fn folder_snapshot(state: State<'_, AppState>, account_id: String, folder: String) -> AppResult<FolderSnapshot> {
    state.with_session(&account_id, |s| {
        let folder = folder.clone();
        Box::pin(async move {
            let (count, uid_validity) = imap::folder_snapshot(s, &folder).await?;
            Ok(FolderSnapshot { count, uid_validity })
        })
    }).await
}

/// Permanently deletes every message of the resolved Trash or Junk folder, only
/// if it still is the mailbox generation (UIDVALIDITY) the user confirmed.
#[tauri::command]
pub async fn empty_folder(state: State<'_, AppState>, account_id: String, folder: String, expected_uid_validity: u32) -> AppResult<u32> {
    let mapping = state.account(&account_id).await?.special_folders;
    state.with_session_once(&account_id, |s| {
        let (folder, mapping) = (folder.clone(), mapping.clone());
        Box::pin(async move { imap::empty_folder(s, &folder, expected_uid_validity, &mapping).await })
    }).await
}

#[tauri::command]
pub async fn mark_folder_read(state: State<'_, AppState>, account_id: String, folder: String) -> AppResult<u32> {
    state.with_session(&account_id, |s| {
        let folder = folder.clone();
        Box::pin(async move { imap::mark_folder_read(s, &folder).await })
    }).await
}

/// The locally cached headers of a folder (sender, subject, date, flags,
/// preview) with the UIDVALIDITY they belong to, newest first, without touching
/// the server. `None` when the index is off or the folder was never opened.
/// The interface shows these rows display-only until the server list replaces them.
#[tauri::command]
pub async fn cached_messages(
    cache: State<'_, CacheStore>,
    account_id: String,
    folder: String,
) -> AppResult<Option<CachedPage>> {
    Ok(cache.snapshot(&account_id, &folder))
}

#[tauri::command]
pub fn get_header_cache_enabled(cache: State<'_, CacheStore>) -> bool {
    cache.enabled()
}

/// Turning the index off also erases it.
#[tauri::command]
pub fn set_header_cache_enabled(cache: State<'_, CacheStore>, enabled: bool) -> AppResult<()> {
    cache.set_enabled(enabled)
}

#[tauri::command]
pub fn clear_header_cache(cache: State<'_, CacheStore>) -> AppResult<()> {
    cache.clear_all()
}

/// Server truth for a page of a folder. With the local index on, only what
/// changed since the last visit is read from the server and the index is updated.
#[tauri::command]
pub async fn list_messages(
    state: State<'_, AppState>,
    cache: State<'_, CacheStore>,
    account_id: String,
    folder: String,
    page: u32,
    page_size: u32,
) -> AppResult<MessagePage> {
    let page_size = page_size.clamp(1, MAX_PAGE_SIZE);
    let cache = &*cache;
    state
        .with_session(&account_id, |s| {
            let folder = folder.clone();
            let sync = cache.handle(&account_id);
            Box::pin(async move { imap::list_messages_synced(s, &folder, page, page_size, sync).await })
        })
        .await
}

/// Unread and total counts for folders, through IMAP STATUS.
#[tauri::command]
pub async fn folder_status(
    state: State<'_, AppState>,
    account_id: String,
    folders: Vec<String>,
) -> AppResult<Vec<FolderStatus>> {
    state
        .with_session(&account_id, |s| {
            let folders = folders.clone();
            Box::pin(async move { imap::folder_status(s, &folders).await })
        })
        .await
}

/// The INBOX of every account merged newest first. Accounts that cannot be
/// read are reported in `failures` instead of failing the call.
#[tauri::command]
pub async fn list_unified_inbox(
    state: State<'_, AppState>,
    cache: State<'_, CacheStore>,
    page_size: u32,
    cursor: Option<Cursor>,
) -> AppResult<UnifiedPage> {
    let page_size = page_size.clamp(1, MAX_PAGE_SIZE);
    let cursor = cursor.unwrap_or_default();
    let state = &*state;
    let cache = &*cache;
    let accounts = state.accounts().await;
    let results = futures::future::join_all(accounts.iter().map(|account| {
        let id = account.id.clone();
        let offset = cursor.get(&id).copied().unwrap_or(0);
        async move {
            let fetched = tokio::time::timeout(
                UNIFIED_ACCOUNT_TIMEOUT,
                state.with_session(&id, |s| {
                    let sync = cache.handle(&id);
                    Box::pin(async move {
                        imap::list_offset_synced(s, unified::INBOX, offset, page_size, sync).await
                    })
                }),
            )
            .await
            .unwrap_or_else(|_| Err(AppError::Network("the server did not answer in time".into())));
            (id, offset, fetched)
        }
    }))
    .await;

    let mut pages = Vec::new();
    let mut failures = Vec::new();
    let mut total = 0u32;
    for (account_id, offset, fetched) in results {
        match fetched {
            Ok((exists, uid_validity, messages)) => {
                total = total.saturating_add(exists);
                pages.push(AccountPage { account_id, offset, total: exists, uid_validity, messages });
            }
            Err(e) => failures.push(UnifiedFailure { account_id, error: e.to_string() }),
        }
    }
    let merged = unified::merge(pages, page_size as usize);
    let cursor = unified::next_cursor(&cursor, &merged);
    Ok(UnifiedPage { messages: merged.messages, cursor, failures, total })
}

/// Unread or flagged messages across every account's INBOX, newest first.
/// Searched on the server each time and never stored. Accounts that cannot
/// be read are reported in `failures`.
#[tauri::command]
pub async fn search_unified(
    state: State<'_, AppState>,
    criterion: Criterion,
    limit: Option<u32>,
) -> AppResult<UnifiedPage> {
    let limit = limit.unwrap_or(SEARCH_LIMIT as u32).clamp(1, MAX_PAGE_SIZE) as usize;
    let state = &*state;
    let accounts = state.accounts().await;
    let results = futures::future::join_all(accounts.iter().map(|account| {
        let id = account.id.clone();
        async move {
            let fetched = tokio::time::timeout(
                UNIFIED_ACCOUNT_TIMEOUT,
                state.with_session(&id, |s| {
                    Box::pin(async move {
                        imap::search_flag(s, unified::INBOX, criterion.keyword(), limit).await
                    })
                }),
            )
            .await
            .unwrap_or_else(|_| Err(AppError::Network("the server did not answer in time".into())));
            (id, fetched)
        }
    }))
    .await;

    let mut pages = Vec::new();
    let mut failures = Vec::new();
    let mut total = 0u32;
    for (account_id, fetched) in results {
        match fetched {
            Ok((found, uid_validity, messages)) => {
                total = total.saturating_add(found);
                pages.push(AccountPage { account_id, offset: 0, total: found, uid_validity, messages });
            }
            Err(e) => failures.push(UnifiedFailure { account_id, error: e.to_string() }),
        }
    }
    let merged = unified::merge(pages, limit);
    Ok(UnifiedPage { messages: merged.messages, cursor: None, failures, total })
}

/// Searches every account at once (INBOX only, or every folder), newest first,
/// at most `search::MAX_RESULTS` in total. Accounts that fail are reported in
/// `failures`; results are searched on the server and never stored.
#[tauri::command]
pub async fn search_all(
    state: State<'_, AppState>,
    query: String,
    filters: SearchFilters,
    scope: SearchScope,
) -> AppResult<UnifiedPage> {
    let criteria = build_criteria(&query, &filters)?;
    let state = &*state;
    let accounts = state.accounts().await;
    let results = futures::future::join_all(accounts.iter().map(|account| {
        let id = account.id.clone();
        let criteria = criteria.clone();
        let mapping = account.special_folders.clone();
        async move {
            let searched = tokio::time::timeout(
                SEARCH_ALL_TIMEOUT,
                state.with_session(&id, {
                    let account_id = id.clone();
                    move |s| {
                    let id = account_id.clone();
                    let criteria = criteria.clone();
                    let mapping = mapping.clone();
                    Box::pin(async move {
                        imap::search_account(s, &id, scope, &criteria, MAX_RESULTS, &mapping).await
                    })
                    }
                }),
            )
            .await
            .unwrap_or_else(|_| Err(AppError::Network("the server did not answer in time".into())));
            (id, searched)
        }
    }))
    .await;

    let mut all_hits = Vec::new();
    let mut failures = Vec::new();
    let mut total = 0u32;
    for (account_id, searched) in results {
        match searched {
            Ok((hits, errors)) => {
                total = hits.iter().fold(total, |t, h| t.saturating_add(h.found));
                all_hits.extend(hits);
                if !errors.is_empty() {
                    failures.push(UnifiedFailure { account_id, error: errors.join("; ") });
                }
            }
            Err(e) => failures.push(UnifiedFailure { account_id, error: e.to_string() }),
        }
    }
    let messages = merge_hits(all_hits, MAX_RESULTS);
    Ok(UnifiedPage { messages, cursor: None, failures, total })
}

#[tauri::command]
pub fn read_language(language: State<'_, Language>) -> &'static str {
    language.read().as_str()
}

#[tauri::command]
pub fn set_language(app: AppHandle, language: State<'_, Language>, locale: String) -> AppResult<()> {
    language.set(&locale)?;
    crate::shell::refresh_tray(&app);
    Ok(())
}

#[tauri::command]
pub fn get_notifications_enabled(settings: State<'_, NotificationSettings>) -> bool {
    settings.enabled()
}

#[tauri::command]
pub fn set_notifications_enabled(
    settings: State<'_, NotificationSettings>,
    enabled: bool,
) -> AppResult<()> {
    settings.set_enabled(enabled)
}

/// Shows the unread total as a taskbar overlay badge (0 removes it); a no-op off Windows.
#[tauri::command]
pub fn set_taskbar_badge(app: AppHandle, count: u32) -> AppResult<()> {
    crate::taskbar_badge::apply(&app, count).map_err(AppError::Invalid)
}

/// The sender's brand logo as a data URI, or `None` (no logo, lookups off, or
/// not a usable address). Consults the sender's domain at most once per cache
/// lifetime; see `brand_logos`.
#[tauri::command]
pub async fn get_sender_logo(logos: State<'_, crate::brand_logos::BrandLogos>, email: String) -> AppResult<Option<String>> {
    Ok(logos.logo(&email, &crate::brand_logos::NetSource).await.map(|l| l.data_uri()))
}

#[tauri::command]
pub fn get_brand_logos_enabled(logos: State<'_, crate::brand_logos::BrandLogos>) -> bool {
    logos.enabled()
}

#[tauri::command]
pub fn set_brand_logos_enabled(logos: State<'_, crate::brand_logos::BrandLogos>, enabled: bool) -> AppResult<()> {
    logos.set_enabled(enabled)
}

#[tauri::command]
pub fn clear_brand_logos(logos: State<'_, crate::brand_logos::BrandLogos>) -> AppResult<()> {
    logos.clear()
}

#[tauri::command]
pub fn get_notification_sound(settings: State<'_, NotificationSettings>) -> bool {
    settings.sound()
}

#[tauri::command]
pub fn set_notification_sound(settings: State<'_, NotificationSettings>, enabled: bool) -> AppResult<()> {
    settings.set_sound(enabled)
}

/// Shows a native test toast (with the sound setting applied) so a user can
/// tell whether desktop notifications work; any failure from the notification
/// system is returned.
#[tauri::command]
pub fn send_test_notification(
    app: AppHandle,
    language: State<'_, Language>,
    settings: State<'_, NotificationSettings>,
) -> AppResult<()> {
    use crate::language::Locale;
    let (title, body) = match language.read() {
        Locale::En => ("Mindy", "Test notification: notifications are working."),
        Locale::Es419 => ("Mindy", "Notificación de prueba: las notificaciones funcionan."),
    };
    let notice = crate::notifications::Notice { title: title.into(), body: body.into(), uid: None, sound: settings.sound(), avatar: crate::notifications::Avatar::None, attribution: None, email: String::new(), labels: None, uid_validity: None };
    crate::notifications::show_logged(&app, "-", 0, &notice)
        .map_err(|e| AppError::Invalid(format!("Could not show the notification: {e}")))
}

#[tauri::command]
pub async fn search_messages(
    state: State<'_, AppState>,
    account_id: String,
    folder: String,
    query: String,
) -> AppResult<MessagePage> {
    let query = query.trim().to_string();
    state
        .with_session(&account_id, |s| {
            let folder = folder.clone();
            let query = query.clone();
            Box::pin(async move {
                if query.is_empty() {
                    imap::list_messages(s, &folder, 0, SEARCH_LIMIT as u32).await
                } else {
                    imap::search(s, &folder, &query, SEARCH_LIMIT).await
                }
            })
        })
        .await
}

#[tauri::command]
pub async fn get_message(
    state: State<'_, AppState>,
    trusted: State<'_, TrustedSenders>,
    cache: State<'_, CacheStore>,
    account_id: String,
    folder: String,
    uid: u32,
    allow_remote_images: Option<bool>,
    expected_uid_validity: Option<u32>,
) -> AppResult<MessageDetail> {
    // A settings file that cannot be read fails closed: images stay blocked.
    let trusted = trusted.list().unwrap_or_else(|e| {
        eprintln!("mindy: trusted senders unavailable: {e}");
        Vec::new()
    });
    let allow = allow_remote_images.unwrap_or(false);
    let mapping = state.account(&account_id).await?.special_folders;
    let detail = state
        .with_session(&account_id, |s| {
            let folder = folder.clone();
            let trusted = trusted.clone();
            let mapping = mapping.clone();
            Box::pin(async move {
                // UIDs only mean something within one generation of the folder.
                if let Some(expected) = expected_uid_validity {
                    imap::ensure_validity(s, &folder, expected).await?;
                }
                let raw = imap::fetch_raw(s, &folder, uid, false).await?;
                let detail = imap::parse_message(&raw, &folder, uid, allow, &trusted)?;
                // Remote images never load in Junk, trusted sender or not. The folder
                // role is only looked up when images would otherwise be shown.
                if detail.remote_images == crate::model::RemoteImages::Shown && imap::is_junk_folder(s, &folder, &mapping).await? {
                    return imap::parse_message_in(&raw, &folder, uid, allow, &trusted, true);
                }
                Ok(detail)
            })
        })
        .await?;
    // Reading marks the message seen on the server; the index mirrors that.
    if let Err(e) = cache.opened(&account_id, &folder, uid) {
        eprintln!("mindy: could not update the header index: {e}");
    }
    Ok(detail)
}

/// Fetch a separate print view with remote content blocked even for trusted senders.
#[tauri::command]
pub async fn get_print_message(state: State<'_, AppState>, account_id: String, folder: String, uid: u32) -> AppResult<MessageDetail> {
    state.with_session(&account_id, |s| {
        let folder = folder.clone();
        Box::pin(async move {
            let raw = imap::fetch_raw(s, &folder, uid, true).await?;
            imap::parse_message(&raw, &folder, uid, false, &[])
        })
    }).await
}

#[tauri::command]
pub fn list_trusted_senders(trusted: State<'_, TrustedSenders>) -> AppResult<Vec<String>> {
    trusted.list()
}

#[tauri::command]
pub fn trust_sender(trusted: State<'_, TrustedSenders>, email: String) -> AppResult<()> {
    trusted.add(&email)
}

#[tauri::command]
pub fn untrust_sender(trusted: State<'_, TrustedSenders>, email: String) -> AppResult<()> {
    trusted.remove(&email)
}

#[tauri::command]
pub async fn set_flag(
    state: State<'_, AppState>,
    cache: State<'_, CacheStore>,
    account_id: String,
    folder: String,
    uids: Vec<u32>,
    flag: String,
    enabled: bool,
) -> AppResult<()> {
    state
        .with_session(&account_id, |s| {
            let (folder, uids, flag) = (folder.clone(), uids.clone(), flag.clone());
            Box::pin(async move { imap::set_flag(s, &folder, &uids, &flag, enabled).await })
        })
        .await?;
    if let Err(e) = cache.set_flag(&account_id, &folder, &uids, &flag, enabled) {
        eprintln!("mindy: could not update the header index: {e}");
    }
    Ok(())
}

/// A toast button that changes mail: \Flagged, or a move to Trash. Both are
/// bound to the UIDVALIDITY the toast was shown under and refused without it.
/// Delete only ever moves to the Trash folder with the server's native MOVE
/// (never an EXPUNGE, so it refuses when the server lacks MOVE, there is no
/// Trash, or the message is already in it).
pub async fn run_toast_action(app: &AppHandle, kind: crate::notifications::ToastActionKind, target: &crate::notifications::ToastTarget) -> AppResult<()> {
    use crate::notifications::ToastActionKind;
    let validity = target.uid_validity.ok_or_else(|| {
        AppError::Invalid("Could not confirm that the message is still the same one; open it in Mindy instead".into())
    })?;
    let state = app.state::<AppState>();
    let cache = app.state::<CacheStore>();
    let (account_id, folder, uid) = (&target.account_id, &target.folder, target.uid);
    match kind {
        ToastActionKind::Reply => Err(AppError::Invalid("Reply is handled by the interface".into())),
        ToastActionKind::Flag => {
            state
                .with_session(account_id, |s| {
                    let folder = folder.clone();
                    Box::pin(async move { imap::set_flag_checked(s, &folder, &[uid], "flagged", true, Some(validity)).await })
                })
                .await?;
            if let Err(e) = cache.set_flag(account_id, folder, &[uid], "flagged", true) {
                eprintln!("mindy: could not update the header index: {e}");
            }
            Ok(())
        }
        ToastActionKind::Delete => {
            let mapping = state.account(account_id).await?.special_folders;
            imap::ensure_source_not_contested(&mapping, folder)?;
            state
                .with_session_once(account_id, |s| {
                    let (folder, mapping) = (folder.clone(), mapping.clone());
                    Box::pin(async move {
                        // Toasts only ever use the server's own MOVE (move_native_checked
                        // refuses without it), never COPY + STORE + EXPUNGE.
                        let folders = imap::list_folders_mapped(s, &mapping).await?;
                        let trash = folders
                            .iter()
                            .find(|f| f.role.as_deref() == Some("trash") && f.selectable)
                            .map(|f| f.path.clone())
                            .ok_or_else(|| AppError::Invalid("There is no Trash folder, so nothing was deleted".into()))?;
                        if trash == folder {
                            return Err(AppError::Invalid("The message is already in the Trash".into()));
                        }
                        imap::move_native_checked(s, &folder, &[uid], &trash, validity).await
                    })
                })
                .await?;
            if let Err(e) = cache.forget_messages(account_id, folder, &[uid]) {
                eprintln!("mindy: could not update the header index: {e}");
            }
            Ok(())
        }
    }
}

#[tauri::command]
pub async fn move_messages(
    state: State<'_, AppState>,
    cache: State<'_, CacheStore>,
    account_id: String,
    folder: String,
    uids: Vec<u32>,
    target: String,
    expected_uid_validity: Option<u32>,
) -> AppResult<()> {
    if target == folder {
        return Ok(());
    }
    // Archive, junk and every other move share this guard: no source folder in a conflicting mapping.
    imap::ensure_source_not_contested(&state.account(&account_id).await?.special_folders, &folder)?;
    state
        .with_session_once(&account_id, |s| {
            let (folder, uids, target) = (folder.clone(), uids.clone(), target.clone());
            Box::pin(async move { imap::move_messages(s, &folder, &uids, &target, expected_uid_validity).await })
        })
        .await?;
    if let Err(e) = cache.forget_messages(&account_id, &folder, &uids) {
        eprintln!("mindy: could not update the header index: {e}");
    }
    Ok(())
}

/// Moves messages to a folder of another account, one at a time: copy to the
/// target, then remove the original by UID. Each step runs once (an APPEND
/// is never replayed); the result lists the outcome of every message.
/// `expected_uid_validity` is the UIDVALIDITY of the source list the UIDs came
/// from; a different generation is refused before anything is fetched.
#[tauri::command]
#[allow(clippy::too_many_arguments)]
pub async fn move_across_accounts(
    state: State<'_, AppState>,
    cache: State<'_, CacheStore>,
    source_account_id: String,
    source_folder: String,
    uids: Vec<u32>,
    expected_uid_validity: u32,
    target_account_id: String,
    target_folder: String,
) -> AppResult<Vec<MoveResult>> {
    use cross_move::MoveStatus;
    const LOST: &str = "not attempted because the connection was lost";
    if uids.is_empty() {
        return Err(AppError::Invalid("No messages selected".into()));
    }
    imap::ensure_source_not_contested(&state.account(&source_account_id).await?.special_folders, &source_folder)?;
    if source_account_id == target_account_id && source_folder == target_folder {
        return Err(AppError::Invalid("Choose a different folder".into()));
    }
    let mut results: Vec<MoveResult> = Vec::with_capacity(uids.len());
    // Why the rest of the batch was not attempted, once something stops it.
    let mut stopped: Option<&str> = None;
    for &uid in &uids {
        let read = state
            .with_session(&source_account_id, |s| {
                let folder = source_folder.clone();
                Box::pin(async move { cross_move::read_source(s, &folder, uid, expected_uid_validity).await })
            })
            .await;
        let message = match read {
            Ok(message) => message,
            Err(e) => {
                results.push(cross_move::failed_read(uid, &e));
                match e {
                    AppError::Network(_) => stopped = Some(LOST),
                    AppError::Invalid(ref m) if m == cross_move::STALE_FOLDER => stopped = Some(cross_move::STALE_FOLDER),
                    _ => {}
                }
                if stopped.is_some() {
                    break;
                }
                continue;
            }
        };
        let stored = state
            .with_session_once(&target_account_id, |s| {
                let (folder, message) = (target_folder.clone(), message.clone());
                Box::pin(async move { cross_move::store_copy(s, &folder, &message).await })
            })
            .await;
        if let Err(e) = stored {
            results.push(cross_move::failed(uid, &e));
            if matches!(e, AppError::Network(_)) {
                stopped = Some(LOST);
                break;
            }
            continue;
        }
        let removal = state
            .with_session_once(&source_account_id, |s| {
                let folder = source_folder.clone();
                let validity = message.uid_validity;
                Box::pin(async move { cross_move::remove_source(s, &folder, uid, validity).await })
            })
            .await;
        let broken = matches!(removal, Err(AppError::Network(_)));
        let result = cross_move::after_removal(uid, removal);
        if result.status == MoveStatus::Moved {
            if let Err(e) = cache.forget_messages(&source_account_id, &source_folder, &[uid]) {
                eprintln!("mindy: could not update the header index: {e}");
            }
        }
        results.push(result);
        if broken {
            stopped = Some(LOST);
            break;
        }
    }
    if let Some(why) = stopped {
        for &uid in &uids[results.len()..] {
            results.push(MoveResult { uid, status: MoveStatus::Failed, reason: Some(why.into()) });
        }
    }
    Ok(results)
}

#[tauri::command]
pub async fn delete_messages(
    state: State<'_, AppState>,
    cache: State<'_, CacheStore>,
    account_id: String,
    folder: String,
    uids: Vec<u32>,
    allow_permanent: bool,
    expected_uid_validity: Option<u32>,
) -> AppResult<imap::DeleteOutcome> {
    let mapping = state.account(&account_id).await?.special_folders;
    let outcome = state
        .with_session_once(&account_id, |s| {
            let (folder, uids, mapping) = (folder.clone(), uids.clone(), mapping.clone());
            Box::pin(async move { imap::delete_messages(s, &folder, &uids, &mapping, allow_permanent, expected_uid_validity).await })
        })
        .await?;
    if let Err(e) = cache.forget_messages(&account_id, &folder, &uids) {
        eprintln!("mindy: could not update the header index: {e}");
    }
    Ok(outcome)
}

/// "Es spam" / "No es spam": marks (spam only) read, sets or clears the
/// $Junk / $NotJunk keywords when the mailbox allows them, then moves the
/// messages to the resolved Junk folder (spam) or INBOX. Bound to the
/// UIDVALIDITY the UIDs were listed under; a contested source is refused.
#[tauri::command]
pub async fn report_spam(
    state: State<'_, AppState>,
    cache: State<'_, CacheStore>,
    account_id: String,
    folder: String,
    uids: Vec<u32>,
    expected_uid_validity: u32,
    spam: bool,
) -> AppResult<()> {
    if uids.is_empty() {
        return Err(AppError::Invalid("No messages selected".into()));
    }
    let mapping = state.account(&account_id).await?.special_folders;
    imap::ensure_source_not_contested(&mapping, &folder)?;
    state
        .with_session_once(&account_id, |s| {
            let (folder, uids, mapping) = (folder.clone(), uids.clone(), mapping.clone());
            Box::pin(async move {
                let folders = imap::list_folders_mapped(s, &mapping).await?;
                let target = imap::spam_target(&folders, spam)?;
                if target == folder {
                    return Err(AppError::Invalid("The messages are already in that folder".into()));
                }
                imap::report_spam_on(s, &folder, &uids, &target, spam, expected_uid_validity).await
            })
        })
        .await?;
    if let Err(e) = cache.forget_messages(&account_id, &folder, &uids) {
        eprintln!("mindy: could not update the header index: {e}");
    }
    Ok(())
}

#[tauri::command]
pub async fn send_message(
    state: State<'_, AppState>,
    identities: State<'_, IdentityStore>,
    message: OutgoingMessage,
) -> AppResult<()> {
    let account = state.account(&message.account_id).await?;
    // Reject unknown or foreign identity ids before accessing credentials or mail.
    let identity = identities.resolve(&account.id, message.identity_id.as_deref())?;
    let credential = state.credential(&account).await?;
    let mut files = compose::load_attachments(&message.attachments).await?;
    if let Some(forward) = message.forward_attachments.as_ref().filter(|f| !f.indexes.is_empty()) {
        // The original's attachments come from the server; nothing is cached on disk.
        let fetched = state
            .with_session(&forward.account_id, |s| {
                let (folder, indexes) = (forward.folder.clone(), forward.indexes.clone());
                let uid = forward.uid;
                Box::pin(async move { imap::get_attachments(s, &folder, uid, &indexes).await })
            })
            .await?;
        files.extend(fetched);
    }
    let raw = smtp::send(&account, &credential, &message, &files, identity.as_ref()).await?;
    // The draft is only removed once the server accepted the message. A failure
    // here is reported, never turned into a send error that invites a duplicate.
    if let Some(draft) = message.draft.clone() {
        let removed = state
            .with_session_once(&account.id, |s| {
                let (account_id, draft, mapping) = (account.id.clone(), draft.clone(), account.special_folders.clone());
                Box::pin(async move {
                    let folder = drafts::drafts_folder_for(s, &mapping).await?;
                    drafts::delete_draft_in(s, &folder, &account_id, &draft).await
                })
            })
            .await;
        if let Err(e) = removed {
            eprintln!("mindy: sent draft not removed from Drafts: {e}");
        }
    }
    // Gmail files sent mail itself; other servers need the copy appended.
    if !account.imap.host.eq_ignore_ascii_case(GMAIL_IMAP_HOST) {
        let appended = state
            .with_session_once(&account.id, |s| {
                let (raw, mapping) = (raw.clone(), account.special_folders.clone());
                Box::pin(async move { imap::append_sent(s, &raw, &mapping).await })
            })
            .await;
        if let Err(e) = appended {
            // The message is already sent; failing here would invite a
            // duplicate send, so the missing Sent copy is only reported.
            eprintln!("mindy: sent message not copied to Sent: {e}");
        }
    }
    Ok(())
}

/// Replaces the account's server draft. The previous draft (if any) is removed
/// only after the new one was appended.
#[tauri::command]
pub async fn save_draft(
    state: State<'_, AppState>,
    identities: State<'_, IdentityStore>,
    message: OutgoingMessage,
    previous: Option<DraftRef>,
) -> AppResult<DraftSaved> {
    let account = state.account(&message.account_id).await?;
    let identity = identities.resolve(&account.id, message.identity_id.as_deref())?;
    let mut files = compose::load_attachments(&message.attachments).await?;
    if let Some(forward) = message.forward_attachments.as_ref().filter(|f| !f.indexes.is_empty()) {
        let fetched = state
            .with_session(&forward.account_id, |s| {
                let (folder, indexes) = (forward.folder.clone(), forward.indexes.clone());
                let uid = forward.uid;
                Box::pin(async move { imap::get_attachments(s, &folder, uid, &indexes).await })
            })
            .await?;
        files.extend(fetched);
    }
    let raw = smtp::build_draft(&account, &message, &files, identity.as_ref())?;
    let message_id = mail_parser::MessageParser::default()
        .parse(&raw)
        .and_then(|m| m.message_id().map(str::to_owned))
        .ok_or_else(|| AppError::Invalid("Could not build the draft".into()))?;
    // APPEND is not idempotent: never replayed.
    state
        .with_session_once(&account.id, |s| {
            let (raw, message_id, previous, account_id, mapping) = (raw.clone(), message_id.clone(), previous.clone(), account.id.clone(), account.special_folders.clone());
            Box::pin(async move {
                let folder = drafts::drafts_folder_for(s, &mapping).await?;
                drafts::save_draft_in(s, &folder, &account_id, &raw, &message_id, previous.as_ref()).await
            })
        })
        .await
}

#[tauri::command]
pub async fn get_draft(
    state: State<'_, AppState>,
    trusted: State<'_, TrustedSenders>,
    account_id: String,
    uid: u32,
    allow_remote_images: Option<bool>,
) -> AppResult<DraftDetail> {
    // Same consent rules as the reader; unreadable settings fail closed.
    let trusted = trusted.list().unwrap_or_else(|e| {
        eprintln!("mindy: trusted senders unavailable: {e}");
        Vec::new()
    });
    let allow = allow_remote_images.unwrap_or(false);
    let mapping = state.account(&account_id).await?.special_folders;
    state
        .with_session(&account_id, |s| {
            let (account_id, trusted, mapping) = (account_id.clone(), trusted.clone(), mapping.clone());
            Box::pin(async move {
                let folder = drafts::drafts_folder_for(s, &mapping).await?;
                drafts::read_draft_in(s, &folder, &account_id, uid, allow, &trusted).await
            })
        })
        .await
}

/// Deletes a draft; false when it was kept (no UIDPLUS, or the folder changed).
/// A draft that belongs to another account is refused.
#[tauri::command]
pub async fn delete_draft(state: State<'_, AppState>, account_id: String, draft: DraftRef) -> AppResult<bool> {
    let mapping = state.account(&account_id).await?.special_folders;
    state
        .with_session_once(&account_id, |s| {
            let (account_id, draft, mapping) = (account_id.clone(), draft.clone(), mapping.clone());
            Box::pin(async move {
                let folder = drafts::drafts_folder_for(s, &mapping).await?;
                drafts::delete_draft_in(s, &folder, &account_id, &draft).await
            })
        })
        .await
}

#[tauri::command]
pub async fn pick_attachments(app: AppHandle) -> AppResult<Vec<AttachmentFile>> {
    let (tx, rx) = tokio::sync::oneshot::channel();
    app.dialog().file().pick_files(move |picked| {
        let _ = tx.send(picked);
    });
    let Some(picked) = rx.await.ok().flatten() else {
        return Ok(Vec::new());
    };
    picked
        .into_iter()
        .map(|p| {
            let path = p
                .into_path()
                .map_err(|e| AppError::Invalid(format!("Cannot attach that file: {e}")))?;
            compose::attachment_file(&path)
        })
        .collect()
}

/// Name and size of files dropped on the composer.
#[tauri::command]
pub fn describe_attachments(paths: Vec<String>) -> AppResult<Vec<AttachmentFile>> {
    paths.iter().map(|p| compose::attachment_file(std::path::Path::new(p))).collect()
}

#[tauri::command]
pub async fn list_identities(state: State<'_, AppState>, store: State<'_, IdentityStore>, account_id: String) -> AppResult<Vec<Identity>> {
    state.account(&account_id).await?;
    store.list(&account_id)
}

#[tauri::command]
pub async fn save_identity(state: State<'_, AppState>, store: State<'_, IdentityStore>, account_id: String, identity: Identity) -> AppResult<Identity> {
    state.account(&account_id).await?;
    store.save(&account_id, identity)
}

#[tauri::command]
pub async fn delete_identity(state: State<'_, AppState>, store: State<'_, IdentityStore>, account_id: String, id: String) -> AppResult<()> {
    state.account(&account_id).await?;
    store.delete(&account_id, &id)
}

#[tauri::command]
pub async fn list_rules(state: State<'_, AppState>, store: State<'_, RuleStore>, account_id: String) -> AppResult<RuleList> {
    state.account(&account_id).await?;
    store.list_all(&account_id)
}

#[tauri::command]
pub async fn save_rule(state: State<'_, AppState>, store: State<'_, RuleStore>, rule: Rule) -> AppResult<Rule> {
    state.account(&rule.account_id).await?;
    store.save(rule)
}

#[tauri::command]
pub async fn delete_rule(state: State<'_, AppState>, store: State<'_, RuleStore>, account_id: String, id: String) -> AppResult<()> {
    state.account(&account_id).await?;
    store.delete(&account_id, &id)
}

#[tauri::command]
pub async fn reorder_rules(
    state: State<'_, AppState>,
    store: State<'_, RuleStore>,
    account_id: String,
    ids: Vec<String>,
) -> AppResult<Vec<Rule>> {
    state.account(&account_id).await?;
    store.reorder(&account_id, &ids)
}

/// Runs one rule on the messages currently in the account's INBOX.
#[tauri::command]
pub async fn apply_rule_now(
    state: State<'_, AppState>,
    store: State<'_, RuleStore>,
    rule_id: String,
) -> AppResult<ApplyResult> {
    let rule = store.find(&rule_id)?;
    let lock = store.account_lock(&rule.account_id);
    let mapping = state.account(&rule.account_id).await?.special_folders;
    state
        .with_session_once(&rule.account_id, |s| {
            let rule = rule.clone();
            let (lock, mapping) = (lock.clone(), mapping.clone());
            Box::pin(async move { crate::rules::apply_now_mapped(s, &rule, &lock, &mapping).await })
        })
        .await
}

#[tauri::command]
pub fn list_signatures(store: State<'_, SignatureStore>) -> AppResult<Signatures> {
    store.list()
}

#[tauri::command]
pub async fn save_signature(store: State<'_, SignatureStore>, signature: Signature, skip_images: Option<Vec<String>>) -> AppResult<SavedSignature> {
    let (signature, image_failures, replacements) = store.save_with_images_report(signature, &skip_images.unwrap_or_default()).await?;
    Ok(SavedSignature { signature, image_failures, replacements })
}

/// The saved signature (its canonical HTML, images embedded) plus the images
/// that could not be embedded.
#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SavedSignature {
    #[serde(flatten)]
    signature: Signature,
    image_failures: Vec<ImageFailure>,
    /// Exact `src` changes the save made, to apply to the editor's current document.
    replacements: Vec<crate::signature_images::ImageReplacement>,
}

/// Lets the user pick a local image for a signature; `None` when cancelled.
#[tauri::command]
pub async fn pick_signature_image(app: AppHandle) -> AppResult<Option<LocalImage>> {
    let (tx, rx) = tokio::sync::oneshot::channel();
    app.dialog().file().add_filter("Images", &["png", "jpg", "jpeg", "gif", "webp"]).pick_file(move |picked| {
        let _ = tx.send(picked);
    });
    let Some(picked) = rx.await.ok().flatten() else {
        return Ok(None);
    };
    let path = picked.into_path().map_err(|e| AppError::Invalid(format!("Cannot use that image: {e}")))?;
    tokio::task::spawn_blocking(move || signature_images::local_image(&path))
        .await
        .map_err(|e| AppError::Invalid(e.to_string()))?
        .map(Some)
}

/// Embeds remote images and re-encodes oversized ones in every saved signature.
#[tauri::command]
pub async fn optimize_signatures(store: State<'_, SignatureStore>) -> AppResult<OptimizeSummary> {
    store.optimize_all().await
}

#[tauri::command]
pub fn delete_signature(store: State<'_, SignatureStore>, id: String) -> AppResult<()> {
    store.delete(&id)
}

#[tauri::command]
pub async fn set_default_signature(
    state: State<'_, AppState>,
    store: State<'_, SignatureStore>,
    account_id: String,
    signature_id: Option<String>,
    // "new", "reply" or "both" (also when absent).
    kind: Option<String>,
) -> AppResult<()> {
    state.account(&account_id).await?;
    let scope = DefaultScope::parse(kind.as_deref())?;
    store.set_default_for(&account_id, signature_id.as_deref(), scope)
}

use crate::attachment_safety::{self, Risk, ScanOutcome};
use crate::language::Locale;
use tauri_plugin_dialog::{MessageDialogButtons, MessageDialogKind};

/// Scanner signature (`scan_and_mark` in production, a mock in tests).
type Scanner = fn(&std::path::Path, Option<&str>) -> Result<ScanOutcome, String>;
/// Mark-of-the-Web writer (`write_mark_of_the_web` in production).
type Marker = fn(&std::path::Path) -> std::io::Result<()>;

/// Title, body and button labels (save anyway, cancel) of the confirmation
/// shown before writing a risky file. `None` for a safe name.
fn risk_prompt(risk: &Risk, locale: Locale) -> Option<(String, String, String, String)> {
    let es = locale == Locale::Es419;
    let title = if es { "Este archivo puede ser peligroso" } else { "This file may be dangerous" };
    let trust = if es {
        "Guárdalo solo si confías en quien lo envía."
    } else {
        "Only save it if you trust the sender."
    };
    let body = match risk {
        Risk::Safe => return None,
        Risk::DoubleExtension { shown, real } if es => {
            format!("Parece un .{shown} pero en realidad es un .{real}. {trust}")
        }
        Risk::DoubleExtension { shown, real } => {
            format!("It looks like a .{shown} but is actually a .{real}. {trust}")
        }
        Risk::Dangerous { ext } if es => {
            format!("Es un archivo .{ext}, un tipo que puede ejecutar código en tu equipo. {trust}")
        }
        Risk::Dangerous { ext } => {
            format!("This is a .{ext} file, a type that can run code on your computer. {trust}")
        }
    };
    let (ok, cancel) = if es { ("Guardar igual", "Cancelar") } else { ("Save anyway", "Cancel") };
    Some((title.into(), body, ok.into(), cancel.into()))
}

/// Native warning dialog (blocking: call from a blocking thread). True = save anyway.
fn native_confirm(app: &AppHandle, locale: Locale, risk: &Risk) -> bool {
    let Some((title, body, ok, cancel)) = risk_prompt(risk, locale) else { return true };
    app.dialog()
        .message(body)
        .title(title)
        .kind(MessageDialogKind::Warning)
        .buttons(MessageDialogButtons::OkCancelCustom(ok, cancel))
        .blocking_show()
}

/// Runs the scan on a file just written. A block removes the file and returns
/// an error with the reason (saying so if the file could not be removed). If
/// the scan itself fails, the Mark-of-the-Web is written here; if that fails
/// too the file is treated as blocked. Success always means either a clean
/// scan or a written Mark-of-the-Web.
fn enforce_scan(path: &std::path::Path, source: &str, scan: Scanner, mark: Marker) -> AppResult<()> {
    let blocked = |reason: String| -> AppError {
        // Only "not found" means the file is gone; any other error means it may remain.
        let remains = match std::fs::remove_file(path) {
            Ok(()) => false,
            Err(e) => e.kind() != std::io::ErrorKind::NotFound,
        };
        if remains {
            AppError::Invalid(format!(
                "Windows bloqueó este archivo: {reason}. Además Mindy no pudo eliminarlo; bórralo manualmente: {}",
                path.display()
            ))
        } else {
            AppError::Invalid(format!("Windows bloqueó este archivo: {reason}"))
        }
    };
    match scan(path, Some(source)) {
        Ok(ScanOutcome::Clean) => Ok(()),
        Ok(ScanOutcome::Blocked(reason)) => Err(blocked(reason)),
        Err(e) => {
            eprintln!("mindy: attachment scan unavailable: {e}");
            match mark(path) {
                Ok(()) => Ok(()),
                Err(m) => Err(blocked(format!("no se pudo verificar el archivo ({e}; {m})"))),
            }
        }
    }
}

/// Writes `bytes` to `path`, then has Windows scan and mark it (blocking thread).
async fn write_scanned(path: &std::path::Path, bytes: &[u8], source: &str, scan: Scanner, mark: Marker) -> AppResult<()> {
    tokio::fs::write(path, bytes).await.map_err(|e| AppError::Storage(e.to_string()))?;
    let (p, src) = (path.to_path_buf(), source.to_string());
    tokio::task::spawn_blocking(move || enforce_scan(&p, &src, scan, mark))
        .await
        .map_err(|e| AppError::Storage(e.to_string()))?
}

/// Saves to the path the user picked. The EFFECTIVE file name (the one chosen
/// in the picker) is classified; a risky one needs `confirm` (run on a
/// blocking thread) to return true, otherwise nothing is written (`false`).
async fn save_checked<C>(path: &std::path::Path, bytes: &[u8], confirm: C, scan: Scanner, mark: Marker) -> AppResult<bool>
where
    C: FnOnce(Risk) -> bool + Send + 'static,
{
    let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let risk = attachment_safety::risk(&name);
    if risk != Risk::Safe {
        let ok = tokio::task::spawn_blocking(move || confirm(risk))
            .await
            .map_err(|e| AppError::Storage(e.to_string()))?;
        if !ok {
            return Ok(false);
        }
    }
    write_scanned(path, bytes, "mail", scan, mark).await?;
    Ok(true)
}

#[tauri::command]
pub async fn save_attachment(
    app: AppHandle,
    state: State<'_, AppState>,
    account_id: String,
    folder: String,
    uid: u32,
    index: usize,
) -> AppResult<Option<String>> {
    let (name, bytes) = state
        .with_session(&account_id, |s| {
            let folder = folder.clone();
            Box::pin(async move { imap::get_attachment(s, &folder, uid, index).await })
        })
        .await?;

    let (tx, rx) = tokio::sync::oneshot::channel();
    app.dialog()
        .file()
        .set_file_name(attachment_safety::safe_attachment_name(&name))
        .save_file(move |picked| {
            let _ = tx.send(picked);
        });
    let Some(picked) = rx.await.ok().flatten() else {
        return Ok(None);
    };
    let path = picked
        .into_path()
        .map_err(|e| AppError::Invalid(format!("Cannot save to that location: {e}")))?;
    let locale = app.state::<Language>().read();
    let handle = app.clone();
    let saved = save_checked(
        &path,
        &bytes,
        move |risk| native_confirm(&handle, locale, &risk),
        attachment_safety::scan_and_mark,
        attachment_safety::write_mark_of_the_web,
    )
    .await?;
    Ok(saved.then(|| path.to_string_lossy().into_owned()))
}

/// Opens an attachment with the default app. The bytes go to a fresh file in
/// Mindy's own temp folder (never a user location); executables are refused.
#[tauri::command]
pub async fn open_attachment(
    app: AppHandle,
    state: State<'_, AppState>,
    account_id: String,
    folder: String,
    uid: u32,
    index: usize,
    expected_uid_validity: Option<u32>,
) -> AppResult<()> {
    let (name, bytes) = state
        .with_session(&account_id, |s| {
            let folder = folder.clone();
            Box::pin(async move {
                if let Some(expected) = expected_uid_validity {
                    imap::ensure_validity(s, &folder, expected).await?;
                }
                imap::get_attachment(s, &folder, uid, index).await
            })
        })
        .await?;
    let path = tokio::task::spawn_blocking(move || {
        let path = crate::attachment_open::stage(&crate::attachment_open::open_root(), &name, &bytes)?;
        enforce_scan(&path, "mail", attachment_safety::scan_and_mark, attachment_safety::write_mark_of_the_web)?;
        Ok::<_, AppError>(path)
    })
    .await
    .map_err(|e| AppError::Storage(e.to_string()))??;
    app.opener()
        .open_path(path.to_string_lossy().into_owned(), None::<&str>)
        .map_err(|e| AppError::Invalid(format!("Could not open the file: {e}")))
}

/// Save the server's original bytes only after the user chooses a destination.
#[tauri::command]
pub async fn export_message(app: AppHandle, state: State<'_, AppState>, account_id: String, folder: String, uid: u32) -> AppResult<Option<String>> {
    let (tx, rx) = tokio::sync::oneshot::channel();
    let filter = app.state::<Language>().read().export_filter();
    app.dialog().file().set_file_name("message.eml").add_filter(filter, &["eml"]).save_file(move |picked| { let _ = tx.send(picked); });
    let path = rx.await.ok().flatten().map(|picked| picked.into_path()
        .map_err(|e| AppError::Invalid(format!("Cannot save to that location: {e}")))).transpose()?;
    export_selected(path, || async {
        state.with_session(&account_id, |s| {
            let folder = folder.clone();
            Box::pin(async move { imap::fetch_raw(s, &folder, uid, true).await })
        }).await
    }).await
}

async fn export_selected<F, Fut>(path: Option<std::path::PathBuf>, fetch: F) -> AppResult<Option<String>>
where F: FnOnce() -> Fut, Fut: std::future::Future<Output = AppResult<Vec<u8>>> {
    let Some(path) = path else { return Ok(None) };
    let bytes = fetch().await?;
    tokio::fs::write(&path, &bytes).await.map_err(|e| AppError::Storage(e.to_string()))?;
    Ok(Some(path.to_string_lossy().into_owned()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn print_view_blocks_remote_images() {
        let raw = b"From: test@example.test\r\nSubject: fixture\r\nContent-Type: text/html; charset=utf-8\r\n\r\n<img src=\"https://example.test/tracker\"><p>hello</p>";
        let detail = imap::parse_message(raw, "INBOX", 7, false, &[]).unwrap();
        assert!(!detail.html.contains("https://example.test/tracker"));
        assert!(detail.html.contains("hello"));
    }

    #[tokio::test]
    async fn export_cancel_does_not_fetch_or_write() {
        let result = export_selected(None, || async { panic!("cancel must not fetch") }).await.unwrap();
        assert_eq!(result, None);
    }

    #[tokio::test]
    async fn export_writes_exact_original_bytes() {
        let dir = std::env::temp_dir().join(format!("mindy-export-test-{}", uuid::Uuid::new_v4()));
        tokio::fs::create_dir(&dir).await.unwrap();
        let path = dir.join("original.eml");
        let original = b"Subject: synthetic\r\nX-Test: \xff\r\n\r\nbody\x00\r\n".to_vec();
        let expected = original.clone();
        let saved = export_selected(Some(path.clone()), || async move { Ok(original) }).await.unwrap();
        assert_eq!(saved, Some(path.to_string_lossy().into_owned()));
        assert_eq!(tokio::fs::read(&path).await.unwrap(), expected);
        tokio::fs::remove_file(path).await.unwrap();
        tokio::fs::remove_dir(dir).await.unwrap();
    }

    #[tokio::test]
    async fn export_failed_fetch_preserves_existing_destination() {
        let dir = std::env::temp_dir().join(format!("mindy-export-failure-test-{}", uuid::Uuid::new_v4()));
        tokio::fs::create_dir(&dir).await.unwrap();
        let path = dir.join("existing.eml");
        let original = b"synthetic existing bytes\x00\xff\r\n";
        tokio::fs::write(&path, original).await.unwrap();
        let result = export_selected(Some(path.clone()), || async {
            Err(AppError::Network("synthetic fetch failure".into()))
        }).await;
        let retained = tokio::fs::read(&path).await.unwrap();
        tokio::fs::remove_file(path).await.unwrap();
        tokio::fs::remove_dir(dir).await.unwrap();
        assert!(matches!(result, Err(AppError::Network(ref message)) if message == "synthetic fetch failure"));
        assert_eq!(retained, original);
    }

    #[test]
    fn attachment_names_cannot_escape_the_chosen_folder() {
        for raw in ["../../etc/passwd", "..\\..\\boot.ini"] {
            let name = attachment_safety::safe_attachment_name(raw);
            assert!(!name.contains(['/', '\\']), "{name}");
        }
        assert_eq!(attachment_safety::safe_attachment_name("report.pdf"), "report.pdf");
        assert_eq!(attachment_safety::safe_attachment_name(".."), "attachment");
    }

    fn scratch(tag: &str) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!("mindy-scan-{tag}-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir(&dir).unwrap();
        dir
    }

    fn scan_clean(_: &std::path::Path, hint: Option<&str>) -> Result<ScanOutcome, String> {
        assert_eq!(hint, Some("mail"));
        Ok(ScanOutcome::Clean)
    }
    fn scan_blocked(_: &std::path::Path, _: Option<&str>) -> Result<ScanOutcome, String> {
        Ok(ScanOutcome::Blocked("antivirus detected a threat".into()))
    }
    fn scan_fails(_: &std::path::Path, _: Option<&str>) -> Result<ScanOutcome, String> {
        Err("service unavailable".into())
    }
    fn mark_ok(_: &std::path::Path) -> std::io::Result<()> {
        Ok(())
    }
    fn mark_fails(_: &std::path::Path) -> std::io::Result<()> {
        Err(std::io::Error::other("stream not supported"))
    }

    #[tokio::test]
    async fn clean_scan_keeps_the_saved_file() {
        let dir = scratch("clean");
        let path = dir.join("ok.pdf");
        write_scanned(&path, b"data", "mail", scan_clean, mark_ok).await.unwrap();
        assert_eq!(std::fs::read(&path).unwrap(), b"data");
        std::fs::remove_file(&path).unwrap();
        std::fs::remove_dir(&dir).unwrap();
    }

    #[tokio::test]
    async fn blocked_scan_removes_the_file_and_reports_the_reason() {
        let dir = scratch("blocked");
        let path = dir.join("bad.exe");
        let err = write_scanned(&path, b"data", "mail", scan_blocked, mark_ok).await.unwrap_err();
        assert_eq!(err.to_string(), "Windows bloqueó este archivo: antivirus detected a threat");
        assert!(!path.exists());
        std::fs::remove_dir(&dir).unwrap();
    }

    #[test]
    fn blocked_file_that_cannot_be_deleted_says_so() {
        // A directory at the path cannot be removed with remove_file.
        let dir = scratch("undeletable");
        let path = dir.join("stuck");
        std::fs::create_dir(&path).unwrap();
        let err = enforce_scan(&path, "mail", scan_blocked, mark_ok).unwrap_err().to_string();
        assert!(err.starts_with("Windows bloqueó este archivo: antivirus detected a threat."), "{err}");
        assert!(err.contains("no pudo eliminarlo"), "{err}");
        std::fs::remove_dir(&path).unwrap();
        std::fs::remove_dir(&dir).unwrap();
    }

    #[tokio::test]
    async fn failed_scan_with_mark_of_the_web_keeps_the_file() {
        let dir = scratch("fails");
        let path = dir.join("x.pdf");
        write_scanned(&path, b"data", "mail", scan_fails, mark_ok).await.unwrap();
        assert!(path.exists());
        std::fs::remove_file(&path).unwrap();
        std::fs::remove_dir(&dir).unwrap();
    }

    #[tokio::test]
    async fn failed_scan_and_failed_mark_of_the_web_is_blocked() {
        let dir = scratch("fails-mark");
        let path = dir.join("x.pdf");
        let err = write_scanned(&path, b"data", "mail", scan_fails, mark_fails).await.unwrap_err();
        assert!(err.to_string().starts_with("Windows bloqueó este archivo"), "{err}");
        assert!(!path.exists());
        std::fs::remove_dir(&dir).unwrap();
    }

    #[tokio::test]
    async fn risky_name_with_declined_confirmation_writes_nothing() {
        let dir = scratch("declined");
        let path = dir.join("invoice.exe");
        let saved = save_checked(&path, b"MZ", |_| false, scan_clean, mark_ok).await.unwrap();
        assert!(!saved);
        assert!(!path.exists());
        std::fs::remove_dir(&dir).unwrap();
    }

    #[tokio::test]
    async fn effective_name_is_classified_after_the_user_edits_it() {
        // Original attachment was "report.pdf"; the user typed a different name.
        for (name, expect) in [
            ("invoice.exe.", Risk::Dangerous { ext: "exe".into() }),
            ("report.exe", Risk::Dangerous { ext: "exe".into() }),
            ("report.pdf.scr", Risk::DoubleExtension { shown: "pdf".into(), real: "scr".into() }),
        ] {
            let dir = scratch("effective");
            let path = dir.join(name);
            let (tx, rx) = std::sync::mpsc::channel();
            let saved = save_checked(
                &path,
                b"x",
                move |r| {
                    tx.send(r).unwrap();
                    false
                },
                scan_clean,
                mark_ok,
            )
            .await
            .unwrap();
            assert!(!saved, "{name}");
            assert_eq!(rx.recv().unwrap(), expect, "{name}");
            assert!(!path.exists());
            std::fs::remove_dir(&dir).unwrap();
        }
    }

    #[tokio::test]
    async fn risky_name_with_accepted_confirmation_is_written_and_scanned() {
        let dir = scratch("accepted");
        let path = dir.join("tool.exe");
        assert!(save_checked(&path, b"MZ", |_| true, scan_clean, mark_ok).await.unwrap());
        assert!(path.exists());
        std::fs::remove_file(&path).unwrap();
        std::fs::remove_dir(&dir).unwrap();
    }

    #[tokio::test]
    async fn safe_name_never_asks() {
        let dir = scratch("safe");
        let path = dir.join("notes.txt");
        let saved = save_checked(&path, b"hi", |_| panic!("must not ask"), scan_clean, mark_ok).await.unwrap();
        assert!(saved && path.exists());
        std::fs::remove_file(&path).unwrap();
        std::fs::remove_dir(&dir).unwrap();
    }

    #[test]
    fn prompt_names_the_real_extension_in_both_languages() {
        let double = Risk::DoubleExtension { shown: "pdf".into(), real: "exe".into() };
        let (title, body, ok, cancel) = risk_prompt(&double, Locale::Es419).unwrap();
        assert_eq!(title, "Este archivo puede ser peligroso");
        assert!(body.contains("Parece un .pdf pero en realidad es un .exe"));
        assert_eq!((ok.as_str(), cancel.as_str()), ("Guardar igual", "Cancelar"));
        let (_, body, ok, cancel) = risk_prompt(&Risk::Dangerous { ext: "scr".into() }, Locale::En).unwrap();
        assert!(body.contains(".scr"));
        assert_eq!((ok.as_str(), cancel.as_str()), ("Save anyway", "Cancel"));
        assert!(risk_prompt(&Risk::Safe, Locale::En).is_none());
    }
}
