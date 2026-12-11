//! Preferences and the small per-user stores: language, notifications, the
//! taskbar badge, the header index and brand-logo switches, trusted senders and
//! sending identities. None of these touch a mailbox.

use tauri::{AppHandle, State};

use crate::cache::CacheStore;
use crate::error::{AppError, AppResult};
use crate::identities::{Identity, IdentityStore};
use crate::imap;
use crate::language::{Language, Locale};
use crate::message_ref::MessageRef;
use crate::notifications::NotificationSettings;
use crate::state::AppState;
use crate::trusted::{SenderCheck, TrustedSenders};

#[tauri::command]
pub fn read_language(language: State<'_, Language>) -> &'static str {
    language.read().as_str()
}

#[tauri::command]
pub fn set_language(
    app: AppHandle,
    language: State<'_, Language>,
    locale: String,
) -> AppResult<()> {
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

#[tauri::command]
pub fn get_notification_sound(settings: State<'_, NotificationSettings>) -> bool {
    settings.sound()
}

#[tauri::command]
pub fn set_notification_sound(
    settings: State<'_, NotificationSettings>,
    enabled: bool,
) -> AppResult<()> {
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
    let (title, body) = match language.read() {
        Locale::En => ("Mindy", "Test notification: notifications are working."),
        Locale::Es419 => (
            "Mindy",
            "Notificación de prueba: las notificaciones funcionan.",
        ),
    };
    let notice = crate::notifications::Notice {
        title: title.into(),
        body: body.into(),
        uid: None,
        sound: settings.sound(),
        avatar: crate::notifications::Avatar::None,
        attribution: None,
        check: crate::trusted::SenderCheck::unverified(false),
        labels: None,
        uid_validity: None,
    };
    crate::notifications::show_logged(&app, "-", 0, &notice)
        .map_err(|e| AppError::Invalid(format!("Could not show the notification: {e}")))
}

/// Shows the unread total as a taskbar overlay badge (0 removes it); a no-op off Windows.
#[tauri::command]
pub fn set_taskbar_badge(app: AppHandle, count: u32) -> AppResult<()> {
    crate::taskbar_badge::apply(&app, count).map_err(AppError::Invalid)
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

/// The brand logo of a message's sender as a data URI, or `None` (no logo,
/// lookups off, or the message is not verified). The sender check is built from
/// the message itself: its `Authentication-Results` header and whether its
/// folder resolves to Junk; only a `dmarc=pass` message outside Junk reaches the
/// lookup, which consults the sender's organisational domain at most once per
/// cache lifetime (see `brand_logos`). The ref is bound to its folder generation.
#[tauri::command]
pub async fn get_sender_logo(
    state: State<'_, AppState>,
    logos: State<'_, crate::brand_logos::BrandLogos>,
    message: MessageRef,
) -> AppResult<Option<String>> {
    // Nothing is read from the server while lookups are off.
    if !logos.enabled() {
        return Ok(None);
    }
    let mapping = state.account(&message.account_id).await?.special_folders;
    let (headers, in_junk) = state
        .with_session(&message.account_id, |s| {
            let (message, mapping) = (message.clone(), mapping.clone());
            Box::pin(async move {
                let headers = imap::fetch_headers(s, &message).await?;
                // The folder role only matters (and is only looked up) for a message that passed.
                let verified = SenderCheck::from_headers(&headers, false, None).verified();
                let in_junk =
                    verified && imap::is_junk_folder(s, &message.folder, &mapping).await?;
                Ok::<_, AppError>((headers, in_junk))
            })
        })
        .await?;
    let check = SenderCheck::from_headers(&headers, in_junk, None);
    Ok(logos
        .logo(&check, &crate::brand_logos::NetSource)
        .await
        .map(|l| l.data_uri()))
}

#[tauri::command]
pub fn get_brand_logos_enabled(logos: State<'_, crate::brand_logos::BrandLogos>) -> bool {
    logos.enabled()
}

#[tauri::command]
pub fn set_brand_logos_enabled(
    logos: State<'_, crate::brand_logos::BrandLogos>,
    enabled: bool,
) -> AppResult<()> {
    logos.set_enabled(enabled)
}

#[tauri::command]
pub fn clear_brand_logos(logos: State<'_, crate::brand_logos::BrandLogos>) -> AppResult<()> {
    logos.clear()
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
pub async fn list_identities(
    state: State<'_, AppState>,
    store: State<'_, IdentityStore>,
    account_id: String,
) -> AppResult<Vec<Identity>> {
    state.account(&account_id).await?;
    store.list(&account_id)
}

#[tauri::command]
pub async fn save_identity(
    state: State<'_, AppState>,
    store: State<'_, IdentityStore>,
    account_id: String,
    identity: Identity,
) -> AppResult<Identity> {
    state.account(&account_id).await?;
    store.save(&account_id, identity)
}

#[tauri::command]
pub async fn delete_identity(
    state: State<'_, AppState>,
    store: State<'_, IdentityStore>,
    account_id: String,
    id: String,
) -> AppResult<()> {
    state.account(&account_id).await?;
    store.delete(&account_id, &id)
}
