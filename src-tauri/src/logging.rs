//! A small rotating diagnostics log. The release build has no console, so
//! background failures (the mail watchers) are written here, in `mindy.log`
//! under the app log directory.
//!
//! What a line may contain is an allowlist, never free text: the account id
//! (reduced to `[A-Za-z0-9_-]`), a **stage** from [`STAGES`] (anything else is
//! `other`), an error **kind** (the interface's `ErrorKind` codes, or
//! `unclassified`) and a coarse **reason** from [`REASONS`]. Server answers,
//! host names, addresses, paths, folder names and message data can therefore
//! never reach the file, whatever the error text said: the text is only ever
//! *classified*, then dropped. Developer-written constant notes go through
//! [`log_note`], whose argument must be `&'static str`.

use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};

use crate::error::{AppError, ErrorKind};

const FILE_NAME: &str = "mindy.log";
const OLD_NAME: &str = "mindy.log.1";

/// When the log would grow past this, it becomes `mindy.log.1`.
pub const MAX_BYTES: u64 = 1024 * 1024;

/// The stages a line may name.
pub const STAGES: &[&str] = &[
    "watch",
    "rules",
    "host",
    "notification",
    "idle",
    "imap",
    "smtp",
    "oauth",
    "logos",
    "sync",
    "cache",
    "send",
    "startup",
    "updater",
    "autodiscover",
];

/// The coarse reasons a line may give.
pub const REASONS: &[&str] = &[
    "timeout",
    "tls",
    "authentication",
    "host paused",
    "host unresponsive",
    "connection",
    "folder changed",
    "credential store",
    "storage",
    "server refused",
    "not found",
    "too large",
    "blocked",
    "invalid",
    "unclassified",
];

/// The error kinds a line may name (`ErrorKind` codes), plus `note` and `unclassified`.
pub const KINDS: &[&str] = &[
    "stale_folder",
    "confirm_permanent_delete",
    "special_folder_missing",
    "timeout",
    "network",
    "auth",
    "invalid",
    "not_found",
    "blocked_attachment",
    "too_large",
    "refused",
    "host_paused",
    "host_unresponsive",
    "storage",
    "unclassified",
    "note",
];

static LOG_DIR: OnceLock<PathBuf> = OnceLock::new();
static WRITE_LOCK: Mutex<()> = Mutex::new(());

/// Chooses the directory the log is written to. Later calls are ignored.
pub fn init(dir: &Path) {
    let _ = LOG_DIR.set(dir.to_path_buf());
}

/// The stage if it is on the allowlist, else `other`.
pub fn stage_name(stage: &str) -> &'static str {
    STAGES
        .iter()
        .copied()
        .find(|s| *s == stage)
        .unwrap_or("other")
}

/// The account id with everything but `[A-Za-z0-9_-]` removed (at most 40
/// characters); `-` when nothing is left.
pub fn account_tag(account_id: &str) -> String {
    let tag: String = account_id
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-'))
        .take(40)
        .collect();
    if tag.is_empty() { "-".to_string() } else { tag }
}

/// The interface code of an error kind.
pub fn kind_name(kind: ErrorKind) -> &'static str {
    match kind {
        ErrorKind::StaleFolder => "stale_folder",
        ErrorKind::ConfirmPermanentDelete => "confirm_permanent_delete",
        ErrorKind::SpecialFolderMissing => "special_folder_missing",
        ErrorKind::Timeout => "timeout",
        ErrorKind::Network => "network",
        ErrorKind::Auth => "auth",
        ErrorKind::Invalid => "invalid",
        ErrorKind::NotFound => "not_found",
        ErrorKind::BlockedAttachment => "blocked_attachment",
        ErrorKind::TooLarge => "too_large",
        ErrorKind::Refused => "refused",
        ErrorKind::HostPaused => "host_paused",
        ErrorKind::HostUnresponsive => "host_unresponsive",
        ErrorKind::Storage => "storage",
    }
}

/// The coarse reason an error kind stands for.
fn reason_of(kind: ErrorKind) -> &'static str {
    match kind {
        ErrorKind::StaleFolder => "folder changed",
        ErrorKind::ConfirmPermanentDelete
        | ErrorKind::SpecialFolderMissing
        | ErrorKind::Invalid => "invalid",
        ErrorKind::Timeout => "timeout",
        ErrorKind::Network => "connection",
        ErrorKind::Auth => "authentication",
        ErrorKind::NotFound => "not found",
        ErrorKind::BlockedAttachment => "blocked",
        ErrorKind::TooLarge => "too large",
        ErrorKind::Refused => "server refused",
        ErrorKind::HostPaused => "host paused",
        ErrorKind::HostUnresponsive => "host unresponsive",
        ErrorKind::Storage => "storage",
    }
}

/// Classifies free error text into an allowlisted (kind, reason) pair. The text
/// itself is only inspected, never kept.
pub fn classify(text: &str) -> (&'static str, &'static str) {
    let t = text.to_ascii_lowercase();
    let has = |needles: &[&str]| needles.iter().any(|n| t.contains(n));
    if has(&["timed out", "timeout", "took too long"]) {
        ("timeout", "timeout")
    } else if has(&["certificate", "tls", "handshake", "ssl"]) {
        ("network", "tls")
    } else if has(&[
        "sign-in",
        "sign in",
        "authentication",
        "authenticate",
        "login",
        "credentials",
        "invalid_grant",
        "unauthorized",
    ]) {
        ("auth", "authentication")
    } else if has(&["paused connections"]) {
        ("host_paused", "host paused")
    } else if has(&["not responding", "firewall"]) {
        ("host_unresponsive", "host unresponsive")
    } else if has(&["folder changed", "uidvalidity"]) {
        ("stale_folder", "folder changed")
    } else if has(&["credential store", "keychain", "secret"]) {
        ("storage", "credential store")
    } else if has(&["could not save", "storage", "disk", "permission denied"]) {
        ("storage", "storage")
    } else if has(&[
        "connection",
        "could not reach",
        "refused",
        "reset",
        "broken pipe",
        "unreachable",
        "resolve",
        "eof",
        "network",
        "closed",
    ]) {
        ("network", "connection")
    } else if has(&["mail server error", "server error", "rejected"]) {
        ("refused", "server refused")
    } else if has(&["not found", "no such"]) {
        ("not_found", "not found")
    } else if has(&["too large", "too big"]) {
        ("too_large", "too large")
    } else {
        ("unclassified", "unclassified")
    }
}

/// One log line: timestamp, account tag, stage, kind and coarse reason.
/// Every part but the timestamp is reduced to the allowlists above.
pub fn format_line(
    timestamp: &str,
    account_id: &str,
    stage: &str,
    kind: &str,
    reason: &str,
) -> String {
    let kind = KINDS
        .iter()
        .copied()
        .find(|k| *k == kind)
        .unwrap_or("unclassified");
    let reason = REASONS
        .iter()
        .copied()
        .find(|r| *r == reason)
        .unwrap_or("unclassified");
    let timestamp: String = timestamp
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | ':' | '.' | '+' | 'T' | 'Z'))
        .collect();
    format!(
        "{timestamp} [{}] {}: {kind}: {reason}\n",
        account_tag(account_id),
        stage_name(stage)
    )
}

/// Appends `line` to `dir/mindy.log`, rotating first when the cap would be passed.
pub fn append(dir: &Path, line: &str, max_bytes: u64) -> std::io::Result<()> {
    std::fs::create_dir_all(dir)?;
    let path = dir.join(FILE_NAME);
    let size = std::fs::metadata(&path).map(|m| m.len()).unwrap_or(0);
    if size > 0 && size + line.len() as u64 > max_bytes {
        std::fs::rename(&path, dir.join(OLD_NAME))?;
    }
    let mut file = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(path)?;
    file.write_all(line.as_bytes())
}

fn write(account_id: &str, stage: &str, kind: &str, reason: &str) {
    let line = format_line(
        &chrono::Utc::now().to_rfc3339(),
        account_id,
        stage,
        kind,
        reason,
    );
    eprint!("mindy: {line}");
    let Some(dir) = LOG_DIR.get() else { return };
    let _guard = WRITE_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let _ = append(dir, &line, MAX_BYTES);
}

/// Records a failure from its error text. The text is classified and dropped
/// (see the module documentation); also printed to stderr; never panics or blocks.
pub fn log(account_id: &str, stage: &str, error: &str) {
    let (kind, reason) = classify(error);
    write(account_id, stage, kind, reason);
}

/// Records a typed error by its kind alone.
#[allow(dead_code)] // for callers that hold an `AppError` instead of its text
pub fn log_error(account_id: &str, stage: &str, error: &AppError) {
    let kind = error.kind();
    write(account_id, stage, kind_name(kind), reason_of(kind));
}

/// Records a developer-written constant note (`&'static str`: dynamic text
/// cannot be passed). The note is not stored; only that one happened.
#[allow(dead_code)] // for callers with a constant message
pub fn log_note(account_id: &str, stage: &str, _note: &'static str) {
    write(account_id, stage, "note", "unclassified");
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scratch() -> PathBuf {
        std::env::temp_dir().join(format!("mindy-log-test-{}", uuid::Uuid::new_v4()))
    }

    #[test]
    fn a_line_has_account_stage_kind_and_reason_on_one_line() {
        let line = format_line(
            "2025-01-02T03:04:05+00:00",
            "acc1",
            "idle",
            "network",
            "connection",
        );
        assert_eq!(
            line,
            "2025-01-02T03:04:05+00:00 [acc1] idle: network: connection\n"
        );
        assert_eq!(line.matches('\n').count(), 1);
    }

    #[test]
    fn unknown_stages_kinds_and_reasons_collapse_to_the_allowlist() {
        let line = format_line(
            "T",
            "a\nb@c.d",
            "imap.secret.example",
            "NO [AUTH] hello",
            "ana@example.com said no",
        );
        assert_eq!(line, "T [abcd] other: unclassified: unclassified\n");
        assert_eq!(account_tag("ana@example.com"), "anaexamplecom");
        assert_eq!(account_tag("@./"), "-");
        assert_eq!(account_tag(&"a".repeat(100)).len(), 40);
        for stage in STAGES {
            assert_eq!(stage_name(stage), *stage);
        }
        assert_eq!(stage_name("watch\r\nFORGED"), "other");
    }

    #[test]
    fn server_text_hosts_emails_and_paths_never_reach_the_line() {
        let hostile = [
            "NO [AUTHENTICATIONFAILED] Invalid credentials for ana@example.com on imap.bank.example (10.1.2.3:993)",
            "could not reach imap.secret-corp.example: connection refused (os error 10061)",
            "C:\\Users\\ana\\AppData\\Local\\app.mindy.mail\\cache\\f3a9.bin could not be read: permission denied",
            "* BAD Folder \"Clients/ACME-secret\" does not exist; token=abcDEF123456",
            "https://u:p@cdn.example/logo.png?sig=1 timed out after 10 seconds",
            "Mindy paused connections to mail.private.example to avoid being blocked; retry in 7 min",
            "stack overflow in /home/ana/.cargo/registry/src/x.rs:12",
            "",
        ];
        for text in hostile {
            let (kind, reason) = classify(text);
            let line = format_line("T", "acc-1", "watch", kind, reason);
            for secret in [
                "ana", "example", "bank", "10.1", "secret", "corp", "C:", "Users", "ACME", "token",
                "abcDEF", "cdn", "sig", "private", "7 min", "cargo", "os error",
            ] {
                assert!(
                    !line.contains(secret),
                    "{secret:?} leaked from {text:?}: {line}"
                );
            }
            assert!(KINDS.contains(&kind), "{kind}");
            assert!(REASONS.contains(&reason), "{reason}");
        }
    }

    #[test]
    fn text_is_classified_coarsely() {
        assert_eq!(
            classify("request timed out after 10 seconds"),
            ("timeout", "timeout")
        );
        assert_eq!(
            classify("invalid peer certificate: UnknownIssuer"),
            ("network", "tls")
        );
        assert_eq!(
            classify("Sign-in failed: Invalid credentials"),
            ("auth", "authentication")
        );
        assert_eq!(
            classify("Mindy paused connections to h"),
            ("host_paused", "host paused")
        );
        assert_eq!(
            classify("The server is not responding; the IP may be blocked"),
            ("host_unresponsive", "host unresponsive")
        );
        assert_eq!(
            classify("The folder changed on the server"),
            ("stale_folder", "folder changed")
        );
        assert_eq!(
            classify("Could not reach the server: connection reset"),
            ("network", "connection")
        );
        assert_eq!(
            classify("Mail server error: NO nope"),
            ("refused", "server refused")
        );
        assert_eq!(
            classify("something nobody planned for"),
            ("unclassified", "unclassified")
        );
    }

    #[test]
    fn typed_errors_are_logged_by_kind_only() {
        use std::time::Duration;
        let errors = [
            AppError::Network("could not reach imap.secret.example".into()),
            AppError::Imap("NO folder Clients/ACME".into()),
            AppError::HostPaused {
                host: "mail.private.example".into(),
                minutes: 7,
                wait: Duration::from_secs(420),
            },
            AppError::Auth("ana@example.com rejected".into()),
            AppError::Storage("C:\\Users\\ana\\x".into()),
            AppError::BlockedAttachment("evil.exe".into()),
            AppError::Timeout,
        ];
        for error in &errors {
            let kind = error.kind();
            let line = format_line("T", "acc", "imap", kind_name(kind), reason_of(kind));
            for secret in [
                "secret", "ACME", "private", "ana", "example", "Users", "evil", "7",
            ] {
                assert!(
                    !line.contains(secret),
                    "{secret:?} leaked from {error}: {line}"
                );
            }
        }
        assert_eq!(
            format_line(
                "T",
                "acc",
                "imap",
                kind_name(ErrorKind::Network),
                reason_of(ErrorKind::Network)
            ),
            "T [acc] imap: network: connection\n"
        );
        assert_eq!(
            format_line(
                "T",
                "acc",
                "host",
                kind_name(ErrorKind::HostPaused),
                reason_of(ErrorKind::HostPaused)
            ),
            "T [acc] host: host_paused: host paused\n"
        );
    }

    #[test]
    fn the_log_rotates_instead_of_growing_past_the_cap() {
        let dir = scratch();
        let line = format_line("T", "a", "watch", "network", "connection");
        let cap = (line.len() * 2) as u64;
        for _ in 0..3 {
            append(&dir, &line, cap).unwrap();
        }
        let current = std::fs::read_to_string(dir.join(FILE_NAME)).unwrap();
        let old = std::fs::read_to_string(dir.join(OLD_NAME)).unwrap();
        assert_eq!(current, line);
        assert_eq!(old, format!("{line}{line}"));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
