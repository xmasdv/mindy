//! The desktop shell: the notification-area (tray) icon, closing to the
//! tray, launching minimized at login and opening Mindy from a notification.
//!
//! The only thing saved is the "keep in tray" switch, in `general.json` in
//! the app config directory. The "start with Windows" choice lives in the
//! operating system (the autostart entry) and is read back from there.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};

use serde::{Deserialize, Serialize};
use tauri::menu::{Menu, MenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{AppHandle, Emitter, Manager, State, WebviewWindow};
use tauri_plugin_autostart::ManagerExt;

use crate::error::{AppError, AppResult};
use crate::language::{Language, Locale};
use crate::message_ref::MessageRef;

const FILE_NAME: &str = "general.json";
const TRAY_ID: &str = "main";
pub const MAIN_WINDOW: &str = "main";
pub const COMPOSE_WINDOW_PREFIX: &str = "compose-";
pub const MESSAGE_WINDOW_PREFIX: &str = "message-";
static NEXT_COMPOSE_ID: AtomicU64 = AtomicU64::new(1);
static NEXT_MESSAGE_ID: AtomicU64 = AtomicU64::new(1);
static EXITING: AtomicBool = AtomicBool::new(false);

pub fn is_exiting() -> bool {
    EXITING.load(Ordering::Acquire)
}

pub fn compose_window_label(n: u64) -> String {
    format!("{COMPOSE_WINDOW_PREFIX}{n}")
}

pub fn is_compose_window(label: &str) -> bool {
    label
        .strip_prefix(COMPOSE_WINDOW_PREFIX)
        .is_some_and(|rest| !rest.is_empty() && rest.bytes().all(|b| b.is_ascii_digit()))
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ComposeWindowOptions {
    pub handoff_id: Option<String>,
    pub draft_folder: Option<String>,
    pub draft_uid: Option<u32>,
    pub draft_uid_validity: Option<u32>,
    pub mode: Option<String>,
    pub source_folder: Option<String>,
    pub source_uid: Option<u32>,
    pub source_uid_validity: Option<u32>,
}

pub fn compose_window_route(account_id: &str, options: Option<&ComposeWindowOptions>) -> String {
    let mut query = url::form_urlencoded::Serializer::new(String::new());
    query.append_pair("accountId", account_id);
    if let Some(opts) = options {
        if let Some(handoff_id) = opts.handoff_id.as_deref().filter(|s| !s.is_empty()) {
            query.append_pair("handoffId", handoff_id);
        }
        if let Some(folder) = opts.draft_folder.as_deref().filter(|s| !s.is_empty()) {
            query.append_pair("draftFolder", folder);
            if let Some(uid) = opts.draft_uid {
                query.append_pair("draftUid", &uid.to_string());
            }
            if let Some(uid_validity) = opts.draft_uid_validity {
                query.append_pair("draftUidValidity", &uid_validity.to_string());
            }
        }
        if let Some(mode) = opts
            .mode
            .as_deref()
            .filter(|s| matches!(*s, "reply" | "replyAll" | "forward"))
        {
            query.append_pair("mode", mode);
        }
        if let Some(folder) = opts.source_folder.as_deref().filter(|s| !s.is_empty()) {
            query.append_pair("sourceFolder", folder);
            if let Some(uid) = opts.source_uid {
                query.append_pair("sourceUid", &uid.to_string());
            }
            if let Some(uid_validity) = opts.source_uid_validity {
                query.append_pair("sourceUidValidity", &uid_validity.to_string());
            }
        }
    }
    format!("/compose?{}", query.finish())
}

pub(crate) fn is_allowed_app_navigation(url: &tauri::Url) -> bool {
    // WebKit (macOS/Linux) invokes `on_navigation` for `<iframe srcdoc>` subframes
    // used by the sanitized email reader and printing. `about:blank` stays blocked.
    if url.as_str() == "about:srcdoc" {
        return true;
    }
    if !url.username().is_empty() || url.password().is_some() {
        return false;
    }
    match (url.scheme(), url.host_str()) {
        ("tauri", Some("localhost")) => url.port().is_none(),
        ("http" | "https", Some("tauri.localhost")) => url.port().is_none(),
        #[cfg(debug_assertions)]
        ("http", Some("localhost" | "127.0.0.1")) => url.port() == Some(1420),
        _ => false,
    }
}

fn apply_window_chrome<'a, R: tauri::Runtime, M: Manager<R>>(
    builder: tauri::WebviewWindowBuilder<'a, R, M>,
) -> tauri::WebviewWindowBuilder<'a, R, M> {
    #[cfg(target_os = "macos")]
    {
        builder
            .decorations(true)
            .title_bar_style(tauri::TitleBarStyle::Overlay)
            .hidden_title(true)
    }
    #[cfg(not(target_os = "macos"))]
    {
        builder.decorations(false)
    }
}

#[tauri::command]
pub async fn open_compose_window(
    app: AppHandle,
    account_id: String,
    options: Option<ComposeWindowOptions>,
) -> AppResult<String> {
    let label = compose_window_label(NEXT_COMPOSE_ID.fetch_add(1, Ordering::Relaxed));
    let route = compose_window_route(&account_id, options.as_ref());
    let builder =
        tauri::WebviewWindowBuilder::new(&app, &label, tauri::WebviewUrl::App(route.into()))
            .title("Mindy")
            .transparent(true)
            .resizable(true)
            .inner_size(760.0, 680.0)
            .min_inner_size(560.0, 480.0)
            .center()
            .visible(true)
            .on_navigation(is_allowed_app_navigation);
    apply_window_chrome(builder)
        .build()
        .map_err(|e| AppError::Storage(e.to_string()))?;
    Ok(label)
}

#[tauri::command]
pub fn focus_compose_window(app: AppHandle, label: String) -> bool {
    if !is_compose_window(&label) {
        return false;
    }
    let Some(window) = app.get_webview_window(&label) else {
        return false;
    };
    let _ = window.show();
    let _ = window.unminimize();
    let _ = window.set_focus();
    true
}

#[tauri::command]
pub fn list_compose_windows(app: AppHandle) -> Vec<String> {
    app.webview_windows()
        .keys()
        .filter(|label| is_compose_window(label))
        .cloned()
        .collect()
}

pub fn message_window_label(n: u64) -> String {
    format!("{MESSAGE_WINDOW_PREFIX}{n}")
}

pub fn is_message_window(label: &str) -> bool {
    label
        .strip_prefix(MESSAGE_WINDOW_PREFIX)
        .is_some_and(|rest| !rest.is_empty() && rest.bytes().all(|b| b.is_ascii_digit()))
}

pub fn message_window_route(message: &MessageRef) -> String {
    let enc = |s: &str| -> String { url::form_urlencoded::byte_serialize(s.as_bytes()).collect() };
    format!(
        "/message?accountId={}&folder={}&uidValidity={}&uid={}",
        enc(&message.account_id),
        enc(&message.folder),
        message.uid_validity,
        message.uid,
    )
}

pub fn local_eml_window_route(local_id: &str) -> String {
    let mut query = url::form_urlencoded::Serializer::new(String::new());
    query.append_pair("localEmlId", local_id);
    format!("/message?{}", query.finish())
}

#[tauri::command]
pub async fn open_message_window(app: AppHandle, message: MessageRef) -> AppResult<String> {
    let label = message_window_label(NEXT_MESSAGE_ID.fetch_add(1, Ordering::Relaxed));
    let route = message_window_route(&message);
    let builder =
        tauri::WebviewWindowBuilder::new(&app, &label, tauri::WebviewUrl::App(route.into()))
            .title("Mindy")
            .transparent(true)
            .resizable(true)
            .inner_size(820.0, 680.0)
            .min_inner_size(560.0, 480.0)
            .center()
            .visible(true)
            .on_navigation(is_allowed_app_navigation);
    apply_window_chrome(builder)
        .build()
        .map_err(|e| AppError::Storage(e.to_string()))?;
    Ok(label)
}

#[tauri::command]
pub async fn open_local_eml_window(
    app: AppHandle,
    store: State<'_, crate::os_open::LocalEmlStore>,
    local_id: String,
) -> AppResult<String> {
    if !store.contains(&local_id) {
        return Err(AppError::NotFound(crate::error::not_found::MESSAGE));
    }
    let label = message_window_label(NEXT_MESSAGE_ID.fetch_add(1, Ordering::Relaxed));
    let route = local_eml_window_route(&local_id);
    let builder =
        tauri::WebviewWindowBuilder::new(&app, &label, tauri::WebviewUrl::App(route.into()))
            .title("Mindy")
            .transparent(true)
            .resizable(true)
            .inner_size(820.0, 680.0)
            .min_inner_size(560.0, 480.0)
            .center()
            .visible(true)
            .on_navigation(is_allowed_app_navigation);
    apply_window_chrome(builder)
        .build()
        .map_err(|e| AppError::Storage(e.to_string()))?;
    store.bind_window(&label, &local_id);
    Ok(label)
}

#[tauri::command]
pub fn focus_message_window(app: AppHandle, label: String) -> bool {
    if !is_message_window(&label) {
        return false;
    }
    let Some(window) = app.get_webview_window(&label) else {
        return false;
    };
    let _ = window.show();
    let _ = window.unminimize();
    let _ = window.set_focus();
    true
}

#[tauri::command]
pub fn list_message_windows(app: AppHandle) -> Vec<String> {
    app.webview_windows()
        .keys()
        .filter(|label| is_message_window(label))
        .cloned()
        .collect()
}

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

fn is_true(v: &bool) -> bool {
    *v
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Settings {
    pub keep_in_tray: bool,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub conversations: bool,
    #[serde(skip_serializing_if = "is_true")]
    pub list_authenticity_marker: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            keep_in_tray: true,
            conversations: false,
            list_authenticity_marker: true,
        }
    }
}

/// Live general settings persisted to `general.json` (`keep_in_tray`, `conversations`,
/// `list_authenticity_marker`).
pub struct GeneralSettings {
    path: PathBuf,
    write_lock: Mutex<()>,
    keep_in_tray: AtomicBool,
    conversations: AtomicBool,
    list_authenticity_marker: AtomicBool,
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
            write_lock: Mutex::new(()),
            keep_in_tray: AtomicBool::new(settings.keep_in_tray),
            conversations: AtomicBool::new(settings.conversations),
            list_authenticity_marker: AtomicBool::new(settings.list_authenticity_marker),
        }
    }

    pub fn keep_in_tray(&self) -> bool {
        self.keep_in_tray.load(Ordering::Relaxed)
    }

    pub fn conversations(&self) -> bool {
        self.conversations.load(Ordering::Relaxed)
    }

    pub fn list_authenticity_marker(&self) -> bool {
        self.list_authenticity_marker.load(Ordering::Relaxed)
    }

    fn persist(&self, next: Settings) -> AppResult<()> {
        let json =
            serde_json::to_vec_pretty(&next).map_err(|e| AppError::Storage(e.to_string()))?;
        crate::store::write_atomic(&self.path, &json)?;
        self.keep_in_tray
            .store(next.keep_in_tray, Ordering::Relaxed);
        self.conversations
            .store(next.conversations, Ordering::Relaxed);
        self.list_authenticity_marker
            .store(next.list_authenticity_marker, Ordering::Relaxed);
        Ok(())
    }

    /// Saves first; the live value only changes once the file is written.
    pub fn set_keep_in_tray(&self, keep: bool) -> AppResult<()> {
        let _guard = crate::state::lock(&self.write_lock);
        self.persist(Settings {
            keep_in_tray: keep,
            conversations: self.conversations(),
            list_authenticity_marker: self.list_authenticity_marker(),
        })
    }

    /// Saves the conversation-grouping preference; the live value changes once written.
    pub fn set_conversations(&self, enabled: bool) -> AppResult<()> {
        let _guard = crate::state::lock(&self.write_lock);
        self.persist(Settings {
            keep_in_tray: self.keep_in_tray(),
            conversations: enabled,
            list_authenticity_marker: self.list_authenticity_marker(),
        })
    }

    /// Saves the Inbox unverified-sender list marker preference; the live value changes once written.
    pub fn set_list_authenticity_marker(&self, enabled: bool) -> AppResult<()> {
        let _guard = crate::state::lock(&self.write_lock);
        self.persist(Settings {
            keep_in_tray: self.keep_in_tray(),
            conversations: self.conversations(),
            list_authenticity_marker: enabled,
        })
    }
}

/// What the interface opens when a notification is clicked: a message, bound
/// to its folder generation (`{ kind: "message", accountId, folder, uidValidity,
/// uid }`), or only a folder (`{ kind: "folder", accountId, folder }`, a grouped
/// notice: nothing is read by UID, so no generation is involved).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
#[cfg_attr(test, derive(ts_rs::TS))]
#[cfg_attr(test, ts(rename = "OpenMessageTarget"))]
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

    /// Drops every remembered notification target belonging to an account.
    pub fn forget_account(&self, account_id: &str) {
        crate::state::lock(&self.inner)
            .1
            .retain(|_, target| match target {
                OpenTarget::Message(m) => m.account_id != account_id,
                OpenTarget::Folder { account_id: id, .. } => id != account_id,
            });
    }
}

/// Tray Quit asks the interface to check its send ownership. There is no forced exit or retry.
pub fn request_quit(app: &AppHandle) {
    if app.get_webview_window(MAIN_WINDOW).is_some() {
        let _ = app.emit("shell:quit-requested", ());
    } else {
        EXITING.store(true, Ordering::Release);
        app.exit(0);
    }
}

/// The interface finished (or has nothing pending): exit now.
#[tauri::command]
pub fn quit_app(app: AppHandle) {
    EXITING.store(true, Ordering::Release);
    app.exit(0);
}

/// A send is in progress: keep the app open and bring its notice forward.
#[tauri::command]
pub fn cancel_quit(app: AppHandle) {
    show_main(&app);
}

/// The unread total shown in the tray tooltip.
#[derive(Default)]
pub struct TrayState {
    unread: AtomicU32,
}

/// Shows the main window, restores it when minimized, applies any pending
/// initial maximize state, and focuses it.
pub fn show_main(app: &AppHandle) {
    if let Some(window) = app.get_webview_window(MAIN_WINDOW) {
        let _ = window.show();
        if window.is_minimized().unwrap_or(false) {
            let _ = window.unminimize();
        }
        if app
            .try_state::<crate::window_placement::WindowPlacement>()
            .is_some_and(|p| p.take_pending_maximize())
        {
            let _ = window.maximize();
        }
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
#[cfg_attr(test, derive(ts_rs::TS))]
#[cfg_attr(test, ts(rename = "GeneralSettings"))]
pub struct GeneralView {
    pub keep_in_tray: bool,
    pub autostart: bool,
    pub conversations: bool,
}

#[tauri::command]
pub fn get_general_settings(app: AppHandle, settings: State<'_, GeneralSettings>) -> GeneralView {
    GeneralView {
        keep_in_tray: settings.keep_in_tray(),
        autostart: app.autolaunch().is_enabled().unwrap_or(false),
        conversations: settings.conversations(),
    }
}

#[tauri::command]
pub fn set_keep_in_tray(settings: State<'_, GeneralSettings>, enabled: bool) -> AppResult<()> {
    settings.set_keep_in_tray(enabled)
}

#[tauri::command]
pub fn set_conversations(settings: State<'_, GeneralSettings>, enabled: bool) -> AppResult<()> {
    settings.set_conversations(enabled)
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

/// Reads `EnableTransparency` from `reg query` output. Defaults to `true` when
/// absent or malformed so unexpected output does not disable Windows 11 Mica.
pub fn parse_transparency_reg(stdout: &str) -> bool {
    let Some(line) = stdout.lines().find(|l| l.contains("EnableTransparency")) else {
        return true;
    };
    !matches!(line.split_whitespace().last(), Some("0x0"))
}

#[cfg(windows)]
fn windows_transparency_enabled() -> bool {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    std::process::Command::new("reg")
        .args([
            "query",
            "HKCU\\Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize",
            "/v",
            "EnableTransparency",
        ])
        .creation_flags(CREATE_NO_WINDOW)
        .output()
        .ok()
        .map(|o| parse_transparency_reg(&String::from_utf8_lossy(&o.stdout)))
        .unwrap_or(true)
}

/// Enables or clears the native Windows 11 Mica backdrop on the calling window.
/// Returns `true` only when native translucency is actually active.
#[tauri::command]
pub fn set_window_backdrop(window: WebviewWindow, translucent: bool, dark: bool) -> bool {
    #[cfg(windows)]
    {
        use tauri::window::{Effect, EffectsBuilder};
        if translucent && windows_transparency_enabled() {
            let effect = if dark {
                Effect::MicaDark
            } else {
                Effect::MicaLight
            };
            return window
                .set_effects(Some(EffectsBuilder::new().effect(effect).build()))
                .is_ok();
        }
        let _ = window.set_effects(None);
        false
    }
    #[cfg(not(windows))]
    {
        let _ = (translucent, dark);
        let _ = window.set_effects(None);
        false
    }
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
    fn conversations_defaults_off_and_round_trips() {
        let dir = TempDir::new();
        let settings = GeneralSettings::new(&dir.0);
        assert!(!settings.conversations());
        settings.set_conversations(true).unwrap();
        assert!(settings.conversations());
        assert!(GeneralSettings::new(&dir.0).conversations());
        settings.set_conversations(false).unwrap();
        assert!(!GeneralSettings::new(&dir.0).conversations());
    }

    #[test]
    fn list_authenticity_marker_defaults_on_and_round_trips() {
        let dir = TempDir::new();
        let settings = GeneralSettings::new(&dir.0);
        assert!(settings.list_authenticity_marker());
        settings.set_list_authenticity_marker(false).unwrap();
        assert!(!settings.list_authenticity_marker());
        assert!(!GeneralSettings::new(&dir.0).list_authenticity_marker());
        settings.set_list_authenticity_marker(true).unwrap();
        assert!(GeneralSettings::new(&dir.0).list_authenticity_marker());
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

    #[test]
    fn forgetting_an_account_drops_its_message_and_folder_targets_only() {
        let targets = NotificationTargets::default();
        let msg = |account: &str, uid: u32| MessageRef {
            account_id: account.into(),
            folder: "INBOX".into(),
            uid_validity: 7,
            uid,
        };
        let a_msg = targets.register("a1", Some(msg("a1", 1)));
        let a_folder = targets.register("a1", None);
        let b_msg = targets.register("a2", Some(msg("a2", 2)));
        let b_folder = targets.register("a2", None);

        targets.forget_account("a1");

        assert_eq!(targets.take(a_msg), None);
        assert_eq!(targets.take(a_folder), None);
        assert_eq!(targets.take(b_msg), Some(OpenTarget::Message(msg("a2", 2))));
        assert_eq!(
            targets.take(b_folder),
            Some(OpenTarget::Folder {
                account_id: "a2".into(),
                folder: "INBOX".into(),
            })
        );
    }

    #[test]
    fn transparency_registry_parser_handles_on_off_and_missing() {
        let on = "\r\nHKEY_CURRENT_USER\\Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize\r\n    EnableTransparency    REG_DWORD    0x1\r\n\r\n";
        let off = "\r\nHKEY_CURRENT_USER\\Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize\r\n    EnableTransparency    REG_DWORD    0x0\r\n\r\n";
        let malformed = "    EnableTransparency    REG_DWORD    nope\r\n";
        assert!(parse_transparency_reg(on));
        assert!(!parse_transparency_reg(off));
        assert!(parse_transparency_reg(""));
        assert!(parse_transparency_reg(malformed));
    }

    #[test]
    fn compose_window_labels_and_routes_are_well_formed() {
        assert_eq!(compose_window_label(1), "compose-1");
        assert_eq!(compose_window_label(42), "compose-42");

        assert!(is_compose_window("compose-1"));
        assert!(is_compose_window("compose-999"));
        assert!(!is_compose_window("main"));
        assert!(!is_compose_window("compose-"));
        assert!(!is_compose_window("compose-abc"));
        assert!(!is_compose_window("compose-1a"));
        assert!(!is_compose_window(""));

        assert_eq!(
            compose_window_route("acc-1", None),
            "/compose?accountId=acc-1"
        );
        assert_eq!(
            compose_window_route("a+b@c.com", None),
            "/compose?accountId=a%2Bb%40c.com"
        );
        assert_eq!(
            compose_window_route(
                "acc-1",
                Some(&ComposeWindowOptions {
                    handoff_id: Some("h-1".to_string()),
                    ..Default::default()
                })
            ),
            "/compose?accountId=acc-1&handoffId=h-1"
        );
        assert_eq!(
            compose_window_route(
                "acc-1",
                Some(&ComposeWindowOptions {
                    draft_folder: Some("Drafts".to_string()),
                    draft_uid: Some(42),
                    draft_uid_validity: Some(7),
                    ..Default::default()
                })
            ),
            "/compose?accountId=acc-1&draftFolder=Drafts&draftUid=42&draftUidValidity=7"
        );
    }

    #[test]
    fn message_window_labels_and_routes_are_well_formed() {
        assert_eq!(message_window_label(1), "message-1");
        assert_eq!(message_window_label(42), "message-42");

        assert!(is_message_window("message-1"));
        assert!(is_message_window("message-999"));
        assert!(!is_message_window("main"));
        assert!(!is_message_window("compose-1"));
        assert!(!is_message_window("message-"));
        assert!(!is_message_window("message-abc"));
        assert!(!is_message_window("message-1a"));
        assert!(!is_message_window(""));

        let message = MessageRef {
            account_id: "a+b@c.com".into(),
            folder: "INBOX/Sub & Co".into(),
            uid_validity: 7,
            uid: 42,
        };
        assert_eq!(
            message_window_route(&message),
            "/message?accountId=a%2Bb%40c.com&folder=INBOX%2FSub+%26+Co&uidValidity=7&uid=42"
        );
        assert_eq!(
            local_eml_window_route("abc-123"),
            "/message?localEmlId=abc-123"
        );
    }

    #[test]
    fn allowed_app_navigation_accepts_only_mindy_origins_and_srcdoc() {
        let parse = |raw: &str| tauri::Url::parse(raw).expect(raw);

        for allowed in [
            "tauri://localhost/",
            "tauri://localhost/compose?accountId=1",
            "https://tauri.localhost/",
            "http://tauri.localhost/message?uid=42",
            "about:srcdoc",
        ] {
            assert!(
                is_allowed_app_navigation(&parse(allowed)),
                "expected {allowed} to be allowed"
            );
        }

        #[cfg(debug_assertions)]
        {
            assert!(is_allowed_app_navigation(&parse("http://localhost:1420/")));
            assert!(is_allowed_app_navigation(&parse(
                "http://127.0.0.1:1420/compose"
            )));
            assert!(!is_allowed_app_navigation(&parse(
                "http://user@localhost:1420/"
            )));
        }
        #[cfg(not(debug_assertions))]
        {
            assert!(!is_allowed_app_navigation(&parse("http://localhost:1420/")));
            assert!(!is_allowed_app_navigation(&parse(
                "http://127.0.0.1:1420/compose"
            )));
        }

        for blocked in [
            "https://example.com/",
            "http://wa.me/123456",
            "mailto:user@example.com",
            "javascript:alert(1)",
            "file:///etc/passwd",
            "file://localhost/etc/passwd",
            "data:text/html,<h1>hi</h1>",
            "blob:https://tauri.localhost/550e8400-e29b-41d4-a716-446655440000",
            "about:blank",
            "https://tauri.localhost.evil.com/",
            "http://tauri.localhost.evil.com/",
            "tauri://evil.com/",
            "tauri://localhost.evil.com/",
            "https://tauri.localhost:9999/",
            "http://tauri.localhost:9999/",
            "tauri://localhost:9999/",
            "https://user@tauri.localhost/",
            "https://user:pass@tauri.localhost/",
            "http://user@tauri.localhost/",
            "tauri://user@localhost/",
            "http://localhost:9999/",
            "https://localhost:1420/",
        ] {
            assert!(
                !is_allowed_app_navigation(&parse(blocked)),
                "expected {blocked} to be rejected"
            );
        }
    }
}
