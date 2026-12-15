//! Folder-generation (UIDVALIDITY) binding and UIDPLUS gating.

use async_imap::Session;
use async_imap::types::{Fetch, Mailbox};
use futures::TryStreamExt;

use super::Capabilities;
use super::Stream;
use crate::error::{AppError, AppResult, Capability};
use crate::message_ref::FolderRef;

/// Refuses a request made against another generation of the folder: UIDs are
/// only meaningful with the UIDVALIDITY they were listed under. The error is
/// the typed [`AppError::StaleFolder`], never a message the interface parses.
pub fn validity_matches(expected: u32, actual: Option<u32>) -> AppResult<()> {
    if actual == Some(expected) {
        Ok(())
    } else {
        Err(AppError::StaleFolder)
    }
}

/// THE guard of the message-identity contract (see `message_ref.rs`): opens
/// `folder` (SELECT when `writable`, EXAMINE otherwise) and refuses with
/// [`AppError::StaleFolder`] unless the server's UIDVALIDITY is the one the
/// ref carries. Every command that fetches, flags, copies, moves or expunges
/// UIDs calls this first; nothing else in the backend selects a folder to act
/// on UIDs it received from the interface.
pub async fn select_bound<S: Stream>(
    session: &mut Session<S>,
    folder: &FolderRef,
    writable: bool,
) -> AppResult<Bound> {
    bind(session, folder, writable, false).await
}

/// Proof that a folder is selected at the generation a [`FolderRef`] names, and
/// of what the server was already asked about it. Later steps of the same
/// operation take `&Bound` instead of selecting or checking capabilities again.
#[derive(Debug)]
pub struct Bound {
    /// The SELECT/EXAMINE response.
    pub mailbox: Mailbox,
    /// The server advertised UIDPLUS (checked by this operation, not assumed).
    uidplus: bool,
}

impl Bound {
    /// Records that this session advertised UIDPLUS (verified by the caller).
    pub(super) fn mark_uidplus(&mut self) {
        self.uidplus = true;
    }

    pub(super) fn has_uidplus(&self) -> bool {
        self.uidplus
    }
}

pub(super) async fn bind<S: Stream>(
    session: &mut Session<S>,
    folder: &FolderRef,
    writable: bool,
    uidplus: bool,
) -> AppResult<Bound> {
    let mailbox = if writable {
        session.select(&folder.folder).await?
    } else {
        session.examine(&folder.folder).await?
    };
    validity_matches(folder.uid_validity, mailbox.uid_validity)?;
    Ok(Bound { mailbox, uidplus })
}

/// The binding for removing messages by UID: UIDPLUS is checked first (a server
/// without it is refused before anything is selected, because a plain EXPUNGE
/// would also remove what something else marked \Deleted), then the folder is
/// selected through the generation check. One SELECT; the capabilities are the
/// ones read when the connection was opened.
pub async fn bind_for_removal<S: Stream>(
    session: &mut Session<S>,
    caps: &Capabilities,
    folder: &FolderRef,
) -> AppResult<Bound> {
    require_uidplus(caps)?;
    bind(session, folder, true, true).await
}

pub(super) async fn uid_fetch_all<S: Stream>(
    session: &mut Session<S>,
    set: &str,
    query: &str,
) -> AppResult<Vec<Fetch>> {
    let fetches: Vec<Fetch> = session.uid_fetch(set, query).await?.try_collect().await?;
    Ok(fetches)
}

/// Refuses, before anything is selected, a server that cannot remove just the
/// chosen UIDs: without UIDPLUS a plain EXPUNGE would also remove messages
/// something else marked \Deleted.
fn require_uidplus(caps: &Capabilities) -> AppResult<()> {
    if caps.uidplus {
        Ok(())
    } else {
        Err(AppError::Unsupported(Capability::Uidplus))
    }
}
