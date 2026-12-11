//! The desktop shell: the notification-area (tray) icon, closing to the
//! tray, launching minimized at login and opening Mindy from a notification.
//!
//! The only thing saved is the "keep in tray" switch, in `general.json` in
//! the app config directory. The "start with Windows" choice lives in the
//! operating system (the autostart entry) and is read back from there.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};

use serde::{Deserialize, Serialize};
use tauri::menu::{Menu, MenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{AppHandle, Emitter, Manager, State};
use tauri_plugin_autostart::ManagerExt;

use crate::error::{AppError, AppResult};
use crate::language::{Language, Locale};
use crate::message_ref::MessageRef;

const FILE_NAME: &str = "general.json";
const TRAY_ID: &str = "main";
pub const MAIN_WINDOW: &str = "main";

/// Passed by the autostart entry so a login launch starts in the tray.
pub const MINIMIZED_FLAG: &str = "--minimized";

/// Notifications whose click target is still remembered.
const MAX_TARGETS: usize = 64;

/// Whether the process was started minimized (the login launch).
pub fn launched_minimized<I: IntoIterator<Item = String>>(args: I) -> bool {
    args.into_iter().skip(1).any(|a| a == MINIMIZED_FLAG)
}

/// The tray tooltip: the app name and, when there is mail, the unread total.
pub fn tray_tooltip(unread: u32, locale: Locale) -> String {
    match (unread, locale) {
        (0, _) => "Mindy".to_string(),
        (1, Locale::En) => "Mindy \u{2014} 1 unread message".to_string(),
        (n, Locale::En) => format!("Mindy \u{2014} {n} unread messages"),
        (1, Locale::Es419) => "Mindy \u{2014} 1 mensaje sin leer".to_string(),
        (n, Locale::Es419) => format!("Mindy \u{2014} {n} mensajes sin leer"),
    }
}

/// The tray menu labels: open, compose, quit.
pub fn tray_labels(locale: Locale) -> [&'static str; 3] {
    match locale {
        Locale::En => ["Open Mindy", "Compose", "Quit"],
        Locale::Es419 => ["Abrir Mindy", "Redactar", "Salir"],
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Settings {
    pub keep_in_tray: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Self { keep_in_tray: true }
    }
}

/// The live "keep in tray" switch, read when the window is closed.
pub struct GeneralSettings {
    path: PathBuf,
    keep_in_tray: AtomicBool,
}

impl GeneralSettings {
    /// Starts from the saved value; a missing or unreadable file means the default.
    pub fn new(dir: &Path) -> Self {
        let path = dir.join(FILE_NAME);
        let settings = match std::fs::read(&path) {
            Ok(raw) => serde_json::from_slice(&raw).unwrap_or_else(|_| {
                crate::logging::log_note(
                    "-",
                    crate::logging::Stage::GeneralSettings,
                    "using default general settings",
                );
                Settings::default()
            }),
            Err(_) => Settings::default(),
        };
        Self {
            path,
            keep_in_tray: AtomicBool::new(settings.keep_in_tray),
        }
    }

    pub fn keep_in_tray(&self) -> bool {
        self.keep_in_tray.load(Ordering::Relaxed)
    }

    /// Saves first; the live value only changes once the file is written.
    pub fn set_keep_in_tray(&self, keep: bool) -> AppResult<()> {
        let json = serde_json::to_vec_pretty(&Settings { keep_in_tray: keep })
            .map_err(|e| AppError::Storage(e.to_string()))?;
        crate::store::write_atomic(&self.path, &json)?;
        self.keep_in_tray.store(keep, Ordering::Relaxed);
        Ok(())
    }
}

/// What the interface opens when a notification is clicked: a message, bound
/// to its folder generation (`{ kind: "message", accountId, folder, uidValidity,
/// uid }`), or only a folder (`{ kind: "folder", accountId, folder }`, a grouped
/// notice: nothing is read by UID, so no generation is involved).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum OpenTarget {
    Message(MessageRef),
    #[serde(rename_all = "camelCase")]
    Folder {
        account_id: String,
        folder: String,
    },
}

/// Remembers which message each shown notification stands for, so a click
/// (which reports only the notification id) can be turned into a target.
#[derive(Default)]
pub struct NotificationTargets {
    inner: Mutex<(i32, BTreeMap<i32, OpenTarget>)>,
}

impl NotificationTargets {
    /// Records a target and returns the notification id to show it with: the
    /// message when there is one, else (a grouped notice) the account's INBOX.
    pub fn register(&self, account_id: &str, message: Option<MessageRef>) -> i32 {
        let mut guard = crate::state::lock(&self.inner);
        guard.0 = if guard.0 >= i32::MAX - 1 {
            1
        } else {
            guard.0 + 1
        };
        let id = guard.0;
        let target = match message {
            Some(message) => OpenTarget::Message(message),
            None => OpenTarget::Folder {
                account_id: account_id.to_string(),
                folder: "INBOX".into(),
            },
        };
        guard.1.insert(id, target);
        while guard.1.len() > MAX_TARGETS {
            guard.1.pop_first();
        }
        id
    }

    /// The target of a clicked notification; each is used once.
    pub fn take(&self, id: i32) -> Option<OpenTarget> {
        crate::state::lock(&self.inner).1.remove(&id)
    }
}

/// Tray Quit never abandons a pending send. Design: the interface owns the wait. Quit emits
/// `shell:quit-requested`; the interface sends everything pending now and calls `quit_app` when all
/// went out (at once when nothing is pending), or `cancel_quit` when one failed (it stays on screen).
/// If the interface is gone or hung, the backend exits by itself after `QUIT_FALLBACK`.
/// A generation counter makes a request and its cancel/fallback match without any lock.
const QUIT_FALLBACK: std::time::Duration = std::time::Duration::from_secs(15);

#[derive(Default)]
pub struct QuitState {
    generation: AtomicU32,
}

impl QuitState {
    /// Starts a request and returns its generation.
    fn request(&self) -> u32 {
        self.generation
            .fetch_add(1, Ordering::SeqCst)
            .wrapping_add(1)
    }

    /// Whether no newer request or cancel happened since `generation`.
    fn is_current(&self, generation: u32) -> bool {
        self.generation.load(Ordering::SeqCst) == generation
    }

    fn cancel(&self) {
        self.generation.fetch_add(1, Ordering::SeqCst);
    }
}

/// Tray Quit: ask the interface to finish its sends; exit at once without a window, and after
/// `QUIT_FALLBACK` whatever the interface does (unless it cancelled).
fn request_quit(app: &AppHandle) {
    let generation = app.state::<QuitState>().request();
    let asked = app.get_webview_window(MAIN_WINDOW).is_some()
        && app.emit("shell:quit-requested", ()).is_ok();
    if !asked {
        app.exit(0);
        return;
    }
    let app = app.clone();
    std::thread::spawn(move || {
        std::thread::sleep(QUIT_FALLBACK);
        if app.state::<QuitState>().is_current(generation) {
            app.exit(0);
        }
    });
}

/// The interface finished (or has nothing pending): exit now.
#[tauri::command]
pub fn quit_app(app: AppHandle) {
    app.exit(0);
}

/// A send failed during Quit: stay open, show the window with the restored message.
#[tauri::command]
pub fn cancel_quit(app: AppHandle, quit: State<'_, QuitState>) {
    quit.cancel();
    show_main(&app);
}

/// The unread total shown in the tray tooltip.
#[derive(Default)]
pub struct TrayState {
    unread: AtomicU32,
}

/// Shows the main window, restores it when minimized and focuses it.
pub fn show_main(app: &AppHandle) {
    if let Some(window) = app.get_webview_window(MAIN_WINDOW) {
        let _ = window.show();
        let _ = window.unminimize();
        let _ = window.set_focus();
    }
}

/// A click on a notification: bring Mindy forward and open its message. An
/// unknown notification (already used or forgotten) only brings Mindy forward.
pub fn notification_clicked(app: &AppHandle, id: Option<i32>) {
    show_main(app);
    let target = id.and_then(|id| app.state::<NotificationTargets>().take(id));
    if let Some(target) = target
        && app.emit("shell:open-message", target).is_err()
    {
        crate::logging::log_note(
            "-",
            crate::logging::Stage::Notification,
            "could not open the clicked message",
        );
    }
}

fn build_menu(app: &AppHandle, locale: Locale) -> tauri::Result<Menu<tauri::Wry>> {
    let [open, compose, quit] = tray_labels(locale);
    let open = MenuItem::with_id(app, "open", open, true, None::<&str>)?;
    let compose = MenuItem::with_id(app, "compose", compose, true, None::<&str>)?;
    let quit = MenuItem::with_id(app, "quit", quit, true, None::<&str>)?;
    Menu::with_items(app, &[&open, &compose, &quit])
}

/// Creates the notification-area icon.
pub fn create_tray(app: &AppHandle) -> tauri::Result<()> {
    let locale = app.state::<Language>().read();
    let mut builder = TrayIconBuilder::with_id(TRAY_ID)
        .tooltip(tray_tooltip(0, locale))
        .menu(&build_menu(app, locale)?)
        .show_menu_on_left_click(false)
        .on_menu_event(|app, event| match event.id.as_ref() {
            "open" => show_main(app),
            "compose" => {
                show_main(app);
                let _ = app.emit("shell:compose", ());
            }
            "quit" => request_quit(app),
            _ => {}
        })
        .on_tray_icon_event(|tray, event| {
            if let TrayIconEvent::Click {
                button: MouseButton::Left,
                button_state: MouseButtonState::Up,
                ..
            } = event
            {
                show_main(tray.app_handle());
            }
        });
    if let Some(icon) = app.default_window_icon() {
        builder = builder.icon(icon.clone());
    }
    builder.build(app)?;
    Ok(())
}

/// Re-applies the language to the tray menu and tooltip.
pub fn refresh_tray(app: &AppHandle) {
    let Some(tray) = app.tray_by_id(TRAY_ID) else {
        return;
    };
    let locale = app.state::<Language>().read();
    if let Ok(menu) = build_menu(app, locale) {
        let _ = tray.set_menu(Some(menu));
    }
    let unread = app.state::<TrayState>().unread.load(Ordering::Relaxed);
    let _ = tray.set_tooltip(Some(tray_tooltip(unread, locale)));
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GeneralView {
    pub keep_in_tray: bool,
    pub autostart: bool,
}

#[tauri::command]
pub fn get_general_settings(app: AppHandle, settings: State<'_, GeneralSettings>) -> GeneralView {
    GeneralView {
        keep_in_tray: settings.keep_in_tray(),
        autostart: app.autolaunch().is_enabled().unwrap_or(false),
    }
}

#[tauri::command]
pub fn set_keep_in_tray(settings: State<'_, GeneralSettings>, enabled: bool) -> AppResult<()> {
    settings.set_keep_in_tray(enabled)
}

#[tauri::command]
pub fn set_autostart(app: AppHandle, enabled: bool) -> AppResult<()> {
    let manager = app.autolaunch();
    let result = if enabled {
        manager.enable()
    } else {
        manager.disable()
    };
    result.map_err(|e| AppError::Storage(e.to_string()))
}

#[tauri::command]
pub fn set_tray_unread(app: AppHandle, count: u32) {
    app.state::<TrayState>()
        .unread
        .store(count, Ordering::Relaxed);
    refresh_tray(&app);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::TempDir;

    fn args(list: &[&str]) -> Vec<String> {
        list.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn only_the_minimized_flag_after_the_program_name_starts_in_the_tray() {
        assert!(launched_minimized(args(&["mindy.exe", "--minimized"])));
        assert!(!launched_minimized(args(&["mindy.exe"])));
        assert!(!launched_minimized(args(&["--minimized"])));
        assert!(!launched_minimized(args(&["mindy.exe", "--minimize"])));
    }

    #[test]
    fn tooltip_shows_the_unread_total_in_both_languages() {
        assert_eq!(tray_tooltip(0, Locale::En), "Mindy");
        assert_eq!(
            tray_tooltip(1, Locale::En),
            "Mindy \u{2014} 1 unread message"
        );
        assert_eq!(
            tray_tooltip(12, Locale::En),
            "Mindy \u{2014} 12 unread messages"
        );
        assert_eq!(tray_tooltip(0, Locale::Es419), "Mindy");
        assert_eq!(
            tray_tooltip(1, Locale::Es419),
            "Mindy \u{2014} 1 mensaje sin leer"
        );
        assert_eq!(
            tray_tooltip(12, Locale::Es419),
            "Mindy \u{2014} 12 mensajes sin leer"
        );
    }

    #[test]
    fn menu_labels_are_localized() {
        assert_eq!(
            tray_labels(Locale::Es419),
            ["Abrir Mindy", "Redactar", "Salir"]
        );
        assert_eq!(tray_labels(Locale::En), ["Open Mindy", "Compose", "Quit"]);
    }

    #[test]
    fn keep_in_tray_defaults_on_and_persists_only_itself() {
        let dir = TempDir::new();
        let settings = GeneralSettings::new(&dir.0);
        assert!(settings.keep_in_tray());
        settings.set_keep_in_tray(false).unwrap();
        assert!(!settings.keep_in_tray());
        assert!(!GeneralSettings::new(&dir.0).keep_in_tray());
        let raw = std::fs::read_to_string(dir.0.join("general.json")).unwrap();
        let value: serde_json::Value = serde_json::from_str(&raw).unwrap();
        assert_eq!(value, serde_json::json!({ "keepInTray": false }));
    }

    #[test]
    fn unreadable_general_settings_fall_back_to_keeping_in_tray() {
        let dir = TempDir::new();
        std::fs::write(dir.0.join("general.json"), b"{not json").unwrap();
        assert!(GeneralSettings::new(&dir.0).keep_in_tray());
    }

    #[test]
    fn a_failed_save_leaves_the_live_value_unchanged() {
        let dir = TempDir::new();
        std::fs::create_dir(dir.0.join("general.json")).unwrap();
        let settings = GeneralSettings::new(&dir.0);
        assert!(settings.set_keep_in_tray(false).is_err());
        assert!(settings.keep_in_tray());
    }

    #[test]
    fn a_clicked_notification_maps_to_its_message_once() {
        let targets = NotificationTargets::default();
        let message = MessageRef {
            account_id: "acc".into(),
            folder: "INBOX".into(),
            uid_validity: 7,
            uid: 42,
        };
        let one = targets.register("acc", Some(message.clone()));
        let group = targets.register("acc", None);
        assert_ne!(one, group);
        assert_eq!(targets.take(one), Some(OpenTarget::Message(message)));
        assert_eq!(targets.take(one), None);
        assert_eq!(
            targets.take(group),
            Some(OpenTarget::Folder {
                account_id: "acc".into(),
                folder: "INBOX".into()
            })
        );
        assert_eq!(targets.take(9999), None);
    }

    #[test]
    fn the_open_target_the_interface_receives_names_the_generation_or_only_the_folder() {
        let message = MessageRef {
            account_id: "acc".into(),
            folder: "INBOX".into(),
            uid_validity: 7,
            uid: 42,
        };
        assert_eq!(
            serde_json::to_value(OpenTarget::Message(message)).unwrap(),
            serde_json::json!({ "kind": "message", "accountId": "acc", "folder": "INBOX", "uidValidity": 7, "uid": 42 })
        );
        assert_eq!(
            serde_json::to_value(OpenTarget::Folder {
                account_id: "acc".into(),
                folder: "INBOX".into()
            })
            .unwrap(),
            serde_json::json!({ "kind": "folder", "accountId": "acc", "folder": "INBOX" })
        );
    }

    #[test]
    fn a_cancel_or_a_newer_request_makes_the_quit_fallback_stale() {
        let quit = QuitState::default();
        let first = quit.request();
        assert!(quit.is_current(first));
        quit.cancel();
        assert!(!quit.is_current(first));
        let second = quit.request();
        let third = quit.request();
        assert!(!quit.is_current(second));
        assert!(quit.is_current(third));
    }

    #[test]
    fn only_the_newest_targets_are_remembered() {
        let targets = NotificationTargets::default();
        let at = |uid: u32| {
            Some(MessageRef {
                account_id: "acc".into(),
                folder: "INBOX".into(),
                uid_validity: 7,
                uid,
            })
        };
        let first = targets.register("acc", at(1));
        for uid in 2..=(MAX_TARGETS as u32 + 1) {
            targets.register("acc", at(uid));
        }
        assert_eq!(targets.take(first), None);
    }
}
