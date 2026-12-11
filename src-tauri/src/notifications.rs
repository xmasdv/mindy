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
pub const MAX_NOTICE_PREVIEW: usize = 120;

/// A new INBOX message announced to the interface and the desktop.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct NewMessage {
    pub uid: u32,
    /// Sender display name, or the address when there is no name.
    pub from: String,
    /// Sender address (drives the avatar color); may be empty.
    pub email: String,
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
    /// The toast's circular icon.
    pub avatar: Avatar,
    /// Sender address, to look for a cached brand logo (empty for none).
    pub email: String,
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
/// (title = sender, then subject, then a short preview), or a single summary
/// above [`GROUP_AFTER`] (title = count, then the account, then the senders).
pub fn plan(account_label: &str, messages: &[NewMessage], locale: Locale, sound: bool) -> Vec<Notice> {
    if messages.is_empty() {
        return Vec::new();
    }
    if messages.len() > GROUP_AFTER {
        return vec![grouped(account_label, messages, locale, sound)];
    }
    messages
        .iter()
        .map(|m| {
            let from = m.from.trim();
            let subject = m.subject.trim();
            let mut body = if subject.is_empty() {
                match locale {
                    Locale::En => "(No subject)",
                    Locale::Es419 => "(Sin asunto)",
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
            let title = if from.is_empty() { m.email.trim() } else { from };
            let title = if title.is_empty() {
                match locale {
                    Locale::En => "Unknown sender",
                    Locale::Es419 => "Remitente desconocido",
                }
            } else {
                title
            };
            let avatar = Avatar::Single(badge_for(from, &m.email));
            Notice { uid: Some(m.uid), title: title.to_string(), body, sound, avatar, email: m.email.trim().to_string() }
        })
        .collect()
}

/// One summary for many messages: count, account, up to three distinct senders
/// and a cluster of their avatars.
fn grouped(account_label: &str, messages: &[NewMessage], locale: Locale, sound: bool) -> Notice {
    let mut senders: Vec<(String, &NewMessage)> = Vec::new();
    for m in messages {
        let key = (if m.email.trim().is_empty() { m.from.trim() } else { m.email.trim() }).to_lowercase();
        if !senders.iter().any(|(k, _)| *k == key) {
            senders.push((key, m));
        }
    }
    let names: Vec<&str> = senders
        .iter()
        .take(3)
        .map(|(_, m)| {
            let name = m.from.trim();
            if name.is_empty() { m.email.trim() } else { name }
        })
        .filter(|n| !n.is_empty())
        .collect();
    let mut who = names.join(", ");
    let more = senders.len().saturating_sub(3);
    if more > 0 {
        who.push_str(&match locale {
            Locale::En => format!(" and {more} more"),
            Locale::Es419 => format!(" y {more} más"),
        });
    }
    let badges: Vec<Badge> = senders.iter().take(3).map(|(_, m)| badge_for(m.from.trim(), &m.email)).collect();
    let title = match locale {
        Locale::En => format!("{} new emails", messages.len()),
        Locale::Es419 => format!("{} correos nuevos", messages.len()),
    };
    Notice {
        title,
        body: format!("{account_label}\n{who}"),
        uid: None,
        sound,
        avatar: if badges.len() == 1 { Avatar::Single(badges[0].clone()) } else { Avatar::Cluster(badges) },
        email: String::new(),
    }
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
    use tauri::Manager;
    use tauri_winrt_notification::{IconCrop, Sound, Toast};
    let (line1, line2) = split_body(&notice.body);
    let identifier = &app.config().identifier;
    let mut toast = Toast::new(identifier).title(&notice.title).text1(line1);
    if let Some(line2) = line2 {
        toast = toast.text2(line2);
    }
    // A cached raster brand logo (never fetched here) replaces the initials.
    let logo = matches!(notice.avatar, Avatar::Single(_))
        .then(|| app.try_state::<crate::brand_logos::BrandLogos>().and_then(|l| l.cached_toast_png(&notice.email)))
        .flatten();
    if let Some(png) = logo.or_else(|| cached_avatar(&avatar_dir(identifier), &notice.avatar)) {
        toast = toast.icon(&png, IconCrop::Circular, &notice.title);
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

    pub(super) struct TempDir(pub(super) PathBuf);

    impl TempDir {
        pub(super) fn new() -> Self {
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
        NewMessage { uid, from: from.into(), email: String::new(), subject: subject.into(), preview: String::new() }
    }

    fn with_preview(uid: u32, from: &str, subject: &str, preview: &str) -> NewMessage {
        NewMessage { preview: preview.into(), ..new_message(uid, from, subject) }
    }

    #[test]
    fn up_to_three_messages_get_one_notification_each() {
        let batch = vec![new_message(1, "Ana", "Lunch?"), new_message(2, "Bob", "Invoice")];
        let notices = plan("me@example.com", &batch, Locale::En, true);
        assert_eq!(notices.len(), 2);
        assert_eq!((notices[0].title.as_str(), notices[0].body.as_str(), notices[0].uid), ("Ana", "Lunch?", Some(1)));
        assert_eq!((notices[1].title.as_str(), notices[1].body.as_str(), notices[1].uid), ("Bob", "Invoice", Some(2)));
        assert!(notices.iter().all(|n| n.sound));
        assert_eq!(notices[0].avatar, Avatar::Single(badge_for("Ana", "")));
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
    fn a_long_preview_is_cut_to_one_hundred_twenty_characters() {
        let long = "á".repeat(250);
        let notices = plan("a", &[with_preview(1, "Ana", "Hi", &long)], Locale::En, true);
        let preview = notices[0].body.split('\n').nth(1).unwrap();
        assert_eq!(preview.chars().count(), 120);
        assert!(preview.ends_with('\u{2026}'));
        let exact = "b".repeat(120);
        let notices = plan("a", &[with_preview(1, "Ana", "Hi", &exact)], Locale::En, true);
        assert_eq!(notices[0].body.split('\n').nth(1).unwrap(), exact);
    }

    fn from_email(uid: u32, name: &str, email: &str) -> NewMessage {
        NewMessage { email: email.into(), ..new_message(uid, name, "Hi") }
    }

    #[test]
    fn more_than_three_messages_are_grouped_with_account_and_senders() {
        let batch = vec![
            from_email(1, "Grace Hopper", "grace@x.org"),
            from_email(2, "Grace Hopper", "GRACE@x.org"),
            from_email(3, "DV Distribuidora", "dv@x.org"),
            from_email(4, "", "gas@x.org"),
        ];
        let en = &plan("me@example.com", &batch, Locale::En, true)[0];
        assert_eq!(en.title, "4 new emails");
        assert_eq!(en.body, "me@example.com\nGrace Hopper, DV Distribuidora, gas@x.org");
        assert_eq!(en.uid, None);
        match &en.avatar {
            Avatar::Cluster(badges) => assert_eq!(badges.len(), 3),
            other => panic!("expected a cluster, got {other:?}"),
        }
        let es = &plan("me@example.com", &batch, Locale::Es419, true)[0];
        assert_eq!(es.title, "4 correos nuevos");
    }

    #[test]
    fn a_group_names_three_senders_then_counts_the_rest() {
        let batch: Vec<_> = (1..=6).map(|i| from_email(i, &format!("S{i}"), &format!("s{i}@x.org"))).collect();
        assert_eq!(plan("a@x.org", &batch, Locale::Es419, true)[0].body, "a@x.org\nS1, S2, S3 y 3 más");
        assert_eq!(plan("a@x.org", &batch, Locale::En, true)[0].body, "a@x.org\nS1, S2, S3 and 3 more");
    }

    #[test]
    fn a_group_from_one_sender_gets_a_single_avatar() {
        let batch: Vec<_> = (1..=4).map(|i| from_email(i, "Ana Ruiz", "ana@x.org")).collect();
        let notice = &plan("a@x.org", &batch, Locale::En, true)[0];
        assert_eq!(notice.body, "a@x.org\nAna Ruiz");
        assert_eq!(notice.avatar, Avatar::Single(badge_for("Ana Ruiz", "ana@x.org")));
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
        assert_eq!(notices[0].body, "(No subject)");
        let notices = plan("me@example.com", &[from_email(1, " ", "ana@x.org")], Locale::En, true);
        assert_eq!(notices[0].title, "ana@x.org");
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
        assert_eq!(notice[0].body, "(Sin asunto)");
        let notice = plan("cuenta", &[with_preview(1, "Alice", "Subject", "Hola")], Locale::Es419, true);
        assert_eq!(notice[0].title, "Alice");
        assert_eq!(notice[0].body, "Subject\nHola");
        let batch: Vec<_> = (1..=4).map(|i| new_message(i, "Alice", "Subject")).collect();
        assert_eq!(plan("cuenta", &batch, Locale::Es419, true)[0].title, "4 correos nuevos");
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
// ---------------------------------------------------------------------------
// Toast avatars
//
// The toast icon is a PNG drawn here without image dependencies: a filled
// circle in the sender's color with the initials in white, rasterized from a
// tiny built-in 5x7 bitmap font and anti-aliased by supersampling. A grouped
// toast gets up to three such circles clustered inside one grey circle.
// Colors and initials mirror `src/lib/avatar.ts` so the toast matches the list.
// ---------------------------------------------------------------------------

/// Same palette as `PALETTE` in `src/lib/avatar.ts`.
const PALETTE: [[u8; 3]; 12] = [
    [0x0a, 0x7f, 0x7d], [0x3b, 0x6f, 0xd4], [0x8a, 0x4f, 0xd0], [0xc2, 0x41, 0x7a],
    [0xc4, 0x57, 0x2b], [0xa1, 0x74, 0x0c], [0x4f, 0x8a, 0x1e], [0x1f, 0x8a, 0x5b],
    [0x2a, 0x7f, 0xa8], [0x6b, 0x5b, 0xd2], [0xb1, 0x3e, 0x3e], [0x5f, 0x6f, 0x7e],
];

/// Backdrop of the grouped avatar (the 03 mockup's grey).
const CLUSTER_BACKGROUND: [u8; 3] = [0x8a, 0x94, 0xa6];

/// Side of the generated avatar PNGs, in pixels (shown at 48 DIP, up to 250%).
pub const AVATAR_SIZE: u32 = 128;

/// Cached avatar files kept on disk; the oldest are removed beyond this.
pub const MAX_CACHED_AVATARS: usize = 200;

/// One sender's circle: initials (already uppercase, at most two) on a color.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Badge {
    pub initials: String,
    pub color: [u8; 3],
}

/// The icon of a toast.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Avatar {
    None,
    Single(Badge),
    /// Two or three senders clustered in one circle.
    Cluster(Vec<Badge>),
}

/// FNV-1a over UTF-16 code units, as `hashString` in `src/lib/avatar.ts`.
fn hash_utf16(value: &str) -> u32 {
    let mut h: u32 = 0x811c_9dc5;
    for unit in value.encode_utf16() {
        h ^= u32::from(unit);
        h = h.wrapping_mul(0x0100_0193);
    }
    h
}

/// The avatar color for an address (trimmed, case-insensitive), as `avatarColor`.
pub fn avatar_color(email: &str) -> [u8; 3] {
    PALETTE[hash_utf16(&email.trim().to_lowercase()) as usize % PALETTE.len()]
}

/// One or two uppercase letters: first and last word of the name, else of the
/// address' local part; `?` when nothing usable. Mirrors `initials` in the UI.
pub fn initials(name: &str, email: &str) -> String {
    let cleaned: String = name.chars().map(|c| if "\"<>()".contains(c) { ' ' } else { c }).collect();
    let source = if cleaned.trim().is_empty() {
        let local = email.split('@').next().unwrap_or("");
        local.chars().map(|c| if "._+-".contains(c) { ' ' } else { c }).collect()
    } else {
        cleaned
    };
    let letters: Vec<char> =
        source.split_whitespace().filter_map(|w| w.chars().find(|c| c.is_alphanumeric())).collect();
    match letters.as_slice() {
        [] => "?".to_string(),
        [one] => one.to_uppercase().collect(),
        [first, .., last] => first.to_uppercase().chain(last.to_uppercase()).collect(),
    }
}

/// The badge for a sender: the colour comes from the address (the name when
/// there is none), the letters from the display name.
pub fn badge_for(name: &str, email: &str) -> Badge {
    let key = if email.trim().is_empty() { name } else { email };
    let name = if name.trim().eq_ignore_ascii_case(email.trim()) { "" } else { name };
    Badge { initials: initials(name, key), color: avatar_color(key) }
}

/// 5x7 glyphs, one byte per row, bit 4 = leftmost column.
fn glyph(c: char) -> [u8; 7] {
    let base = match c {
        'À'..='Å' => 'A',
        'È'..='Ë' => 'E',
        'Ì'..='Ï' => 'I',
        'Ò'..='Ö' | 'Ø' => 'O',
        'Ù'..='Ü' => 'U',
        'Ç' => 'C',
        'Ñ' => 'N',
        'Ý' => 'Y',
        other => other,
    };
    match base {
        'A' => [0x0e, 0x11, 0x11, 0x1f, 0x11, 0x11, 0x11],
        'B' => [0x1e, 0x11, 0x11, 0x1e, 0x11, 0x11, 0x1e],
        'C' => [0x0e, 0x11, 0x10, 0x10, 0x10, 0x11, 0x0e],
        'D' => [0x1e, 0x11, 0x11, 0x11, 0x11, 0x11, 0x1e],
        'E' => [0x1f, 0x10, 0x10, 0x1e, 0x10, 0x10, 0x1f],
        'F' => [0x1f, 0x10, 0x10, 0x1e, 0x10, 0x10, 0x10],
        'G' => [0x0e, 0x11, 0x10, 0x17, 0x11, 0x11, 0x0f],
        'H' => [0x11, 0x11, 0x11, 0x1f, 0x11, 0x11, 0x11],
        'I' => [0x0e, 0x04, 0x04, 0x04, 0x04, 0x04, 0x0e],
        'J' => [0x07, 0x02, 0x02, 0x02, 0x02, 0x12, 0x0c],
        'K' => [0x11, 0x12, 0x14, 0x18, 0x14, 0x12, 0x11],
        'L' => [0x10, 0x10, 0x10, 0x10, 0x10, 0x10, 0x1f],
        'M' => [0x11, 0x1b, 0x15, 0x15, 0x11, 0x11, 0x11],
        'N' => [0x11, 0x19, 0x15, 0x13, 0x11, 0x11, 0x11],
        'O' => [0x0e, 0x11, 0x11, 0x11, 0x11, 0x11, 0x0e],
        'P' => [0x1e, 0x11, 0x11, 0x1e, 0x10, 0x10, 0x10],
        'Q' => [0x0e, 0x11, 0x11, 0x11, 0x15, 0x12, 0x0d],
        'R' => [0x1e, 0x11, 0x11, 0x1e, 0x14, 0x12, 0x11],
        'S' => [0x0f, 0x10, 0x10, 0x0e, 0x01, 0x01, 0x1e],
        'T' => [0x1f, 0x04, 0x04, 0x04, 0x04, 0x04, 0x04],
        'U' => [0x11, 0x11, 0x11, 0x11, 0x11, 0x11, 0x0e],
        'V' => [0x11, 0x11, 0x11, 0x11, 0x11, 0x0a, 0x04],
        'W' => [0x11, 0x11, 0x11, 0x15, 0x15, 0x1b, 0x11],
        'X' => [0x11, 0x11, 0x0a, 0x04, 0x0a, 0x11, 0x11],
        'Y' => [0x11, 0x11, 0x0a, 0x04, 0x04, 0x04, 0x04],
        'Z' => [0x1f, 0x01, 0x02, 0x04, 0x08, 0x10, 0x1f],
        '0' => [0x0e, 0x11, 0x13, 0x15, 0x19, 0x11, 0x0e],
        '1' => [0x04, 0x0c, 0x04, 0x04, 0x04, 0x04, 0x0e],
        '2' => [0x0e, 0x11, 0x01, 0x02, 0x04, 0x08, 0x1f],
        '3' => [0x1e, 0x01, 0x01, 0x0e, 0x01, 0x01, 0x1e],
        '4' => [0x02, 0x06, 0x0a, 0x12, 0x1f, 0x02, 0x02],
        '5' => [0x1f, 0x10, 0x1e, 0x01, 0x01, 0x11, 0x0e],
        '6' => [0x06, 0x08, 0x10, 0x1e, 0x11, 0x11, 0x0e],
        '7' => [0x1f, 0x01, 0x02, 0x04, 0x08, 0x08, 0x08],
        '8' => [0x0e, 0x11, 0x11, 0x0e, 0x11, 0x11, 0x0e],
        '9' => [0x0e, 0x11, 0x11, 0x0f, 0x01, 0x02, 0x0c],
        _ => [0x0e, 0x11, 0x01, 0x02, 0x04, 0x00, 0x04],
    }
}

/// A circle in the 48x48 design space, with its initials.
struct Disc<'a> {
    cx: f32,
    cy: f32,
    r: f32,
    color: [u8; 3],
    /// Outline drawn around the disc, in the backdrop color (0 = none).
    ring: f32,
    ring_color: [u8; 3],
    initials: Option<&'a str>,
    /// Height of the text in design units.
    text_height: f32,
}

impl Disc<'_> {
    /// The color at a design-space point, if this disc (or its ring) covers it.
    fn sample(&self, x: f32, y: f32) -> Option<[u8; 3]> {
        let d2 = (x - self.cx).powi(2) + (y - self.cy).powi(2);
        if d2 > (self.r + self.ring).powi(2) {
            return None;
        }
        if d2 > self.r * self.r {
            return Some(self.ring_color);
        }
        if let Some(text) = self.initials {
            if self.text_covers(text, x, y) {
                return Some([255, 255, 255]);
            }
        }
        Some(self.color)
    }

    fn text_covers(&self, text: &str, x: f32, y: f32) -> bool {
        let chars: Vec<char> = text.chars().collect();
        let cell = self.text_height / 7.0;
        let columns = (chars.len() * 6 - 1) as f32;
        let gx = (x - (self.cx - columns * cell / 2.0)) / cell;
        let gy = (y - (self.cy - self.text_height / 2.0)) / cell;
        if gx < 0.0 || gy < 0.0 || gy >= 7.0 || gx >= columns {
            return false;
        }
        let (col, row) = (gx as usize, gy as usize);
        if col % 6 == 5 {
            return false;
        }
        chars
            .get(col / 6)
            .map(|c| (glyph(*c)[row] >> (4 - col % 6)) & 1 == 1)
            .unwrap_or(false)
    }
}

fn single(b: &Badge) -> Disc<'_> {
    Disc {
        cx: 24.0, cy: 24.0, r: 24.0, color: b.color, ring: 0.0, ring_color: b.color,
        initials: Some(&b.initials), text_height: 19.0,
    }
}

/// Renders the avatar as a square RGBA8 image of `size` pixels (4x4 samples per
/// pixel; the edge pixels get partial alpha). Empty for [`Avatar::None`].
fn rasterize(avatar: &Avatar, size: u32) -> Vec<u8> {
    let mut shapes: Vec<Disc> = Vec::new();
    match avatar {
        Avatar::None => return Vec::new(),
        Avatar::Single(badge) => shapes.push(single(badge)),
        Avatar::Cluster(badges) if badges.len() < 2 => {
            if let Some(badge) = badges.first() {
                shapes.push(single(badge));
            }
        }
        Avatar::Cluster(badges) => {
            shapes.push(Disc {
                cx: 24.0, cy: 24.0, r: 24.0, color: CLUSTER_BACKGROUND, ring: 0.0,
                ring_color: CLUSTER_BACKGROUND, initials: None, text_height: 0.0,
            });
            let spots: &[(f32, f32)] = if badges.len() == 2 {
                &[(15.5, 24.0), (32.5, 24.0)]
            } else {
                &[(17.0, 19.0), (31.0, 19.0), (24.0, 31.0)]
            };
            for (badge, (cx, cy)) in badges.iter().zip(spots) {
                shapes.push(Disc {
                    cx: *cx, cy: *cy, r: 10.5, color: badge.color, ring: 1.5,
                    ring_color: CLUSTER_BACKGROUND, initials: Some(&badge.initials), text_height: 7.0,
                });
            }
        }
    }
    const SUB: u32 = 4;
    let scale = 48.0 / (size * SUB) as f32;
    let mut out = Vec::with_capacity((size * size * 4) as usize);
    for py in 0..size {
        for px in 0..size {
            let (mut sum, mut covered) = ([0u32; 3], 0u32);
            for sy in 0..SUB {
                for sx in 0..SUB {
                    let x = ((px * SUB + sx) as f32 + 0.5) * scale;
                    let y = ((py * SUB + sy) as f32 + 0.5) * scale;
                    if let Some(c) = shapes.iter().rev().find_map(|s| s.sample(x, y)) {
                        covered += 1;
                        for i in 0..3 {
                            sum[i] += u32::from(c[i]);
                        }
                    }
                }
            }
            if covered == 0 {
                out.extend_from_slice(&[0, 0, 0, 0]);
            } else {
                let alpha = (covered * 255 + SUB * SUB / 2) / (SUB * SUB);
                out.extend_from_slice(&[
                    (sum[0] / covered) as u8, (sum[1] / covered) as u8, (sum[2] / covered) as u8, alpha as u8,
                ]);
            }
        }
    }
    out
}

fn crc32(bytes: &[u8]) -> u32 {
    let mut crc = 0xffff_ffffu32;
    for b in bytes {
        crc ^= u32::from(*b);
        for _ in 0..8 {
            crc = if crc & 1 == 1 { (crc >> 1) ^ 0xedb8_8320 } else { crc >> 1 };
        }
    }
    !crc
}

fn png_chunk(out: &mut Vec<u8>, kind: &[u8; 4], data: &[u8]) {
    out.extend_from_slice(&(data.len() as u32).to_be_bytes());
    let mut body = kind.to_vec();
    body.extend_from_slice(data);
    out.extend_from_slice(&body);
    out.extend_from_slice(&crc32(&body).to_be_bytes());
}

/// Encodes RGBA8 pixels as a PNG, using uncompressed ("stored") deflate blocks:
/// a few tens of KB per avatar, and no compression dependency.
fn encode_png(rgba: &[u8], size: u32) -> Vec<u8> {
    let stride = size as usize * 4;
    let mut raw = Vec::with_capacity(rgba.len() + size as usize);
    for row in rgba.chunks(stride) {
        raw.push(0); // filter: none
        raw.extend_from_slice(row);
    }
    let mut z = vec![0x78, 0x01];
    let blocks: Vec<&[u8]> = raw.chunks(65_535).collect();
    for (i, block) in blocks.iter().enumerate() {
        z.push(u8::from(i + 1 == blocks.len()));
        z.extend_from_slice(&(block.len() as u16).to_le_bytes());
        z.extend_from_slice(&(!(block.len() as u16)).to_le_bytes());
        z.extend_from_slice(block);
    }
    let (mut a, mut b) = (1u32, 0u32);
    for byte in &raw {
        a = (a + u32::from(*byte)) % 65_521;
        b = (b + a) % 65_521;
    }
    z.extend_from_slice(&((b << 16) | a).to_be_bytes());

    let mut header = Vec::new();
    header.extend_from_slice(&size.to_be_bytes());
    header.extend_from_slice(&size.to_be_bytes());
    header.extend_from_slice(&[8, 6, 0, 0, 0]); // 8 bit, RGBA
    let mut png = vec![0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a];
    png_chunk(&mut png, b"IHDR", &header);
    png_chunk(&mut png, b"IDAT", &z);
    png_chunk(&mut png, b"IEND", &[]);
    png
}

/// The avatar as PNG bytes of `size` x `size` pixels; `None` for no avatar.
pub fn avatar_png(avatar: &Avatar, size: u32) -> Option<Vec<u8>> {
    let pixels = rasterize(avatar, size);
    (!pixels.is_empty()).then(|| encode_png(&pixels, size))
}

/// The cache file name: a stable hash of what is drawn.
fn cache_name(avatar: &Avatar) -> Option<String> {
    let badges: Vec<&Badge> = match avatar {
        Avatar::None => return None,
        Avatar::Single(b) => vec![b],
        Avatar::Cluster(bs) => bs.iter().collect(),
    };
    let mut key = format!("v1|{}|{}", matches!(avatar, Avatar::Cluster(_)), AVATAR_SIZE);
    for b in badges {
        key.push_str(&format!("|{}:{:02x}{:02x}{:02x}", b.initials, b.color[0], b.color[1], b.color[2]));
    }
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for byte in key.bytes() {
        h ^= u64::from(byte);
        h = h.wrapping_mul(0x0000_0100_0000_01b3);
    }
    Some(format!("{h:016x}.png"))
}

/// Removes the oldest `.png` files in `dir` beyond `keep`.
pub fn prune_avatars(dir: &Path, keep: usize) {
    let Ok(entries) = std::fs::read_dir(dir) else { return };
    let mut files: Vec<(std::time::SystemTime, PathBuf)> = entries
        .filter_map(|e| e.ok())
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|x| x == "png"))
        .map(|p| (std::fs::metadata(&p).and_then(|m| m.modified()).unwrap_or(std::time::UNIX_EPOCH), p))
        .collect();
    if files.len() <= keep {
        return;
    }
    files.sort();
    let excess = files.len() - keep;
    for (_, path) in files.into_iter().take(excess) {
        let _ = std::fs::remove_file(path);
    }
}

/// Writes the avatar PNG into `dir` unless cached, prunes the cache and returns
/// the file path (`None` for no avatar or when it cannot be written).
#[cfg_attr(not(windows), allow(dead_code))]
pub fn cached_avatar(dir: &Path, avatar: &Avatar) -> Option<PathBuf> {
    let path = dir.join(cache_name(avatar)?);
    if !path.exists() {
        let png = avatar_png(avatar, AVATAR_SIZE)?;
        std::fs::create_dir_all(dir).ok()?;
        crate::store::write_atomic(&path, &png).ok()?;
        prune_avatars(dir, MAX_CACHED_AVATARS);
    }
    Some(path)
}

/// `%LOCALAPPDATA%\<identifier>\avatars` (the system temp folder without it).
#[cfg_attr(not(windows), allow(dead_code))]
fn avatar_dir(identifier: &str) -> PathBuf {
    let base = std::env::var_os("LOCALAPPDATA").map(PathBuf::from).unwrap_or_else(std::env::temp_dir);
    base.join(identifier).join("avatars")
}

#[cfg(test)]
mod avatar_tests {
    use super::tests::TempDir;
    use super::*;

    #[test]
    fn avatar_colors_are_deterministic_and_mirror_the_interface() {
        assert_eq!(avatar_color("ana@x.org"), avatar_color("  ANA@x.org "));
        assert!(PALETTE.contains(&avatar_color("someone@else.org")));
        // FNV-1a of "a" is 0xe40c292c; 0xe40c292c % 12 = 4 (src/lib/avatar.ts).
        assert_eq!(hash_utf16("a"), 0xe40c_292c);
        assert_eq!(avatar_color("a"), PALETTE[4]);
    }

    #[test]
    fn initials_follow_the_interface_rules() {
        assert_eq!(initials("Grace Brewster Hopper", "g@x.org"), "GH");
        assert_eq!(initials("ana", "a@x.org"), "A");
        assert_eq!(initials("  ", "maria.lopez@x.org"), "ML");
        assert_eq!(initials("\"Óscar\"", "o@x.org"), "Ó");
        assert_eq!(initials("", ""), "?");
        assert_eq!(badge_for("ana@x.org", "ana@x.org").initials, "A");
    }

    fn png_size(png: &[u8]) -> (u32, u32) {
        (u32::from_be_bytes(png[16..20].try_into().unwrap()), u32::from_be_bytes(png[20..24].try_into().unwrap()))
    }

    #[test]
    fn a_single_avatar_is_a_valid_png_of_the_requested_size() {
        let avatar = Avatar::Single(badge_for("Ana Ruiz", "ana@x.org"));
        let png = avatar_png(&avatar, 64).unwrap();
        assert_eq!(&png[..8], &[0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a]);
        assert_eq!(&png[12..16], b"IHDR");
        assert_eq!(png_size(&png), (64, 64));
        assert_eq!(&png[png.len() - 8..png.len() - 4], b"IEND");
        assert_eq!(&png[png.len() - 12..png.len() - 8], &[0, 0, 0, 0]);
        assert_eq!(png_size(&avatar_png(&avatar, 96).unwrap()), (96, 96));
        assert!(avatar_png(&Avatar::None, 64).is_none());
    }

    #[test]
    fn the_rendered_circle_is_colored_inside_and_transparent_in_the_corners() {
        let badge = badge_for("Ana Ruiz", "ana@x.org");
        let pixels = rasterize(&Avatar::Single(badge.clone()), 48);
        assert_eq!(pixels.len(), 48 * 48 * 4);
        assert_eq!(pixels[3], 0, "corner is transparent");
        // Left edge of the circle at mid height: solid and in the sender's color.
        let mid = (24 * 48 + 3) * 4;
        assert_eq!(&pixels[mid..mid + 4], &[badge.color[0], badge.color[1], badge.color[2], 255]);
        // Some pixel is the white of the initials.
        assert!(pixels.chunks(4).any(|p| p == [255, 255, 255, 255]));
    }

    #[test]
    fn a_cluster_draws_a_grey_backdrop_with_the_senders_circles() {
        let badges = vec![badge_for("A B", "a@x.org"), badge_for("C D", "c@x.org"), badge_for("E F", "e@x.org")];
        let png = avatar_png(&Avatar::Cluster(badges.clone()), 96).unwrap();
        assert_eq!(png_size(&png), (96, 96));
        let pixels = rasterize(&Avatar::Cluster(badges.clone()), 96);
        let at = |x: usize, y: usize| &pixels[(y * 96 + x) * 4..(y * 96 + x) * 4 + 4];
        assert_eq!(at(2, 48)[..3].to_vec(), CLUSTER_BACKGROUND.to_vec());
        // The first circle's centre (17,19 of 48) is not covered by its initials' gap row.
        assert!(badges.iter().any(|b| (0..96).any(|x| at(x, 38)[..3] == b.color[..])));
    }

    #[test]
    fn avatars_are_cached_by_content_and_pruned_to_the_newest() {
        let dir = TempDir::new();
        let avatars = dir.0.join("avatars");
        let one = Avatar::Single(badge_for("Ana Ruiz", "ana@x.org"));
        let path = cached_avatar(&avatars, &one).unwrap();
        assert_eq!(cached_avatar(&avatars, &one).unwrap(), path);
        assert_eq!(&std::fs::read(&path).unwrap()[..4], &[0x89, b'P', b'N', b'G']);
        assert_ne!(cached_avatar(&avatars, &Avatar::Single(badge_for("Bob Z", "bob@x.org"))).unwrap(), path);
        assert!(cached_avatar(&avatars, &Avatar::None).is_none());

        let old = std::time::SystemTime::UNIX_EPOCH;
        for i in 0..5u64 {
            let p = avatars.join(format!("old{i}.png"));
            std::fs::write(&p, b"x").unwrap();
            let file = std::fs::OpenOptions::new().write(true).open(&p).unwrap();
            file.set_modified(old + std::time::Duration::from_secs(i + 1)).unwrap();
        }
        std::fs::write(avatars.join("keep.txt"), b"x").unwrap();
        prune_avatars(&avatars, 3);
        let mut left: Vec<String> = std::fs::read_dir(&avatars)
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
            .filter(|n| n.ends_with(".png"))
            .collect();
        left.sort();
        assert_eq!(left.len(), 3);
        for gone in ["old0.png", "old1.png", "old2.png", "old3.png"] {
            assert!(!left.contains(&gone.to_string()), "{gone} is the oldest and is removed");
        }
        assert!(left.contains(&"old4.png".to_string()));
        assert!(avatars.join("keep.txt").exists());
        assert!(path.exists(), "the newest files survive");
    }
}
