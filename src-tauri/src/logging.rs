//! A small rotating diagnostics log. The release build has no console, so
//! background failures (the mail watchers) are written here, in `mindy.log`
//! under the app log directory.
//!
//! What a line may contain is fixed by types, never free text: the account id
//! (reduced to `[A-Za-z0-9_-]`), a [`Stage`], an [`Outcome`] (the interface's
//! `ErrorKind` code of a typed [`AppError`], or a developer-written note) and
//! the coarse reason that kind stands for. Server answers, host names,
//! addresses, paths, folder names and message data can therefore never reach
//! the file, whatever the error carried: only its kind is read, the text is
//! dropped. Nothing parses error text.

use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};

use crate::error::{AppError, ErrorKind};
use crate::rules::{Problem, ProblemKind};

const FILE_NAME: &str = "mindy.log";
const OLD_NAME: &str = "mindy.log.1";

/// When the log would grow past this, it becomes `mindy.log.1`.
pub const MAX_BYTES: u64 = 512 * 1024;

/// The part of the app a line comes from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Stage {
    Watch,
    Login,
    Rules,
    Host,
    Notification,
    Logos,
    Send,
    Startup,
    Credentials,
    GeneralSettings,
    SignatureImages,
    AttachmentScan,
    TrustedSenders,
    HeaderIndex,
    Tray,
    RemoveAccount,
    Updater,
    OsOpen,
}

impl Stage {
    /// Every stage, for tests that check the names are well formed.
    pub const ALL: [Stage; 18] = [
        Stage::Watch,
        Stage::Login,
        Stage::Rules,
        Stage::Host,
        Stage::Notification,
        Stage::Logos,
        Stage::Send,
        Stage::Startup,
        Stage::Credentials,
        Stage::GeneralSettings,
        Stage::SignatureImages,
        Stage::AttachmentScan,
        Stage::TrustedSenders,
        Stage::HeaderIndex,
        Stage::Tray,
        Stage::RemoveAccount,
        Stage::Updater,
        Stage::OsOpen,
    ];

    /// The name written to the log.
    pub const fn name(self) -> &'static str {
        match self {
            Stage::Watch => "watch",
            Stage::Login => "login",
            Stage::Rules => "rules",
            Stage::Host => "host",
            Stage::Notification => "notification",
            Stage::Logos => "logos",
            Stage::Send => "send",
            Stage::Startup => "startup",
            Stage::Credentials => "credentials",
            Stage::GeneralSettings => "general-settings",
            Stage::SignatureImages => "signature-images",
            Stage::AttachmentScan => "attachment-scan",
            Stage::TrustedSenders => "trusted-senders",
            Stage::HeaderIndex => "header-index",
            Stage::Tray => "tray",
            Stage::RemoveAccount => "remove-account",
            Stage::Updater => "updater",
            Stage::OsOpen => "os-open",
        }
    }
}

/// Closed-set host-guard pause events; never carries a hostname or account id.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HostEvent {
    NoAnswer,
    Refused,
    Busy,
    BudgetPaused,
}

impl HostEvent {
    const fn code(self) -> &'static str {
        match self {
            HostEvent::NoAnswer => "no_answer",
            HostEvent::Refused => "refused",
            HostEvent::Busy => "busy",
            HostEvent::BudgetPaused => "budget_paused",
        }
    }

    const fn reason(self) -> &'static str {
        match self {
            HostEvent::NoAnswer => "pausing connections to host",
            HostEvent::Refused => "connection refused; pausing connections to host",
            HostEvent::Busy => "server busy; pausing connections to host",
            HostEvent::BudgetPaused => "connection budget used up; pausing connections to host",
        }
    }
}

/// What happened: a typed error (by kind alone), a rule problem (by kind
/// alone) or a constant note.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Outcome {
    Error(ErrorKind),
    /// A rule problem; the reason is that of the failure that caused it, if any.
    Problem(ProblemKind, Option<ErrorKind>),
    /// A classified login failure: kind (`auth`, `busy`, `network`, `refused`) and response code.
    Login {
        kind: &'static str,
        code: &'static str,
    },
    Host(HostEvent),
    Note,
}

static LOG_DIR: OnceLock<PathBuf> = OnceLock::new();
static WRITE_LOCK: Mutex<()> = Mutex::new(());

/// Chooses the directory the log is written to. Later calls are ignored.
pub fn init(dir: &Path) {
    let _ = LOG_DIR.set(dir.to_path_buf());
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

/// The snake_case code a closed enum serializes to (`ErrorKind` and
/// `ProblemKind` are the one source of the names, shared with the interface).
fn code_of(kind: impl serde::Serialize) -> String {
    match serde_json::to_value(kind) {
        Ok(serde_json::Value::String(code)) => code,
        _ => "unclassified".to_string(),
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

/// One log line: timestamp, account tag, stage, kind and coarse reason.
/// Everything but the timestamp comes from closed sets.
pub fn format_line(timestamp: &str, account_id: &str, stage: Stage, outcome: Outcome) -> String {
    let (kind, reason) = match outcome {
        Outcome::Error(kind) => (code_of(kind), reason_of(kind)),
        Outcome::Problem(kind, cause) => (code_of(kind), cause.map_or("unclassified", reason_of)),
        Outcome::Login { kind, code } => (kind.to_string(), code),
        Outcome::Host(event) => (event.code().to_string(), event.reason()),
        Outcome::Note => ("note".to_string(), "unclassified"),
    };
    let timestamp: String = timestamp
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | ':' | '.' | '+' | 'T' | 'Z'))
        .collect();
    format!(
        "{timestamp} [{}] {}: {kind}: {reason}\n",
        account_tag(account_id),
        stage.name()
    )
}

/// Appends `line` to `dir/mindy.log`, rotating first when the cap would be passed.
pub fn append(dir: &Path, line: &str, max_bytes: u64) -> std::io::Result<()> {
    std::fs::create_dir_all(dir)?;
    let path = dir.join(FILE_NAME);
    let size = std::fs::metadata(&path).map(|m| m.len()).unwrap_or(0);
    if size > 0 && size + line.len() as u64 > max_bytes {
        let old = dir.join(OLD_NAME);
        if std::fs::rename(&path, &old).is_err() {
            let _ = std::fs::remove_file(&old);
            std::fs::rename(&path, &old)?;
        }
    }
    let mut file = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(path)?;
    file.write_all(line.as_bytes())
}

fn write(account_id: &str, stage: Stage, outcome: Outcome) {
    let line = format_line(&chrono::Utc::now().to_rfc3339(), account_id, stage, outcome);
    eprint!("mindy: {line}");
    let Some(dir) = LOG_DIR.get() else { return };
    let _guard = crate::state::lock(&WRITE_LOCK);
    let _ = append(dir, &line, MAX_BYTES);
}

/// Records a typed error by its kind alone (its text is dropped); also printed
/// to stderr; never panics or blocks.
pub fn log_error(account_id: &str, stage: Stage, error: &AppError) {
    write(account_id, stage, Outcome::Error(error.kind()));
}

/// Records a rule problem by its kind (and its cause's kind) alone; its detail
/// (a folder name, say) is dropped.
pub fn log_problem(account_id: &str, stage: Stage, problem: &Problem) {
    let cause = problem.cause.as_ref().map(|c| c.kind);
    write(account_id, stage, Outcome::Problem(problem.kind, cause));
}

/// Records a developer-written constant note (`&'static str`: dynamic text
/// cannot be passed). The note is not stored; only that one happened.
pub fn log_note(account_id: &str, stage: Stage, _note: &'static str) {
    write(account_id, stage, Outcome::Note);
}

/// Records a classified login failure using only closed kind and response-code constants.
pub fn log_login(account_id: &str, kind: &'static str, code: &'static str) {
    write(account_id, Stage::Login, Outcome::Login { kind, code });
}

/// Records a host-guard pause event using only closed-set codes and `"-"`
/// so hostnames never leak into `mindy.log`.
pub fn log_host(event: HostEvent) {
    write("-", Stage::Host, Outcome::Host(event));
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::error::NetCause;

    fn scratch() -> PathBuf {
        std::env::temp_dir().join(format!("mindy-log-test-{}", uuid::Uuid::new_v4()))
    }

    #[test]
    fn a_line_has_account_stage_kind_and_reason_on_one_line() {
        let line = format_line(
            "2025-01-02T03:04:05+00:00",
            "acc1",
            Stage::Watch,
            Outcome::Error(ErrorKind::Network),
        );
        assert_eq!(
            line,
            "2025-01-02T03:04:05+00:00 [acc1] watch: network: connection\n"
        );
        assert_eq!(line.matches('\n').count(), 1);
        assert_eq!(
            format_line("T", "-", Stage::Tray, Outcome::Note),
            "T [-] tray: note: unclassified\n"
        );
        assert_eq!(
            format_line(
                "T",
                "acc1",
                Stage::Login,
                Outcome::Login {
                    kind: "busy",
                    code: "UNAVAILABLE",
                },
            ),
            "T [acc1] login: busy: UNAVAILABLE\n"
        );
    }

    #[test]
    fn hostile_account_ids_and_timestamps_are_reduced() {
        let line = format_line(
            "T\nFORGED",
            "a\nb@c.d",
            Stage::Rules,
            Outcome::Error(ErrorKind::Invalid),
        );
        assert_eq!(line, "TFORGED [abcd] rules: invalid: invalid\n");
        assert_eq!(account_tag("ana@example.com"), "anaexamplecom");
        assert_eq!(account_tag("@./"), "-");
        assert_eq!(account_tag(&"a".repeat(100)).len(), 40);
    }

    #[test]
    fn every_stage_has_a_distinct_plain_name() {
        let mut seen = std::collections::HashSet::new();
        for stage in Stage::ALL {
            let name = stage.name();
            assert!(
                !name.is_empty() && name.chars().all(|c| c.is_ascii_lowercase() || c == '-'),
                "{name}"
            );
            assert!(seen.insert(name), "{name} is used twice");
        }
        for (stage, name) in [
            (Stage::AttachmentScan, "attachment-scan"),
            (Stage::TrustedSenders, "trusted-senders"),
            (Stage::HeaderIndex, "header-index"),
            (Stage::Tray, "tray"),
            (Stage::RemoveAccount, "remove-account"),
            (Stage::Updater, "updater"),
            (Stage::OsOpen, "os-open"),
        ] {
            assert_eq!(stage.name(), name);
        }
    }

    #[test]
    fn every_error_kind_has_a_code_and_a_reason() {
        for (kind, code, reason) in [
            (ErrorKind::StaleFolder, "stale_folder", "folder changed"),
            (
                ErrorKind::ConfirmPermanentDelete,
                "confirm_permanent_delete",
                "invalid",
            ),
            (
                ErrorKind::SpecialFolderMissing,
                "special_folder_missing",
                "invalid",
            ),
            (ErrorKind::Timeout, "timeout", "timeout"),
            (ErrorKind::Network, "network", "connection"),
            (ErrorKind::Auth, "auth", "authentication"),
            (ErrorKind::Invalid, "invalid", "invalid"),
            (ErrorKind::NotFound, "not_found", "not found"),
            (
                ErrorKind::BlockedAttachment,
                "blocked_attachment",
                "blocked",
            ),
            (ErrorKind::TooLarge, "too_large", "too large"),
            (ErrorKind::Refused, "refused", "server refused"),
            (ErrorKind::HostPaused, "host_paused", "host paused"),
            (
                ErrorKind::HostUnresponsive,
                "host_unresponsive",
                "host unresponsive",
            ),
            (ErrorKind::Storage, "storage", "storage"),
        ] {
            assert_eq!(code_of(kind), code);
            assert_eq!(reason_of(kind), reason);
        }
    }

    #[test]
    fn typed_errors_are_logged_by_kind_only() {
        use std::time::Duration;
        let errors = [
            AppError::network(NetCause::Reset, "could not reach imap.secret.example"),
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
            let line = format_line("T", "acc", Stage::Watch, Outcome::Error(error.kind()));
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
                Stage::Host,
                Outcome::Error(ErrorKind::HostPaused)
            ),
            "T [acc] host: host_paused: host paused\n"
        );
    }

    #[test]
    fn a_rule_problem_is_logged_by_its_kind_and_its_causes_kind_only() {
        let line = format_line(
            "T",
            "acc",
            Stage::Rules,
            Outcome::Problem(ProblemKind::Move, Some(ErrorKind::Network)),
        );
        assert_eq!(line, "T [acc] rules: move: connection\n");
        let line = format_line(
            "T",
            "acc",
            Stage::Rules,
            Outcome::Problem(ProblemKind::NoJunkFolder, None),
        );
        assert_eq!(line, "T [acc] rules: no_junk_folder: unclassified\n");
    }

    #[test]
    fn the_log_rotates_instead_of_growing_past_the_cap() {
        let dir = scratch();
        let line = format_line("T", "a", Stage::Watch, Outcome::Error(ErrorKind::Network));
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

    #[test]
    fn max_bytes_is_512_kib() {
        assert_eq!(MAX_BYTES, 512 * 1024);
    }

    #[test]
    fn rotation_replaces_existing_old_log_without_error() {
        let dir = scratch();
        let line = format_line("T", "a", Stage::Watch, Outcome::Error(ErrorKind::Network));
        let cap = (line.len() * 2) as u64;
        for _ in 0..5 {
            append(&dir, &line, cap).unwrap();
        }
        let current = std::fs::read_to_string(dir.join(FILE_NAME)).unwrap();
        let old = std::fs::read_to_string(dir.join(OLD_NAME)).unwrap();
        assert_eq!(current, line);
        assert_eq!(old, format!("{line}{line}"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn host_events_log_closed_set_without_hostnames() {
        for (event, code, reason) in [
            (
                HostEvent::NoAnswer,
                "no_answer",
                "pausing connections to host",
            ),
            (
                HostEvent::Refused,
                "refused",
                "connection refused; pausing connections to host",
            ),
            (
                HostEvent::Busy,
                "busy",
                "server busy; pausing connections to host",
            ),
            (
                HostEvent::BudgetPaused,
                "budget_paused",
                "connection budget used up; pausing connections to host",
            ),
        ] {
            let line = format_line("T", "-", Stage::Host, Outcome::Host(event));
            assert_eq!(line, format!("T [-] host: {code}: {reason}\n"));
        }
    }
}
