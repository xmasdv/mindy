//! The import sessions (2.0 #230): the rows of a file read for a preview, held in
//! memory until the user commits or cancels. A session lasts 30 minutes, and at
//! most three are kept (the oldest goes first). Nothing here is written to disk,
//! and the webview only ever holds the opaque id.

use std::sync::Mutex;
use std::time::{Duration, Instant};

use super::import::Row;
use crate::error::{AppError, AppResult, invalid};

/// How long a preview stays open.
pub const TTL: Duration = Duration::from_secs(30 * 60);
/// Most sessions kept at once.
pub const MAX_SESSIONS: usize = 3;

/// The rows of one preview.
pub struct Pending {
    pub rows: Vec<Row>,
    created: Instant,
}

/// The open previews. Managed as Tauri state.
#[derive(Default)]
pub struct ImportSessions {
    sessions: Mutex<Vec<(String, Pending)>>,
}

impl ImportSessions {
    /// Keeps the rows under `id`. When there are already [`MAX_SESSIONS`], the oldest goes.
    pub fn insert(&self, id: String, rows: Vec<Row>) {
        let now = Instant::now();
        let mut sessions = crate::state::lock(&self.sessions);
        sessions.retain(|(_, pending)| !is_expired(pending.created, now));
        while sessions.len() >= MAX_SESSIONS {
            sessions.remove(0);
        }
        sessions.push((id, Pending { rows, created: now }));
    }

    /// Takes the session out for a commit. It is gone unless [`ImportSessions::restore`] puts it back.
    pub fn take(&self, id: &str) -> AppResult<Pending> {
        let now = Instant::now();
        let mut sessions = crate::state::lock(&self.sessions);
        sessions.retain(|(_, pending)| !is_expired(pending.created, now));
        let position = sessions
            .iter()
            .position(|(key, _)| key == id)
            .ok_or_else(expired)?;
        Ok(sessions.remove(position).1)
    }

    /// Puts a session back after a commit failed, so the user can try again. Other previews may have
    /// been opened meanwhile, so the cap holds here too: the oldest goes first. An expired one is dropped.
    pub fn restore(&self, id: String, pending: Pending) {
        let now = Instant::now();
        let mut sessions = crate::state::lock(&self.sessions);
        sessions.retain(|(_, kept)| !is_expired(kept.created, now));
        if is_expired(pending.created, now) {
            return;
        }
        while sessions.len() >= MAX_SESSIONS {
            sessions.remove(0);
        }
        sessions.push((id, pending));
    }

    /// Drops a session. An unknown id is ignored.
    pub fn cancel(&self, id: &str) {
        crate::state::lock(&self.sessions).retain(|(key, _)| key != id);
    }
}

fn is_expired(created: Instant, now: Instant) -> bool {
    now.saturating_duration_since(created) >= TTL
}

fn expired() -> AppError {
    AppError::rejected(invalid::IMPORT_EXPIRED, "the import is no longer open")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rows() -> Vec<Row> {
        Vec::new()
    }

    #[test]
    fn a_session_expires_after_thirty_minutes() {
        let created = Instant::now();
        assert!(!is_expired(created, created + TTL - Duration::from_secs(1)));
        assert!(is_expired(created, created + TTL));
    }

    #[test]
    fn a_taken_session_is_gone_until_it_is_restored() {
        let sessions = ImportSessions::default();
        sessions.insert("a".into(), rows());
        let pending = sessions.take("a").expect("open");
        assert!(sessions.take("a").is_err());
        sessions.restore("a".into(), pending);
        assert!(sessions.take("a").is_ok());
    }

    #[test]
    fn restore_keeps_the_cap_when_other_previews_opened_meanwhile() {
        let sessions = ImportSessions::default();
        for id in ["a", "b", "c"] {
            sessions.insert(id.into(), rows());
        }
        let pending = sessions.take("a").expect("open");
        sessions.insert("d".into(), rows());
        sessions.restore("a".into(), pending);
        assert_eq!(crate::state::lock(&sessions.sessions).len(), MAX_SESSIONS);
        assert!(
            sessions.take("b").is_err(),
            "the oldest of the kept ones went"
        );
        assert!(sessions.take("a").is_ok());
    }

    #[test]
    fn a_fourth_session_pushes_out_the_oldest() {
        let sessions = ImportSessions::default();
        for id in ["a", "b", "c", "d"] {
            sessions.insert(id.into(), rows());
        }
        assert!(sessions.take("a").is_err(), "the oldest is gone");
        assert!(sessions.take("d").is_ok());
    }

    #[test]
    fn cancel_drops_the_session_and_ignores_unknown_ids() {
        let sessions = ImportSessions::default();
        sessions.insert("a".into(), rows());
        sessions.cancel("missing");
        sessions.cancel("a");
        assert!(sessions.take("a").is_err());
    }
}
