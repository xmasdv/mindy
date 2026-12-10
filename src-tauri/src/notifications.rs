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

/// A new INBOX message announced to the interface and the desktop.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct NewMessage {
    pub uid: u32,
    pub from: String,
    pub subject: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Notice {
    pub title: String,
    pub body: String,
    /// The message a click opens; `None` (a grouped notice) opens the Inbox.
    pub uid: Option<u32>,
}

/// The desktop notifications for a batch of new messages: one
/// "<sender>: <subject>" each, or a single summary above [`GROUP_AFTER`].
pub fn plan(account_label: &str, messages: &[NewMessage], locale: Locale) -> Vec<Notice> {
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
        }];
    }
    messages
        .iter()
        .map(|m| {
            let from = m.from.trim();
            let subject = m.subject.trim();
            Notice {
                uid: Some(m.uid),
                title: account_label.to_string(),
                body: format!(
                    "{}: {}",
                    if from.is_empty() { match locale { Locale::En => "Unknown sender", Locale::Es419 => "Remitente desconocido" } } else { from },
                    if subject.is_empty() { match locale { Locale::En => "(no subject)", Locale::Es419 => "(sin asunto)" } } else { subject },
                ),
            }
        })
        .collect()
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Settings {
    pub notifications_enabled: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Self { notifications_enabled: true }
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
    store: SettingsStore,
}

impl NotificationSettings {
    /// Starts from the saved value; an unreadable file means the default.
    pub fn new(store: SettingsStore) -> Self {
        let settings = store.load().unwrap_or_else(|e| {
            eprintln!("mindy: using default notification settings: {e}");
            Settings::default()
        });
        Self { enabled: AtomicBool::new(settings.notifications_enabled), store }
    }

    pub fn enabled(&self) -> bool {
        self.enabled.load(Ordering::Relaxed)
    }

    /// Saves first; the live value only changes once the file is written.
    pub fn set_enabled(&self, enabled: bool) -> AppResult<()> {
        self.store.save(&Settings { notifications_enabled: enabled })?;
        self.enabled.store(enabled, Ordering::Relaxed);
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
        NewMessage { uid, from: from.into(), subject: subject.into() }
    }

    #[test]
    fn up_to_three_messages_get_one_notification_each() {
        let batch = vec![new_message(1, "Ana", "Lunch?"), new_message(2, "Bob", "Invoice")];
        let notices = plan("me@example.com", &batch, Locale::En);
        assert_eq!(
            notices,
            vec![
                Notice { title: "me@example.com".into(), body: "Ana: Lunch?".into(), uid: Some(1) },
                Notice { title: "me@example.com".into(), body: "Bob: Invoice".into(), uid: Some(2) },
            ]
        );
        assert_eq!(plan("x", &[new_message(1, "A", "s"), new_message(2, "B", "s"), new_message(3, "C", "s")], Locale::En).len(), 3);
    }

    #[test]
    fn more_than_three_messages_are_grouped() {
        let batch: Vec<_> = (1..=4).map(|i| new_message(i, "Ana", "Hi")).collect();
        let notices = plan("me@example.com", &batch, Locale::En);
        assert_eq!(notices, vec![Notice { title: "me@example.com".into(), body: "4 new messages".into(), uid: None }]);
    }

    #[test]
    fn blank_sender_and_subject_get_readable_fallbacks() {
        let notices = plan("me@example.com", &[new_message(1, "  ", "")], Locale::En);
        assert_eq!(notices[0].body, "Unknown sender: (no subject)");
    }

    #[test]
    fn no_messages_means_no_notifications() {
        assert!(plan("me@example.com", &[], Locale::En).is_empty());
    }

    #[test]
    fn spanish_notices_translate_only_authored_text() {
        let notice = plan("cuenta", &[new_message(1, "", "")], Locale::Es419);
        assert_eq!(notice[0].body, "Remitente desconocido: (sin asunto)");
        let notice = plan("cuenta", &[new_message(1, "Alice", "Subject")], Locale::Es419);
        assert_eq!(notice[0].body, "Alice: Subject");
        let batch: Vec<_> = (1..=4).map(|i| new_message(i, "Alice", "Subject")).collect();
        assert_eq!(plan("cuenta", &batch, Locale::Es419)[0].body, "4 mensajes nuevos");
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
        store.save(&Settings { notifications_enabled: false }).unwrap();
        assert!(!store.load().unwrap().notifications_enabled);
        let raw = std::fs::read_to_string(dir.0.join("notifications.json")).unwrap();
        assert!(raw.contains("\"notificationsEnabled\""), "{raw}");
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
