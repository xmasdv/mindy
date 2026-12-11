//! Errors returned to the interface as typed codes.
//!
//! The interface receives `{ "kind": <snake_case code>, "detail": <optional
//! machine detail, e.g. a role or host>, "retryAfter": <optional seconds>,
//! "message": <English diagnostic, for logs only> }`. User-facing text lives
//! in the frontend (`src/lib/errors.ts`), keyed by `kind`.

use serde::ser::SerializeStruct;
use serde::{Deserialize, Serialize, Serializer};

/// Stable error codes shared with `AppErrorKind` in `src/lib/errors.ts`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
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

#[derive(Debug, thiserror::Error)]
pub enum AppError {
    #[error("{0}")]
    Invalid(String),
    #[error("Account not found")]
    AccountNotFound,
    #[error("Sign-in failed: {0}")]
    Auth(String),
    /// The IMAP server refused a command (NO or BAD). The connection is fine.
    #[error("Mail server error: {0}")]
    Imap(String),
    #[error("Sending failed: {0}")]
    Smtp(String),
    /// The connection failed or broke; the session must not be reused.
    #[error("Could not reach the server: {0}")]
    Network(String),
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
    #[error("special-folder-missing:{0}")]
    SpecialFolderMissing(String),
    /// A delete would remove messages for good (they already are in Trash) and
    /// the caller did not say the user confirmed. Nothing was changed.
    #[error("confirm-permanent-delete")]
    ConfirmPermanent,
    /// The ref's UIDVALIDITY no longer matches the folder. Nothing was changed.
    #[error("The folder changed on the server")]
    StaleFolder,
    #[error("The operation timed out")]
    Timeout,
    #[error("Not found: {0}")]
    NotFound(String),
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
}

pub type AppResult<T> = Result<T, AppError>;

impl AppError {
    /// The stable code the interface switches on.
    pub fn kind(&self) -> ErrorKind {
        match self {
            AppError::Invalid(_) => ErrorKind::Invalid,
            AppError::AccountNotFound | AppError::NotFound(_) => ErrorKind::NotFound,
            AppError::Auth(_) => ErrorKind::Auth,
            AppError::Imap(_) | AppError::Smtp(_) | AppError::Refused(_) => ErrorKind::Refused,
            AppError::Network(_) => ErrorKind::Network,
            AppError::HostPaused { .. } => ErrorKind::HostPaused,
            AppError::HostUnresponsive { .. } => ErrorKind::HostUnresponsive,
            AppError::SpecialFolderMissing(_) => ErrorKind::SpecialFolderMissing,
            AppError::ConfirmPermanent => ErrorKind::ConfirmPermanentDelete,
            AppError::StaleFolder => ErrorKind::StaleFolder,
            AppError::Timeout => ErrorKind::Timeout,
            AppError::BlockedAttachment(_) => ErrorKind::BlockedAttachment,
            AppError::TooLarge(_) => ErrorKind::TooLarge,
            AppError::Secret(_) | AppError::Storage(_) => ErrorKind::Storage,
        }
    }

    /// Optional machine detail (role name, host) for the interface.
    pub fn detail(&self) -> Option<String> {
        match self {
            AppError::SpecialFolderMissing(role) => Some(role.clone()),
            AppError::HostPaused { host, .. } => Some(host.clone()),
            AppError::BlockedAttachment(d) | AppError::TooLarge(d) | AppError::NotFound(d) => {
                Some(d.clone())
            }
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

impl From<async_imap::error::Error> for AppError {
    fn from(err: async_imap::error::Error) -> Self {
        use async_imap::error::Error;
        match err {
            Error::No(msg) | Error::Bad(msg) => AppError::Imap(msg),
            // A lost connection or an unreadable response leaves the stream
            // unusable; only a new session can continue.
            Error::Io(e) => AppError::Network(e.to_string()),
            Error::ConnectionLost => AppError::Network("connection lost".into()),
            Error::Parse(e) => AppError::Network(format!("unreadable server response: {e}")),
            other => AppError::Imap(other.to_string()),
        }
    }
}

impl From<std::io::Error> for AppError {
    fn from(err: std::io::Error) -> Self {
        AppError::Network(err.to_string())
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
        let json = serde_json::to_value(AppError::SpecialFolderMissing("trash".into())).unwrap();
        assert_eq!(
            json,
            serde_json::json!({ "kind": "special_folder_missing", "detail": "trash", "message": "special-folder-missing:trash" })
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
    fn existing_variants_map_to_kinds() {
        assert_eq!(AppError::Imap("x".into()).kind(), ErrorKind::Refused);
        assert_eq!(AppError::Network("x".into()).kind(), ErrorKind::Network);
        assert_eq!(AppError::AccountNotFound.kind(), ErrorKind::NotFound);
        assert_eq!(AppError::Auth("x".into()).kind(), ErrorKind::Auth);
    }
}
