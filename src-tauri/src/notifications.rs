//! Notification text and the notification setting. On Windows the toast is
//! built and shown through WinRT; other platforms use `tauri-plugin-notification`.
//!
//! The only thing stored on disk is the on/off switch, in
//! `notifications.json` in the app config directory.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};

use serde::{Deserialize, Serialize};

use crate::error::{AppError, AppResult};
use crate::language::Locale;
use crate::logging::{Stage, log_error, log_note};
pub use crate::message_ref::MessageRef;
use crate::trusted::SenderCheck;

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
    /// UIDVALIDITY the INBOX selection that produced this message reported
    /// (`None` when the server gave none). Never sent to the interface.
    #[serde(skip)]
    pub uid_validity: Option<u32>,
    /// What the receiving server vouched for about the sender (`dmarc=pass`
    /// for the From domain); gates the brand logo on the toast. Never sent to
    /// the interface.
    #[serde(skip)]
    pub check: SenderCheck,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Notice {
    pub title: String,
    pub body: String,
    /// The message a click opens; `None` (a grouped notice) opens the Inbox.
    pub uid: Option<u32>,
    /// The folder generation `uid` was read under, as captured when it was fetched.
    pub uid_validity: Option<u32>,
    /// Whether the toast plays the default Windows notification sound.
    pub sound: bool,
    /// The toast's circular icon.
    pub avatar: Avatar,
    /// Secondary line under the message text (a single message: the account's address).
    pub attribution: Option<String>,
    /// Labels of the Reply / Flag / Delete buttons; `None` (a grouped notice) has no buttons.
    pub labels: Option<ActionLabels>,
    /// The sender check of the message (verified senders only get a cached brand logo).
    pub check: SenderCheck,
}

/// Button labels of a single-message toast.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ActionLabels {
    pub reply: &'static str,
    pub flag: &'static str,
    pub delete: &'static str,
}

pub fn action_labels(locale: Locale) -> ActionLabels {
    match locale {
        Locale::En => ActionLabels {
            reply: "Reply",
            flag: "Flag",
            delete: "Delete",
        },
        Locale::Es419 => ActionLabels {
            reply: "Responder",
            flag: "Destacar",
            delete: "Eliminar",
        },
    }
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
pub fn plan(
    account_label: &str,
    messages: &[NewMessage],
    locale: Locale,
    sound: bool,
) -> Vec<Notice> {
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
            let title = if from.is_empty() {
                m.email.trim()
            } else {
                from
            };
            let title = if title.is_empty() {
                match locale {
                    Locale::En => "Unknown sender",
                    Locale::Es419 => "Remitente desconocido",
                }
            } else {
                title
            };
            let avatar = Avatar::Single(badge_for(from, &m.email));
            let attribution = Some(account_label.trim().to_string()).filter(|a| !a.is_empty());
            Notice {
                uid: Some(m.uid),
                uid_validity: m.uid_validity,
                title: title.to_string(),
                body,
                sound,
                avatar,
                attribution,
                labels: Some(action_labels(locale)),
                check: m.check.clone(),
            }
        })
        .collect()
}

/// One summary for many messages: count, account, up to three distinct senders
/// and a cluster of their avatars.
fn grouped(account_label: &str, messages: &[NewMessage], locale: Locale, sound: bool) -> Notice {
    let mut senders: Vec<(String, &NewMessage)> = Vec::new();
    for m in messages {
        let key = (if m.email.trim().is_empty() {
            m.from.trim()
        } else {
            m.email.trim()
        })
        .to_lowercase();
        if !senders.iter().any(|(k, _)| *k == key) {
            senders.push((key, m));
        }
    }
    let names: Vec<&str> = senders
        .iter()
        .take(3)
        .map(|(_, m)| {
            let name = m.from.trim();
            if name.is_empty() {
                m.email.trim()
            } else {
                name
            }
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
    let badges: Vec<Badge> = senders
        .iter()
        .take(3)
        .map(|(_, m)| badge_for(m.from.trim(), &m.email))
        .collect();
    let title = match locale {
        Locale::En => format!("{} new emails", messages.len()),
        Locale::Es419 => format!("{} correos nuevos", messages.len()),
    };
    Notice {
        title,
        body: format!("{account_label}\n{who}"),
        uid: None,
        uid_validity: None,
        sound,
        avatar: if badges.len() == 1 {
            Avatar::Single(badges[0].clone())
        } else {
            Avatar::Cluster(badges)
        },
        attribution: None,
        labels: None,
        check: SenderCheck::unverified(false),
    }
}

/// Shows a notice as a native toast (on Windows: bottom right, kept in the
/// Action Center). `id` lets a click find its message. Without sound the toast
/// is silent.
///
/// On Windows the toast is built as XML and shown synchronously through WinRT
/// (so a failure is returned; the notification plugin drops every error). A
/// single-message toast carries Reply / Flag / Delete buttons when `target`
/// names the message.
#[cfg(windows)]
pub fn show(
    app: &tauri::AppHandle,
    id: i32,
    notice: &Notice,
    target: Option<&ToastTarget>,
) -> Result<(), String> {
    use windows::Data::Xml::Dom::XmlDocument;
    use windows::Foundation::TypedEventHandler;
    use windows::UI::Notifications::{ToastNotification, ToastNotificationManager};
    use windows::core::{HSTRING, IInspectable};

    use tauri::Manager;
    let identifier = app.config().identifier.clone();
    // Toasts follow the Windows (system) theme: the header symbol and the button icons match it.
    let light_theme = windows_uses_light_theme();
    refresh_app_id(&identifier, light_theme);
    // A cached raster brand logo (never fetched here) replaces the initials.
    let logo = matches!(notice.avatar, Avatar::Single(_))
        .then(|| {
            app.try_state::<crate::brand_logos::BrandLogos>()
                .and_then(|l| l.cached_toast_png(&notice.check))
        })
        .flatten();
    let assets = ToastAssets {
        avatar_uri: logo
            .or_else(|| cached_avatar(&avatar_dir(&identifier), &notice.avatar))
            .map(|p| file_uri(&p)),
        icon_uris: target
            .filter(|_| notice.labels.is_some())
            .and_then(|_| toast_icons_dir(std::env::var_os("LOCALAPPDATA"), &identifier))
            .and_then(|dir| ensure_button_icons(&dir, light_theme))
            .map(|paths| {
                [
                    file_uri(&paths[0]),
                    file_uri(&paths[1]),
                    file_uri(&paths[2]),
                ]
            }),
    };
    let xml = toast_xml(notice, target, &assets);
    let doc = XmlDocument::new().map_err(|e| e.to_string())?;
    doc.LoadXml(&HSTRING::from(xml))
        .map_err(|e| e.to_string())?;
    let toast = ToastNotification::CreateToastNotification(&doc).map_err(|e| e.to_string())?;
    let handle = app.clone();
    // The activation handler owns the target this toast was issued for.
    let issued = target.cloned();
    let handler = TypedEventHandler::<ToastNotification, IInspectable>::new(move |_, insp| {
        activated(
            &handle,
            id,
            activated_arguments(&insp).as_deref(),
            issued.as_ref(),
        );
        Ok(())
    });
    toast.Activated(&handler).map_err(|e| e.to_string())?;
    let notifier = ToastNotificationManager::CreateToastNotifierWithId(&HSTRING::from(identifier))
        .map_err(|e| e.to_string())?;
    notifier.Show(&toast).map_err(|e| e.to_string())
}

/// The `arguments` of the clicked toast or button; `None` when empty.
#[cfg(windows)]
fn activated_arguments(insp: &Option<windows::core::IInspectable>) -> Option<String> {
    use windows::core::Interface;
    let args = insp
        .as_ref()?
        .cast::<windows::UI::Notifications::ToastActivatedEventArgs>()
        .ok()?;
    let text = args.Arguments().ok()?.to_string();
    (!text.is_empty()).then_some(text)
}

/// Shows a desktop notification through `tauri-plugin-notification` on
/// non-Windows platforms.
#[cfg(not(windows))]
pub fn show(
    app: &tauri::AppHandle,
    id: i32,
    notice: &Notice,
    _target: Option<&ToastTarget>,
) -> Result<(), String> {
    use tauri_plugin_notification::NotificationExt;
    let mut toast = app
        .notification()
        .builder()
        .id(id)
        .title(notice.title.clone())
        .body(notice.body.clone());
    if notice.sound {
        toast = toast.sound("default");
    }
    toast.show().map_err(|e| e.to_string())
}

/// Splits a notice body into the toast's first line and an optional second line.
fn split_body(body: &str) -> (&str, Option<&str>) {
    match body.split_once('\n') {
        Some((first, rest)) if !rest.trim().is_empty() => (first, Some(rest)),
        Some((first, _)) => (first, None),
        None => (body, None),
    }
}

/// Shows a notice and records a failure in the diagnostics log (account id
/// only, never the notification text).
pub fn show_logged(
    app: &tauri::AppHandle,
    account_id: &str,
    id: i32,
    notice: &Notice,
) -> Result<(), String> {
    let target = target_for(account_id, notice);
    let result = show(app, id, notice, target.as_ref());
    if result.is_err() {
        log_note(
            account_id,
            Stage::Notification,
            "the toast could not be shown",
        );
    }
    result
}

/// The message a single-message toast is issued for, with the UIDVALIDITY
/// captured when it was fetched (used verbatim). `None` for a grouped or plain
/// notice, and for a message whose folder generation the server did not
/// report: such a toast has no buttons rather than unbound ones.
pub fn target_for(account_id: &str, notice: &Notice) -> Option<ToastTarget> {
    let uid = notice.uid?;
    notice.labels.as_ref()?;
    Some(ToastTarget {
        account_id: account_id.to_string(),
        folder: "INBOX".into(),
        uid,
        uid_validity: notice.uid_validity?,
    })
}

#[cfg(windows)]
/// The Windows theme the AppUserModelID icon was last registered for.
static REGISTERED_THEME: std::sync::Mutex<Option<bool>> = std::sync::Mutex::new(None);

/// Registers Mindy's AppUserModelID (the bundle identifier) for the current
/// user so Windows attributes toasts to "Mindy", draws the brand symbol for the
/// current Windows theme in their header, and keeps them in the Action Center
/// even without a Start-menu shortcut carrying the ID.
#[cfg(windows)]
pub fn register_app_id(identifier: &str) {
    register_app_id_for(identifier, windows_uses_light_theme());
}

#[cfg(windows)]
/// Registers again when the Windows theme changed since the last registration,
/// so the header symbol keeps its contrast (called before each toast).
fn refresh_app_id(identifier: &str, light_theme: bool) {
    let registered = *REGISTERED_THEME.lock().unwrap_or_else(|e| e.into_inner());
    if needs_registration(registered, light_theme) {
        register_app_id_for(identifier, light_theme);
    }
}

#[cfg(windows)]
fn register_app_id_for(identifier: &str, light_theme: bool) {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    let key = format!("HKCU\\Software\\Classes\\AppUserModelId\\{identifier}");
    let icon = toast_icons_dir(std::env::var_os("LOCALAPPDATA"), identifier)
        .and_then(|dir| ensure_app_icon(&dir, light_theme));
    for (name, value) in app_id_values(icon.as_deref()) {
        let result = std::process::Command::new("reg")
            .args(["add", &key, "/v", name, "/t", "REG_SZ", "/d", &value, "/f"])
            .creation_flags(CREATE_NO_WINDOW)
            .output();
        if !result.is_ok_and(|o| o.status.success()) {
            log_note(
                "-",
                Stage::Notification,
                "could not register the notification app id",
            );
            return;
        }
    }
    *REGISTERED_THEME.lock().unwrap_or_else(|e| e.into_inner()) = Some(light_theme);
}

/// AppUserModelID registration is Windows-specific; no-op elsewhere.
#[cfg(not(windows))]
pub fn register_app_id(_identifier: &str) {}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Settings {
    pub notifications_enabled: bool,
    /// Play the default notification sound with each toast.
    pub sound_enabled: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            notifications_enabled: true,
            sound_enabled: true,
        }
    }
}

pub struct SettingsStore {
    path: PathBuf,
}

impl SettingsStore {
    pub fn new(dir: &Path) -> Self {
        Self {
            path: dir.join(FILE_NAME),
        }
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
        let json =
            serde_json::to_vec_pretty(settings).map_err(|e| AppError::Storage(e.to_string()))?;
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
            log_error("-", Stage::Notification, &e);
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
        self.store.save(&Settings {
            notifications_enabled: enabled,
            sound_enabled: self.sound(),
        })?;
        self.enabled.store(enabled, Ordering::Relaxed);
        Ok(())
    }

    pub fn sound(&self) -> bool {
        self.sound.load(Ordering::Relaxed)
    }

    /// Saves first; the live value only changes once the file is written.
    pub fn set_sound(&self, sound: bool) -> AppResult<()> {
        self.store.save(&Settings {
            notifications_enabled: self.enabled(),
            sound_enabled: sound,
        })?;
        self.sound.store(sound, Ordering::Relaxed);
        Ok(())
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
    [0x0a, 0x7f, 0x7d],
    [0x3b, 0x6f, 0xd4],
    [0x8a, 0x4f, 0xd0],
    [0xc2, 0x41, 0x7a],
    [0xc4, 0x57, 0x2b],
    [0xa1, 0x74, 0x0c],
    [0x4f, 0x8a, 0x1e],
    [0x1f, 0x8a, 0x5b],
    [0x2a, 0x7f, 0xa8],
    [0x6b, 0x5b, 0xd2],
    [0xb1, 0x3e, 0x3e],
    [0x5f, 0x6f, 0x7e],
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
    let cleaned: String = name
        .chars()
        .map(|c| if "\"<>()".contains(c) { ' ' } else { c })
        .collect();
    let source = if cleaned.trim().is_empty() {
        let local = email.split('@').next().unwrap_or("");
        local
            .chars()
            .map(|c| if "._+-".contains(c) { ' ' } else { c })
            .collect()
    } else {
        cleaned
    };
    let letters: Vec<char> = source
        .split_whitespace()
        .filter_map(|w| w.chars().find(|c| c.is_alphanumeric()))
        .collect();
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
    let name = if name.trim().eq_ignore_ascii_case(email.trim()) {
        ""
    } else {
        name
    };
    Badge {
        initials: initials(name, key),
        color: avatar_color(key),
    }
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
        '+' => [0x00, 0x04, 0x04, 0x1f, 0x04, 0x04, 0x00],
        _ => [0x0e, 0x11, 0x01, 0x02, 0x04, 0x00, 0x04],
    }
}

/// A circle in the 48x48 design space, with its initials.
pub(crate) struct Disc<'a> {
    pub(crate) cx: f32,
    pub(crate) cy: f32,
    pub(crate) r: f32,
    pub(crate) color: [u8; 3],
    /// Outline drawn around the disc, in the backdrop color (0 = none).
    pub(crate) ring: f32,
    pub(crate) ring_color: [u8; 3],
    pub(crate) initials: Option<&'a str>,
    /// Height of the text in design units.
    pub(crate) text_height: f32,
    /// Draws every glyph twice (half a cell apart) for heavier strokes.
    pub(crate) bold: bool,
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
        if let Some(text) = self.initials
            && self.text_covers(text, x, y)
        {
            return Some([255, 255, 255]);
        }
        Some(self.color)
    }

    fn text_covers(&self, text: &str, x: f32, y: f32) -> bool {
        if self.glyph_hit(text, x, y) {
            return true;
        }
        self.bold && self.glyph_hit(text, x - self.text_height / 14.0, y)
    }

    fn glyph_hit(&self, text: &str, x: f32, y: f32) -> bool {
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
        cx: 24.0,
        cy: 24.0,
        r: 24.0,
        color: b.color,
        ring: 0.0,
        ring_color: b.color,
        initials: Some(&b.initials),
        text_height: 19.0,
        bold: false,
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
                cx: 24.0,
                cy: 24.0,
                r: 24.0,
                color: CLUSTER_BACKGROUND,
                ring: 0.0,
                ring_color: CLUSTER_BACKGROUND,
                initials: None,
                text_height: 0.0,
                bold: false,
            });
            let spots: &[(f32, f32)] = if badges.len() == 2 {
                &[(15.5, 24.0), (32.5, 24.0)]
            } else {
                &[(17.0, 19.0), (31.0, 19.0), (24.0, 31.0)]
            };
            for (badge, (cx, cy)) in badges.iter().zip(spots) {
                shapes.push(Disc {
                    cx: *cx,
                    cy: *cy,
                    r: 10.5,
                    color: badge.color,
                    ring: 1.5,
                    ring_color: CLUSTER_BACKGROUND,
                    initials: Some(&badge.initials),
                    text_height: 7.0,
                    bold: false,
                });
            }
        }
    }
    render(&shapes, size)
}

/// Renders discs drawn in a 48x48 design space as RGBA8 (4x4 samples per pixel).
pub(crate) fn render(shapes: &[Disc], size: u32) -> Vec<u8> {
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
                    (sum[0] / covered) as u8,
                    (sum[1] / covered) as u8,
                    (sum[2] / covered) as u8,
                    alpha as u8,
                ]);
            }
        }
    }
    out
}

/// Encodes RGBA8 pixels (`size` x `size`) as a PNG with the image crate, the
/// one PNG encoder in the app. The buffers are drawn by Mindy at exactly that
/// size, so encoding to memory cannot fail; a mismatch would yield an empty
/// vector (caught by the debug assertion and by every test that decodes the result).
pub(crate) fn encode_png(rgba: &[u8], size: u32) -> Vec<u8> {
    use image::ImageEncoder;
    debug_assert_eq!(rgba.len(), size as usize * size as usize * 4);
    let mut png = Vec::new();
    image::codecs::png::PngEncoder::new(&mut png)
        .write_image(rgba, size, size, image::ExtendedColorType::Rgba8)
        .map(|()| png)
        .unwrap_or_default()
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
    let mut key = format!(
        "v1|{}|{}",
        matches!(avatar, Avatar::Cluster(_)),
        AVATAR_SIZE
    );
    for b in badges {
        key.push_str(&format!(
            "|{}:{:02x}{:02x}{:02x}",
            b.initials, b.color[0], b.color[1], b.color[2]
        ));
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
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    let mut files: Vec<(std::time::SystemTime, PathBuf)> = entries
        .filter_map(|e| e.ok())
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|x| x == "png"))
        .map(|p| {
            (
                std::fs::metadata(&p)
                    .and_then(|m| m.modified())
                    .unwrap_or(std::time::UNIX_EPOCH),
                p,
            )
        })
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
#[cfg(windows)]
fn avatar_dir(identifier: &str) -> PathBuf {
    let base = std::env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .unwrap_or_else(std::env::temp_dir);
    base.join(identifier).join("avatars")
}

// ---------------------------------------------------------------------------
// Toast XML, button icons and activation
//
// The toast XML is built by hand (tauri-winrt-notification cannot write
// `imageUri` on buttons or an attribution line). A single-message toast has
// three buttons; each one's `arguments` carries the action and the message it
// acts on, and comes back unchanged when the button is clicked.
// ---------------------------------------------------------------------------

/// The toast buttons, in display order.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ToastActionKind {
    Reply,
    Flag,
    Delete,
}

impl ToastActionKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Reply => "reply",
            Self::Flag => "flag",
            Self::Delete => "delete",
        }
    }

    fn parse(value: &str) -> Option<Self> {
        match value {
            "reply" => Some(Self::Reply),
            "flag" => Some(Self::Flag),
            "delete" => Some(Self::Delete),
            _ => None,
        }
    }
}

/// The message a toast announces: a [`MessageRef`], so its UIDVALIDITY (the
/// folder generation the UID was read under) is required. A toast is only
/// issued for a message whose generation is known; every action it triggers
/// is checked against that generation by `select_bound`.
pub type ToastTarget = MessageRef;

/// The `arguments` string of a button: `action=reply&account=...&folder=...&uid=7&validity=3`
/// (values percent-encoded).
pub fn encode_action(kind: ToastActionKind, target: &ToastTarget) -> String {
    let mut out = url::form_urlencoded::Serializer::new(String::new());
    out.append_pair("action", kind.as_str())
        .append_pair("account", &target.account_id)
        .append_pair("folder", &target.folder)
        .append_pair("uid", &target.uid.to_string())
        .append_pair("validity", &target.uid_validity.to_string());
    out.finish()
}

/// The inverse of [`encode_action`]. `None` for anything else: the body
/// click (`action=open`), an unknown action, a missing or repeated field, a
/// UID or UIDVALIDITY that is not a positive number, or an empty account/folder.
pub fn parse_action(arguments: &str) -> Option<(ToastActionKind, ToastTarget)> {
    let (mut action, mut account, mut folder, mut uid, mut validity) =
        (None, None, None, None, None);
    for (key, value) in url::form_urlencoded::parse(arguments.as_bytes()) {
        let slot = match key.as_ref() {
            "action" => &mut action,
            "account" => &mut account,
            "folder" => &mut folder,
            "uid" => &mut uid,
            "validity" => &mut validity,
            _ => return None,
        };
        if slot.replace(value.into_owned()).is_some() {
            return None;
        }
    }
    let kind = ToastActionKind::parse(&action?)?;
    let number = |text: String| text.parse::<u32>().ok().filter(|n| *n > 0);
    let account_id = account.filter(|a| !a.is_empty())?;
    let folder = folder.filter(|f| !f.is_empty())?;
    let uid = number(uid?)?;
    let uid_validity = number(validity?)?;
    Some((
        kind,
        ToastTarget {
            account_id,
            folder,
            uid,
            uid_validity,
        },
    ))
}

/// The buttons a toast is issued with. Every target carries its folder
/// generation, so all three are bound to it (Flag and Delete change mail).
pub fn offered_actions(_target: &ToastTarget) -> Vec<ToastActionKind> {
    vec![
        ToastActionKind::Reply,
        ToastActionKind::Flag,
        ToastActionKind::Delete,
    ]
}

/// What a toast activation does.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Activation {
    /// The toast body: open the message (or the Inbox).
    Open,
    /// An offered button of the issued target.
    Run(ToastActionKind),
    /// Anything else; nothing is done.
    Rejected,
}

/// Decides an activation against the target the toast was issued for (captured
/// when it was shown). The arguments only name the action: they must describe
/// exactly that target, and the action must be one the toast offered.
pub fn authorize_activation(arguments: Option<&str>, issued: Option<&ToastTarget>) -> Activation {
    match arguments {
        None | Some("") | Some("action=open") => return Activation::Open,
        Some(_) => {}
    }
    let (Some(arguments), Some(issued)) = (arguments, issued) else {
        return Activation::Rejected;
    };
    match parse_action(arguments) {
        Some((kind, target)) if target == *issued && offered_actions(issued).contains(&kind) => {
            Activation::Run(kind)
        }
        _ => Activation::Rejected,
    }
}

/// Runs `execute` for an authorized button click and for nothing else.
pub fn activate<F: FnMut(ToastActionKind, &ToastTarget)>(
    arguments: Option<&str>,
    issued: Option<&ToastTarget>,
    mut execute: F,
) -> Activation {
    let decision = authorize_activation(arguments, issued);
    if let (Activation::Run(kind), Some(target)) = (decision, issued) {
        execute(kind, target);
    }
    decision
}

/// The pictures a toast refers to, as `file:///` URIs.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ToastAssets {
    pub avatar_uri: Option<String>,
    /// Reply, Flag and Delete button icons.
    pub icon_uris: Option<[String; 3]>,
}

/// Escapes text for an XML element or a double-quoted attribute.
pub fn xml_escape(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&apos;"),
            // Characters XML 1.0 cannot carry at all.
            c if (c as u32) < 0x20 && !matches!(c, '\t' | '\n' | '\r') => {}
            c => out.push(c),
        }
    }
    out
}

/// The toast as XML: avatar, title, subject, preview, attribution and, for a
/// single message with a `target`, the three action buttons.
pub fn toast_xml(notice: &Notice, target: Option<&ToastTarget>, assets: &ToastAssets) -> String {
    let mut xml = String::from(
        r#"<toast activationType="foreground" launch="action=open"><visual><binding template="ToastGeneric">"#,
    );
    if let Some(uri) = &assets.avatar_uri {
        xml.push_str(&format!(
            r#"<image placement="appLogoOverride" hint-crop="circle" src="{}"/>"#,
            xml_escape(uri)
        ));
    }
    xml.push_str(&format!("<text>{}</text>", xml_escape(&notice.title)));
    let (first, second) = split_body(&notice.body);
    xml.push_str(&format!("<text>{}</text>", xml_escape(first)));
    if let Some(second) = second {
        xml.push_str(&format!("<text>{}</text>", xml_escape(second)));
    }
    if let Some(account) = notice
        .attribution
        .as_deref()
        .map(str::trim)
        .filter(|a| !a.is_empty())
    {
        xml.push_str(&format!(
            r#"<text placement="attribution">{}</text>"#,
            xml_escape(account)
        ));
    }
    xml.push_str("</binding></visual>");
    if let (Some(labels), Some(target)) = (&notice.labels, target) {
        xml.push_str("<actions>");
        for kind in offered_actions(target) {
            let (i, label) = match kind {
                ToastActionKind::Reply => (0, labels.reply),
                ToastActionKind::Flag => (1, labels.flag),
                ToastActionKind::Delete => (2, labels.delete),
            };
            xml.push_str(&format!(r#"<action content="{}""#, xml_escape(label)));
            if let Some(icons) = &assets.icon_uris {
                xml.push_str(&format!(r#" imageUri="{}""#, xml_escape(&icons[i])));
            }
            xml.push_str(&format!(
                r#" arguments="{}" activationType="foreground"/>"#,
                xml_escape(&encode_action(kind, target))
            ));
        }
        xml.push_str("</actions>");
    }
    xml.push_str(if notice.sound {
        r#"<audio src="ms-winsoundevent:Notification.Default"/>"#
    } else {
        r#"<audio silent="true"/>"#
    });
    xml.push_str("</toast>");
    xml
}

/// `file:///C:/dir/name.png` for a local path (backslashes and URI-special
/// characters in the path are converted or percent-encoded).
pub fn file_uri(path: &Path) -> String {
    let text = path.display().to_string().replace('\\', "/");
    let mut out = String::from("file:///");
    for byte in text.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' | b'/' | b':' => {
                out.push(byte as char)
            }
            other => out.push_str(&format!("%{other:02X}")),
        }
    }
    out
}

// ----- button icons -----

/// The glyphs drawn on the buttons.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ButtonIcon {
    Reply,
    Flag,
    Delete,
}

/// Side of the generated button icons, in pixels (shown at 16 DIP, up to 400%).
pub const ICON_SIZE: u32 = 64;

const ICON_COLOR_ON_LIGHT: [u8; 3] = [0x1b, 0x1b, 0x1b];
const ICON_COLOR_ON_DARK: [u8; 3] = [0xff, 0xff, 0xff];

fn segment_distance(p: (f32, f32), a: (f32, f32), b: (f32, f32)) -> f32 {
    let (dx, dy) = (b.0 - a.0, b.1 - a.1);
    let length2 = dx * dx + dy * dy;
    let t = if length2 == 0.0 {
        0.0
    } else {
        (((p.0 - a.0) * dx + (p.1 - a.1) * dy) / length2).clamp(0.0, 1.0)
    };
    ((p.0 - (a.0 + t * dx)).powi(2) + (p.1 - (a.1 + t * dy)).powi(2)).sqrt()
}

fn thick_line(p: (f32, f32), a: (f32, f32), b: (f32, f32), width: f32) -> bool {
    segment_distance(p, a, b) <= width / 2.0
}

fn in_polygon(polygon: &[(f32, f32)], p: (f32, f32)) -> bool {
    let mut inside = false;
    let mut j = polygon.len() - 1;
    for i in 0..polygon.len() {
        let (a, b) = (polygon[i], polygon[j]);
        if (a.1 > p.1) != (b.1 > p.1) && p.0 < (b.0 - a.0) * (p.1 - a.1) / (b.1 - a.1) + a.0 {
            inside = !inside;
        }
        j = i;
    }
    inside
}

/// Whether a point of the 24x24 design space is inked.
fn icon_covers(icon: ButtonIcon, x: f32, y: f32) -> bool {
    let p = (x, y);
    match icon {
        ButtonIcon::Reply => {
            in_polygon(&[(2.5, 10.0), (10.0, 3.0), (10.0, 17.0)], p)
                || thick_line(p, (9.0, 10.0), (16.0, 10.0), 3.0)
                || thick_line(p, (16.0, 10.0), (20.0, 13.0), 3.0)
                || thick_line(p, (20.0, 13.0), (20.0, 19.5), 3.0)
        }
        ButtonIcon::Flag => {
            thick_line(p, (5.5, 3.0), (5.5, 21.0), 2.4)
                || in_polygon(
                    &[
                        (5.5, 4.0),
                        (19.5, 4.0),
                        (15.5, 8.5),
                        (19.5, 13.0),
                        (5.5, 13.0),
                    ],
                    p,
                )
        }
        ButtonIcon::Delete => {
            let outer = in_polygon(&[(6.5, 8.5), (17.5, 8.5), (16.6, 21.0), (7.4, 21.0)], p);
            let inner = in_polygon(&[(8.0, 10.2), (16.0, 10.2), (15.3, 19.3), (8.7, 19.3)], p);
            (outer && !inner)
                || thick_line(p, (3.5, 6.2), (20.5, 6.2), 2.2)
                || thick_line(p, (9.0, 3.6), (15.0, 3.6), 2.0)
                || thick_line(p, (10.2, 11.5), (10.2, 17.5), 1.6)
                || thick_line(p, (13.8, 11.5), (13.8, 17.5), 1.6)
        }
    }
}

/// The icon as RGBA8 pixels of `size` x `size` (4x4 samples per pixel; the
/// glyph is `color`, anti-aliased through the alpha channel).
fn rasterize_icon(icon: ButtonIcon, size: u32, color: [u8; 3]) -> Vec<u8> {
    const SUB: u32 = 4;
    let scale = 24.0 / (size * SUB) as f32;
    let mut out = Vec::with_capacity((size * size * 4) as usize);
    for py in 0..size {
        for px in 0..size {
            let mut covered = 0u32;
            for sy in 0..SUB {
                for sx in 0..SUB {
                    let x = ((px * SUB + sx) as f32 + 0.5) * scale;
                    let y = ((py * SUB + sy) as f32 + 0.5) * scale;
                    if icon_covers(icon, x, y) {
                        covered += 1;
                    }
                }
            }
            let alpha = (covered * 255 + SUB * SUB / 2) / (SUB * SUB);
            out.extend_from_slice(&[color[0], color[1], color[2], alpha as u8]);
        }
    }
    out
}

/// The icon as PNG bytes; dark ink for a light Windows theme, white for a dark one.
pub fn icon_png(icon: ButtonIcon, size: u32, light_theme: bool) -> Vec<u8> {
    let color = if light_theme {
        ICON_COLOR_ON_LIGHT
    } else {
        ICON_COLOR_ON_DARK
    };
    encode_png(&rasterize_icon(icon, size, color), size)
}

fn icon_file_name(icon: ButtonIcon, light_theme: bool) -> String {
    let name = match icon {
        ButtonIcon::Reply => "reply",
        ButtonIcon::Flag => "flag",
        ButtonIcon::Delete => "delete",
    };
    format!(
        "{name}-{}-v1.png",
        if light_theme { "light" } else { "dark" }
    )
}

/// Writes the three button icons for a theme into `dir` unless already there,
/// and returns their paths (Reply, Flag, Delete); `None` when one cannot be written.
pub fn ensure_button_icons(dir: &Path, light_theme: bool) -> Option<[PathBuf; 3]> {
    let mut paths = Vec::with_capacity(3);
    for icon in [ButtonIcon::Reply, ButtonIcon::Flag, ButtonIcon::Delete] {
        let path = dir.join(icon_file_name(icon, light_theme));
        if !path.exists() {
            std::fs::create_dir_all(dir).ok()?;
            crate::store::write_atomic(&path, &icon_png(icon, ICON_SIZE, light_theme)).ok()?;
        }
        paths.push(path);
    }
    paths.try_into().ok()
}

/// Mindy's app icon for the toast header (96 px teal tile with blue arcs and
/// white M, generated by `scripts/generate-icons.py`). Both theme files carry
/// the same tile so Windows light and dark toasts show the app icon.
const APP_ICON_LIGHT: &[u8] = include_bytes!("../icons/notification-light.png");
const APP_ICON_DARK: &[u8] = include_bytes!("../icons/notification-dark.png");

/// The app icon for a Windows theme (both variants use the teal app tile).
pub fn app_icon_png(light_theme: bool) -> &'static [u8] {
    if light_theme {
        APP_ICON_LIGHT
    } else {
        APP_ICON_DARK
    }
}

/// Writes the app icon for a theme into `dir` unless the same bytes are already
/// there (a newer build replaces an older icon); returns its path.
pub fn ensure_app_icon(dir: &Path, light_theme: bool) -> Option<PathBuf> {
    let png = app_icon_png(light_theme);
    let path = dir.join(if light_theme {
        "mindy-light.png"
    } else {
        "mindy-dark.png"
    });
    if std::fs::read(&path).ok().as_deref() != Some(png) {
        std::fs::create_dir_all(dir).ok()?;
        crate::store::write_atomic(&path, png).ok()?;
    }
    Some(path)
}

/// The registry values of Mindy's AppUserModelID: its name and, when the file
/// exists, the image Windows draws next to it in the toast header. `IconUri`
/// must be an image: pointed at the program, the header shows no icon.
pub fn app_id_values(icon: Option<&Path>) -> Vec<(&'static str, String)> {
    let mut values = vec![("DisplayName", "Mindy".to_string())];
    if let Some(icon) = icon {
        values.push(("IconUri", icon.display().to_string()));
    }
    values
}

/// Whether the AppUserModelID must be written again: never written in this run,
/// or written for the other Windows theme.
pub fn needs_registration(registered: Option<bool>, light_theme: bool) -> bool {
    registered != Some(light_theme)
}

/// `%LOCALAPPDATA%\<identifier>\toast-icons`; `None` without a (non-empty)
/// `LOCALAPPDATA`: no temp-folder fallback, the toast then has no button icons.
pub fn toast_icons_dir(
    local_app_data: Option<std::ffi::OsString>,
    identifier: &str,
) -> Option<PathBuf> {
    let base = local_app_data.filter(|b| !b.is_empty())?;
    Some(PathBuf::from(base).join(identifier).join("toast-icons"))
}

/// Reads `SystemUsesLightTheme` out of `reg query` output: `Some(true)` for
/// `0x1`, `Some(false)` for `0x0`, `None` when the value is absent or odd.
pub fn parse_uses_light_theme(output: &str) -> Option<bool> {
    let line = output
        .lines()
        .find(|l| l.contains("SystemUsesLightTheme"))?;
    match line.split_whitespace().last()? {
        "0x1" => Some(true),
        "0x0" => Some(false),
        _ => None,
    }
}

/// Whether Windows (the taskbar and toasts) uses the light theme; light when unreadable.
#[cfg(windows)]
fn windows_uses_light_theme() -> bool {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    std::process::Command::new("reg")
        .args([
            "query",
            "HKCU\\Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize",
            "/v",
            "SystemUsesLightTheme",
        ])
        .creation_flags(CREATE_NO_WINDOW)
        .output()
        .ok()
        .and_then(|o| parse_uses_light_theme(&String::from_utf8_lossy(&o.stdout)))
        .unwrap_or(true)
}

// ----- activation -----

/// A click on a toast. The body opens the message as before. A button runs
/// its action only if it is one the toast offered for the target it was issued
/// for; anything else is rejected before any server or cache write.
#[cfg(windows)]
fn activated(
    app: &tauri::AppHandle,
    id: i32,
    arguments: Option<&str>,
    issued: Option<&ToastTarget>,
) {
    use tauri::Emitter;
    let decision = activate(arguments, issued, |kind, target| {
        if kind == ToastActionKind::Reply {
            crate::shell::show_main(app);
            if app
                .emit("shell:toast-action", action_payload(kind, target))
                .is_err()
            {
                log_note(
                    &target.account_id,
                    Stage::Notification,
                    "could not tell the interface",
                );
            }
        } else {
            run_in_background(app, kind, target.clone());
        }
    });
    match decision {
        Activation::Open => crate::shell::notification_clicked(app, Some(id)),
        Activation::Run(_) => {}
        Activation::Rejected => {
            let account = issued.map(|t| t.account_id.as_str()).unwrap_or("-");
            log_note(
                account,
                Stage::Notification,
                "rejected a toast action that does not match its message",
            );
        }
    }
}

/// What the interface receives for `shell:toast-action`.
pub fn action_payload(kind: ToastActionKind, target: &ToastTarget) -> serde_json::Value {
    serde_json::json!({
        "action": kind.as_str(),
        "accountId": target.account_id,
        "folder": target.folder,
        "uid": target.uid,
        "uidValidity": target.uid_validity,
    })
}

/// Flags or deletes the message without touching the window; the result is
/// logged (account id and ok/error only). Success refreshes the folder through
/// `mail:changed`; failure brings Mindy forward and sends `shell:toast-error`
/// so the interface shows its usual error toast.
#[cfg(windows)]
fn run_in_background(app: &tauri::AppHandle, kind: ToastActionKind, target: ToastTarget) {
    use tauri::Emitter;
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        let result = crate::commands::messages::run_toast_action(&app, kind, &target).await;
        if let Err(e) = &result {
            log_error(&target.account_id, Stage::Notification, e);
        }
        // The interface words a failure from its typed `error` (kind, detail); `message` is the English diagnostic.
        let emitted = match result {
            Ok(_) => app.emit(
                "mail:changed",
                serde_json::json!({ "accountId": target.account_id, "folder": target.folder }),
            ),
            Err(error) => {
                crate::shell::show_main(&app);
                app.emit("shell:toast-error", serde_json::json!({ "action": kind.as_str(), "message": error.to_string(), "error": error }))
            }
        };
        if emitted.is_err() {
            log_note(
                &target.account_id,
                Stage::Notification,
                "could not tell the interface",
            );
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::TempDir;

    fn new_message(uid: u32, from: &str, subject: &str) -> NewMessage {
        NewMessage {
            uid,
            from: from.into(),
            email: String::new(),
            check: SenderCheck::unverified(false),
            subject: subject.into(),
            preview: String::new(),
            uid_validity: None,
        }
    }

    fn with_preview(uid: u32, from: &str, subject: &str, preview: &str) -> NewMessage {
        NewMessage {
            preview: preview.into(),
            ..new_message(uid, from, subject)
        }
    }

    #[test]
    fn up_to_three_messages_get_one_notification_each() {
        let batch = vec![
            new_message(1, "Ana", "Lunch?"),
            new_message(2, "Bob", "Invoice"),
        ];
        let notices = plan("me@example.com", &batch, Locale::En, true);
        assert_eq!(notices.len(), 2);
        assert_eq!(
            (
                notices[0].title.as_str(),
                notices[0].body.as_str(),
                notices[0].uid
            ),
            ("Ana", "Lunch?", Some(1))
        );
        assert_eq!(
            (
                notices[1].title.as_str(),
                notices[1].body.as_str(),
                notices[1].uid
            ),
            ("Bob", "Invoice", Some(2))
        );
        assert!(notices.iter().all(|n| n.sound));
        assert_eq!(notices[0].avatar, Avatar::Single(badge_for("Ana", "")));
        let three = [
            new_message(1, "A", "s"),
            new_message(2, "B", "s"),
            new_message(3, "C", "s"),
        ];
        assert_eq!(plan("x", &three, Locale::En, true).len(), 3);
    }

    #[test]
    fn the_body_is_the_subject_then_the_preview_on_a_second_line() {
        let batch = [with_preview(
            1,
            "Ana",
            "Lunch?",
            "  Are you free\n at   noon? ",
        )];
        let notices = plan("me@example.com", &batch, Locale::En, true);
        assert_eq!(notices[0].title, "Ana");
        assert_eq!(notices[0].body, "Lunch?\nAre you free at noon?");
    }

    #[test]
    fn a_missing_preview_leaves_only_the_subject_line() {
        let notices = plan(
            "a",
            &[with_preview(1, "Ana", "Hi", "   ")],
            Locale::En,
            true,
        );
        assert_eq!(notices[0].body, "Hi");
    }

    #[test]
    fn a_long_preview_is_cut_to_one_hundred_twenty_characters() {
        let long = "á".repeat(250);
        let notices = plan(
            "a",
            &[with_preview(1, "Ana", "Hi", &long)],
            Locale::En,
            true,
        );
        let preview = notices[0].body.split('\n').nth(1).unwrap();
        assert_eq!(preview.chars().count(), 120);
        assert!(preview.ends_with('\u{2026}'));
        let exact = "b".repeat(120);
        let notices = plan(
            "a",
            &[with_preview(1, "Ana", "Hi", &exact)],
            Locale::En,
            true,
        );
        assert_eq!(notices[0].body.split('\n').nth(1).unwrap(), exact);
    }

    fn from_email(uid: u32, name: &str, email: &str) -> NewMessage {
        NewMessage {
            email: email.into(),
            check: SenderCheck::unverified(false),
            ..new_message(uid, name, "Hi")
        }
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
        assert_eq!(
            en.body,
            "me@example.com\nGrace Hopper, DV Distribuidora, gas@x.org"
        );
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
        let batch: Vec<_> = (1..=6)
            .map(|i| from_email(i, &format!("S{i}"), &format!("s{i}@x.org")))
            .collect();
        assert_eq!(
            plan("a@x.org", &batch, Locale::Es419, true)[0].body,
            "a@x.org\nS1, S2, S3 y 3 más"
        );
        assert_eq!(
            plan("a@x.org", &batch, Locale::En, true)[0].body,
            "a@x.org\nS1, S2, S3 and 3 more"
        );
    }

    #[test]
    fn a_group_from_one_sender_gets_a_single_avatar() {
        let batch: Vec<_> = (1..=4)
            .map(|i| from_email(i, "Ana Ruiz", "ana@x.org"))
            .collect();
        let notice = &plan("a@x.org", &batch, Locale::En, true)[0];
        assert_eq!(notice.body, "a@x.org\nAna Ruiz");
        assert_eq!(
            notice.avatar,
            Avatar::Single(badge_for("Ana Ruiz", "ana@x.org"))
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
        let notices = plan(
            "me@example.com",
            &[new_message(1, "  ", "")],
            Locale::En,
            true,
        );
        assert_eq!(notices[0].title, "Unknown sender");
        assert_eq!(notices[0].body, "(No subject)");
        let notices = plan(
            "me@example.com",
            &[from_email(1, " ", "ana@x.org")],
            Locale::En,
            true,
        );
        assert_eq!(notices[0].title, "ana@x.org");
    }

    #[test]
    fn a_body_splits_into_two_toast_lines() {
        assert_eq!(split_body("Subject"), ("Subject", None));
        assert_eq!(split_body("Subject\nPreview"), ("Subject", Some("Preview")));
        assert_eq!(split_body("Subject\n  "), ("Subject", None));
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
        let notice = plan(
            "cuenta",
            &[with_preview(1, "Alice", "Subject", "Hola")],
            Locale::Es419,
            true,
        );
        assert_eq!(notice[0].title, "Alice");
        assert_eq!(notice[0].body, "Subject\nHola");
        let batch: Vec<_> = (1..=4)
            .map(|i| new_message(i, "Alice", "Subject"))
            .collect();
        assert_eq!(
            plan("cuenta", &batch, Locale::Es419, true)[0].title,
            "4 correos nuevos"
        );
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
        std::fs::write(
            dir.0.join("notifications.json"),
            br#"{"notificationsEnabled": false}"#,
        )
        .unwrap();
        let settings = SettingsStore::new(&dir.0).load().unwrap();
        assert!(!settings.notifications_enabled);
        assert!(settings.sound_enabled);
    }

    #[test]
    fn settings_default_to_enabled_when_the_file_is_missing() {
        let dir = TempDir::new();
        assert!(
            SettingsStore::new(&dir.0)
                .load()
                .unwrap()
                .notifications_enabled
        );
        assert!(NotificationSettings::new(SettingsStore::new(&dir.0)).enabled());
    }

    #[test]
    fn settings_round_trip_through_the_file() {
        let dir = TempDir::new();
        let store = SettingsStore::new(&dir.0);
        store
            .save(&Settings {
                notifications_enabled: false,
                sound_enabled: false,
            })
            .unwrap();
        assert!(!store.load().unwrap().notifications_enabled);
        let raw = std::fs::read_to_string(dir.0.join("notifications.json")).unwrap();
        assert!(raw.contains("\"notificationsEnabled\""), "{raw}");
        assert!(raw.contains("\"soundEnabled\""), "{raw}");
        let leftovers: Vec<_> = std::fs::read_dir(&dir.0)
            .unwrap()
            .map(|e| e.unwrap().file_name())
            .collect();
        assert_eq!(
            leftovers.len(),
            1,
            "no temporary file stays behind: {leftovers:?}"
        );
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

#[cfg(test)]
mod avatar_tests {
    use super::*;
    use crate::test_support::TempDir;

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
        (
            u32::from_be_bytes(png[16..20].try_into().unwrap()),
            u32::from_be_bytes(png[20..24].try_into().unwrap()),
        )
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
        assert_eq!(
            &pixels[mid..mid + 4],
            &[badge.color[0], badge.color[1], badge.color[2], 255]
        );
        // Some pixel is the white of the initials.
        assert!(pixels.chunks(4).any(|p| p == [255, 255, 255, 255]));
    }

    #[test]
    fn a_cluster_draws_a_grey_backdrop_with_the_senders_circles() {
        let badges = vec![
            badge_for("A B", "a@x.org"),
            badge_for("C D", "c@x.org"),
            badge_for("E F", "e@x.org"),
        ];
        let png = avatar_png(&Avatar::Cluster(badges.clone()), 96).unwrap();
        assert_eq!(png_size(&png), (96, 96));
        let pixels = rasterize(&Avatar::Cluster(badges.clone()), 96);
        let at = |x: usize, y: usize| &pixels[(y * 96 + x) * 4..(y * 96 + x) * 4 + 4];
        assert_eq!(at(2, 48)[..3].to_vec(), CLUSTER_BACKGROUND.to_vec());
        // The first circle's centre (17,19 of 48) is not covered by its initials' gap row.
        assert!(
            badges
                .iter()
                .any(|b| (0..96).any(|x| at(x, 38)[..3] == b.color[..]))
        );
    }

    #[test]
    fn avatars_are_cached_by_content_and_pruned_to_the_newest() {
        let dir = TempDir::new();
        let avatars = dir.0.join("avatars");
        let one = Avatar::Single(badge_for("Ana Ruiz", "ana@x.org"));
        let path = cached_avatar(&avatars, &one).unwrap();
        assert_eq!(cached_avatar(&avatars, &one).unwrap(), path);
        assert_eq!(
            &std::fs::read(&path).unwrap()[..4],
            &[0x89, b'P', b'N', b'G']
        );
        assert_ne!(
            cached_avatar(&avatars, &Avatar::Single(badge_for("Bob Z", "bob@x.org"))).unwrap(),
            path
        );
        assert!(cached_avatar(&avatars, &Avatar::None).is_none());

        let old = std::time::SystemTime::UNIX_EPOCH;
        for i in 0..5u64 {
            let p = avatars.join(format!("old{i}.png"));
            std::fs::write(&p, b"x").unwrap();
            let file = std::fs::OpenOptions::new().write(true).open(&p).unwrap();
            file.set_modified(old + std::time::Duration::from_secs(i + 1))
                .unwrap();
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
            assert!(
                !left.contains(&gone.to_string()),
                "{gone} is the oldest and is removed"
            );
        }
        assert!(left.contains(&"old4.png".to_string()));
        assert!(avatars.join("keep.txt").exists());
        assert!(path.exists(), "the newest files survive");
    }
}

#[cfg(test)]
mod toast_tests {
    use super::*;
    use crate::test_support::TempDir;

    fn target() -> ToastTarget {
        ToastTarget {
            account_id: "acc 1".into(),
            folder: "INBOX".into(),
            uid: 42,
            uid_validity: 7,
        }
    }

    fn single_notice() -> Notice {
        let batch = [NewMessage {
            uid: 42,
            from: "Ana <&> \"Ruiz\"".into(),
            email: "ana@x.org".into(),
            check: SenderCheck::unverified(false),
            subject: "Q&A <today> 'ok'".into(),
            preview: "See you at 5 > 4".into(),
            uid_validity: Some(7),
        }];
        plan("me@example.com", &batch, Locale::Es419, true).remove(0)
    }

    fn assets() -> ToastAssets {
        ToastAssets {
            avatar_uri: Some("file:///C:/a%20b/av.png".into()),
            icon_uris: Some([
                "file:///i/reply.png".into(),
                "file:///i/flag.png".into(),
                "file:///i/delete.png".into(),
            ]),
        }
    }

    #[test]
    fn a_single_toast_has_avatar_texts_attribution_and_three_buttons() {
        let xml = toast_xml(&single_notice(), Some(&target()), &assets());
        assert!(
            xml.starts_with(r#"<toast activationType="foreground" launch="action=open">"#),
            "{xml}"
        );
        assert!(xml.contains(r#"<image placement="appLogoOverride" hint-crop="circle" src="file:///C:/a%20b/av.png"/>"#), "{xml}");
        assert!(
            xml.contains("<text>Ana &lt;&amp;&gt; &quot;Ruiz&quot;</text>"),
            "{xml}"
        );
        assert!(
            xml.contains("<text>Q&amp;A &lt;today&gt; &apos;ok&apos;</text>"),
            "{xml}"
        );
        assert!(xml.contains("<text>See you at 5 &gt; 4</text>"), "{xml}");
        assert!(
            xml.contains(r#"<text placement="attribution">me@example.com</text>"#),
            "{xml}"
        );
        assert_eq!(xml.matches("<action ").count(), 3, "{xml}");
        for (label, icon, kind) in [
            ("Responder", "reply", ToastActionKind::Reply),
            ("Destacar", "flag", ToastActionKind::Flag),
            ("Eliminar", "delete", ToastActionKind::Delete),
        ] {
            let arguments = xml_escape(&encode_action(kind, &target()));
            let button = format!(
                r#"<action content="{label}" imageUri="file:///i/{icon}.png" arguments="{arguments}" activationType="foreground"/>"#
            );
            assert!(xml.contains(&button), "{button} not in {xml}");
        }
        assert!(
            xml.contains(r#"<audio src="ms-winsoundevent:Notification.Default"/>"#),
            "{xml}"
        );
        assert!(xml.ends_with("</toast>"), "{xml}");
    }

    #[test]
    fn english_buttons_and_silent_toasts() {
        let mut notice = plan(
            "me@example.com",
            &[NewMessage {
                uid: 1,
                from: "Ana".into(),
                email: String::new(),
                check: SenderCheck::unverified(false),
                subject: "Hi".into(),
                preview: String::new(),
                uid_validity: Some(7),
            }],
            Locale::En,
            false,
        )
        .remove(0);
        let xml = toast_xml(&notice, Some(&target()), &assets());
        for label in ["Reply", "Flag", "Delete"] {
            assert!(
                xml.contains(&format!(r#"<action content="{label}""#)),
                "{xml}"
            );
        }
        assert!(xml.contains(r#"<audio silent="true"/>"#), "{xml}");
        // No target (the UID/UIDVALIDITY unknown at all): no buttons rather than broken ones.
        assert!(!toast_xml(&notice, None, &assets()).contains("<actions>"));
        notice.attribution = Some("  ".into());
        assert!(!toast_xml(&notice, Some(&target()), &assets()).contains("attribution"));
    }

    #[test]
    fn a_grouped_toast_has_no_buttons_and_opens_the_inbox() {
        let batch: Vec<_> = (1..=4)
            .map(|i| NewMessage {
                uid: i,
                from: format!("S{i}"),
                email: format!("s{i}@x.org"),
                check: SenderCheck::unverified(false),
                subject: "x".into(),
                preview: String::new(),
                uid_validity: Some(7),
            })
            .collect();
        let notice = plan("me@example.com", &batch, Locale::En, true).remove(0);
        let xml = toast_xml(&notice, Some(&target()), &assets());
        assert!(
            !xml.contains("<actions>") && !xml.contains("<action "),
            "{xml}"
        );
        assert!(!xml.contains("attribution"), "{xml}");
        assert!(xml.contains("<text>4 new emails</text>"), "{xml}");
        assert!(xml.contains("<text>me@example.com</text>"), "{xml}");
        assert!(xml.contains(r#"launch="action=open""#), "{xml}");
    }

    #[test]
    fn buttons_without_icon_files_still_work() {
        let xml = toast_xml(&single_notice(), Some(&target()), &ToastAssets::default());
        assert_eq!(xml.matches("<action ").count(), 3);
        assert!(
            !xml.contains("imageUri") && !xml.contains("<image "),
            "{xml}"
        );
    }

    #[test]
    fn xml_escape_handles_markup_quotes_and_control_characters() {
        assert_eq!(
            xml_escape(r#"<a href="x">&'"#),
            "&lt;a href=&quot;x&quot;&gt;&amp;&apos;"
        );
        assert_eq!(xml_escape("a\u{0}b\u{8}c\tz"), "abc\tz");
    }

    #[test]
    fn action_arguments_round_trip() {
        let tricky = ToastTarget {
            account_id: "a&b=c d".into(),
            folder: "Entrada/Ñandú &1".into(),
            uid: 4_000_000_000,
            uid_validity: 1,
        };
        for kind in [
            ToastActionKind::Reply,
            ToastActionKind::Flag,
            ToastActionKind::Delete,
        ] {
            for t in [target(), tricky.clone()] {
                assert_eq!(
                    parse_action(&encode_action(kind, &t)),
                    Some((kind, t.clone())),
                    "{kind:?} {t:?}"
                );
            }
        }
        assert_eq!(
            encode_action(ToastActionKind::Flag, &target()),
            "action=flag&account=acc+1&folder=INBOX&uid=42&validity=7"
        );
    }

    #[test]
    fn malformed_arguments_are_rejected() {
        for bad in [
            "",
            "action=open",
            "action=reply",
            "action=archive&account=a&folder=INBOX&uid=1",
            "account=a&folder=INBOX&uid=1",
            "action=flag&folder=INBOX&uid=1",
            "action=flag&account=a&uid=1",
            "action=flag&account=&folder=INBOX&uid=1",
            "action=flag&account=a&folder=&uid=1",
            "action=flag&account=a&folder=INBOX",
            "action=flag&account=a&folder=INBOX&uid=0",
            "action=flag&account=a&folder=INBOX&uid=-3",
            "action=flag&account=a&folder=INBOX&uid=x",
            "action=flag&account=a&folder=INBOX&uid=4294967296",
            "action=flag&account=a&folder=INBOX&uid=1&validity=0",
            "action=flag&account=a&folder=INBOX&uid=1&validity=abc",
            "action=flag&account=a&folder=INBOX&uid=1&uid=2",
            "action=flag&action=delete&account=a&folder=INBOX&uid=1",
            "action=delete&account=a&folder=INBOX&uid=1&extra=1",
            "garbage",
        ] {
            assert_eq!(parse_action(bad), None, "{bad:?} must be rejected");
        }
    }

    #[test]
    fn file_uris_use_forward_slashes_and_encode_special_characters() {
        assert_eq!(
            file_uri(Path::new("C:\\Users\\Ana María\\a#b.png")),
            "file:///C:/Users/Ana%20Mar%C3%ADa/a%23b.png"
        );
    }

    fn decoded(png: &[u8]) -> (u32, u32) {
        (
            u32::from_be_bytes(png[16..20].try_into().unwrap()),
            u32::from_be_bytes(png[20..24].try_into().unwrap()),
        )
    }

    #[test]
    fn each_icon_is_a_png_with_ink_and_transparent_corners_in_both_variants() {
        for icon in [ButtonIcon::Reply, ButtonIcon::Flag, ButtonIcon::Delete] {
            for light in [true, false] {
                let png = icon_png(icon, 64, light);
                assert_eq!(&png[..8], &[0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a]);
                assert_eq!(decoded(&png), (64, 64));
                let color = if light {
                    ICON_COLOR_ON_LIGHT
                } else {
                    ICON_COLOR_ON_DARK
                };
                let pixels = rasterize_icon(icon, 64, color);
                assert_eq!(pixels.len(), 64 * 64 * 4);
                assert_eq!(pixels[3], 0, "{icon:?} corner is transparent");
                let inked = pixels.chunks(4).filter(|p| p[3] == 255).count();
                assert!(inked > 100, "{icon:?} has solid ink ({inked})");
                assert!(
                    pixels.chunks(4).all(|p| p[..3] == color),
                    "{icon:?} uses one color"
                );
            }
        }
        assert_ne!(
            rasterize_icon(ButtonIcon::Reply, 32, [0; 3]),
            rasterize_icon(ButtonIcon::Delete, 32, [0; 3])
        );
    }

    #[test]
    fn the_app_icon_is_the_brand_symbol_for_the_windows_theme() {
        let dir = TempDir::new();
        let icons = dir.0.join("toast-icons");
        let light = ensure_app_icon(&icons, true).unwrap();
        let dark = ensure_app_icon(&icons, false).unwrap();
        assert_ne!(light, dark);
        assert_eq!(std::fs::read(&light).unwrap(), app_icon_png(true));
        assert_eq!(std::fs::read(&dark).unwrap(), app_icon_png(false));
        assert_eq!(app_icon_png(true), app_icon_png(false));
        for png in [app_icon_png(true), app_icon_png(false)] {
            assert_eq!(&png[1..4], b"PNG");
            assert_eq!(decoded(png), (96, 96));
        }
        // An older or damaged copy is replaced by the icon this build ships.
        std::fs::write(&light, b"old").unwrap();
        assert_eq!(ensure_app_icon(&icons, true).unwrap(), light);
        assert_eq!(std::fs::read(&light).unwrap(), app_icon_png(true));
    }

    #[test]
    fn the_app_id_names_mindy_and_points_its_icon_at_an_image_never_the_program() {
        let icon =
            Path::new(r"C:\Users\a\AppData\Local\app.mindy.mail\toast-icons\mindy-light.png");
        let values = app_id_values(Some(icon));
        assert_eq!(values[0], ("DisplayName", "Mindy".to_string()));
        assert_eq!(values[1], ("IconUri", icon.display().to_string()));
        assert!(values.iter().all(|(_, v)| !v.ends_with(".exe")));
        // Without an icon file Windows shows its default rather than a blank square.
        assert_eq!(
            app_id_values(None),
            vec![("DisplayName", "Mindy".to_string())]
        );
    }

    #[test]
    fn the_app_id_is_registered_again_only_when_the_windows_theme_changed() {
        assert!(needs_registration(None, true));
        assert!(needs_registration(Some(true), false));
        assert!(!needs_registration(Some(false), false));
    }

    #[test]
    fn button_icons_are_written_once_per_theme() {
        let dir = TempDir::new();
        let icons = dir.0.join("toast-icons");
        let light = ensure_button_icons(&icons, true).unwrap();
        let dark = ensure_button_icons(&icons, false).unwrap();
        assert_eq!(light.len(), 3);
        for path in light.iter().chain(dark.iter()) {
            assert_eq!(&std::fs::read(path).unwrap()[1..4], b"PNG", "{path:?}");
        }
        assert!(light.iter().all(|p| !dark.contains(p)));
        let first = std::fs::metadata(&light[0]).unwrap().modified().unwrap();
        assert_eq!(ensure_button_icons(&icons, true).unwrap(), light);
        assert_eq!(
            std::fs::metadata(&light[0]).unwrap().modified().unwrap(),
            first,
            "not rewritten"
        );
        assert_eq!(std::fs::read_dir(&icons).unwrap().count(), 6);
    }

    #[test]
    fn the_windows_theme_value_is_read_from_reg_query_output() {
        let out = |v: &str| {
            format!(
                "\r\nHKEY_CURRENT_USER\\Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize\r\n    SystemUsesLightTheme    REG_DWORD    {v}\r\n\r\n"
            )
        };
        assert_eq!(parse_uses_light_theme(&out("0x1")), Some(true));
        assert_eq!(parse_uses_light_theme(&out("0x0")), Some(false));
        assert_eq!(parse_uses_light_theme(&out("0x7")), None);
        assert_eq!(
            parse_uses_light_theme(
                "ERROR: The system was unable to find the specified registry key or value."
            ),
            None
        );
    }

    #[test]
    fn the_interface_payload_names_the_message_and_its_generation() {
        assert_eq!(
            action_payload(ToastActionKind::Reply, &target()),
            serde_json::json!({ "action": "reply", "accountId": "acc 1", "folder": "INBOX", "uid": 42, "uidValidity": 7 })
        );
    }
}

#[cfg(test)]
mod activation_tests {
    use super::*;

    fn message(uid_validity: Option<u32>) -> NewMessage {
        NewMessage {
            uid: 42,
            from: "Ana".into(),
            email: "ana@x.org".into(),
            check: SenderCheck::unverified(false),
            subject: "Hi".into(),
            preview: String::new(),
            uid_validity,
        }
    }

    fn issued(validity: u32) -> ToastTarget {
        let notice = plan(
            "me@example.com",
            &[message(Some(validity))],
            Locale::En,
            true,
        )
        .remove(0);
        target_for("acc", &notice).unwrap()
    }

    #[test]
    fn the_generation_captured_at_fetch_time_reaches_the_toast_verbatim() {
        let notice = plan(
            "me@example.com",
            &[message(Some(123_456))],
            Locale::En,
            true,
        )
        .remove(0);
        assert_eq!(notice.uid_validity, Some(123_456));
        let target = target_for("acc", &notice).unwrap();
        assert_eq!(
            target,
            ToastTarget {
                account_id: "acc".into(),
                folder: "INBOX".into(),
                uid: 42,
                uid_validity: 123_456
            }
        );
        let xml = toast_xml(&notice, Some(&target), &ToastAssets::default());
        assert!(xml.contains("validity=123456"), "{xml}");
        // A grouped notice has no target.
        let batch: Vec<_> = (1..=4)
            .map(|i| NewMessage {
                uid: i,
                ..message(Some(1))
            })
            .collect();
        assert_eq!(
            target_for("acc", &plan("a", &batch, Locale::En, true)[0]),
            None
        );
    }

    #[test]
    fn an_unknown_generation_issues_no_target_and_so_no_buttons() {
        let notice = plan("me@example.com", &[message(None)], Locale::En, true).remove(0);
        assert_eq!(notice.uid_validity, None);
        // No ref without a UIDVALIDITY: nothing unbound can ever be issued.
        assert_eq!(target_for("acc", &notice), None);
        let xml = toast_xml(&notice, None, &ToastAssets::default());
        assert!(
            !xml.contains("<action ") && !xml.contains("<actions>"),
            "{xml}"
        );
        assert_eq!(
            offered_actions(&issued(3)),
            vec![
                ToastActionKind::Reply,
                ToastActionKind::Flag,
                ToastActionKind::Delete
            ]
        );
    }

    fn run(
        arguments: Option<&str>,
        issued: Option<&ToastTarget>,
    ) -> (Activation, Vec<(ToastActionKind, ToastTarget)>) {
        let mut executed = Vec::new();
        let decision = activate(arguments, issued, |kind, target| {
            executed.push((kind, target.clone()))
        });
        (decision, executed)
    }

    #[test]
    fn an_offered_button_for_the_issued_target_runs_once() {
        let target = issued(7);
        for kind in [
            ToastActionKind::Reply,
            ToastActionKind::Flag,
            ToastActionKind::Delete,
        ] {
            let (decision, executed) = run(Some(&encode_action(kind, &target)), Some(&target));
            assert_eq!(decision, Activation::Run(kind));
            assert_eq!(executed, vec![(kind, target.clone())]);
        }
    }

    #[test]
    fn the_toast_body_opens_without_running_anything() {
        let target = issued(7);
        for args in [None, Some(""), Some("action=open")] {
            assert_eq!(run(args, Some(&target)), (Activation::Open, vec![]));
            assert_eq!(run(args, None), (Activation::Open, vec![]));
        }
    }

    #[test]
    fn a_different_target_or_an_unoffered_action_is_rejected_without_executing() {
        let target = issued(7);
        let other_uid = ToastTarget {
            uid: 43,
            ..target.clone()
        };
        let other_account = ToastTarget {
            account_id: "other".into(),
            ..target.clone()
        };
        let other_folder = ToastTarget {
            folder: "Trash".into(),
            ..target.clone()
        };
        let other_generation = ToastTarget {
            uid_validity: 8,
            ..target.clone()
        };
        for forged in [&other_uid, &other_account, &other_folder, &other_generation] {
            for kind in [
                ToastActionKind::Reply,
                ToastActionKind::Flag,
                ToastActionKind::Delete,
            ] {
                let (decision, executed) = run(Some(&encode_action(kind, forged)), Some(&target));
                assert_eq!(
                    (decision, executed.len()),
                    (Activation::Rejected, 0),
                    "{kind:?} {forged:?}"
                );
            }
        }
        // Arguments without a UIDVALIDITY describe no message at all.
        for kind in [
            ToastActionKind::Reply,
            ToastActionKind::Flag,
            ToastActionKind::Delete,
        ] {
            let unbound = format!("action={}&account=acc&folder=INBOX&uid=42", kind.as_str());
            assert_eq!(
                run(Some(&unbound), Some(&target)),
                (Activation::Rejected, vec![]),
                "{unbound}"
            );
        }
        // Malformed arguments, or a button argument on a toast with no target.
        for bad in [
            "garbage",
            "action=flag",
            "action=archive&account=acc&folder=INBOX&uid=42&validity=7",
        ] {
            assert_eq!(
                run(Some(bad), Some(&target)),
                (Activation::Rejected, vec![]),
                "{bad}"
            );
        }
        assert_eq!(
            run(Some(&encode_action(ToastActionKind::Delete, &target)), None),
            (Activation::Rejected, vec![])
        );
    }

    #[test]
    fn button_icons_have_no_temp_folder_fallback() {
        assert_eq!(toast_icons_dir(None, "app.mindy.mail"), None);
        assert_eq!(toast_icons_dir(Some("".into()), "app.mindy.mail"), None);
        assert_eq!(
            toast_icons_dir(
                Some("C:\\Users\\a\\AppData\\Local".into()),
                "app.mindy.mail"
            ),
            Some(
                PathBuf::from("C:\\Users\\a\\AppData\\Local")
                    .join("app.mindy.mail")
                    .join("toast-icons")
            )
        );
    }
}
