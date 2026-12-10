//! Notification text and the notification setting.
//!
//! The only thing stored on disk is the on/off switch, in
//! `notifications.json` in the app config directory.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};

use serde::{Deserialize, Serialize};

use crate::error::{AppError, AppResult};
use crate::language::Locale;

const FILE_NAME: &str = "notifications.json";

/// More new messages than this arriving together become one notification.
pub const GROUP_AFTER: usize = 3;

/// Longest message preview in a notification, in characters.
pub const MAX_NOTICE_PREVIEW: usize = 100;

/// A new INBOX message announced to the interface and the desktop.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct NewMessage {
    pub uid: u32,
    pub from: String,
    pub subject: String,
    /// Plain-text start of the message (the list preview); may be empty.
    pub preview: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Notice {
    pub title: String,
    pub body: String,
    /// The message a click opens; `None` (a grouped notice) opens the Inbox.
    pub uid: Option<u32>,
    /// Whether the toast plays the default Windows notification sound.
    pub sound: bool,
}

/// Cuts a preview to [`MAX_NOTICE_PREVIEW`] characters, ending in an ellipsis
/// when something was dropped.
fn short_preview(preview: &str) -> String {
    let text = preview.split_whitespace().collect::<Vec<_>>().join(" ");
    if text.chars().count() <= MAX_NOTICE_PREVIEW {
        return text;
    }
    let mut cut: String = text.chars().take(MAX_NOTICE_PREVIEW - 1).collect();
    cut.truncate(cut.trim_end().len());
    cut.push('\u{2026}');
    cut
}

/// The desktop notifications for a batch of new messages: one per message
/// (title = sender, body = subject, then a short preview on a second line), or
/// a single summary above [`GROUP_AFTER`].
pub fn plan(account_label: &str, messages: &[NewMessage], locale: Locale, sound: bool) -> Vec<Notice> {
    if messages.is_empty() {
        return Vec::new();
    }
    if messages.len() > GROUP_AFTER {
        return vec![Notice {
            title: account_label.to_string(),
            body: match locale {
                Locale::En => format!("{} new messages", messages.len()),
                Locale::Es419 => format!("{} mensajes nuevos", messages.len()),
            },
            uid: None,
            sound,
        }];
    }
    messages
        .iter()
        .map(|m| {
            let from = m.from.trim();
            let subject = m.subject.trim();
            let mut body = if subject.is_empty() {
                match locale {
                    Locale::En => "(no subject)",
                    Locale::Es419 => "(sin asunto)",
                }
                .to_string()
            } else {
                subject.to_string()
            };
            let preview = short_preview(&m.preview);
            if !preview.is_empty() {
                body.push('\n');
                body.push_str(&preview);
            }
            let title = if from.is_empty() {
                match locale {
                    Locale::En => "Unknown sender",
                    Locale::Es419 => "Remitente desconocido",
                }
                .to_string()
            } else {
                from.to_string()
            };
            Notice { uid: Some(m.uid), title, body, sound }
        })
        .collect()
}

/// Shows a notice as a native toast (on Windows: bottom right, kept in the
/// Action Center). `id` lets a click find its message. Without sound the toast
/// is silent: the Windows backend plays only a sound it is told to.
///
/// On Windows the toast is shown synchronously through WinRT, so a failure is
/// returned (the notification plugin shows on a background thread and drops
/// every error). Elsewhere the notification plugin is used.
#[cfg(windows)]
pub fn show(app: &tauri::AppHandle, id: i32, notice: &Notice) -> Result<(), String> {
    use tauri_winrt_notification::{Sound, Toast};
    let (line1, line2) = split_body(&notice.body);
    let mut toast = Toast::new(&app.config().identifier).title(&notice.title).text1(line1);
    if let Some(line2) = line2 {
        toast = toast.text2(line2);
    }
    let handle = app.clone();
    toast
        .sound(if notice.sound { Some(Sound::Default) } else { None })
        .on_activated(move |_| {
            crate::shell::notification_clicked(&handle, Some(id));
            Ok(())
        })
        .show()
        .map_err(|e| e.to_string())
}

#[cfg(not(windows))]
pub fn show(app: &tauri::AppHandle, id: i32, notice: &Notice) -> Result<(), String> {
    use tauri_plugin_notification::NotificationExt;
    let mut toast = app.notification().builder().id(id).title(notice.title.clone()).body(notice.body.clone());
    if notice.sound {
        toast = toast.sound("default");
    }
    toast.show().map_err(|e| e.to_string())
}

/// Splits a notice body into the toast's first line and an optional second line.
#[cfg_attr(not(windows), allow(dead_code))]
fn split_body(body: &str) -> (&str, Option<&str>) {
    match body.split_once('\n') {
        Some((first, rest)) if !rest.trim().is_empty() => (first, Some(rest)),
        Some((first, _)) => (first, None),
        None => (body, None),
    }
}

/// Shows a notice and records the outcome in the diagnostics log (account id
/// and ok/error only, never the notification text).
pub fn show_logged(app: &tauri::AppHandle, account_id: &str, id: i32, notice: &Notice) -> Result<(), String> {
    let result = show(app, id, notice);
    crate::logging::log(account_id, "notification", &outcome_text(&result));
    result
}

/// The log text of a notification attempt: `ok` or `error: ...`.
pub fn outcome_text(result: &Result<(), String>) -> String {
    match result {
        Ok(()) => "ok".to_string(),
        Err(e) => format!("error: {e}"),
    }
}

/// Registers Mindy's AppUserModelID (the bundle identifier) for the current
/// user so Windows attributes toasts to "Mindy" and keeps them in the Action
/// Center even without a Start-menu shortcut carrying the ID.
#[cfg(windows)]
pub fn register_app_id(identifier: &str) {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    let key = format!("HKCU\\Software\\Classes\\AppUserModelId\\{identifier}");
    let mut values = vec![("DisplayName", "Mindy".to_string())];
    if let Ok(exe) = std::env::current_exe() {
        values.push(("IconUri", exe.display().to_string()));
    }
    for (name, value) in values {
        let result = std::process::Command::new("reg")
            .args(["add", &key, "/v", name, "/t", "REG_SZ", "/d", &value, "/f"])
            .creation_flags(CREATE_NO_WINDOW)
            .output();
        if let Err(e) = result {
            eprintln!("mindy: could not register the notification app id: {e}");
            return;
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Settings {
    pub notifications_enabled: bool,
    /// Play the default notification sound with each toast.
    pub sound_enabled: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Self { notifications_enabled: true, sound_enabled: true }
    }
}

pub struct SettingsStore {
    path: PathBuf,
}

impl SettingsStore {
    pub fn new(dir: &Path) -> Self {
        Self { path: dir.join(FILE_NAME) }
    }

    /// Loads the settings; a missing file means the defaults.
    pub fn load(&self) -> AppResult<Settings> {
        let raw = match std::fs::read(&self.path) {
            Ok(raw) => raw,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Settings::default()),
            Err(e) => return Err(AppError::Storage(format!("{FILE_NAME} is unreadable: {e}"))),
        };
        serde_json::from_slice(&raw)
            .map_err(|e| AppError::Storage(format!("{FILE_NAME} is unreadable: {e}")))
    }

    /// Replaces the settings atomically.
    pub fn save(&self, settings: &Settings) -> AppResult<()> {
        let json = serde_json::to_vec_pretty(settings)
            .map_err(|e| AppError::Storage(e.to_string()))?;
        crate::store::write_atomic(&self.path, &json)
    }
}

/// The live switch read by the watchers and changed from the interface.
pub struct NotificationSettings {
    enabled: AtomicBool,
    sound: AtomicBool,
    store: SettingsStore,
}

impl NotificationSettings {
    /// Starts from the saved value; an unreadable file means the default.
    pub fn new(store: SettingsStore) -> Self {
        let settings = store.load().unwrap_or_else(|e| {
            eprintln!("mindy: using default notification settings: {e}");
            Settings::default()
        });
        Self {
            enabled: AtomicBool::new(settings.notifications_enabled),
            sound: AtomicBool::new(settings.sound_enabled),
            store,
        }
    }

    pub fn enabled(&self) -> bool {
        self.enabled.load(Ordering::Relaxed)
    }

    /// Saves first; the live value only changes once the file is written.
    pub fn set_enabled(&self, enabled: bool) -> AppResult<()> {
        self.store.save(&Settings { notifications_enabled: enabled, sound_enabled: self.sound() })?;
        self.enabled.store(enabled, Ordering::Relaxed);
        Ok(())
    }

    pub fn sound(&self) -> bool {
        self.sound.load(Ordering::Relaxed)
    }

    /// Saves first; the live value only changes once the file is written.
    pub fn set_sound(&self, sound: bool) -> AppResult<()> {
        self.store.save(&Settings { notifications_enabled: self.enabled(), sound_enabled: sound })?;
        self.sound.store(sound, Ordering::Relaxed);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct TempDir(PathBuf);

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

    fn new_message(uid: u32, from: &str, subject: &str) -> NewMessage {
        NewMessage { uid, from: from.into(), subject: subject.into(), preview: String::new() }
    }

    fn with_preview(uid: u32, from: &str, subject: &str, preview: &str) -> NewMessage {
        NewMessage { preview: preview.into(), ..new_message(uid, from, subject) }
    }

    #[test]
    fn up_to_three_messages_get_one_notification_each() {
        let batch = vec![new_message(1, "Ana", "Lunch?"), new_message(2, "Bob", "Invoice")];
        let notices = plan("me@example.com", &batch, Locale::En, true);
        assert_eq!(
            notices,
            vec![
                Notice { title: "Ana".into(), body: "Lunch?".into(), uid: Some(1), sound: true },
                Notice { title: "Bob".into(), body: "Invoice".into(), uid: Some(2), sound: true },
            ]
        );
        let three = [new_message(1, "A", "s"), new_message(2, "B", "s"), new_message(3, "C", "s")];
        assert_eq!(plan("x", &three, Locale::En, true).len(), 3);
    }

    #[test]
    fn the_body_is_the_subject_then_the_preview_on_a_second_line() {
        let batch = [with_preview(1, "Ana", "Lunch?", "  Are you free\n at   noon? ")];
        let notices = plan("me@example.com", &batch, Locale::En, true);
        assert_eq!(notices[0].title, "Ana");
        assert_eq!(notices[0].body, "Lunch?\nAre you free at noon?");
    }

    #[test]
    fn a_missing_preview_leaves_only_the_subject_line() {
        let notices = plan("a", &[with_preview(1, "Ana", "Hi", "   ")], Locale::En, true);
        assert_eq!(notices[0].body, "Hi");
    }

    #[test]
    fn a_long_preview_is_cut_to_one_hundred_characters() {
        let long = "á".repeat(250);
        let notices = plan("a", &[with_preview(1, "Ana", "Hi", &long)], Locale::En, true);
        let preview = notices[0].body.split('\n').nth(1).unwrap();
        assert_eq!(preview.chars().count(), 100);
        assert!(preview.ends_with('\u{2026}'));
        let exact = "b".repeat(100);
        let notices = plan("a", &[with_preview(1, "Ana", "Hi", &exact)], Locale::En, true);
        assert_eq!(notices[0].body.split('\n').nth(1).unwrap(), exact);
    }

    #[test]
    fn more_than_three_messages_are_grouped() {
        let batch: Vec<_> = (1..=4).map(|i| with_preview(i, "Ana", "Hi", "secret preview")).collect();
        let notices = plan("me@example.com", &batch, Locale::En, true);
        assert_eq!(
            notices,
            vec![Notice { title: "me@example.com".into(), body: "4 new messages".into(), uid: None, sound: true }]
        );
    }

    #[test]
    fn the_sound_flag_reaches_single_and_grouped_notices() {
        let one = plan("a", &[new_message(1, "Ana", "Hi")], Locale::En, false);
        assert!(!one[0].sound);
        let batch: Vec<_> = (1..=4).map(|i| new_message(i, "Ana", "Hi")).collect();
        assert!(!plan("a", &batch, Locale::En, false)[0].sound);
        assert!(plan("a", &batch, Locale::En, true)[0].sound);
    }

    #[test]
    fn blank_sender_and_subject_get_readable_fallbacks() {
        let notices = plan("me@example.com", &[new_message(1, "  ", "")], Locale::En, true);
        assert_eq!(notices[0].title, "Unknown sender");
        assert_eq!(notices[0].body, "(no subject)");
    }

    #[test]
    fn a_body_splits_into_two_toast_lines() {
        assert_eq!(split_body("Subject"), ("Subject", None));
        assert_eq!(split_body("Subject\nPreview"), ("Subject", Some("Preview")));
        assert_eq!(split_body("Subject\n  "), ("Subject", None));
    }

    #[test]
    fn the_log_text_of_an_attempt_is_ok_or_the_error() {
        assert_eq!(outcome_text(&Ok(())), "ok");
        assert_eq!(outcome_text(&Err("boom".into())), "error: boom");
    }

    #[test]
    fn no_messages_means_no_notifications() {
        assert!(plan("me@example.com", &[], Locale::En, true).is_empty());
    }

    #[test]
    fn spanish_notices_translate_only_authored_text() {
        let notice = plan("cuenta", &[new_message(1, "", "")], Locale::Es419, true);
        assert_eq!(notice[0].title, "Remitente desconocido");
        assert_eq!(notice[0].body, "(sin asunto)");
        let notice = plan("cuenta", &[with_preview(1, "Alice", "Subject", "Hola")], Locale::Es419, true);
        assert_eq!(notice[0].title, "Alice");
        assert_eq!(notice[0].body, "Subject\nHola");
        let batch: Vec<_> = (1..=4).map(|i| new_message(i, "Alice", "Subject")).collect();
        assert_eq!(plan("cuenta", &batch, Locale::Es419, true)[0].body, "4 mensajes nuevos");
    }

    #[test]
    fn sound_defaults_on_and_persists_with_the_other_setting() {
        let dir = TempDir::new();
        let settings = NotificationSettings::new(SettingsStore::new(&dir.0));
        assert!(settings.sound());
        settings.set_sound(false).unwrap();
        settings.set_enabled(false).unwrap();
        let reloaded = NotificationSettings::new(SettingsStore::new(&dir.0));
        assert!(!reloaded.sound());
        assert!(!reloaded.enabled());
        reloaded.set_enabled(true).unwrap();
        assert!(!NotificationSettings::new(SettingsStore::new(&dir.0)).sound());
    }

    #[test]
    fn an_old_settings_file_without_sound_keeps_sound_on() {
        let dir = TempDir::new();
        std::fs::write(dir.0.join("notifications.json"), br#"{"notificationsEnabled": false}"#).unwrap();
        let settings = SettingsStore::new(&dir.0).load().unwrap();
        assert!(!settings.notifications_enabled);
        assert!(settings.sound_enabled);
    }

    #[test]
    fn settings_default_to_enabled_when_the_file_is_missing() {
        let dir = TempDir::new();
        assert!(SettingsStore::new(&dir.0).load().unwrap().notifications_enabled);
        assert!(NotificationSettings::new(SettingsStore::new(&dir.0)).enabled());
    }

    #[test]
    fn settings_round_trip_through_the_file() {
        let dir = TempDir::new();
        let store = SettingsStore::new(&dir.0);
        store.save(&Settings { notifications_enabled: false, sound_enabled: false }).unwrap();
        assert!(!store.load().unwrap().notifications_enabled);
        let raw = std::fs::read_to_string(dir.0.join("notifications.json")).unwrap();
        assert!(raw.contains("\"notificationsEnabled\""), "{raw}");
        assert!(raw.contains("\"soundEnabled\""), "{raw}");
        let leftovers: Vec<_> = std::fs::read_dir(&dir.0).unwrap().map(|e| e.unwrap().file_name()).collect();
        assert_eq!(leftovers.len(), 1, "no temporary file stays behind: {leftovers:?}");
    }

    #[test]
    fn switching_notifications_persists_across_restarts() {
        let dir = TempDir::new();
        let settings = NotificationSettings::new(SettingsStore::new(&dir.0));
        settings.set_enabled(false).unwrap();
        assert!(!settings.enabled());
        assert!(!NotificationSettings::new(SettingsStore::new(&dir.0)).enabled());
        settings.set_enabled(true).unwrap();
        assert!(NotificationSettings::new(SettingsStore::new(&dir.0)).enabled());
    }

    #[test]
    fn unreadable_settings_fall_back_to_enabled() {
        let dir = TempDir::new();
        std::fs::write(dir.0.join("notifications.json"), b"{not json").unwrap();
        assert!(SettingsStore::new(&dir.0).load().is_err());
        assert!(NotificationSettings::new(SettingsStore::new(&dir.0)).enabled());
    }

    #[test]
    fn a_failed_save_leaves_the_live_value_unchanged() {
        let dir = TempDir::new();
        // A directory where the file should go makes the rename fail.
        std::fs::create_dir(dir.0.join("notifications.json")).unwrap();
        let settings = NotificationSettings::new(SettingsStore::new(&dir.0));
        assert!(settings.enabled());
        assert!(settings.set_enabled(false).is_err());
        assert!(settings.enabled());
    }
}
