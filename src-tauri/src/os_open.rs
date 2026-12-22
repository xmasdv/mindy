//! Native OS open handling for `mailto:` links and local `.eml` files.
//!
//! Security boundaries:
//! - `mailto:` URIs are strictly parsed per RFC 6068 with hard caps on URI length,
//!   recipient count, subject length, and body size. Unknown or unsafe headers
//!   (`attach`, `from`, `x-*`, etc.) are ignored, and CR/LF/NUL control characters
//!   in header fields fail closed. Parsed links only pre-fill a compose window and
//!   never auto-send.
//! - Local `.eml` files are opened only from OS launch arguments or macOS
//!   `RunEvent::Opened` URLs (never from frontend-supplied paths), read through a
//!   bounded `take(MAX_EML_BYTES + 1)` reader, parsed in memory with the existing
//!   sanitizer and remote images blocked, and referenced over IPC only by an
//!   opaque session UUID (`local_id`).

use std::collections::{HashMap, VecDeque};
use std::fs::File;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter, Manager, State};

use crate::attachment_safety::safe_attachment_name;
use crate::error::{AppError, AppResult, not_found};
use crate::imap;
use crate::logging::{self, Stage};
use crate::message_ref::MessageRef;
use crate::model::MessageDetail;

/// Event emitted to the main window when an OS `mailto:` or `.eml` open arrives
/// after the frontend has mounted and drained cold-start opens.
pub const OS_OPEN_EVENT: &str = "shell:os-open";

/// Maximum accepted length of a `mailto:` URI in bytes (32 KiB).
pub const MAX_MAILTO_URI_BYTES: usize = 32 * 1024;
/// Maximum total recipients across `to`, `cc`, and `bcc` from one `mailto:` URI.
pub const MAX_MAILTO_RECIPIENTS: usize = 50;
/// Maximum characters for a single recipient entry from `mailto:`.
pub const MAX_MAILTO_RECIPIENT_CHARS: usize = 320;
/// Maximum characters for a `mailto:` subject.
pub const MAX_MAILTO_SUBJECT_CHARS: usize = 1024;
/// Maximum UTF-8 bytes for a `mailto:` body (16 KiB).
pub const MAX_MAILTO_BODY_BYTES: usize = 16 * 1024;

/// Maximum raw `.eml` file size read into memory (25 MiB).
pub const MAX_EML_BYTES: u64 = 25 * 1024 * 1024;
/// Maximum items accepted from a single OS launch or handoff batch.
pub const MAX_LAUNCH_BATCH: usize = 8;
/// Maximum parsed local `.eml` messages kept in session memory (FIFO eviction).
pub const MAX_LOCAL_EMLS: usize = 16;
/// Maximum queued cold-start OS open events held before the frontend drains them.
pub const MAX_PENDING_OPENS: usize = 32;

const LOCAL_ACCOUNT_ID: &str = "__local__";
const LOCAL_FOLDER: &str = "LOCAL";

/// Parsed, sanitized draft fields extracted from an RFC 6068 `mailto:` URI.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(test, derive(ts_rs::TS))]
pub struct MailtoDraft {
    pub to: Vec<String>,
    pub cc: Vec<String>,
    pub bcc: Vec<String>,
    pub subject: String,
    pub body: String,
}

/// An OS open event forwarded to the main window.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
#[cfg_attr(test, derive(ts_rs::TS))]
pub enum OsOpenEvent {
    Mailto(MailtoDraft),
    #[serde(rename_all = "camelCase")]
    Eml {
        local_id: String,
        file_name: String,
    },
}

/// Sanitized in-memory view of an opened local `.eml` file.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(test, derive(ts_rs::TS))]
pub struct LocalEmlDetail {
    pub local_id: String,
    pub file_name: String,
    pub message: MessageDetail,
}

/// Raw OS launch target before parsing or reading from disk.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum OsOpenInput {
    Mailto(String),
    Eml(PathBuf),
}

fn has_ascii_prefix(value: &str, prefix: &str) -> bool {
    value
        .get(..prefix.len())
        .is_some_and(|head| head.eq_ignore_ascii_case(prefix))
}

fn has_eml_extension(path: &Path) -> bool {
    path.extension()
        .and_then(|ext| ext.to_str())
        .is_some_and(|ext| ext.eq_ignore_ascii_case("eml"))
}

fn hex_nibble(b: u8) -> Option<u8> {
    match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'a'..=b'f' => Some(b - b'a' + 10),
        b'A'..=b'F' => Some(b - b'A' + 10),
        _ => None,
    }
}

/// Pure RFC 3986 / RFC 6068 percent-decoding (`+` stays literal so addresses
/// like `user+tag@example.com` and text like `C++` are preserved). Returns
/// `None` if the decoded bytes are not valid UTF-8.
fn percent_decode(raw: &str) -> Option<String> {
    let bytes = raw.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%'
            && i + 2 < bytes.len()
            && let (Some(hi), Some(lo)) = (hex_nibble(bytes[i + 1]), hex_nibble(bytes[i + 2]))
        {
            out.push((hi << 4) | lo);
            i += 3;
            continue;
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8(out).ok()
}

fn has_header_control_chars(s: &str) -> bool {
    s.chars().any(char::is_control)
}

fn truncate_chars(s: &str, max_chars: usize) -> String {
    s.chars().take(max_chars).collect()
}

fn truncate_utf8_bytes(s: &str, max_bytes: usize) -> String {
    if s.len() <= max_bytes {
        return s.to_string();
    }
    let mut end = max_bytes;
    while end > 0 && !s.is_char_boundary(end) {
        end -= 1;
    }
    s[..end].to_string()
}

/// Splits a comma-separated recipient list outside double quotes and angle brackets.
fn split_recipients(input: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut current = String::new();
    let mut quoted = false;
    let mut angle = false;
    let mut escaped = false;
    for ch in input.chars() {
        if escaped {
            current.push(ch);
            escaped = false;
            continue;
        }
        if ch == '\\' && quoted {
            current.push(ch);
            escaped = true;
            continue;
        }
        if ch == '"' {
            quoted = !quoted;
            current.push(ch);
            continue;
        }
        if ch == '<' && !quoted {
            angle = true;
            current.push(ch);
            continue;
        }
        if ch == '>' && !quoted {
            angle = false;
            current.push(ch);
            continue;
        }
        if ch == ',' && !quoted && !angle {
            let trimmed = current.trim();
            if !trimmed.is_empty() {
                out.push(trimmed.to_string());
            }
            current.clear();
            continue;
        }
        current.push(ch);
    }
    let trimmed = current.trim();
    if !trimmed.is_empty() {
        out.push(trimmed.to_string());
    }
    out
}

fn push_recipients(raw: &str, dest: &mut Vec<String>, total_recipients: &mut usize) -> Option<()> {
    let decoded = percent_decode(raw)?;
    if has_header_control_chars(&decoded) {
        return None;
    }
    for item in split_recipients(&decoded) {
        if *total_recipients >= MAX_MAILTO_RECIPIENTS {
            break;
        }
        if item.chars().count() > MAX_MAILTO_RECIPIENT_CHARS {
            continue;
        }
        dest.push(item);
        *total_recipients += 1;
    }
    Some(())
}

/// Strictly parses an RFC 6068 `mailto:` URI into draft fields.
///
/// Fails closed (`None`) when the scheme is not `mailto:`, the URI exceeds
/// [`MAX_MAILTO_URI_BYTES`], percent-decoding produces invalid UTF-8, or any
/// header field (`to`, `cc`, `bcc`, `subject`) contains CR/LF/NUL or other
/// control characters (preventing header injection). Unknown query parameters
/// (such as `attach`, `from`, `x-*`) are ignored.
pub fn parse_mailto(uri: &str) -> Option<MailtoDraft> {
    if uri.len() > MAX_MAILTO_URI_BYTES || !has_ascii_prefix(uri, "mailto:") {
        return None;
    }
    let rest = &uri["mailto:".len()..];
    let (raw_path, raw_query) = match rest.split_once('?') {
        Some((path, query)) => (path, Some(query)),
        None => (rest, None),
    };

    let mut draft = MailtoDraft::default();
    let mut total_recipients = 0usize;

    if !raw_path.is_empty() {
        push_recipients(raw_path, &mut draft.to, &mut total_recipients)?;
    }

    if let Some(query) = raw_query {
        for pair in query.split('&') {
            if pair.is_empty() {
                continue;
            }
            let Some((raw_key, raw_val)) = pair.split_once('=') else {
                continue;
            };
            let key = percent_decode(raw_key)?;
            if has_header_control_chars(&key) {
                return None;
            }
            match key.to_ascii_lowercase().as_str() {
                "to" => push_recipients(raw_val, &mut draft.to, &mut total_recipients)?,
                "cc" => push_recipients(raw_val, &mut draft.cc, &mut total_recipients)?,
                "bcc" => push_recipients(raw_val, &mut draft.bcc, &mut total_recipients)?,
                "subject" => {
                    let decoded = percent_decode(raw_val)?;
                    if has_header_control_chars(&decoded) {
                        return None;
                    }
                    if draft.subject.is_empty() {
                        draft.subject = truncate_chars(decoded.trim(), MAX_MAILTO_SUBJECT_CHARS);
                    }
                }
                "body" => {
                    let decoded = percent_decode(raw_val)?;
                    if decoded.contains('\0') {
                        return None;
                    }
                    if draft.body.is_empty() {
                        let normalized = decoded.replace("\r\n", "\n").replace('\r', "\n");
                        let cleaned: String = normalized
                            .chars()
                            .filter(|c| *c == '\n' || *c == '\t' || !c.is_control())
                            .collect();
                        draft.body = truncate_utf8_bytes(&cleaned, MAX_MAILTO_BODY_BYTES);
                    }
                }
                // Strictly ignore unknown or unsafe headers (`attach`, `from`, `x-*`, etc.).
                _ => {}
            }
        }
    }

    Some(draft)
}

fn classify_file_url(raw: &str) -> Option<OsOpenInput> {
    let parsed = url::Url::parse(raw).ok()?;
    if !parsed.scheme().eq_ignore_ascii_case("file") {
        return None;
    }
    let path = parsed.to_file_path().ok()?;
    has_eml_extension(&path).then_some(OsOpenInput::Eml(path))
}

/// Classifies command-line arguments (after `argv[0]`) into bounded OS open inputs.
///
/// Skips flags starting with `-`, rejects oversized `mailto:` URIs and non-`file://`
/// URL schemes, accepts `.eml` paths and `file://...eml` URLs case-insensitively,
/// and caps the batch at [`MAX_LAUNCH_BATCH`].
pub fn classify_launch_args(args: &[String]) -> Vec<OsOpenInput> {
    let mut out = Vec::new();
    for arg in args {
        if out.len() >= MAX_LAUNCH_BATCH {
            break;
        }
        if arg.is_empty() || arg.starts_with('-') {
            continue;
        }
        if has_ascii_prefix(arg, "mailto:") {
            if arg.len() <= MAX_MAILTO_URI_BYTES {
                out.push(OsOpenInput::Mailto(arg.clone()));
            }
            continue;
        }
        if has_ascii_prefix(arg, "file://") {
            if let Some(input) = classify_file_url(arg) {
                out.push(input);
            }
            continue;
        }
        // Reject other URL schemes (http://, https://, javascript:, etc.).
        if arg.contains("://") {
            continue;
        }
        let path = Path::new(arg);
        if has_eml_extension(path) {
            out.push(OsOpenInput::Eml(path.to_path_buf()));
        }
    }
    out
}

/// Classifies URLs delivered by macOS `RunEvent::Opened` into bounded OS open inputs.
pub fn classify_urls(urls: &[url::Url]) -> Vec<OsOpenInput> {
    let mut out = Vec::new();
    for url in urls {
        if out.len() >= MAX_LAUNCH_BATCH {
            break;
        }
        if url.scheme().eq_ignore_ascii_case("mailto") {
            let raw = url.as_str();
            if raw.len() <= MAX_MAILTO_URI_BYTES {
                out.push(OsOpenInput::Mailto(raw.to_string()));
            }
        } else if url.scheme().eq_ignore_ascii_case("file")
            && let Ok(path) = url.to_file_path()
            && has_eml_extension(&path)
        {
            out.push(OsOpenInput::Eml(path));
        }
    }
    out
}

/// Parses raw `.eml` bytes in memory using Mindy's standard MIME parser and HTML
/// sanitizer with remote images blocked and zero network or disk writes.
pub fn parse_eml_bytes(raw: &[u8]) -> AppResult<MessageDetail> {
    if raw.is_empty() {
        return Err(AppError::Invalid("Empty .eml file".into()));
    }
    if raw.len() as u64 > MAX_EML_BYTES {
        return Err(AppError::TooLarge(format!(
            "This .eml file exceeds the {} MB limit",
            MAX_EML_BYTES / (1024 * 1024)
        )));
    }
    let synthetic = MessageRef {
        account_id: LOCAL_ACCOUNT_ID.to_string(),
        folder: LOCAL_FOLDER.to_string(),
        uid_validity: 1,
        uid: 1,
    };
    imap::parse_message(raw, &synthetic, false, &[], false)
}

fn display_eml_name(path: &Path) -> String {
    let raw = path
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("message.eml");
    let safe = safe_attachment_name(raw);
    if safe.is_empty() {
        "message.eml".to_string()
    } else {
        safe
    }
}

/// Reads and parses a local `.eml` file in memory, failing closed on wrong
/// extensions, directories, unreadable files, empty files, or oversized files.
pub fn load_eml_file(path: &Path) -> AppResult<(String, MessageDetail)> {
    if !has_eml_extension(path) {
        return Err(AppError::Invalid("Not an .eml file".into()));
    }
    let file =
        File::open(path).map_err(|e| AppError::Invalid(format!("Could not open .eml: {e}")))?;
    let meta = file
        .metadata()
        .map_err(|e| AppError::Invalid(format!("Could not inspect .eml: {e}")))?;
    if !meta.is_file() {
        return Err(AppError::Invalid("Target is not a regular file".into()));
    }
    if meta.len() > MAX_EML_BYTES {
        return Err(AppError::TooLarge(format!(
            "This .eml file exceeds the {} MB limit",
            MAX_EML_BYTES / (1024 * 1024)
        )));
    }
    let mut raw = Vec::new();
    file.take(MAX_EML_BYTES + 1)
        .read_to_end(&mut raw)
        .map_err(|e| AppError::Invalid(format!("Could not read .eml: {e}")))?;
    if raw.len() as u64 > MAX_EML_BYTES {
        return Err(AppError::TooLarge(format!(
            "This .eml file exceeds the {} MB limit",
            MAX_EML_BYTES / (1024 * 1024)
        )));
    }
    let detail = parse_eml_bytes(&raw)?;
    Ok((display_eml_name(path), detail))
}

#[derive(Default)]
struct LocalEmlInner {
    entries: VecDeque<LocalEmlDetail>,
    windows: HashMap<String, String>,
}

/// Session-only in-memory store for opened local `.eml` messages, keyed by an
/// opaque UUID so the frontend never passes arbitrary filesystem paths over IPC.
#[derive(Default)]
pub struct LocalEmlStore {
    inner: Mutex<LocalEmlInner>,
}

impl LocalEmlStore {
    pub fn insert(&self, file_name: String, message: MessageDetail) -> String {
        let local_id = uuid::Uuid::new_v4().to_string();
        let mut guard = crate::state::lock(&self.inner);
        guard.entries.push_back(LocalEmlDetail {
            local_id: local_id.clone(),
            file_name,
            message,
        });
        while guard.entries.len() > MAX_LOCAL_EMLS {
            if let Some(evicted) = guard.entries.pop_front() {
                guard.windows.retain(|_, id| *id != evicted.local_id);
            }
        }
        local_id
    }

    pub fn contains(&self, local_id: &str) -> bool {
        let guard = crate::state::lock(&self.inner);
        guard.entries.iter().any(|e| e.local_id == local_id)
    }

    pub fn get(&self, local_id: &str) -> Option<LocalEmlDetail> {
        let guard = crate::state::lock(&self.inner);
        guard
            .entries
            .iter()
            .find(|e| e.local_id == local_id)
            .cloned()
    }

    pub fn remove(&self, local_id: &str) -> bool {
        let mut guard = crate::state::lock(&self.inner);
        let before = guard.entries.len();
        guard.entries.retain(|e| e.local_id != local_id);
        guard.windows.retain(|_, id| id != local_id);
        guard.entries.len() != before
    }

    pub fn bind_window(&self, label: &str, local_id: &str) {
        let mut guard = crate::state::lock(&self.inner);
        guard
            .windows
            .insert(label.to_string(), local_id.to_string());
    }

    pub fn remove_by_window(&self, label: &str) -> bool {
        let mut guard = crate::state::lock(&self.inner);
        let Some(local_id) = guard.windows.remove(label) else {
            return false;
        };
        let before = guard.entries.len();
        guard.entries.retain(|e| e.local_id != local_id);
        guard.entries.len() != before
    }
}

#[derive(Default)]
struct PendingInner {
    ready: bool,
    queue: VecDeque<OsOpenEvent>,
}

/// Queue of OS open events captured before the frontend mounts. Once the
/// frontend calls `take_pending_os_opens`, subsequent events are emitted live.
#[derive(Default)]
pub struct PendingOsOpens {
    inner: Mutex<PendingInner>,
}

impl PendingOsOpens {
    /// Queues `events` while the frontend is not yet ready; returns them back
    /// for immediate emission once the frontend has already mounted.
    pub fn queue_or_emit(&self, events: Vec<OsOpenEvent>) -> Vec<OsOpenEvent> {
        if events.is_empty() {
            return Vec::new();
        }
        let mut guard = crate::state::lock(&self.inner);
        if guard.ready {
            return events;
        }
        for event in events {
            guard.queue.push_back(event);
            while guard.queue.len() > MAX_PENDING_OPENS {
                guard.queue.pop_front();
            }
        }
        Vec::new()
    }

    /// Marks the frontend ready and drains all queued events.
    pub fn take_all(&self) -> Vec<OsOpenEvent> {
        let mut guard = crate::state::lock(&self.inner);
        guard.ready = true;
        guard.queue.drain(..).collect()
    }
}

/// Converts raw OS open inputs into validated `OsOpenEvent` items, loading any
/// `.eml` files into `store`. Invalid inputs fail closed without aborting the batch.
pub fn resolve_inputs(inputs: Vec<OsOpenInput>, store: &LocalEmlStore) -> Vec<OsOpenEvent> {
    let mut events = Vec::new();
    for input in inputs {
        match input {
            OsOpenInput::Mailto(uri) => {
                if let Some(draft) = parse_mailto(&uri) {
                    events.push(OsOpenEvent::Mailto(draft));
                } else {
                    logging::log_note("-", Stage::OsOpen, "ignored invalid mailto uri");
                }
            }
            OsOpenInput::Eml(path) => match load_eml_file(&path) {
                Ok((file_name, message)) => {
                    let local_id = store.insert(file_name.clone(), message);
                    events.push(OsOpenEvent::Eml {
                        local_id,
                        file_name,
                    });
                }
                Err(e) => {
                    logging::log_error("-", Stage::OsOpen, &e);
                }
            },
        }
    }
    events
}

/// Captures cold-start launch arguments into `pending` before the frontend mounts.
pub fn ingest_cold_start(
    inputs: Vec<OsOpenInput>,
    store: &LocalEmlStore,
    pending: &PendingOsOpens,
) -> bool {
    let events = resolve_inputs(inputs, store);
    let any = !events.is_empty();
    let _ = pending.queue_or_emit(events);
    any
}

/// Routes live OS open inputs (single-instance handoff or macOS `RunEvent::Opened`):
/// queues if the frontend has not mounted yet, or emits `shell:os-open` to `main`.
pub fn handle_inputs(app: &AppHandle, inputs: Vec<OsOpenInput>) -> bool {
    if inputs.is_empty() {
        return false;
    }
    let Some(store) = app.try_state::<LocalEmlStore>() else {
        return false;
    };
    let Some(pending) = app.try_state::<PendingOsOpens>() else {
        return false;
    };
    let events = resolve_inputs(inputs, &store);
    if events.is_empty() {
        return false;
    }
    for event in pending.queue_or_emit(events) {
        if app
            .emit_to(crate::shell::MAIN_WINDOW, OS_OPEN_EVENT, event)
            .is_err()
        {
            logging::log_note("-", Stage::OsOpen, "could not emit os-open event");
        }
    }
    true
}

/// Drains OS open events captured before the main window mounted.
#[tauri::command]
pub fn take_pending_os_opens(pending: State<'_, PendingOsOpens>) -> Vec<OsOpenEvent> {
    pending.take_all()
}

/// Returns a parsed, sanitized local `.eml` message by its opaque session token.
#[tauri::command]
pub fn get_local_eml(
    store: State<'_, LocalEmlStore>,
    local_id: String,
) -> AppResult<LocalEmlDetail> {
    store
        .get(&local_id)
        .ok_or(AppError::NotFound(not_found::MESSAGE))
}

/// Releases an in-memory local `.eml` message when its reader window closes.
#[tauri::command]
pub fn close_local_eml(store: State<'_, LocalEmlStore>, local_id: String) {
    store.remove(&local_id);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::RemoteImages;
    use crate::test_support::TempDir;

    fn strings(list: &[&str]) -> Vec<String> {
        list.iter().map(|s| (*s).to_string()).collect()
    }

    #[test]
    fn parse_mailto_handles_rfc_6068_fields_percent_encoding_and_plus_signs() {
        let uri = "MAILTO:ana+work@example.com,%20%22Doe%2C%20Jane%22%20%3Cjane@example.com%3E?To=bob@example.com&cc=carol@example.com,dan@example.com&BCC=secret@example.com&Subject=Reun%C3%ADon%20C%2B%2B&body=Hola%20equipo%0D%0A%0D%0AGracias%201%2B1";
        let draft = parse_mailto(uri).expect("valid mailto");
        assert_eq!(
            draft.to,
            vec![
                "ana+work@example.com",
                "\"Doe, Jane\" <jane@example.com>",
                "bob@example.com"
            ]
        );
        assert_eq!(draft.cc, vec!["carol@example.com", "dan@example.com"]);
        assert_eq!(draft.bcc, vec!["secret@example.com"]);
        assert_eq!(draft.subject, "Reuníon C++");
        assert_eq!(draft.body, "Hola equipo\n\nGracias 1+1");
    }

    #[test]
    fn parse_mailto_allows_bare_scheme_and_query_only_to() {
        assert_eq!(parse_mailto("mailto:"), Some(MailtoDraft::default()));
        let draft = parse_mailto("mailto:?to=ada@example.com&subject=Hi").unwrap();
        assert_eq!(draft.to, vec!["ada@example.com"]);
        assert_eq!(draft.subject, "Hi");
    }

    #[test]
    fn parse_mailto_ignores_unknown_and_unsafe_headers() {
        let uri = "mailto:ana@example.com?attach=/etc/passwd&attachment=secret.txt&from=boss@example.com&x-priority=1&reply-to=evil@example.com&subject=Safe";
        let draft = parse_mailto(uri).unwrap();
        assert_eq!(draft.to, vec!["ana@example.com"]);
        assert!(draft.cc.is_empty());
        assert!(draft.bcc.is_empty());
        assert_eq!(draft.subject, "Safe");
        assert!(draft.body.is_empty());
    }

    #[test]
    fn parse_mailto_rejects_header_injection_and_nul_bytes() {
        for malicious in [
            "mailto:ana@example.com%0D%0ABcc:evil@example.com",
            "mailto:ana@example.com%0ABcc:evil@example.com",
            "mailto:ana@example.com?to=bob@example.com%0D%0ACc:evil@example.com",
            "mailto:ana@example.com?cc=bob@example.com%00",
            "mailto:ana@example.com?bcc=bob@example.com%0A",
            "mailto:ana@example.com?subject=Hello%0D%0ABcc:evil@example.com",
            "mailto:ana@example.com?subject=Hello%0AWorld",
            "mailto:ana@example.com?body=Hello%00World",
            "mailto:ana@example.com?sub%0Aject=Evil",
            "https://example.com",
            "javascript:alert(1)",
        ] {
            assert_eq!(parse_mailto(malicious), None, "must reject {malicious:?}");
        }
    }

    #[test]
    fn parse_mailto_enforces_uri_recipient_and_body_caps() {
        let oversized_uri = format!("mailto:a@b.com?body={}", "x".repeat(MAX_MAILTO_URI_BYTES));
        assert_eq!(parse_mailto(&oversized_uri), None);

        let many_to = (0..70)
            .map(|i| format!("u{i}@example.com"))
            .collect::<Vec<_>>()
            .join(",");
        let draft = parse_mailto(&format!("mailto:{many_to}?cc=extra@example.com")).unwrap();
        assert_eq!(draft.to.len(), MAX_MAILTO_RECIPIENTS);
        assert!(draft.cc.is_empty());

        // Fit comfortably inside MAX_MAILTO_URI_BYTES while exceeding MAX_MAILTO_BODY_BYTES.
        let fitted_body = "á".repeat(10_000); // 20,000 UTF-8 bytes
        let draft = parse_mailto(&format!("mailto:a@b.com?body={fitted_body}")).unwrap();
        assert!(draft.body.len() <= MAX_MAILTO_BODY_BYTES);
        assert!(draft.body.ends_with('á'));
    }

    #[test]
    fn resolve_inputs_skips_bad_entries_and_stores_valid_emls() {
        let dir = TempDir::new();
        let valid_eml = dir.0.join("valid.eml");
        std::fs::write(
            &valid_eml,
            b"From: ana@example.com\r\nSubject: Ok\r\n\r\nHello",
        )
        .unwrap();

        let store = LocalEmlStore::default();
        let pending = PendingOsOpens::default();
        let inputs = vec![
            OsOpenInput::Mailto("mailto:bad%0D%0ABcc:evil@example.com".into()),
            OsOpenInput::Eml(dir.0.join("missing.eml")),
            OsOpenInput::Mailto("mailto:ana@example.com?subject=Hi".into()),
            OsOpenInput::Eml(valid_eml),
        ];

        assert!(ingest_cold_start(inputs, &store, &pending));
        let events = pending.take_all();
        assert_eq!(events.len(), 2);
        assert!(matches!(&events[0], OsOpenEvent::Mailto(d) if d.subject == "Hi"));
        match &events[1] {
            OsOpenEvent::Eml {
                local_id,
                file_name,
            } => {
                assert_eq!(file_name, "valid.eml");
                let stored = store.get(local_id).expect("stored in LocalEmlStore");
                assert_eq!(stored.message.subject, "Ok");
            }
            other => panic!("expected Eml event, got {other:?}"),
        }
    }

    #[test]
    fn classify_launch_args_skips_flags_invalid_schemes_and_caps_batch() {
        let temp = TempDir::new();
        let eml_path = temp.0.join("report 2026.eml");
        let file_url = url::Url::from_file_path(&eml_path).unwrap().to_string();
        let oversized_mailto = format!("mailto:a@b.com?body={}", "a".repeat(MAX_MAILTO_URI_BYTES));

        let args = strings(&[
            "--minimized",
            "-v",
            "",
            "https://example.com/fake.eml",
            "notes.txt",
            "invoice.pdf.exe",
            &oversized_mailto,
            "MAILTO:ana@example.com?subject=Hi",
            "C:\\mail\\Saved.EML",
            &file_url,
        ]);
        let inputs = classify_launch_args(&args);
        assert_eq!(
            inputs,
            vec![
                OsOpenInput::Mailto("MAILTO:ana@example.com?subject=Hi".into()),
                OsOpenInput::Eml(PathBuf::from("C:\\mail\\Saved.EML")),
                OsOpenInput::Eml(eml_path),
            ]
        );

        let batch: Vec<String> = (0..20)
            .map(|i| format!("mailto:u{i}@example.com"))
            .collect();
        assert_eq!(classify_launch_args(&batch).len(), MAX_LAUNCH_BATCH);
    }

    #[test]
    fn classify_urls_accepts_mailto_and_eml_file_urls_only() {
        let temp = TempDir::new();
        let eml_path = temp.0.join("msg.eml");
        let txt_path = temp.0.join("note.txt");
        let urls = vec![
            url::Url::parse("mailto:ana@example.com").unwrap(),
            url::Url::from_file_path(&eml_path).unwrap(),
            url::Url::from_file_path(&txt_path).unwrap(),
            url::Url::parse("https://example.com/fake.eml").unwrap(),
        ];
        assert_eq!(
            classify_urls(&urls),
            vec![
                OsOpenInput::Mailto("mailto:ana@example.com".into()),
                OsOpenInput::Eml(eml_path),
            ]
        );
    }

    #[test]
    fn load_eml_file_parses_in_memory_blocks_remote_images_and_strips_scripts() {
        let dir = TempDir::new();
        let path = dir.0.join("quarterly.eml");
        let raw = concat!(
            "From: Ana <ana@example.com>\r\n",
            "To: You <you@example.com>\r\n",
            "Subject: Local Preview\r\n",
            "Date: Mon, 14 Dec 2026 10:00:00 +0000\r\n",
            "Content-Type: text/html; charset=utf-8\r\n",
            "\r\n",
            "<script>alert(1)</script><img src=\"https://tracker.example/p.png\"><p>Hello local</p>"
        );
        std::fs::write(&path, raw).unwrap();

        let (file_name, detail) = load_eml_file(&path).unwrap();
        assert_eq!(file_name, "quarterly.eml");
        assert_eq!(detail.subject, "Local Preview");
        assert_eq!(detail.from.len(), 1);
        assert_eq!(detail.from[0].email, "ana@example.com");
        assert_eq!(detail.remote_images, RemoteImages::Blocked);
        assert!(!detail.html.contains("script"));
        assert!(!detail.html.contains("tracker.example"));
        assert!(detail.html.contains("Hello local"));
    }

    #[test]
    fn load_eml_file_fails_closed_for_directories_missing_wrong_ext_empty_and_oversized() {
        let dir = TempDir::new();

        // Non-existent .eml
        assert!(load_eml_file(&dir.0.join("missing.eml")).is_err());

        // Directory named with .eml suffix
        let fake_dir = dir.0.join("folder.eml");
        std::fs::create_dir(&fake_dir).unwrap();
        assert!(load_eml_file(&fake_dir).is_err());

        // Wrong extension
        let txt = dir.0.join("plain.txt");
        std::fs::write(&txt, b"Subject: hi\r\n\r\nbody").unwrap();
        assert!(load_eml_file(&txt).is_err());

        // Empty .eml
        let empty = dir.0.join("empty.eml");
        std::fs::write(&empty, b"").unwrap();
        assert!(load_eml_file(&empty).is_err());

        // Oversized .eml (sparse file > MAX_EML_BYTES)
        let big = dir.0.join("huge.eml");
        let f = File::create(&big).unwrap();
        f.set_len(MAX_EML_BYTES + 1).unwrap();
        drop(f);
        let err = load_eml_file(&big).unwrap_err();
        assert_eq!(err.kind(), crate::error::ErrorKind::TooLarge);
    }

    #[test]
    fn local_eml_store_evicts_fifo_at_cap_and_cleans_up_by_window() {
        let store = LocalEmlStore::default();
        let detail = parse_eml_bytes(b"From: a@b.com\r\nSubject: Hi\r\n\r\nBody").unwrap();

        let mut ids = Vec::new();
        for i in 0..=MAX_LOCAL_EMLS {
            ids.push(store.insert(format!("msg-{i}.eml"), detail.clone()));
        }
        assert!(!store.contains(&ids[0]), "oldest entry must be evicted");
        assert!(store.contains(&ids[1]));
        assert!(store.contains(&ids[MAX_LOCAL_EMLS]));

        let bound_id = ids[MAX_LOCAL_EMLS].clone();
        store.bind_window("message-7", &bound_id);
        assert!(store.remove_by_window("message-7"));
        assert!(!store.contains(&bound_id));
        assert!(!store.remove_by_window("message-7"));
    }

    #[test]
    fn pending_os_opens_queues_until_taken_then_returns_live_events() {
        let pending = PendingOsOpens::default();
        let event = |email: &str| {
            OsOpenEvent::Mailto(MailtoDraft {
                to: vec![email.to_string()],
                ..Default::default()
            })
        };

        // Before frontend mounts: queued, nothing emitted yet.
        assert!(
            pending
                .queue_or_emit(vec![event("a@example.com")])
                .is_empty()
        );
        assert!(
            pending
                .queue_or_emit(vec![event("b@example.com")])
                .is_empty()
        );

        let drained = pending.take_all();
        assert_eq!(
            drained,
            vec![event("a@example.com"), event("b@example.com")]
        );
        assert!(pending.take_all().is_empty());

        // After frontend mounted: returned immediately for live emission.
        let live = pending.queue_or_emit(vec![event("c@example.com")]);
        assert_eq!(live, vec![event("c@example.com")]);
        assert!(pending.take_all().is_empty());
    }

    #[test]
    fn os_open_events_serialize_with_expected_wire_shapes() {
        let mailto = OsOpenEvent::Mailto(MailtoDraft {
            to: vec!["ana@example.com".into()],
            cc: vec![],
            bcc: vec![],
            subject: "Hi".into(),
            body: "Hello".into(),
        });
        assert_eq!(
            serde_json::to_value(&mailto).unwrap(),
            serde_json::json!({
                "kind": "mailto",
                "to": ["ana@example.com"],
                "cc": [],
                "bcc": [],
                "subject": "Hi",
                "body": "Hello"
            })
        );

        let eml = OsOpenEvent::Eml {
            local_id: "id-1".into(),
            file_name: "note.eml".into(),
        };
        assert_eq!(
            serde_json::to_value(&eml).unwrap(),
            serde_json::json!({
                "kind": "eml",
                "localId": "id-1",
                "fileName": "note.eml"
            })
        );
    }
}
