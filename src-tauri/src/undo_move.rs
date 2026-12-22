//! In-memory, session-only undo history for moves, archive, junk and Trash deletes (#218).
//!
//! Nothing here is written to disk and no message bodies or subjects are stored.
//! A group is recorded only when every moved message returned an exact `COPYUID`
//! or `APPENDUID` mapping; undo never searches or guesses destination UIDs.

use std::collections::{HashSet, VecDeque};

use async_imap::Session;
use futures::TryStreamExt;
use serde::{Deserialize, Serialize};

use crate::cross_move::{self, Removal};
use crate::error::{AppError, AppResult, Capability};
use crate::imap::{self, Capabilities, CopyUid, MovePolicy, Stream};
use crate::message_ref::{FolderRef, MessageRef};

/// Maximum undo groups kept in memory per session (oldest dropped FIFO).
pub const UNDO_CAP: usize = 10;

/// What kind of triage move created an [`UndoGroup`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum UndoKind {
    Move,
    Archive,
    Junk,
    Trash,
}

/// Why an undo was refused without mutating any folder.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(test, derive(ts_rs::TS))]
pub enum UndoRefusal {
    FolderChanged,
}

/// Result of running `undo_move` for one session group id.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(test, derive(ts_rs::TS))]
pub struct UndoOutcome {
    pub restored: u32,
    pub skipped: u32,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(test, ts(optional))]
    pub refused: Option<UndoRefusal>,
}

impl UndoOutcome {
    pub fn empty() -> Self {
        Self {
            restored: 0,
            skipped: 0,
            refused: None,
        }
    }

    pub fn refused(reason: UndoRefusal) -> Self {
        Self {
            restored: 0,
            skipped: 0,
            refused: Some(reason),
        }
    }
}

/// One moved message tracked by its original folder generation and exact
/// destination [`MessageRef`] from `COPYUID` or `APPENDUID`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MovedMessage {
    pub source: FolderRef,
    pub dest: MessageRef,
    pub cross_account: bool,
}

/// One undoable user action (single message or multi-select batch).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UndoGroup {
    pub id: u32,
    pub kind: UndoKind,
    pub moves: Vec<MovedMessage>,
}

struct HistoryState {
    next_id: u32,
    groups: VecDeque<UndoGroup>,
}

impl Default for HistoryState {
    fn default() -> Self {
        Self {
            next_id: 1,
            groups: VecDeque::new(),
        }
    }
}

/// Session-only in-memory stack of recent moves. Empty on startup and never persisted.
#[derive(Default)]
pub struct UndoHistory {
    inner: std::sync::Mutex<HistoryState>,
}

impl UndoHistory {
    /// Records `moves` as one undo group and returns its session id.
    /// Returns `None` if `moves` is empty. Drops the oldest group past [`UNDO_CAP`].
    pub fn push(&self, kind: UndoKind, moves: Vec<MovedMessage>) -> Option<u32> {
        if moves.is_empty() {
            return None;
        }
        let mut state = crate::state::lock(&self.inner);
        let id = state.next_id;
        state.next_id = state.next_id.wrapping_add(1).max(1);
        state.groups.push_back(UndoGroup { id, kind, moves });
        while state.groups.len() > UNDO_CAP {
            state.groups.pop_front();
        }
        Some(id)
    }

    /// Takes the group with `group_id` out of history so it can be undone at most once.
    pub fn take(&self, group_id: u32) -> Option<UndoGroup> {
        let mut state = crate::state::lock(&self.inner);
        let pos = state.groups.iter().position(|g| g.id == group_id)?;
        state.groups.remove(pos)
    }

    /// Drops every group that references `account_id` as source or destination.
    pub fn clear_account(&self, account_id: &str) {
        let mut state = crate::state::lock(&self.inner);
        state.groups.retain(|group| {
            !group
                .moves
                .iter()
                .any(|m| m.source.account_id == account_id || m.dest.account_id == account_id)
        });
    }

    #[cfg(test)]
    fn len(&self) -> usize {
        crate::state::lock(&self.inner).groups.len()
    }
}

/// Builds exact [`MovedMessage`] entries for a same-account move from `COPYUID`.
/// Returns `None` unless `copy_uid` has a non-zero destination `UIDVALIDITY` and
/// maps every distinct requested source UID one-to-one to a distinct non-zero
/// destination UID. Partial or mismatched mappings return `None` (never guessed).
pub fn same_account_moves(
    source: &FolderRef,
    target: &str,
    requested_uids: &[u32],
    copy_uid: Option<CopyUid>,
) -> Option<Vec<MovedMessage>> {
    let copy_uid = copy_uid?;
    if copy_uid.uid_validity == 0 || requested_uids.is_empty() {
        return None;
    }
    let expected: HashSet<u32> = requested_uids.iter().copied().collect();
    if copy_uid.pairs.len() != expected.len() {
        return None;
    }
    let mut seen_src = HashSet::with_capacity(expected.len());
    let mut seen_dst = HashSet::with_capacity(expected.len());
    let mut moves = Vec::with_capacity(expected.len());
    for (src_uid, dst_uid) in copy_uid.pairs {
        if !expected.contains(&src_uid)
            || dst_uid == 0
            || !seen_src.insert(src_uid)
            || !seen_dst.insert(dst_uid)
        {
            return None;
        }
        moves.push(MovedMessage {
            source: source.clone(),
            dest: MessageRef {
                account_id: source.account_id.clone(),
                folder: target.to_owned(),
                uid_validity: copy_uid.uid_validity,
                uid: dst_uid,
            },
            cross_account: false,
        });
    }
    Some(moves)
}

/// Returns the subset of `uids` that still exist in the currently selected mailbox,
/// preserving requested order (deduplicated). Unsolicited FETCH rows for other UIDs
/// are ignored.
pub async fn existing_uids<S: Stream>(
    session: &mut Session<S>,
    uids: &[u32],
) -> AppResult<Vec<u32>> {
    if uids.is_empty() {
        return Ok(Vec::new());
    }
    let wanted: HashSet<u32> = uids.iter().copied().collect();
    let set = imap::uid_ranges(uids);
    let mut stream = session.uid_fetch(&set, "(UID)").await?;
    let mut found = HashSet::with_capacity(wanted.len());
    while let Some(fetch) = stream.try_next().await? {
        if let Some(uid) = fetch.uid
            && wanted.contains(&uid)
        {
            found.insert(uid);
        }
    }
    let mut ordered = Vec::with_capacity(found.len());
    let mut seen = HashSet::with_capacity(found.len());
    for &uid in uids {
        if found.contains(&uid) && seen.insert(uid) {
            ordered.push(uid);
        }
    }
    Ok(ordered)
}

/// Outcome of checking destination folder validity and UID presence before undoing.
pub enum DestCheck {
    Ready { present: Vec<u32>, skipped: u32 },
    Refused(UndoRefusal),
}

/// Verifies the destination folder's `UIDVALIDITY` (read-only) and returns which
/// `dest_uids` still exist there alongside the missing count.
pub async fn verify_dest_and_existing<S: Stream>(
    session: &mut Session<S>,
    dest_folder: &FolderRef,
    dest_uids: &[u32],
) -> AppResult<DestCheck> {
    match imap::select_bound(session, dest_folder, false).await {
        Ok(_) => {}
        Err(AppError::StaleFolder) => return Ok(DestCheck::Refused(UndoRefusal::FolderChanged)),
        Err(e) => return Err(e),
    }
    let present = existing_uids(session, dest_uids).await?;
    let skipped = u32::try_from(dest_uids.len().saturating_sub(present.len())).unwrap_or(u32::MAX);
    Ok(DestCheck::Ready { present, skipped })
}

/// Verifies the source folder's `UIDVALIDITY` (read-only) before restoring messages into it.
/// Returns `Some(UndoRefusal::FolderChanged)` when the source folder generation changed.
pub async fn verify_source_validity<S: Stream>(
    session: &mut Session<S>,
    source: &FolderRef,
) -> AppResult<Option<UndoRefusal>> {
    match imap::select_bound(session, source, false).await {
        Ok(_) => Ok(None),
        Err(AppError::StaleFolder) => Ok(Some(UndoRefusal::FolderChanged)),
        Err(e) => Err(e),
    }
}

/// Undoes a same-account move on one IMAP session:
/// 1. `SELECT` destination folder and verify `dest_folder.uid_validity` (mismatch refuses with zero further commands).
/// 2. `STATUS` source folder `(UIDVALIDITY)` and verify `source.uid_validity` without changing selection.
/// 3. `UID FETCH <set> (UID)` to keep only destination UIDs that still exist (skipping missing ones).
/// 4. Move the remaining UIDs back to `source.folder` in a single `UID MOVE` (or `UID COPY` + `UID EXPUNGE`).
pub async fn undo_same_account<S: Stream>(
    session: &mut Session<S>,
    caps: &Capabilities,
    source: &FolderRef,
    dest_folder: &FolderRef,
    dest_uids: &[u32],
) -> AppResult<UndoOutcome> {
    if dest_uids.is_empty() {
        return Ok(UndoOutcome::empty());
    }
    let mut bound = match imap::select_bound(session, dest_folder, true).await {
        Ok(b) => b,
        Err(AppError::StaleFolder) => return Ok(UndoOutcome::refused(UndoRefusal::FolderChanged)),
        Err(e) => return Err(e),
    };
    match session.status(&source.folder, "(UIDVALIDITY)").await {
        Ok(mailbox) => {
            if mailbox.uid_validity != Some(source.uid_validity) {
                return Ok(UndoOutcome::refused(UndoRefusal::FolderChanged));
            }
        }
        Err(e) => {
            let err = AppError::from(e);
            if matches!(err, AppError::Imap(_)) {
                return Ok(UndoOutcome::refused(UndoRefusal::FolderChanged));
            }
            return Err(err);
        }
    }
    let present = existing_uids(session, dest_uids).await?;
    let skipped = u32::try_from(dest_uids.len().saturating_sub(present.len())).unwrap_or(u32::MAX);
    if present.is_empty() {
        return Ok(UndoOutcome {
            restored: 0,
            skipped,
            refused: None,
        });
    }
    imap::move_messages_bound(
        session,
        caps,
        &mut bound,
        &present,
        &source.folder,
        MovePolicy::Any,
    )
    .await
    .map_err(AppError::from)?;
    Ok(UndoOutcome {
        restored: u32::try_from(present.len()).unwrap_or(u32::MAX),
        skipped,
        refused: None,
    })
}

/// Undoes a cross-account move given direct sessions to the destination and source accounts:
/// verifies both folders' `UIDVALIDITY` and existence first, then copies each present
/// message back to `source` (preserving flags and internal date) and expunges only its
/// exact destination UID.
pub async fn undo_cross_account_sessions<S: Stream>(
    dest_session: &mut Session<S>,
    dest_caps: &Capabilities,
    src_session: &mut Session<S>,
    source: &FolderRef,
    dest_folder: &FolderRef,
    dest_uids: &[u32],
) -> AppResult<UndoOutcome> {
    if dest_uids.is_empty() {
        return Ok(UndoOutcome::empty());
    }
    let (present, mut skipped) =
        match verify_dest_and_existing(dest_session, dest_folder, dest_uids).await? {
            DestCheck::Ready { present, skipped } => (present, skipped),
            DestCheck::Refused(refusal) => return Ok(UndoOutcome::refused(refusal)),
        };
    if present.is_empty() {
        return Ok(UndoOutcome {
            restored: 0,
            skipped,
            refused: None,
        });
    }
    if !dest_caps.uidplus {
        return Err(AppError::Unsupported(Capability::Uidplus));
    }
    if let Some(refusal) = verify_source_validity(src_session, source).await? {
        return Ok(UndoOutcome::refused(refusal));
    }
    let mut restored = 0u32;
    for uid in present {
        let message = match cross_move::read_source(dest_session, dest_folder, uid).await {
            Ok(m) => m,
            Err(AppError::NotFound(_)) => {
                skipped = skipped.saturating_add(1);
                continue;
            }
            Err(AppError::StaleFolder) if restored == 0 => {
                return Ok(UndoOutcome::refused(UndoRefusal::FolderChanged));
            }
            Err(e) => return Err(e),
        };
        cross_move::store_copy(src_session, &source.folder, &message).await?;
        match cross_move::remove_source(dest_session, dest_caps, dest_folder, uid).await? {
            Removal::Removed => {
                restored = restored.saturating_add(1);
            }
            Removal::Kept(_) | Removal::MarkedDeleted(_) => {
                return Err(AppError::Imap(
                    "Copied back, but the destination copy could not be removed".into(),
                ));
            }
        }
    }
    Ok(UndoOutcome {
        restored,
        skipped,
        refused: None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::SpecialFolders;
    use crate::test_support::fake_imap::{self, Action, Script as ImapScript};
    use crate::test_support::fixtures::fref;

    const BODY: &[u8] = b"Subject: hello\r\n\r\nbody";

    fn sample_move(src_acc: &str, dst_acc: &str, uid: u32) -> MovedMessage {
        MovedMessage {
            source: FolderRef {
                account_id: src_acc.into(),
                folder: "INBOX".into(),
                uid_validity: 7,
            },
            dest: MessageRef {
                account_id: dst_acc.into(),
                folder: "Archive".into(),
                uid_validity: 1,
                uid,
            },
            cross_account: src_acc != dst_acc,
        }
    }

    #[tokio::test]
    async fn copyuid_drives_exact_undo_move() {
        let history = UndoHistory::default();
        let source = fref("INBOX", 7);

        let (copy_uid, move_cmds) = ImapScript::new()
            .caps("MOVE UIDPLUS")
            .validity(7)
            .on_command(|tag, cmd| {
                if cmd.starts_with("UID MOVE ") {
                    Action::Reply(format!(
                        "* OK [COPYUID 1 7 42] moved\r\n* 1 EXPUNGE\r\n{tag} OK done\r\n"
                    ))
                } else {
                    Action::Default
                }
            })
            .run_connected(|mut s, caps| async move {
                let res = imap::move_messages(
                    &mut s,
                    &caps,
                    &fref("INBOX", 7),
                    &[7],
                    "Archive",
                    MovePolicy::Any,
                )
                .await
                .unwrap();
                (res, s)
            })
            .await;
        assert_eq!(
            move_cmds,
            ["CAPABILITY", "SELECT \"INBOX\"", "UID MOVE 7 \"Archive\""]
        );

        let moves = same_account_moves(&source, "Archive", &[7], copy_uid).unwrap();
        let id = history.push(UndoKind::Move, moves).unwrap();
        let group = history.take(id).unwrap();
        let dest_folder = group.moves[0].dest.folder_ref();
        let dest_uids: Vec<u32> = group.moves.iter().map(|m| m.dest.uid).collect();

        let (outcome, undo_cmds) = ImapScript::new()
            .caps("MOVE UIDPLUS")
            .validity(1)
            .on_command(|tag, cmd| {
                if cmd.starts_with("STATUS ") {
                    Action::Reply(format!(
                        "* STATUS \"INBOX\" (UIDVALIDITY 7)\r\n{tag} OK status\r\n"
                    ))
                } else if cmd.starts_with("UID FETCH ") {
                    Action::Reply(format!("* 1 FETCH (UID 42)\r\n{tag} OK fetch\r\n"))
                } else {
                    Action::Default
                }
            })
            .run_connected(|mut s, caps| async move {
                let res = undo_same_account(&mut s, &caps, &source, &dest_folder, &dest_uids)
                    .await
                    .unwrap();
                (res, s)
            })
            .await;

        assert_eq!(
            outcome,
            UndoOutcome {
                restored: 1,
                skipped: 0,
                refused: None,
            }
        );
        assert_eq!(
            undo_cmds,
            [
                "CAPABILITY",
                "SELECT \"Archive\"",
                "STATUS \"INBOX\" (UIDVALIDITY)",
                "UID FETCH 42 (UID)",
                "UID MOVE 42 \"INBOX\"",
            ]
        );
    }

    #[tokio::test]
    async fn multi_select_undo_is_one_step() {
        let history = UndoHistory::default();
        let source = fref("INBOX", 7);

        let (copy_uid, _) = ImapScript::new()
            .caps("MOVE UIDPLUS")
            .validity(7)
            .on_command(|tag, cmd| {
                if cmd.starts_with("UID MOVE ") {
                    Action::Reply(format!(
                        "* OK [COPYUID 9 10:12 50:52] moved\r\n{tag} OK done\r\n"
                    ))
                } else {
                    Action::Default
                }
            })
            .run_connected(|mut s, caps| async move {
                let res = imap::move_messages(
                    &mut s,
                    &caps,
                    &fref("INBOX", 7),
                    &[10, 11, 12],
                    "Archive",
                    MovePolicy::Any,
                )
                .await
                .unwrap();
                (res, s)
            })
            .await;

        let moves = same_account_moves(&source, "Archive", &[10, 11, 12], copy_uid).unwrap();
        let id = history.push(UndoKind::Archive, moves).unwrap();
        assert_eq!(history.len(), 1);
        let group = history.take(id).unwrap();
        assert_eq!(history.len(), 0);
        let dest_folder = group.moves[0].dest.folder_ref();
        let dest_uids: Vec<u32> = group.moves.iter().map(|m| m.dest.uid).collect();

        let (outcome, undo_cmds) = ImapScript::new()
            .caps("MOVE UIDPLUS")
            .validity(9)
            .on_command(|tag, cmd| {
                if cmd.starts_with("STATUS ") {
                    Action::Reply(format!(
                        "* STATUS \"INBOX\" (UIDVALIDITY 7)\r\n{tag} OK status\r\n"
                    ))
                } else if cmd.starts_with("UID FETCH ") {
                    Action::Reply(format!(
                        "* 1 FETCH (UID 50)\r\n* 2 FETCH (UID 51)\r\n* 3 FETCH (UID 52)\r\n{tag} OK fetch\r\n"
                    ))
                } else {
                    Action::Default
                }
            })
            .run_connected(|mut s, caps| async move {
                let res = undo_same_account(&mut s, &caps, &source, &dest_folder, &dest_uids)
                    .await
                    .unwrap();
                (res, s)
            })
            .await;

        assert_eq!(outcome.restored, 3);
        assert_eq!(outcome.skipped, 0);
        assert_eq!(outcome.refused, None);
        assert_eq!(
            undo_cmds
                .iter()
                .filter(|c| c.starts_with("UID MOVE "))
                .cloned()
                .collect::<Vec<_>>(),
            ["UID MOVE 50,51,52 \"INBOX\""]
        );
    }

    #[tokio::test]
    async fn no_copyuid_means_no_undo() {
        let history = UndoHistory::default();
        let source = fref("INBOX", 7);

        let (copy_uid, _) = ImapScript::new()
            .caps("MOVE")
            .validity(7)
            .run_connected(|mut s, caps| async move {
                let res = imap::move_messages(
                    &mut s,
                    &caps,
                    &fref("INBOX", 7),
                    &[7],
                    "Archive",
                    MovePolicy::Any,
                )
                .await
                .unwrap();
                (res, s)
            })
            .await;

        assert_eq!(copy_uid, None);
        let moves = same_account_moves(&source, "Archive", &[7], copy_uid);
        assert_eq!(moves, None);
        assert_eq!(history.len(), 0);
    }

    #[test]
    fn partial_copyuid_mapping_means_no_undo() {
        let source = fref("INBOX", 7);
        // Server mapped only 1 of 2 requested UIDs: refuse rather than guess.
        let partial = CopyUid {
            uid_validity: 1,
            pairs: vec![(7, 42)],
        };
        assert_eq!(
            same_account_moves(&source, "Archive", &[7, 8], Some(partial)),
            None
        );
        // Zero UIDVALIDITY or zero destination UID is rejected.
        let zero_uv = CopyUid {
            uid_validity: 0,
            pairs: vec![(7, 42)],
        };
        assert_eq!(
            same_account_moves(&source, "Archive", &[7], Some(zero_uv)),
            None
        );
        let zero_uid = CopyUid {
            uid_validity: 1,
            pairs: vec![(7, 0)],
        };
        assert_eq!(
            same_account_moves(&source, "Archive", &[7], Some(zero_uid)),
            None
        );
    }

    #[tokio::test]
    async fn uidvalidity_change_refuses_undo() {
        let source = fref("INBOX", 7);
        let dest = fref("Archive", 1);

        let (outcome, cmds) = ImapScript::new()
            .caps("MOVE UIDPLUS")
            .validity(2)
            .run_connected(|mut s, caps| async move {
                let res = undo_same_account(&mut s, &caps, &source, &dest, &[42])
                    .await
                    .unwrap();
                (res, s)
            })
            .await;

        assert_eq!(outcome, UndoOutcome::refused(UndoRefusal::FolderChanged));
        assert_eq!(cmds, ["CAPABILITY", "SELECT \"Archive\""]);
    }

    #[tokio::test]
    async fn source_uidvalidity_change_refuses_undo() {
        let source = fref("INBOX", 7);
        let dest = fref("Archive", 1);

        let (outcome, cmds) = ImapScript::new()
            .caps("MOVE UIDPLUS")
            .validity(1)
            .on_command(|tag, cmd| {
                if cmd.starts_with("STATUS ") {
                    Action::Reply(format!(
                        "* STATUS \"INBOX\" (UIDVALIDITY 8)\r\n{tag} OK status\r\n"
                    ))
                } else {
                    Action::Default
                }
            })
            .run_connected(|mut s, caps| async move {
                let res = undo_same_account(&mut s, &caps, &source, &dest, &[42])
                    .await
                    .unwrap();
                (res, s)
            })
            .await;

        assert_eq!(outcome, UndoOutcome::refused(UndoRefusal::FolderChanged));
        assert_eq!(
            cmds,
            [
                "CAPABILITY",
                "SELECT \"Archive\"",
                "STATUS \"INBOX\" (UIDVALIDITY)",
            ]
        );
    }

    #[tokio::test]
    async fn missing_destination_uid_is_skipped_not_guessed() {
        let source = fref("INBOX", 7);
        let dest = fref("Archive", 1);

        let (outcome, cmds) = ImapScript::new()
            .caps("MOVE UIDPLUS")
            .validity(1)
            .on_command(|tag, cmd| {
                if cmd.starts_with("STATUS ") {
                    Action::Reply(format!(
                        "* STATUS \"INBOX\" (UIDVALIDITY 7)\r\n{tag} OK status\r\n"
                    ))
                } else if cmd.starts_with("UID FETCH ") {
                    // Only UID 51 still exists; 50 and 52 are gone (and 99 is unsolicited noise).
                    Action::Reply(format!(
                        "* 1 FETCH (UID 51)\r\n* 2 FETCH (UID 99)\r\n{tag} OK fetch\r\n"
                    ))
                } else {
                    Action::Default
                }
            })
            .run_connected(|mut s, caps| async move {
                let res = undo_same_account(&mut s, &caps, &source, &dest, &[50, 51, 52])
                    .await
                    .unwrap();
                (res, s)
            })
            .await;

        assert_eq!(
            outcome,
            UndoOutcome {
                restored: 1,
                skipped: 2,
                refused: None,
            }
        );
        assert_eq!(
            cmds,
            [
                "CAPABILITY",
                "SELECT \"Archive\"",
                "STATUS \"INBOX\" (UIDVALIDITY)",
                "UID FETCH 50:52 (UID)",
                "UID MOVE 51 \"INBOX\"",
            ]
        );
    }

    #[tokio::test]
    async fn all_destination_uids_missing_skips_without_mutating() {
        let source = fref("INBOX", 7);
        let dest = fref("Archive", 1);

        let (outcome, cmds) = ImapScript::new()
            .caps("MOVE UIDPLUS")
            .validity(1)
            .on_command(|tag, cmd| {
                if cmd.starts_with("STATUS ") {
                    Action::Reply(format!(
                        "* STATUS \"INBOX\" (UIDVALIDITY 7)\r\n{tag} OK status\r\n"
                    ))
                } else if cmd.starts_with("UID FETCH ") {
                    Action::Reply(format!("{tag} OK fetch\r\n"))
                } else {
                    Action::Default
                }
            })
            .run_connected(|mut s, caps| async move {
                let res = undo_same_account(&mut s, &caps, &source, &dest, &[50, 51])
                    .await
                    .unwrap();
                (res, s)
            })
            .await;

        assert_eq!(
            outcome,
            UndoOutcome {
                restored: 0,
                skipped: 2,
                refused: None,
            }
        );
        assert!(cmds.iter().all(|c| !c.starts_with("UID MOVE")
            && !c.starts_with("UID COPY")
            && !c.contains("EXPUNGE")));
    }

    #[tokio::test]
    async fn undo_same_account_falls_back_to_copy_expunge_without_move() {
        let source = fref("INBOX", 7);
        let dest = fref("Archive", 1);

        let (outcome, cmds) = ImapScript::new()
            .caps("UIDPLUS")
            .validity(1)
            .on_command(|tag, cmd| {
                if cmd.starts_with("STATUS ") {
                    Action::Reply(format!(
                        "* STATUS \"INBOX\" (UIDVALIDITY 7)\r\n{tag} OK status\r\n"
                    ))
                } else if cmd.starts_with("UID FETCH ") {
                    Action::Reply(format!("* 1 FETCH (UID 42)\r\n{tag} OK fetch\r\n"))
                } else {
                    Action::Default
                }
            })
            .run_connected(|mut s, caps| async move {
                let res = undo_same_account(&mut s, &caps, &source, &dest, &[42])
                    .await
                    .unwrap();
                (res, s)
            })
            .await;

        assert_eq!(outcome.restored, 1);
        assert_eq!(
            cmds,
            [
                "CAPABILITY",
                "SELECT \"Archive\"",
                "STATUS \"INBOX\" (UIDVALIDITY)",
                "UID FETCH 42 (UID)",
                "UID COPY 42 \"INBOX\"",
                "UID STORE 42 +FLAGS.SILENT (\\Deleted)",
                "UID EXPUNGE 42",
            ]
        );
    }

    #[tokio::test]
    async fn cross_account_undo_uses_appenduid() {
        let source = FolderRef {
            account_id: "src".into(),
            folder: "INBOX".into(),
            uid_validity: 3,
        };
        let dest_caps = Capabilities {
            uidplus: true,
            ..Default::default()
        };

        // Destination server: holds UID 99 under UIDVALIDITY 1.
        let (mut dst_session, dst_handle) = ImapScript::new()
            .caps("UIDPLUS")
            .validity(1)
            .on_command_async(|tag, command, _conn| {
                let tag = tag.to_owned();
                let command = command.to_owned();
                Box::pin(async move {
                    if command == "UID FETCH 99 (UID)" {
                        Action::Reply(format!("* 1 FETCH (UID 99)\r\n{tag} OK fetch\r\n"))
                    } else if command.starts_with("UID FETCH ") && command.contains("RFC822.SIZE") {
                        Action::Reply(format!(
                            "* 1 FETCH (UID 99 FLAGS (\\Seen \\Flagged) INTERNALDATE \"17-Jul-2024 02:44:25 +0200\" RFC822.SIZE {})\r\n{tag} OK fetch\r\n",
                            BODY.len()
                        ))
                    } else if command.starts_with("UID FETCH ") {
                        Action::Reply(format!(
                            "* 1 FETCH (UID 99 BODY[] {{{}}}\r\n{})\r\n{tag} OK fetch\r\n",
                            BODY.len(),
                            String::from_utf8_lossy(BODY)
                        ))
                    } else {
                        Action::Default
                    }
                })
            })
            .spawn()
            .await;

        // Source server: UIDVALIDITY 3, accepts APPEND.
        let (mut src_session, src_handle) = ImapScript::new()
            .caps("UIDPLUS")
            .validity(3)
            .on_command_async(|tag, command, conn| {
                let tag = tag.to_owned();
                let command = command.to_owned();
                Box::pin(async move {
                    if command.starts_with("APPEND ") {
                        let size: usize = command
                            .rsplit_once('{')
                            .unwrap()
                            .1
                            .trim_end_matches('}')
                            .parse()
                            .unwrap();
                        conn.write(b"+ go\r\n").await;
                        let mut literal = vec![0; size + 2];
                        conn.read_exact(&mut literal).await.unwrap();
                        conn.commands.push(format!("literal {size}"));
                        Action::Reply(format!("{tag} OK [APPENDUID 3 105] done\r\n"))
                    } else {
                        Action::Default
                    }
                })
            })
            .spawn()
            .await;

        let dest_folder = FolderRef {
            account_id: "dst".into(),
            folder: "Archive".into(),
            uid_validity: 1,
        };
        let outcome = undo_cross_account_sessions(
            &mut dst_session,
            &dest_caps,
            &mut src_session,
            &source,
            &dest_folder,
            &[99],
        )
        .await
        .unwrap();

        let dst_cmds = fake_imap::finish(dst_session, dst_handle).await;
        let src_cmds = fake_imap::finish(src_session, src_handle).await;

        assert_eq!(
            outcome,
            UndoOutcome {
                restored: 1,
                skipped: 0,
                refused: None,
            }
        );
        assert_eq!(
            src_cmds,
            [
                "EXAMINE \"INBOX\"",
                "APPEND \"INBOX\" (\\Seen \\Flagged) \"17-Jul-2024 02:44:25 +0200\" {22}",
                "literal 22",
            ]
        );
        assert_eq!(
            dst_cmds,
            [
                "EXAMINE \"Archive\"",
                "UID FETCH 99 (UID)",
                "EXAMINE \"Archive\"",
                "UID FETCH 99 (FLAGS INTERNALDATE RFC822.SIZE)",
                "UID FETCH 99 (BODY.PEEK[])",
                "SELECT \"Archive\"",
                "UID STORE 99 +FLAGS.SILENT (\\Deleted)",
                "UID EXPUNGE 99",
            ]
        );
    }

    #[tokio::test]
    async fn cross_account_uidvalidity_change_refuses_undo() {
        let source = FolderRef {
            account_id: "src".into(),
            folder: "INBOX".into(),
            uid_validity: 3,
        };
        let dest_folder = FolderRef {
            account_id: "dst".into(),
            folder: "Archive".into(),
            uid_validity: 1,
        };
        let dest_caps = Capabilities {
            uidplus: true,
            ..Default::default()
        };

        let (mut dst_session, dst_handle) =
            ImapScript::new().caps("UIDPLUS").validity(2).spawn().await;
        let (mut src_session, src_handle) =
            ImapScript::new().caps("UIDPLUS").validity(3).spawn().await;

        let outcome = undo_cross_account_sessions(
            &mut dst_session,
            &dest_caps,
            &mut src_session,
            &source,
            &dest_folder,
            &[99],
        )
        .await
        .unwrap();

        let dst_cmds = fake_imap::finish(dst_session, dst_handle).await;
        let src_cmds = fake_imap::finish(src_session, src_handle).await;

        assert_eq!(outcome, UndoOutcome::refused(UndoRefusal::FolderChanged));
        assert_eq!(dst_cmds, ["EXAMINE \"Archive\""]);
        assert!(src_cmds.is_empty());
    }

    #[tokio::test]
    async fn permanent_delete_has_no_undo() {
        let trash_list = "* LIST (\\Trash) \"/\" \"Trash\"\r\n";
        let (effect, _) = ImapScript::new()
            .caps("MOVE UIDPLUS")
            .list(trash_list)
            .validity(7)
            .run_connected(|mut s, caps| async move {
                let res = imap::delete_messages(
                    &mut s,
                    &caps,
                    &fref("Trash", 7),
                    &[5],
                    &SpecialFolders::default(),
                    true,
                )
                .await
                .unwrap();
                (res, s)
            })
            .await;

        assert_eq!(effect.outcome, imap::DeleteOutcome::Deleted);
        assert_eq!(effect.target, None);
        assert_eq!(effect.copy_uid, None);
    }

    #[test]
    fn history_cap_drops_oldest() {
        let history = UndoHistory::default();
        let mut ids = Vec::new();
        for i in 1..=(UNDO_CAP as u32 + 1) {
            ids.push(
                history
                    .push(UndoKind::Move, vec![sample_move("a", "a", i)])
                    .unwrap(),
            );
        }
        assert_eq!(history.len(), UNDO_CAP);
        // The first group was evicted when the 11th arrived.
        assert_eq!(history.take(ids[0]), None);
        // The second and last groups are still present.
        assert!(history.take(ids[1]).is_some());
        assert!(history.take(*ids.last().unwrap()).is_some());
    }

    #[test]
    fn take_removes_group_so_second_call_is_noop() {
        let history = UndoHistory::default();
        let id = history
            .push(UndoKind::Trash, vec![sample_move("a", "a", 42)])
            .unwrap();
        assert!(history.take(id).is_some());
        assert_eq!(history.take(id), None);
        assert_eq!(history.push(UndoKind::Move, Vec::new()), None);
    }

    #[test]
    fn clear_account_drops_groups_mentioning_source_or_dest() {
        let history = UndoHistory::default();
        let same_a = history
            .push(UndoKind::Move, vec![sample_move("a", "a", 1)])
            .unwrap();
        let cross_ab = history
            .push(UndoKind::Move, vec![sample_move("a", "b", 2)])
            .unwrap();
        let cross_ba = history
            .push(UndoKind::Move, vec![sample_move("b", "a", 3)])
            .unwrap();
        let same_b = history
            .push(UndoKind::Move, vec![sample_move("b", "b", 4)])
            .unwrap();

        history.clear_account("a");
        assert_eq!(history.take(same_a), None);
        assert_eq!(history.take(cross_ab), None);
        assert_eq!(history.take(cross_ba), None);
        assert!(history.take(same_b).is_some());
    }
}
