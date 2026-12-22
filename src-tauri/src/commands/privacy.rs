//! Privacy settings: sender brand logos and trusted senders. Nothing here
//! touches a mailbox; whether a sender is verified is decided once, when a
//! message list is fetched (`senderVerified` on the row).

use tauri::State;

use crate::brand_logos::{BrandLogos, NetSource};
use crate::error::AppResult;
use crate::shell::GeneralSettings;
use crate::trusted::TrustedSenders;

/// The brand logo of a sender address as a data URI, or `None` (no logo, or
/// lookups off). No mail is read: only the address's organisational domain is
/// looked up, at most once per cache lifetime (see `brand_logos`). The
/// interface asks only for rows whose `senderVerified` is true, only when they
/// are visible.
#[tauri::command]
pub async fn get_sender_logo(
    logos: State<'_, BrandLogos>,
    email: String,
) -> AppResult<Option<String>> {
    Ok(logos.logo(&email, &NetSource).await.map(|l| l.data_uri()))
}

#[tauri::command]
pub fn get_brand_logos_enabled(logos: State<'_, BrandLogos>) -> bool {
    logos.enabled()
}

#[tauri::command]
pub fn set_brand_logos_enabled(logos: State<'_, BrandLogos>, enabled: bool) -> AppResult<()> {
    logos.set_enabled(enabled)
}

#[tauri::command]
pub fn clear_brand_logos(logos: State<'_, BrandLogos>) -> AppResult<()> {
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

/// Stops trusting several senders in one atomic write: one invalid address
/// rejects the whole batch and nothing changes.
#[tauri::command]
pub fn untrust_senders(trusted: State<'_, TrustedSenders>, emails: Vec<String>) -> AppResult<()> {
    trusted.remove_many(&emails)
}

#[tauri::command]
pub fn get_list_authenticity_marker(settings: State<'_, GeneralSettings>) -> bool {
    settings.list_authenticity_marker()
}

#[tauri::command]
pub fn set_list_authenticity_marker(
    settings: State<'_, GeneralSettings>,
    enabled: bool,
) -> AppResult<()> {
    settings.set_list_authenticity_marker(enabled)
}
