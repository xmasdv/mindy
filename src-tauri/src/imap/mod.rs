//! Always-online IMAP access. Nothing fetched here is written to disk, except
//! message headers into the encrypted local index (see `cache.rs`) when that
//! is switched on.

use async_imap::Session;
use tokio::io::{AsyncRead, AsyncWrite};
use tokio::net::TcpStream;
use tokio_rustls::client::TlsStream;

use crate::error::{AppError, AppResult};

mod bound;
mod capabilities;
mod connect;
mod folders;
mod listing;
mod message;
mod mutations;
mod peek;
mod preview_fetch;
mod search;
#[cfg(test)]
mod tests;
mod threads;
mod uidplus;

pub use bound::{Bound, bind_for_removal, select_bound, validity_matches};
pub use capabilities::{Capabilities, KeywordSupport, read_capabilities};
pub use connect::connect;
pub use folders::{
    DeletePlan, apply_special_folders, assign_name_roles, by_role, can_empty, delete_plan,
    empty_folder, ensure_source_not_contested, fold_name, folder_snapshot, is_junk, list_folders,
    list_folders_mapped, mark_folder_read, move_folder, move_target, mutate_folder, name_role,
    require_role, role_at,
};
pub use listing::{
    Judge, NEW_MAIL_ITEMS, Slice, fetch_new, fetch_rule_facts, folder_status, highest_uid,
    list_slice,
};
pub(crate) use message::parsed_addresses;
pub use message::{
    fetch_raw, get_attachment, get_attachments, parse_draft_message, parse_message,
    remote_images_allowed,
};
pub use mutations::{
    DeleteEffect, DeleteOutcome, DeleteResult, JunkKeywords, MoveError, MovePolicy, SpamStep,
    allows_junk_keywords, append_sent, delete_messages, expunge_exact, is_junk_folder,
    move_messages, move_messages_bound, native_move_plan, remove_exact, report_spam,
    require_native_move, set_flag, spam_plan, spam_target,
};
pub use search::{
    CriteriaHits, SenderHit, search, search_account, search_flag, search_sender_in_folder,
    search_uids,
};
pub use threads::{
    MAX_SENT_IDS, SentThreadHits, gmail_thread_ids, parse_thread, sent_members, sort_members,
    validate_header_id,
};
pub(crate) use uidplus::append_message;
pub use uidplus::{CopyUid, uid_copy_tracked, uid_move_tracked};

pub use peek::PeekStream;

/// Transport stream accepted by every session-taking IMAP helper (real TLS or in-memory test duplex).
pub trait Stream: AsyncRead + AsyncWrite + Unpin + Send + std::fmt::Debug {}
impl<T: AsyncRead + AsyncWrite + Unpin + Send + std::fmt::Debug> Stream for T {}

pub type ImapStream = PeekStream<TlsStream<TcpStream>>;
pub type ImapSession = Session<ImapStream>;

/// What an account signs in with, resolved from the credential store.
pub enum Credential {
    Password(String),
    /// An OAuth 2.0 access token, used with SASL XOAUTH2.
    Bearer(String),
}

/// Decodes a raw header value, including RFC 2047 encoded words.
pub fn decode_header_value(raw: &[u8]) -> String {
    // Line breaks would end the synthetic header early.
    let value: Vec<u8> = raw
        .iter()
        .map(|&b| if b == b'\r' || b == b'\n' { b' ' } else { b })
        .collect();
    let mut header = Vec::with_capacity(value.len() + 16);
    header.extend_from_slice(b"Subject: ");
    header.extend_from_slice(&value);
    header.extend_from_slice(b"\r\n\r\n");
    mail_parser::MessageParser::default()
        .parse(&header)
        .and_then(|m| m.subject().map(str::to_owned))
        .unwrap_or_else(|| String::from_utf8_lossy(&value).trim().to_string())
}

/// Quotes a string for an IMAP command argument.
pub fn quote(value: &str) -> String {
    let escaped = value
        .replace('\\', "\\\\")
        .replace('"', "\\\"")
        .replace(['\r', '\n'], " ");
    format!("\"{escaped}\"")
}

/// Compresses UIDs into IMAP ranges ("1:3,7,9:10").
pub fn uid_ranges(uids: &[u32]) -> String {
    let mut sorted = uids.to_vec();
    sorted.sort_unstable();
    sorted.dedup();
    let mut parts: Vec<String> = Vec::new();
    let mut i = 0;
    while i < sorted.len() {
        let start = sorted[i];
        let mut end = start;
        while i + 1 < sorted.len() && sorted[i + 1] == end + 1 {
            i += 1;
            end = sorted[i];
        }
        parts.push(if start == end {
            start.to_string()
        } else {
            format!("{start}:{end}")
        });
        i += 1;
    }
    parts.join(",")
}

/// The UID set of a command; an empty one is an internal precondition (the
/// commands refuse an empty selection before they get here).
pub(super) fn uid_set(uids: &[u32]) -> AppResult<String> {
    if uids.is_empty() {
        return Err(AppError::Invalid("No messages selected".into()));
    }
    Ok(uids
        .iter()
        .map(u32::to_string)
        .collect::<Vec<_>>()
        .join(","))
}
