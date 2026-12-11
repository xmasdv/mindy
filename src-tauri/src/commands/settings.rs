//! Preferences: language, notifications, the taskbar badge and the header
//! index switch. None of these touch a mailbox. Brand logos and trusted
//! senders are in `privacy.rs`, sending identities in `identity.rs`.

use tauri::{AppHandle, State};

use crate::cache::CacheStore;
use crate::error::{AppError, AppResult, invalid};
use crate::language::{Language, Locale};
use crate::notifications::NotificationSettings;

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
        .map_err(|e| AppError::rejected(invalid::NOTIFICATION_FAILED, e.to_string()))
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
