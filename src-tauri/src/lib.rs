pub mod commands;
pub mod compose;
pub mod error;
pub mod imap;
pub mod keychain;
pub mod model;
pub mod oauth;
pub mod paging;
pub mod sanitize;
pub mod signatures;
pub mod smtp;
pub mod state;
pub mod store;
pub mod trusted;

use std::sync::Arc;

use tauri::Manager;

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    // TLS uses ring only; reqwest and the IMAP client read the process
    // default provider. An error means one is already installed. ring is a
    // deliberate choice (no aws-lc-rs C build), so its deprecation for lacking
    // post-quantum key exchange is accepted for now.
    #[allow(deprecated)]
    let _ = rustls::crypto::ring::default_provider().install_default();

    tauri::Builder::default()
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_dialog::init())
        .setup(|app| {
            let dir = app.path().app_config_dir()?;
            let store = store::AccountStore::new(&dir);
            let accounts = store.load().unwrap_or_else(|e| {
                eprintln!("mindy: starting without accounts: {e}");
                Vec::new()
            });
            app.manage(trusted::TrustedSenders::new(&dir));
            app.manage(signatures::SignatureStore::new(&dir));
            app.manage(state::AppState::new(
                store,
                accounts,
                Arc::new(keychain::KeyringStore),
            ));
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            commands::list_accounts,
            commands::google_sign_in_available,
            commands::add_password_account,
            commands::add_google_account,
            commands::remove_account,
            commands::list_folders,
            commands::list_messages,
            commands::search_messages,
            commands::get_message,
            commands::list_trusted_senders,
            commands::trust_sender,
            commands::untrust_sender,
            commands::set_flag,
            commands::move_messages,
            commands::delete_messages,
            commands::send_message,
            commands::save_attachment,
            commands::pick_attachments,
            commands::describe_attachments,
            commands::list_signatures,
            commands::save_signature,
            commands::delete_signature,
            commands::set_default_signature,
        ])
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}
