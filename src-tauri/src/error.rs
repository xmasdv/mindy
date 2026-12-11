//! Errors returned to the interface as readable messages.

use serde::{Serialize, Serializer};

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
    #[error("Mindy pausó las conexiones a {host} para no ser bloqueado por el servidor; reintenta en {minutes} min")]
    HostPaused { host: String, minutes: u64, wait: std::time::Duration },
    /// Several connection attempts in a row got no answer at all.
    #[error("El servidor no responde. Puede que tu IP esté bloqueada por el firewall del hosting.")]
    HostUnresponsive { wait: std::time::Duration },
    /// An action needs a special folder (`trash`, `junk`, `drafts`, `sent`,
    /// `archive`) that is neither detected nor mapped. Nothing was changed; the
    /// interface asks the user to pick one. The text is parsed by the interface.
    #[error("special-folder-missing:{0}")]
    SpecialFolderMissing(String),
    /// A delete would remove messages for good (they already are in Trash) and
    /// the caller did not say the user confirmed. Nothing was changed. The text is parsed by the interface.
    #[error("confirm-permanent-delete")]
    ConfirmPermanent,
    #[error("Credential store error: {0}")]
    Secret(String),
    #[error("Could not save settings: {0}")]
    Storage(String),
}

pub type AppResult<T> = Result<T, AppError>;

impl AppError {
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
        serializer.serialize_str(&self.to_string())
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
        assert!(matches!(AppError::from(ImapError::No("over quota".into())), AppError::Imap(m) if m == "over quota"));
        assert!(matches!(AppError::from(ImapError::Bad("bad command".into())), AppError::Imap(_)));
        let reset = std::io::Error::new(std::io::ErrorKind::ConnectionReset, "reset");
        assert!(matches!(AppError::from(ImapError::Io(reset)), AppError::Network(_)));
        assert!(matches!(AppError::from(ImapError::ConnectionLost), AppError::Network(_)));
        let garbled = async_imap::error::ParseError::Unexpected("* garbage".into());
        assert!(matches!(AppError::from(ImapError::Parse(garbled)), AppError::Network(_)));
    }
}
