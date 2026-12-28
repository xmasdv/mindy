//! Errors returned to the interface as typed codes.
//!
//! The interface receives `{ "kind": <snake_case code>, "detail": <optional
//! code or identifier, e.g. a role, a host or a network cause>, "retryAfter":
//! <optional seconds>, "message": <English diagnostic, for logs only> }`.
//! User-facing text lives in the frontend (`src/lib/errors.ts`), keyed by
//! `kind` and `detail`; no sentence ever travels as a `detail`.

use serde::ser::SerializeStruct;
use serde::{Deserialize, Serialize, Serializer};

use crate::model::SpecialRole;

/// Stable error codes shared with `AppErrorKind` in `src/lib/errors.ts`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[cfg_attr(test, derive(ts_rs::TS))]
#[cfg_attr(test, ts(rename = "BackendErrorKind"))]
pub enum ErrorKind {
    /// The folder's UIDVALIDITY no longer matches the ref; nothing changed.
    StaleFolder,
    /// A permanent delete needs the user's confirmation; nothing changed.
    ConfirmPermanentDelete,
    /// A special folder role (detail = role) is neither detected nor mapped.
    SpecialFolderMissing,
    Timeout,
    Network,
    Auth,
    Invalid,
    NotFound,
    BlockedAttachment,
    TooLarge,
    /// The server (or Mindy's own policy) refused the request; the connection is fine.
    Refused,
    /// Mindy itself paused connections to a host (detail = host; see retryAfter).
    HostPaused,
    /// Several connection attempts got no answer at all.
    HostUnresponsive,
    /// Credential store or settings storage failed.
    Storage,
}

/// The stable `detail` codes of an `invalid` error: the user-visible refusals.
/// The interface words each one (`INVALID_MESSAGES` in `src/lib/errors.ts`,
/// which a test keeps in step with this list); anything else is `invalid`
/// without a detail and gets the generic message.
pub mod invalid {
    pub const ACCOUNT_EXISTS: &str = "account_exists";
    pub const ACCOUNT_CHANGED: &str = "account_changed";
    pub const ACCOUNT_ORDER: &str = "account_order";
    pub const DISPLAY_NAME_REQUIRED: &str = "display_name_required";
    pub const EMAIL_INVALID: &str = "email_invalid";
    pub const PASSWORD_REQUIRED: &str = "password_required";
    pub const PASSWORD_AGAIN: &str = "password_again";
    pub const GOOGLE_SIGN_IN: &str = "google_sign_in";
    pub const MICROSOFT_SIGN_IN: &str = "microsoft_sign_in";
    pub const USERNAME_REQUIRED: &str = "username_required";
    pub const SERVER_HOST_REQUIRED: &str = "server_host_required";
    pub const SERVER_PORT_REQUIRED: &str = "server_port_required";
    pub const SPECIAL_FOLDER_DUPLICATE: &str = "special_folder_duplicate";
    pub const SPECIAL_FOLDER_UNKNOWN: &str = "special_folder_unknown";
    pub const SPECIAL_FOLDER_CONTESTED: &str = "special_folder_contested";
    pub const FOLDER_INVALID: &str = "folder_invalid";
    pub const FOLDER_PROTECTED: &str = "folder_protected";
    pub const FOLDER_EXISTS: &str = "folder_exists";
    pub const FOLDER_SERVER: &str = "folder_server";
    pub const FOLDER_INTO_ITSELF: &str = "folder_into_itself";
    pub const FOLDER_SAME: &str = "folder_same";
    pub const MESSAGES_ONE_FOLDER: &str = "messages_one_folder";
    pub const RULE_ACCOUNT: &str = "rule_account";
    pub const RULE_NAME: &str = "rule_name";
    pub const RULE_CONDITIONS: &str = "rule_conditions";
    pub const RULE_CONDITION_VALUE: &str = "rule_condition_value";
    pub const RULE_ACTIONS: &str = "rule_actions";
    pub const RULE_MOVE_FOLDER: &str = "rule_move_folder";
    pub const RULE_LIMIT: &str = "rule_limit";
    pub const RULE_ORDER: &str = "rule_order";
    pub const IDENTITY_NAME: &str = "identity_name";
    pub const IDENTITY_ADDRESS: &str = "identity_address";
    pub const IDENTITY_REPLY_TO: &str = "identity_reply_to";
    pub const SEARCH_EMPTY: &str = "search_empty";
    pub const SEARCH_DATE: &str = "search_date";
    pub const ATTACHMENTS_TOO_BIG: &str = "attachments_too_big";
    pub const SIGNATURE_TOO_BIG: &str = "signature_too_big";
    pub const CHECK_MINUTES: &str = "check_minutes";
    pub const RULE_NOT_FOUND: &str = "rule_not_found";
    pub const IDENTITY_NOT_FOUND: &str = "identity_not_found";
    pub const IMPORT_FORMAT: &str = "import_format";
    pub const IMPORT_EMPTY: &str = "import_empty";
    pub const IMPORT_UNREADABLE: &str = "import_unreadable";
    pub const IMPORT_EXPIRED: &str = "import_expired";
    pub const IMPORT_OVERRIDE: &str = "import_override";
    pub const SENDER_INVALID: &str = "sender_invalid";
    pub const RECIPIENT_INVALID: &str = "recipient_invalid";
    pub const RECIPIENT_REQUIRED: &str = "recipient_required";
    pub const SERVER_NAME_INVALID: &str = "server_name_invalid";
    pub const FOLDER_NOT_EMPTYABLE: &str = "folder_not_emptyable";
    pub const MESSAGE_IN_TRASH: &str = "message_in_trash";
    pub const ATTACHMENT_NOT_FOUND: &str = "attachment_not_found";
    pub const ATTACHMENT_UNREADABLE: &str = "attachment_unreadable";
    pub const BROWSER_OPEN: &str = "browser_open";
    pub const DRAFT_FOREIGN_ACCOUNT: &str = "draft_foreign_account";
    pub const DRAFT_NOT_IN_FOLDER: &str = "draft_not_in_folder";
    pub const SIGNATURE_NAME_REQUIRED: &str = "signature_name_required";
    pub const SIGNATURE_NAME_TOO_LONG: &str = "signature_name_too_long";
    pub const SIGNATURE_NOT_FOUND: &str = "signature_not_found";
    pub const SIGNATURE_DEFAULT_KIND: &str = "signature_default_kind";
    pub const LANGUAGE_UNSUPPORTED: &str = "language_unsupported";
    pub const IMAGE_UNREADABLE: &str = "image_unreadable";
    pub const IMAGE_TOO_BIG: &str = "image_too_big";
    pub const IMAGE_UNSUPPORTED: &str = "image_unsupported";
    pub const SAVE_LOCATION: &str = "save_location";
    pub const OPEN_FAILED: &str = "open_failed";
    pub const NOTIFICATION_FAILED: &str = "notification_failed";
}

/// Detail codes of `not_found` errors: what no longer exists.
pub mod not_found {
    pub const MESSAGE: &str = "message";
    pub const IDENTITY: &str = "identity";
}

/// Detail codes of `refused` errors beyond capability requirements.
pub mod refused {
    pub const SERVER_BUSY: &str = "server_busy";
}

/// Detail codes of an `auth` error that comes from a sign-in (`AUTH_MESSAGES` in
/// `src/lib/errors.ts`, which a test keeps in step with this list).
pub mod sign_in {
    /// The refresh token was revoked or expired: sign in again.
    pub const EXPIRED: &str = "expired";
    /// The user closed the sign-in or pressed Cancel.
    pub const CANCELLED: &str = "cancelled";
    /// The user (or Google's policy) refused the consent screen.
    pub const ACCESS_DENIED: &str = "access_denied";
    /// The granted permissions lack Gmail access, so Mindy cannot work.
    pub const MISSING_SCOPE: &str = "missing_scope";
    /// Re-authentication signed in with another account than the one re-authenticated.
    pub const ACCOUNT_MISMATCH: &str = "account_mismatch";
    /// An organization administrator must grant consent for Mindy.
    pub const ADMIN_CONSENT: &str = "admin_consent";
    /// Conditional Access or MFA policy blocked sign-in.
    pub const CONDITIONAL_ACCESS: &str = "conditional_access";
    /// The organization disabled IMAP or SMTP AUTH for this mailbox.
    pub const AUTH_DISABLED: &str = "auth_disabled";
}

/// Detail codes of a `storage` error.
pub mod storage {
    /// A sealed file is present but cannot be opened (wrong key, tampered, or not
    /// Mindy's). Nothing was changed; the user may reset that store explicitly.
    pub const UNREADABLE: &str = "unreadable";
}

/// Detail codes that qualify a [`Cause`](super::Cause) beyond its kind.
pub mod detail {
    /// The step was never tried because an earlier one stopped the batch.
    pub const NOT_ATTEMPTED: &str = "not_attempted";
    /// The connection broke while a copy was being stored: it may exist.
    pub const COPY_UNCONFIRMED: &str = "copy_unconfirmed";
}

/// How a failed connection ended, decided from `io::ErrorKind` or a timeout
/// and never from error text (which the OS words in its own language).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum NetCause {
    /// Nothing came back before the limit.
    NoAnswer,
    /// The server (or a firewall) refused or aborted the connection.
    Refused,
    /// The connection broke or the other side closed it.
    Reset,
    /// The TLS handshake failed.
    Tls,
    Other,
}

impl NetCause {
    pub fn of_io(kind: std::io::ErrorKind) -> Self {
        use std::io::ErrorKind as K;
        match kind {
            K::TimedOut | K::WouldBlock => NetCause::NoAnswer,
            K::ConnectionRefused | K::ConnectionAborted => NetCause::Refused,
            K::ConnectionReset | K::BrokenPipe | K::UnexpectedEof | K::NotConnected => {
                NetCause::Reset
            }
            _ => NetCause::Other,
        }
    }

    /// The stable code sent as the `detail` of a `network` error.
    pub fn code(self) -> &'static str {
        match self {
            NetCause::NoAnswer => "no_answer",
            NetCause::Refused => "refused",
            NetCause::Reset => "reset",
            NetCause::Tls => "tls",
            NetCause::Other => "other",
        }
    }
}

/// A failed connection: its typed cause and the English diagnostic for logs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NetError {
    pub cause: NetCause,
    pub message: String,
}

impl std::fmt::Display for NetError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.message)
    }
}

/// A server feature an action needs and the server does not advertise.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Capability {
    Uidplus,
    Move,
    MoveOrUidplus,
    SpecialUse,
}

impl Capability {
    /// The stable code sent as the `detail` of the `refused` error.
    pub fn code(self) -> &'static str {
        match self {
            Capability::Uidplus => "needs_uidplus",
            Capability::Move => "needs_move",
            Capability::MoveOrUidplus => "needs_move_or_uidplus",
            Capability::SpecialUse => "needs_special_use",
        }
    }

    /// The IMAP extension(s) the action needs, for a developer-facing message.
    pub fn requirement(self) -> &'static str {
        match self {
            Capability::Uidplus => "UIDPLUS",
            Capability::Move => "MOVE",
            Capability::MoveOrUidplus => "MOVE or UIDPLUS",
            Capability::SpecialUse => "SPECIAL-USE",
        }
    }
}

/// A failure carried as data inside a result (one move of a batch, one step of
/// a rule run): the error kind and an optional code, never a sentence.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[cfg_attr(test, ts(rename = "BackendErrorReason"))]
pub struct Cause {
    pub kind: ErrorKind,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(test, ts(optional))]
    pub detail: Option<String>,
}

impl Cause {
    /// A cause with one of the [`detail`] codes.
    pub fn new(kind: ErrorKind, detail: &str) -> Self {
        Self {
            kind,
            detail: Some(detail.to_owned()),
        }
    }

    /// The kind and detail the interface would get for `error`.
    pub fn of(error: &AppError) -> Self {
        Self {
            kind: error.kind(),
            detail: error.detail(),
        }
    }
}

#[derive(Debug, thiserror::Error)]
pub enum AppError {
    /// A refusal without a user-facing wording (an internal precondition).
    #[error("{0}")]
    Invalid(String),
    /// An input Mindy refuses. `code` is one of [`invalid`] (sent as `detail`);
    /// `message` is the English diagnostic for logs.
    #[error("{message}")]
    Rejected { code: &'static str, message: String },
    #[error("Account not found")]
    AccountNotFound,
    #[error("Sign-in failed: {0}")]
    Auth(String),
    /// A bare-NO password failure that may be transient; pauses the account but
    /// allows the watcher to retry on a slow backoff.
    #[error("Sign-in failed: {0}")]
    AuthRetryable(String),
    /// An `auth` error with a [`sign_in`] code the interface words.
    #[error("Sign-in failed: {message}")]
    SignIn { code: &'static str, message: String },
    /// The IMAP server refused a command (NO or BAD). The connection is fine.
    #[error("Mail server error: {0}")]
    Imap(String),
    /// The server reported a temporary busy/limit condition (e.g. `[UNAVAILABLE]`).
    #[error("Mail server busy: {0}")]
    Busy(String),
    #[error("Sending failed: {0}")]
    Smtp(String),
    /// The connection failed or broke; the session must not be reused.
    #[error("Could not reach the server: {0}")]
    Network(NetError),
    /// The server lacks a feature the action needs. Nothing was changed.
    #[error("The server does not support {}", .0.requirement())]
    Unsupported(Capability),
    /// Mindy itself holds back new connections to this host (budget used up
    /// or backing off), so the server does not block the user's IP.
    #[error(
        "Mindy paused connections to {host} to avoid being blocked by the server; retry in {minutes} min"
    )]
    HostPaused {
        host: String,
        minutes: u64,
        wait: std::time::Duration,
    },
    /// Several connection attempts in a row got no answer at all.
    #[error("The server is not responding; the IP may be blocked by the host's firewall")]
    HostUnresponsive { wait: std::time::Duration },
    /// An action needs a special folder (`trash`, `junk`, `drafts`, `sent`,
    /// `archive`) that is neither detected nor mapped. Nothing was changed; the
    /// interface asks the user to pick one.
    #[error("No {} folder is known for this account", .0.code())]
    SpecialFolderMissing(SpecialRole),
    /// A delete would remove messages for good (they already are in Trash) and
    /// the caller did not say the user confirmed. Nothing was changed.
    #[error("This would delete messages permanently and was not confirmed")]
    ConfirmPermanent,
    /// The ref's UIDVALIDITY no longer matches the folder. Nothing was changed.
    #[error("The folder changed on the server")]
    StaleFolder,
    #[error("The operation timed out")]
    Timeout,
    /// `0` is one of [`not_found`] (sent as `detail`).
    #[error("Not found: {0}")]
    NotFound(&'static str),
    #[error("Attachment blocked: {0}")]
    BlockedAttachment(String),
    #[error("Too large: {0}")]
    TooLarge(String),
    /// Refused by Mindy's own policy (not by the server).
    #[error("Refused: {0}")]
    Refused(String),
    #[error("Credential store error: {0}")]
    Secret(String),
    #[error("Could not save settings: {0}")]
    Storage(String),
    /// A sealed file is present but cannot be opened. Nothing was changed and
    /// nothing is erased automatically. `file` is the file name, for logs.
    #[error("{file} is unreadable and was not changed")]
    Unreadable { file: String },
}

pub type AppResult<T> = Result<T, AppError>;

impl AppError {
    /// A refused input the interface can word: `code` is one of [`invalid`].
    pub fn rejected(code: &'static str, message: impl Into<String>) -> Self {
        AppError::Rejected {
            code,
            message: message.into(),
        }
    }

    /// A sign-in error with one of the [`sign_in`] codes.
    pub fn sign_in(code: &'static str, message: impl Into<String>) -> Self {
        AppError::SignIn {
            code,
            message: message.into(),
        }
    }

    /// Whether the error is an `auth` error: rejected or missing credentials, which pause the account.
    pub fn is_auth(&self) -> bool {
        self.kind() == ErrorKind::Auth
    }

    /// Whether an `auth` error came from a bare-NO password rejection that may
    /// recover on its own with slow backoff.
    pub fn is_auth_retryable(&self) -> bool {
        matches!(self, AppError::AuthRetryable(_))
    }

    /// A failed connection with its typed cause.
    pub fn network(cause: NetCause, message: impl Into<String>) -> Self {
        AppError::Network(NetError {
            cause,
            message: message.into(),
        })
    }

    /// The server closed the connection (or sent BYE) mid-exchange.
    pub fn closed() -> Self {
        Self::network(NetCause::Reset, "server closed the connection")
    }

    /// The stable code the interface switches on.
    pub fn kind(&self) -> ErrorKind {
        match self {
            AppError::Invalid(_) | AppError::Rejected { .. } => ErrorKind::Invalid,
            AppError::AccountNotFound | AppError::NotFound(_) => ErrorKind::NotFound,
            AppError::Auth(_) | AppError::AuthRetryable(_) | AppError::SignIn { .. } => {
                ErrorKind::Auth
            }
            AppError::Imap(_)
            | AppError::Busy(_)
            | AppError::Smtp(_)
            | AppError::Refused(_)
            | AppError::Unsupported(_) => ErrorKind::Refused,
            AppError::Network(_) => ErrorKind::Network,
            AppError::HostPaused { .. } => ErrorKind::HostPaused,
            AppError::HostUnresponsive { .. } => ErrorKind::HostUnresponsive,
            AppError::SpecialFolderMissing(_) => ErrorKind::SpecialFolderMissing,
            AppError::ConfirmPermanent => ErrorKind::ConfirmPermanentDelete,
            AppError::StaleFolder => ErrorKind::StaleFolder,
            AppError::Timeout => ErrorKind::Timeout,
            AppError::BlockedAttachment(_) => ErrorKind::BlockedAttachment,
            AppError::TooLarge(_) => ErrorKind::TooLarge,
            AppError::Secret(_) | AppError::Storage(_) | AppError::Unreadable { .. } => {
                ErrorKind::Storage
            }
        }
    }

    /// Optional machine detail for the interface: a code or an identifier
    /// (role, host, file name), never a sentence.
    pub fn detail(&self) -> Option<String> {
        match self {
            AppError::Rejected { code, .. } | AppError::SignIn { code, .. } => {
                Some((*code).to_string())
            }
            AppError::Network(net) => Some(net.cause.code().to_string()),
            AppError::Busy(_) => Some(refused::SERVER_BUSY.to_string()),
            AppError::Unsupported(capability) => Some(capability.code().to_string()),
            AppError::SpecialFolderMissing(role) => Some(role.code().to_string()),
            AppError::NotFound(what) => Some((*what).to_string()),
            AppError::HostPaused { host, .. } => Some(host.clone()),
            AppError::BlockedAttachment(name) => Some(name.clone()),
            AppError::Unreadable { .. } => Some(storage::UNREADABLE.to_string()),
            _ => None,
        }
    }

    /// How long Mindy itself will not connect, for host-level pauses.
    pub fn retry_after(&self) -> Option<std::time::Duration> {
        match self {
            AppError::HostPaused { wait, .. } | AppError::HostUnresponsive { wait } => Some(*wait),
            _ => None,
        }
    }
}

impl Serialize for AppError {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let detail = self.detail();
        let retry = self.retry_after().map(|d| d.as_secs());
        let len = 2 + usize::from(detail.is_some()) + usize::from(retry.is_some());
        let mut out = serializer.serialize_struct("AppError", len)?;
        out.serialize_field("kind", &self.kind())?;
        if let Some(d) = &detail {
            out.serialize_field("detail", d)?;
        }
        if let Some(r) = retry {
            out.serialize_field("retryAfter", &r)?;
        }
        out.serialize_field("message", &self.to_string())?;
        out.end()
    }
}

/// Extracts the leading bracketed IMAP response code (e.g. `[THROTTLED]` -> `"THROTTLED"`).
pub(crate) fn extract_imap_response_code(msg: &str) -> Option<&str> {
    let rest = msg.trim_start().strip_prefix('[')?;
    let end = rest.find(']')?;
    rest[..end]
        .split_whitespace()
        .next()
        .filter(|s| !s.is_empty())
}

/// IMAP response codes that indicate provider rate-limiting or temporary server saturation.
pub fn is_rate_limit_code(code: &str) -> bool {
    code.eq_ignore_ascii_case("THROTTLED")
        || code.eq_ignore_ascii_case("OVERQUOTA")
        || code.eq_ignore_ascii_case("UNAVAILABLE")
        || code.eq_ignore_ascii_case("LIMIT")
        || code.eq_ignore_ascii_case("INUSE")
        || code.eq_ignore_ascii_case("SERVERBUG")
}

/// Provider-specific IMAP response text indicating connection or request rate-limiting
/// (when the server omits a standard response code or wraps it in `[ALERT]`).
pub fn is_rate_limit_text(text: &str) -> bool {
    let lower = text.to_ascii_lowercase();
    lower.contains("too many simultaneous connections")
        || lower.contains("too many connections")
        || lower.contains("maximum number of connections")
        || lower.contains("throttled")
        || lower.contains("throttling")
        || lower.contains("rate limit")
        || lower.contains("rate-limit")
        || lower.contains("ratelimit")
        || lower.contains("server busy")
        || lower.contains("temporarily unavailable")
        || lower.contains("bandwidth limit")
}

/// True when an IMAP `NO`/`BAD` response message signals provider throttling or rate-limiting.
pub fn is_rate_limit_response(msg: &str) -> bool {
    extract_imap_response_code(msg).is_some_and(is_rate_limit_code) || is_rate_limit_text(msg)
}

impl From<async_imap::error::Error> for AppError {
    fn from(err: async_imap::error::Error) -> Self {
        use async_imap::error::Error;
        match err {
            Error::No(msg) | Error::Bad(msg) => {
                if is_rate_limit_response(&msg) {
                    AppError::Busy(msg)
                } else {
                    AppError::Imap(msg)
                }
            }
            // A lost connection or an unreadable response leaves the stream
            // unusable; only a new session can continue.
            Error::Io(e) => AppError::from(e),
            Error::ConnectionLost => AppError::network(NetCause::Reset, "connection lost"),
            Error::Parse(e) => {
                AppError::network(NetCause::Other, format!("unreadable server response: {e}"))
            }
            other => AppError::Imap(other.to_string()),
        }
    }
}

impl From<std::io::Error> for AppError {
    fn from(err: std::io::Error) -> Self {
        AppError::network(NetCause::of_io(err.kind()), err.to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use async_imap::error::Error as ImapError;

    #[test]
    fn imap_refusals_and_broken_connections_map_apart() {
        assert!(
            matches!(AppError::from(ImapError::No("over quota".into())), AppError::Imap(m) if m == "over quota")
        );
        assert!(matches!(
            AppError::from(ImapError::Bad("bad command".into())),
            AppError::Imap(_)
        ));
        let reset = std::io::Error::new(std::io::ErrorKind::ConnectionReset, "reset");
        assert!(matches!(
            AppError::from(ImapError::Io(reset)),
            AppError::Network(_)
        ));
        assert!(matches!(
            AppError::from(ImapError::ConnectionLost),
            AppError::Network(_)
        ));
        let garbled = async_imap::error::ParseError::Unexpected("* garbage".into());
        assert!(matches!(
            AppError::from(ImapError::Parse(garbled)),
            AppError::Network(_)
        ));
    }

    #[test]
    fn kinds_serialize_as_stable_snake_case_codes() {
        let codes = [
            (ErrorKind::StaleFolder, "stale_folder"),
            (
                ErrorKind::ConfirmPermanentDelete,
                "confirm_permanent_delete",
            ),
            (ErrorKind::SpecialFolderMissing, "special_folder_missing"),
            (ErrorKind::Timeout, "timeout"),
            (ErrorKind::Network, "network"),
            (ErrorKind::Auth, "auth"),
            (ErrorKind::Invalid, "invalid"),
            (ErrorKind::NotFound, "not_found"),
            (ErrorKind::BlockedAttachment, "blocked_attachment"),
            (ErrorKind::TooLarge, "too_large"),
            (ErrorKind::Refused, "refused"),
            (ErrorKind::HostPaused, "host_paused"),
            (ErrorKind::HostUnresponsive, "host_unresponsive"),
            (ErrorKind::Storage, "storage"),
        ];
        for (kind, code) in codes {
            assert_eq!(serde_json::to_value(kind).unwrap(), serde_json::json!(code));
        }
    }

    #[test]
    fn app_error_serializes_kind_detail_and_english_message() {
        let json =
            serde_json::to_value(AppError::SpecialFolderMissing(SpecialRole::Trash)).unwrap();
        assert_eq!(
            json,
            serde_json::json!({ "kind": "special_folder_missing", "detail": "trash", "message": "No trash folder is known for this account" })
        );
        let json = serde_json::to_value(AppError::ConfirmPermanent).unwrap();
        assert_eq!(json["kind"], "confirm_permanent_delete");
        assert!(json.get("detail").is_none());
        let json = serde_json::to_value(AppError::StaleFolder).unwrap();
        assert_eq!(json["kind"], "stale_folder");
        let paused = AppError::HostPaused {
            host: "h".into(),
            minutes: 2,
            wait: std::time::Duration::from_secs(120),
        };
        let json = serde_json::to_value(paused).unwrap();
        assert_eq!(json["kind"], "host_paused");
        assert_eq!(json["detail"], "h");
        assert_eq!(json["retryAfter"], 120);
    }

    #[test]
    fn a_rejected_input_is_invalid_with_its_code_as_detail() {
        let json = serde_json::to_value(AppError::rejected(
            invalid::RULE_NAME,
            "Give the rule a name",
        ))
        .unwrap();
        assert_eq!(
            json,
            serde_json::json!({ "kind": "invalid", "detail": "rule_name", "message": "Give the rule a name" })
        );
        // An internal refusal stays `invalid` without a detail.
        let json = serde_json::to_value(AppError::Invalid("x".into())).unwrap();
        assert_eq!(json["kind"], "invalid");
        assert!(json.get("detail").is_none());
    }

    #[test]
    fn existing_variants_map_to_kinds() {
        assert_eq!(AppError::Imap("x".into()).kind(), ErrorKind::Refused);
        assert_eq!(
            AppError::network(NetCause::Other, "x").kind(),
            ErrorKind::Network
        );
        assert_eq!(AppError::AccountNotFound.kind(), ErrorKind::NotFound);
        assert_eq!(AppError::Auth("x".into()).kind(), ErrorKind::Auth);
        assert_eq!(
            AppError::Unsupported(Capability::Uidplus).kind(),
            ErrorKind::Refused
        );
    }

    /// The cause comes from the `io::ErrorKind`, so a localized OS message
    /// (Spanish Windows, say) classifies exactly like the English one.
    #[test]
    fn a_network_cause_is_typed_from_the_io_kind_never_from_text() {
        use std::io::{Error, ErrorKind as K};
        let cause = |kind: K, text: &str| match AppError::from(Error::new(kind, text)) {
            AppError::Network(net) => net.cause,
            other => panic!("not a network error: {other:?}"),
        };
        assert_eq!(
            cause(K::TimedOut, "Intento de conexión fallido"),
            NetCause::NoAnswer
        );
        assert_eq!(cause(K::ConnectionRefused, "x"), NetCause::Refused);
        assert_eq!(cause(K::ConnectionAborted, "x"), NetCause::Refused);
        assert_eq!(cause(K::ConnectionReset, "timed out"), NetCause::Reset);
        assert_eq!(cause(K::UnexpectedEof, "x"), NetCause::Reset);
        assert_eq!(cause(K::PermissionDenied, "refused"), NetCause::Other);
        assert_eq!(AppError::closed().detail().as_deref(), Some("reset"));
    }

    #[test]
    fn a_network_error_sends_its_cause_and_other_details_are_codes_only() {
        let json = serde_json::to_value(AppError::network(NetCause::NoAnswer, "h did not answer"))
            .unwrap();
        assert_eq!(json["kind"], "network");
        assert_eq!(json["detail"], "no_answer");
        let json = serde_json::to_value(AppError::Unsupported(Capability::MoveOrUidplus)).unwrap();
        assert_eq!(json["kind"], "refused");
        assert_eq!(json["detail"], "needs_move_or_uidplus");
        let json = serde_json::to_value(AppError::NotFound(not_found::MESSAGE)).unwrap();
        assert_eq!(json["detail"], "message");
        // A size sentence is a diagnostic for the log, not a detail.
        let json =
            serde_json::to_value(AppError::TooLarge("This message is 60 MB".into())).unwrap();
        assert!(json.get("detail").is_none());
    }

    #[test]
    fn a_cause_carries_kind_and_code_without_a_message() {
        let cause = Cause::of(&AppError::Unsupported(Capability::Uidplus));
        assert_eq!(
            serde_json::to_value(&cause).unwrap(),
            serde_json::json!({ "kind": "refused", "detail": "needs_uidplus" })
        );
        let bare = Cause::of(&AppError::StaleFolder);
        assert_eq!(
            serde_json::to_value(&bare).unwrap(),
            serde_json::json!({ "kind": "stale_folder" })
        );
        assert_eq!(
            Cause::new(ErrorKind::Network, detail::NOT_ATTEMPTED)
                .detail
                .as_deref(),
            Some("not_attempted")
        );
    }

    #[test]
    fn sign_in_errors_are_auth_with_their_code_and_message() {
        let err = AppError::sign_in(sign_in::EXPIRED, "Google sign-in expired");
        assert_eq!(err.kind(), ErrorKind::Auth);
        assert!(err.is_auth());
        assert_eq!(err.detail().as_deref(), Some("expired"));
        assert_eq!(err.to_string(), "Sign-in failed: Google sign-in expired");
        assert!(AppError::Auth("x".into()).is_auth());
        assert!(!AppError::Timeout.is_auth());

        for (code, expected) in [
            (sign_in::ADMIN_CONSENT, "admin_consent"),
            (sign_in::CONDITIONAL_ACCESS, "conditional_access"),
            (sign_in::AUTH_DISABLED, "auth_disabled"),
        ] {
            let err = AppError::sign_in(code, "work sign-in blocked");
            assert_eq!(err.kind(), ErrorKind::Auth);
            assert!(err.is_auth());
            assert_eq!(err.detail().as_deref(), Some(expected));
        }
    }

    #[test]
    fn imap_throttling_responses_map_to_busy() {
        for msg in [
            "[THROTTLED] Connection throttled (Failure)",
            "[OVERQUOTA] Bandwidth limits were exceeded (Failure)",
            "[ALERT] Too many simultaneous connections. (Failure)",
            "Too many simultaneous connections (Failure)",
            "[UNAVAILABLE] Temporary server error",
            "[LIMIT] Connection limit reached",
            "Server Busy. Request is throttled.",
            "User is throttled. Rate limit exceeded.",
            "Too many connections from this IP",
        ] {
            let err = AppError::from(ImapError::No(msg.into()));
            assert!(
                matches!(err, AppError::Busy(_)),
                "expected Busy for {msg:?}, got {err:?}"
            );
            assert_eq!(err.detail().as_deref(), Some(refused::SERVER_BUSY));
        }

        // Plain non-throttling refusals stay AppError::Imap.
        assert!(matches!(
            AppError::from(ImapError::No("Mailbox does not exist".into())),
            AppError::Imap(_)
        ));
    }

    #[test]
    fn an_unreadable_sealed_file_is_storage_with_its_own_detail() {
        let err = AppError::Unreadable {
            file: "book.bin".into(),
        };
        let json = serde_json::to_value(&err).unwrap();
        assert_eq!(json["kind"], "storage");
        assert_eq!(json["detail"], "unreadable");
        assert_eq!(
            json["message"],
            "book.bin is unreadable and was not changed"
        );
        assert!(json.get("retryAfter").is_none());
    }
}
