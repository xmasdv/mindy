mod attachment_open;
mod attachment_safety;
pub mod autodiscover;
pub mod brand_logos;
pub mod cache;
pub mod calendar;
pub mod commands;
pub mod compose;
pub mod contacts;
pub mod conversations;
pub mod cross_move;
mod css;
pub mod drafts;
pub mod error;
pub mod folder_management;
pub mod forget;
pub mod host_guard;
pub mod identities;
pub mod imap;
pub mod json_store;
pub mod keychain;
pub mod language;
pub mod logging;
pub mod message_ref;
pub mod model;
pub mod notifications;
pub mod oauth;
pub mod os_open;
pub mod paging;
pub mod preview;
pub mod rules;
mod safe_http;
pub mod sanitize;
pub mod sealed_store;
pub mod search;
pub mod shell;
pub mod signature_images;
pub mod signatures;
pub mod smtp;
pub mod state;
pub mod store;
pub mod subscriptions;
pub mod taskbar_badge;
#[cfg(test)]
pub(crate) mod test_support;
mod tls;
pub mod trusted;
#[cfg(test)]
mod ts_bindings;
pub mod undo_move;
pub mod unified;
pub mod watch;
pub mod window_placement;

use std::sync::Arc;

use base64::Engine;
use tauri::{Emitter, Manager};
use tauri_plugin_notification::NotificationExt;

/// A second launch brings the running window forward, except the --minimized
/// login launch, which must stay quiet in the tray.
fn second_launch_shows_window(args: &[String]) -> bool {
    !shell::launched_minimized(args.iter().cloned())
}

fn updater_trusted(config: Option<&serde_json::Value>) -> bool {
    let Some(config) = config else { return false };
    let key = config.get("pubkey").and_then(|v| v.as_str()).unwrap_or("");
    let endpoints = config.get("endpoints").and_then(|v| v.as_array());
    let key_valid = base64::engine::general_purpose::STANDARD
        .decode(key)
        .ok()
        .and_then(|bytes| String::from_utf8(bytes).ok())
        .is_some_and(|text| minisign_verify::PublicKey::decode(&text).is_ok());
    key_valid
        && endpoints.is_some_and(|items| {
            !items.is_empty()
                && items.iter().all(|item| {
                    item.as_str()
                        .and_then(|s| url::Url::parse(s).ok())
                        .is_some_and(|url| {
                            url.scheme() == "https"
                                && url.host_str().is_some()
                                && url.username().is_empty()
                                && url.password().is_none()
                        })
                })
        })
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
enum UpdaterFailureStep {
    Check,
    Download,
    Install,
}

impl UpdaterFailureStep {
    const fn log_note(self) -> &'static str {
        match self {
            Self::Check => "update check failed",
            Self::Download => "update download failed",
            Self::Install => "update install failed",
        }
    }
}

#[tauri::command]
fn updater_configured(app: tauri::AppHandle) -> bool {
    updater_trusted(app.config().plugins.0.get("updater"))
}

#[tauri::command]
fn log_updater_failure(step: UpdaterFailureStep) {
    logging::log_note("-", logging::Stage::Updater, step.log_note());
}

/// Installs the process-wide TLS provider (ring only). reqwest and the IMAP
/// client read it; an error means one is already installed, so calling this
/// again is harmless. ring is a deliberate choice (no aws-lc-rs C build), so
/// its deprecation for lacking post-quantum key exchange is accepted for now.
pub(crate) fn install_tls_provider() {
    #[allow(deprecated)]
    let _ = rustls::crypto::ring::default_provider().install_default();
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    install_tls_provider();

    let builder = tauri::Builder::default();
    // One Mindy per user: it is the only writer of the local header index, so
    // cross-process races on the cache files cannot happen. A second launch
    // exits at once; the running instance comes forward unless the launch was
    // the --minimized login start. Registered first, as the plugin requires.
    #[cfg(desktop)]
    let builder = builder.plugin(tauri_plugin_single_instance::init(|app, args, _cwd| {
        let inputs = os_open::classify_launch_args(args.get(1..).unwrap_or(&[]));
        let handled = os_open::handle_inputs(app, inputs);
        if handled || second_launch_shows_window(&args) {
            shell::show_main(app);
        }
    }));
    builder
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_notification::init())
        // A login launch passes --minimized so Mindy starts in the tray.
        .plugin(tauri_plugin_autostart::init(
            tauri_plugin_autostart::MacosLauncher::LaunchAgent,
            Some(vec![shell::MINIMIZED_FLAG]),
        ))
        .plugin(
            tauri::plugin::Builder::<tauri::Wry, ()>::new("nav-guard")
                .on_navigation(|_webview, url| shell::is_allowed_app_navigation(url))
                .build(),
        )
        .on_window_event(|window, event| {
            match event {
                // Closing the main window either keeps Mindy in the tray or routes through quit coordination.
                tauri::WindowEvent::CloseRequested { api, .. }
                    if window.label() == shell::MAIN_WINDOW && !shell::is_exiting() =>
                {
                    if let Some(placement) = window.try_state::<window_placement::WindowPlacement>()
                    {
                        placement.flush();
                    }
                    api.prevent_close();
                    if window
                        .try_state::<shell::GeneralSettings>()
                        .is_some_and(|s| s.keep_in_tray())
                    {
                        let _ = window.hide();
                    } else {
                        shell::request_quit(window.app_handle());
                    }
                }
                tauri::WindowEvent::Moved(pos) if window.label() == shell::MAIN_WINDOW => {
                    if let Some(placement) = window.try_state::<window_placement::WindowPlacement>()
                    {
                        placement.on_moved(window.app_handle(), window, *pos);
                    }
                }
                tauri::WindowEvent::Resized(size) if window.label() == shell::MAIN_WINDOW => {
                    if let Some(placement) = window.try_state::<window_placement::WindowPlacement>()
                    {
                        placement.on_resized(window.app_handle(), window, *size);
                    }
                }
                tauri::WindowEvent::Destroyed if shell::is_compose_window(window.label()) => {
                    let _ = window
                        .app_handle()
                        .emit("compose:window-closed", window.label());
                }
                tauri::WindowEvent::Destroyed if shell::is_message_window(window.label()) => {
                    if let Some(store) = window.try_state::<os_open::LocalEmlStore>() {
                        store.remove_by_window(window.label());
                    }
                    let _ = window
                        .app_handle()
                        .emit("message:window-closed", window.label());
                }
                _ => {}
            }
        })
        .setup(|app| {
            // Attachments opened in earlier runs are no longer needed.
            attachment_open::clean(&attachment_open::open_root());
            #[cfg(desktop)]
            if updater_trusted(app.config().plugins.0.get("updater")) {
                app.handle()
                    .plugin(tauri_plugin_updater::Builder::new().build())?;
            }
            if let Ok(log_dir) = app.path().app_log_dir() {
                logging::init(&log_dir);
            }
            let dir = app.path().app_config_dir()?;
            let store = store::AccountStore::new(&dir);
            let accounts = store.load().unwrap_or_else(|e| {
                logging::log_error("-", logging::Stage::Startup, &e);
                Vec::new()
            });
            app.manage(trusted::TrustedSenders::new(&dir));
            app.manage(signatures::SignatureStore::new(&dir));
            app.manage(identities::IdentityStore::new(&dir));
            app.manage(rules::RuleStore::new(&dir));
            let account_ids: Vec<String> = accounts.iter().map(|a| a.id.clone()).collect();
            let secrets: Arc<dyn keychain::SecretStore> = Arc::new(keychain::KeyringStore);
            // Encrypted header index; its key lives in the OS credential store.
            let keys: Arc<dyn cache::KeyProvider> =
                Arc::new(cache::KeychainKey::new(secrets.clone()));
            // Brand logos share that key: their index is encrypted too.
            app.manage(brand_logos::BrandLogos::new(
                &dir,
                &brand_logos::logos_dir(&app.config().identifier),
                keys.clone(),
            ));
            let header_cache = cache::CacheStore::new(&app.path().app_data_dir()?, keys);
            if let Err(e) = header_cache.retain_accounts(&account_ids) {
                logging::log_error("-", logging::Stage::HeaderIndex, &e);
            }
            app.manage(header_cache);
            // The address book (2.0 #229): sealed under its own key; its settings are plain JSON.
            app.manage(contacts::store::ContactStore::new(
                &app.path().app_data_dir()?,
                secrets.clone(),
            ));
            app.manage(contacts::settings::store(&dir));
            app.manage(contacts::import_session::ImportSessions::default());
            app.manage(undo_move::UndoHistory::default());
            let app_state = state::AppState::new(store, accounts, secrets);
            let rate_limit_handle = app.handle().clone();
            app_state.set_rate_limit_listener(move |account_id, retry_at_ms| {
                let event = watch::RateLimitEvent {
                    account_id: account_id.to_string(),
                    retry_at_ms,
                };
                if rate_limit_handle.emit("mail:rate-limit", event).is_err() {
                    logging::log_note(
                        account_id,
                        logging::Stage::Watch,
                        "could not tell the interface",
                    );
                }
            });
            app.manage(app_state);
            notifications::register_app_id(&app.config().identifier);
            app.manage(notifications::NotificationSettings::new(
                notifications::SettingsStore::new(&dir),
            ));
            app.manage(language::Language::new(&dir));
            app.manage(shell::GeneralSettings::new(&dir));
            let placement = window_placement::WindowPlacement::new(&dir);
            if let Some(main_window) = app.get_webview_window(shell::MAIN_WINDOW) {
                placement.apply_on_startup(&main_window);
            }
            app.manage(placement);
            app.manage(shell::NotificationTargets::default());
            app.manage(shell::TrayState::default());
            let local_emls = os_open::LocalEmlStore::default();
            let pending_opens = os_open::PendingOsOpens::default();
            let cold_args: Vec<String> = std::env::args().skip(1).collect();
            let cold_inputs = os_open::classify_launch_args(&cold_args);
            os_open::ingest_cold_start(cold_inputs, &local_emls, &pending_opens);
            app.manage(local_emls);
            app.manage(pending_opens);
            // Clicking a desktop notification brings Mindy forward and opens its message.
            let handle = app.handle().clone();
            app.notification().on_action(move |performed| {
                if performed.action_id() == "tap" {
                    shell::notification_clicked(&handle, performed.notification().map(|n| n.id()));
                }
            })?;
            // The window starts hidden; a login launch (--minimized) keeps it in the
            // tray. Without a tray icon it is always shown so Mindy stays reachable.
            let tray = shell::create_tray(app.handle());
            if tray.is_err() {
                logging::log_note("-", logging::Stage::Tray, "could not create the tray icon");
            }
            if tray.is_err() || !shell::launched_minimized(std::env::args()) {
                shell::show_main(app.handle());
            }
            // One background INBOX watcher per account (IMAP IDLE), deferred briefly
            // so interactive boot (`list_folders` + `list_messages("INBOX")`) runs first.
            let watchers = watch::Watchers::default();
            for id in &account_ids {
                watchers.start_deferred(app.handle(), id, watch::BOOT_WATCH_DELAY);
            }
            watchers.watch_clock();
            app.manage(watchers);
            app.manage(state::Keepalive::spawn(app.handle().clone()));
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            updater_configured,
            log_updater_failure,
            shell::get_general_settings,
            shell::set_keep_in_tray,
            shell::set_conversations,
            shell::set_autostart,
            shell::set_tray_unread,
            shell::set_window_backdrop,
            shell::open_compose_window,
            shell::focus_compose_window,
            shell::list_compose_windows,
            shell::open_message_window,
            shell::open_local_eml_window,
            shell::focus_message_window,
            shell::list_message_windows,
            os_open::take_pending_os_opens,
            os_open::get_local_eml,
            os_open::close_local_eml,
            shell::quit_app,
            shell::cancel_quit,
            commands::accounts::list_accounts,
            commands::accounts::google_sign_in_available,
            commands::accounts::microsoft_sign_in_available,
            commands::accounts::discover_mail_settings,
            commands::accounts::add_password_account,
            commands::accounts::add_google_account,
            commands::accounts::add_microsoft_account,
            commands::accounts::update_account,
            commands::accounts::retry_account,
            commands::accounts::reauth_account,
            commands::accounts::cancel_sign_in,
            commands::accounts::auth_paused_accounts,
            commands::accounts::rate_limited_accounts,
            commands::accounts::reorder_accounts,
            commands::accounts::remove_account,
            commands::accounts::set_check_interval,
            commands::folders::list_folders,
            commands::folders::get_special_folders,
            commands::folders::set_special_folders,
            commands::folders::create_folder,
            commands::folders::rename_folder,
            commands::folders::delete_folder,
            commands::folders::move_folder,
            commands::folders::folder_snapshot,
            commands::folders::empty_folder,
            commands::folders::mark_folder_read,
            commands::messages::list_messages,
            commands::messages::cached_messages,
            commands::conversations::list_conversations,
            commands::conversations::conversation_members,
            commands::conversations::conversation_action,
            commands::settings::get_header_cache_enabled,
            commands::settings::set_header_cache_enabled,
            commands::settings::clear_header_cache,
            commands::folders::folder_status,
            commands::messages::list_unified_inbox,
            commands::messages::search_unified,
            commands::messages::search_all,
            commands::settings::read_language,
            commands::settings::set_language,
            commands::settings::get_notifications_enabled,
            commands::settings::set_notifications_enabled,
            commands::settings::set_taskbar_badge,
            commands::settings::get_notification_sound,
            commands::privacy::get_sender_logo,
            commands::privacy::get_brand_logos_enabled,
            commands::privacy::set_brand_logos_enabled,
            commands::privacy::clear_brand_logos,
            commands::settings::set_notification_sound,
            commands::settings::send_test_notification,
            commands::messages::search_messages,
            commands::messages::get_message,
            commands::messages::get_print_message,
            commands::attachments::export_message,
            commands::privacy::list_trusted_senders,
            commands::privacy::trust_sender,
            commands::privacy::untrust_senders,
            commands::privacy::get_list_authenticity_marker,
            commands::privacy::set_list_authenticity_marker,
            commands::messages::set_flag,
            commands::messages::move_messages,
            commands::messages::move_across_accounts,
            commands::messages::delete_messages,
            commands::messages::report_spam,
            commands::messages::undo_move,
            commands::outgoing::send_message,
            commands::outgoing::send_imip_reply,
            commands::attachments::save_attachment,
            commands::attachments::save_inline_image,
            commands::attachments::open_attachment,
            commands::outgoing::pick_attachments,
            commands::outgoing::describe_attachments,
            commands::outgoing::pick_inline_image,
            commands::outgoing::prepare_inline_image,
            commands::outgoing::save_draft,
            commands::outgoing::get_draft,
            commands::outgoing::delete_draft,
            commands::identity::list_identities,
            commands::identity::save_identity,
            commands::identity::delete_identity,
            commands::rules::list_rules,
            commands::rules::save_rule,
            commands::rules::delete_rule,
            commands::rules::reorder_rules,
            commands::rules::apply_rule_now,
            commands::signatures::list_signatures,
            commands::signatures::save_signature,
            commands::signatures::delete_signature,
            commands::signatures::pick_signature_image,
            commands::signatures::optimize_signatures,
            commands::signatures::set_default_signature,
            commands::contacts::load_address_book,
            commands::contacts::save_contact,
            commands::contacts::delete_contacts,
            commands::contacts::save_group,
            commands::contacts::delete_group,
            commands::contacts::get_contact_photo,
            commands::contacts::pick_contact_photo,
            commands::contacts::record_sent,
            commands::contacts::get_contact_settings,
            commands::contacts::set_contact_settings,
            commands::contacts::export_contacts,
            commands::contacts::erase_contacts,
            commands::contacts::open_contacts_window,
            commands::contacts::start_import,
            commands::contacts::commit_import,
            commands::contacts::cancel_import,
            commands::subscriptions::unsubscribe_one_click,
            commands::subscriptions::list_subscriptions,
            commands::subscriptions::block_sender,
            commands::subscriptions::sweep_sender_preview,
            commands::subscriptions::sweep_sender_execute,
        ])
        .build(tauri::generate_context!())
        .expect("error while building tauri application")
        .run(|app, event| {
            #[cfg(target_os = "macos")]
            if let tauri::RunEvent::Opened { urls } = &event {
                let inputs = os_open::classify_urls(urls);
                if os_open::handle_inputs(app, inputs) {
                    shell::show_main(app);
                }
            }
            if matches!(event, tauri::RunEvent::Exit) {
                if let Some(placement) = app.try_state::<window_placement::WindowPlacement>() {
                    placement.flush();
                }
                app.state::<state::Keepalive>().stop();
                app.state::<watch::Watchers>().stop_all();
                let state = app.state::<state::AppState>();
                let _ = tauri::async_runtime::block_on(tokio::time::timeout(
                    std::time::Duration::from_secs(1),
                    state.logout_all_sessions(),
                ));
                attachment_open::clean(&attachment_open::open_root());
            }
        });
}

#[cfg(test)]
mod single_instance_tests {
    use super::second_launch_shows_window;

    #[test]
    fn a_second_launch_shows_the_window_unless_it_is_the_minimized_login_start() {
        let args = |list: &[&str]| list.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        assert!(second_launch_shows_window(&args(&["mindy.exe"])));
        assert!(second_launch_shows_window(&args(&[
            "mindy.exe",
            "mailto:ana@example.com"
        ])));
        assert!(!second_launch_shows_window(&args(&[
            "mindy.exe",
            "--minimized"
        ])));
    }
}

#[cfg(test)]
mod updater_tests {
    use super::{UpdaterFailureStep, updater_trusted};
    use base64::Engine;
    use serde_json::json;

    #[test]
    fn updater_failure_step_only_accepts_closed_variants() {
        for (raw, expected, note) in [
            (
                "\"check\"",
                UpdaterFailureStep::Check,
                "update check failed",
            ),
            (
                "\"download\"",
                UpdaterFailureStep::Download,
                "update download failed",
            ),
            (
                "\"install\"",
                UpdaterFailureStep::Install,
                "update install failed",
            ),
        ] {
            let parsed: UpdaterFailureStep = serde_json::from_str(raw).unwrap();
            assert_eq!(parsed, expected);
            assert_eq!(parsed.log_note(), note);
        }
        assert!(serde_json::from_str::<UpdaterFailureStep>("\"arbitrary text\"").is_err());
    }

    #[test]
    fn trust_requires_a_key_and_https_endpoints() {
        // Public-only test vector from minisign-verify's published documentation.
        let public = "untrusted comment: minisign public key E7620F1842B4E81F\nRWQf6LRCGA9i53mlYecO4IzT51TGPpvWucNSCh1CBM0QTaLn73Y7GFO3";
        let key = base64::engine::general_purpose::STANDARD.encode(public);
        let endpoint = "https://example.test/latest.json";
        assert!(!updater_trusted(None));
        for invalid in [
            "",
            "fixture",
            "%%%%",
            "dW50cnVzdGVkIGNvbW1lbnQ6IG9ubHk=",
            "/w==",
        ] {
            assert!(
                !updater_trusted(Some(&json!({"pubkey": invalid, "endpoints": [endpoint]}))),
                "{invalid}"
            );
        }
        assert!(!updater_trusted(Some(
            &json!({"pubkey": key, "endpoints": []})
        )));
        assert!(!updater_trusted(Some(
            &json!({"pubkey": key, "endpoints": ["http://example.test/latest.json"]})
        )));
        assert!(!updater_trusted(Some(
            &json!({"pubkey": key, "endpoints": ["https://user@example.test/latest.json"]})
        )));
        assert!(updater_trusted(Some(
            &json!({"pubkey": key, "endpoints": [endpoint]})
        )));
    }
}
