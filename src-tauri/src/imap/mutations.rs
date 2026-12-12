//! Message flag updates, targeted moves, deletions, spam reporting and Sent append.

use async_imap::Session;
use async_imap::types::Flag;

use super::bound::{Bound, bind, bind_for_removal, select_bound};
use super::folders::{
    DeletePlan, delete_plan, ensure_source_not_contested, is_junk, list_folders_mapped,
    require_role,
};
use super::{Stream, uid_ranges, uid_set};
use crate::error::{AppError, AppResult, Capability};
use crate::message_ref::FolderRef;
use crate::model::{Folder, MessageFlag, SpecialFolders, SpecialRole, same_mailbox};

/// Adds or removes a system flag (`\Seen`, `\Flagged`, ...) on messages of one
/// folder generation (checked by [`select_bound`] before any STORE).
pub async fn set_flag<S: Stream>(
    session: &mut Session<S>,
    folder: &FolderRef,
    uids: &[u32],
    flag: MessageFlag,
    enabled: bool,
) -> AppResult<()> {
    let flag = flag.imap();
    let set = uid_set(uids)?;
    select_bound(session, folder, true).await?;
    let op = if enabled {
        "+FLAGS.SILENT"
    } else {
        "-FLAGS.SILENT"
    };
    // The STORE response stream hides a tagged NO; check the completion instead.
    session
        .run_command_and_check_ok(format!("UID STORE {set} {op} ({flag})"))
        .await?;
    Ok(())
}

/// The refusal for a move that must not fall back to COPY + STORE + EXPUNGE
/// (a notification's Delete button): the server needs the native MOVE command.
pub fn require_native_move(has_move: bool) -> AppResult<()> {
    if has_move {
        Ok(())
    } else {
        Err(AppError::Unsupported(Capability::Move))
    }
}

/// The IMAP verbs a native-only move issues, in order: the (re)select that
/// checks UIDVALIDITY, then `UID MOVE`. Refused when MOVE is not advertised;
/// COPY, STORE and EXPUNGE are never part of the plan.
pub fn native_move_plan(has_move: bool) -> AppResult<&'static [&'static str]> {
    require_native_move(has_move)?;
    Ok(&["SELECT", "UID MOVE"])
}

/// How a move may be carried out.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MovePolicy {
    /// `UID MOVE` when the server has it, else COPY + STORE + a targeted UID
    /// EXPUNGE (UIDPLUS). A mailbox-wide EXPUNGE is never used.
    Any,
    /// `UID MOVE` and nothing else (a toast's Delete button): refused without
    /// MOVE, never COPY + STORE + EXPUNGE.
    NativeOnly,
}

/// Why a move did not complete.
#[derive(Debug)]
pub enum MoveError {
    /// Nothing was removed from the source folder.
    Failed(AppError),
    /// The messages were copied and marked `\Deleted` in the source folder,
    /// but the targeted EXPUNGE failed: they are copied, not yet gone.
    MarkedDeleted(AppError),
}

impl From<MoveError> for AppError {
    fn from(error: MoveError) -> Self {
        match error {
            MoveError::Failed(e) | MoveError::MarkedDeleted(e) => e,
        }
    }
}

/// The one move operation: moves `uids` of `folder` to `target`. The folder is
/// selected through [`select_bound`] (before any COPY, STORE or MOVE), so UIDs
/// of another generation are refused with [`AppError::StaleFolder`]. A failed
/// EXPUNGE after a successful COPY and STORE is [`MoveError::MarkedDeleted`].
pub async fn move_messages<S: Stream>(
    session: &mut Session<S>,
    folder: &FolderRef,
    uids: &[u32],
    target: &str,
    policy: MovePolicy,
) -> Result<(), MoveError> {
    let set = uid_set(uids).map_err(MoveError::Failed)?;
    let caps = session
        .capabilities()
        .await
        .map_err(|e| MoveError::Failed(e.into()))?;
    if policy == MovePolicy::NativeOnly {
        native_move_plan(caps.has_str("MOVE")).map_err(MoveError::Failed)?;
    }
    // Never use a mailbox-wide EXPUNGE for moves: it could delete other clients'
    // unrelated messages. Refuse before COPY if targeted expunge is unavailable.
    if !caps.has_str("MOVE") && !caps.has_str("UIDPLUS") {
        return Err(MoveError::Failed(AppError::Unsupported(
            Capability::MoveOrUidplus,
        )));
    }
    let bound = bind(session, folder, true, caps.has_str("UIDPLUS"))
        .await
        .map_err(MoveError::Failed)?;
    if caps.has_str("MOVE") {
        session
            .uid_mv(&set, target)
            .await
            .map_err(|e| MoveError::Failed(e.into()))?;
    } else {
        session
            .uid_copy(&set, target)
            .await
            .map_err(|e| MoveError::Failed(e.into()))?;
        expunge_exact(session, &bound, uids).await?;
    }
    Ok(())
}

/// Moves `uids` from an already-bound writable folder to `target` without
/// selecting the folder a second time. Checks capabilities (`MOVE` or
/// `UIDPLUS`) before copying or expunging, and records `UIDPLUS` on `bound`
/// when advertised.
pub async fn move_messages_bound<S: Stream>(
    session: &mut Session<S>,
    bound: &mut Bound,
    uids: &[u32],
    target: &str,
    policy: MovePolicy,
) -> Result<(), MoveError> {
    let set = uid_set(uids).map_err(MoveError::Failed)?;
    let caps = session
        .capabilities()
        .await
        .map_err(|e| MoveError::Failed(e.into()))?;
    if policy == MovePolicy::NativeOnly {
        native_move_plan(caps.has_str("MOVE")).map_err(MoveError::Failed)?;
    }
    if !caps.has_str("MOVE") && !caps.has_str("UIDPLUS") {
        return Err(MoveError::Failed(AppError::Unsupported(
            Capability::MoveOrUidplus,
        )));
    }
    if caps.has_str("UIDPLUS") {
        bound.mark_uidplus();
    }
    if caps.has_str("MOVE") {
        session
            .uid_mv(&set, target)
            .await
            .map_err(|e| MoveError::Failed(e.into()))?;
    } else {
        session
            .uid_copy(&set, target)
            .await
            .map_err(|e| MoveError::Failed(e.into()))?;
        expunge_exact(session, bound, uids).await?;
    }
    Ok(())
}

/// THE removal of messages by UID, used by every delete, empty, cross-account
/// move and draft replacement: flags exactly these UIDs \Deleted and removes
/// exactly them (UID EXPUNGE, never a mailbox-wide one). The [`Bound`] is the
/// proof that the folder generation was checked and UIDPLUS advertised, so
/// nothing is selected or asked again here. Both
/// completions are read, so a refusal is an error and never a silent skip:
/// [`MoveError::Failed`] means nothing was removed (or the connection broke and
/// the outcome is unknown: the error is then a `Network` one),
/// [`MoveError::MarkedDeleted`] means the STORE worked and the server refused
/// the EXPUNGE.
pub async fn expunge_exact<S: Stream>(
    session: &mut Session<S>,
    bound: &Bound,
    uids: &[u32],
) -> Result<(), MoveError> {
    if uids.is_empty() {
        return Err(MoveError::Failed(AppError::Invalid(
            "No messages selected".into(),
        )));
    }
    if !bound.has_uidplus() {
        return Err(MoveError::Failed(AppError::Unsupported(
            Capability::Uidplus,
        )));
    }
    let set = uid_ranges(uids);
    // The STORE response stream hides a tagged NO; the completion is checked instead.
    session
        .run_command_and_check_ok(format!("UID STORE {set} +FLAGS.SILENT (\\Deleted)"))
        .await
        .map_err(|e| MoveError::Failed(e.into()))?;
    session
        .run_command_and_check_ok(format!("UID EXPUNGE {set}"))
        .await
        .map_err(|e| match AppError::from(e) {
            refused @ AppError::Imap(_) => MoveError::MarkedDeleted(refused),
            other => MoveError::Failed(other),
        })
}

/// [`expunge_exact`] for a caller with nothing bound yet (a draft replacement,
/// a cross-account move's source): binds with [`bind_for_removal`] first.
pub async fn remove_exact<S: Stream>(
    session: &mut Session<S>,
    folder: &FolderRef,
    uids: &[u32],
) -> Result<(), MoveError> {
    let bound = bind_for_removal(session, folder)
        .await
        .map_err(MoveError::Failed)?;
    expunge_exact(session, &bound, uids).await
}

/// What a delete really did, so the interface can say so.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "lowercase")]
#[cfg_attr(test, derive(ts_rs::TS))]
pub enum DeleteOutcome {
    /// Moved to the Trash folder.
    Trashed,
    /// Removed for good (the messages already were in Trash).
    Deleted,
}

/// Moves messages to Trash, or deletes them for good when they already are in
/// Trash (only with UID EXPUNGE; never a mailbox-wide EXPUNGE). With no known
/// Trash it fails with [`AppError::SpecialFolderMissing`] before touching
/// anything: mail is never silently expunged or hidden. Both paths go through
/// [`select_bound`], so another folder generation is refused.
pub async fn delete_messages<S: Stream>(
    session: &mut Session<S>,
    folder: &FolderRef,
    uids: &[u32],
    mapping: &SpecialFolders,
    allow_permanent: bool,
) -> AppResult<DeleteOutcome> {
    uid_set(uids)?;
    // A contested source is refused before anything is listed or selected.
    ensure_source_not_contested(mapping, &folder.folder)?;
    let folders = list_folders_mapped(session, mapping).await?;
    match delete_plan(&folders, &folder.folder)? {
        DeletePlan::MoveTo(trash) => move_messages(session, folder, uids, &trash, MovePolicy::Any)
            .await
            .map(|()| DeleteOutcome::Trashed)
            .map_err(AppError::from),
        DeletePlan::ExpungeInPlace => {
            // Deleting for good needs the user's explicit say-so, decided here and not in the interface.
            if !allow_permanent {
                return Err(AppError::ConfirmPermanent);
            }
            remove_exact(session, folder, uids)
                .await
                .map(|()| DeleteOutcome::Deleted)
                .map_err(AppError::from)
        }
    }
}

/// One step of a spam report, in the order it runs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SpamStep {
    Store(String),
    Move,
}

/// Whether the selected mailbox lets clients set the `$Junk` / `$NotJunk`
/// keywords: PERMANENTFLAGS lists them or `\*` (any new keyword).
pub fn allows_junk_keywords(permanent: &[Flag<'_>]) -> JunkKeywords {
    let wildcard = permanent.iter().any(|f| matches!(f, Flag::MayCreate));
    let listed = |keyword: &str| {
        permanent
            .iter()
            .any(|f| matches!(f, Flag::Custom(name) if name.eq_ignore_ascii_case(keyword)))
    };
    JunkKeywords {
        junk: wildcard || listed("$Junk"),
        not_junk: wildcard || listed("$NotJunk"),
    }
}

/// Which of the two keywords the mailbox lets us store, each decided on its own.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct JunkKeywords {
    pub junk: bool,
    pub not_junk: bool,
}

impl JunkKeywords {
    pub const NONE: JunkKeywords = JunkKeywords {
        junk: false,
        not_junk: false,
    };
    pub const ALL: JunkKeywords = JunkKeywords {
        junk: true,
        not_junk: true,
    };
}

/// The steps that report `set` as spam (`spam`) or as not spam, in order:
/// spam marks the messages read, then (only when the mailbox allows the
/// keywords) adds `$Junk` and removes `$NotJunk`; not-spam does the inverse and
/// leaves `\Seen` alone. The move always comes last, after every flag change.
pub fn spam_plan(set: &str, spam: bool, keywords: JunkKeywords) -> Vec<SpamStep> {
    let store = |op: &str, flag: &str| SpamStep::Store(format!("UID STORE {set} {op} ({flag})"));
    let mut steps = Vec::new();
    if spam {
        steps.push(store("+FLAGS.SILENT", "\\Seen"));
    }
    // Each keyword is stored only when PERMANENTFLAGS allows that very keyword (or \*).
    let (add, remove) = if spam {
        (("$Junk", keywords.junk), ("$NotJunk", keywords.not_junk))
    } else {
        (("$NotJunk", keywords.not_junk), ("$Junk", keywords.junk))
    };
    if add.1 {
        steps.push(store("+FLAGS.SILENT", add.0));
    }
    if remove.1 {
        steps.push(store("-FLAGS.SILENT", remove.0));
    }
    steps.push(SpamStep::Move);
    steps
}

/// Reports messages as spam / not spam: binds to the folder generation through
/// [`select_bound`], runs [`spam_plan`] (keywords only when PERMANENTFLAGS allow
/// them), then moves them to `target` with the usual targeted move.
pub async fn report_spam<S: Stream>(
    session: &mut Session<S>,
    folder: &FolderRef,
    uids: &[u32],
    target: &str,
    spam: bool,
) -> AppResult<()> {
    let set = uid_set(uids)?;
    let mut bound = select_bound(session, folder, true).await?;
    for step in spam_plan(
        &set,
        spam,
        allows_junk_keywords(&bound.mailbox.permanent_flags),
    ) {
        match step {
            SpamStep::Store(command) => {
                session.run_command_and_check_ok(command).await?;
            }
            SpamStep::Move => {
                move_messages_bound(session, &mut bound, uids, target, MovePolicy::Any)
                    .await
                    .map_err(AppError::from)?;
            }
        }
    }
    Ok(())
}

/// The folder a spam report moves to: the resolved Junk, or INBOX for "not spam".
/// Without a known Junk the caller gets [`AppError::SpecialFolderMissing`].
pub fn spam_target(folders: &[Folder], spam: bool) -> AppResult<String> {
    if !spam {
        return Ok("INBOX".into());
    }
    require_role(folders, SpecialRole::Junk).map(|f| f.path.clone())
}

/// Whether `folder` resolves to the Junk role (mapping first, then the server).
/// The INBOX never does (its role cannot be remapped), so it costs no lookup.
pub async fn is_junk_folder<S: Stream>(
    session: &mut Session<S>,
    folder: &str,
    mapping: &SpecialFolders,
) -> AppResult<bool> {
    if same_mailbox(folder, crate::unified::INBOX) {
        return Ok(false);
    }
    let folders = list_folders_mapped(session, mapping).await?;
    Ok(is_junk(&folders, folder))
}

/// Stores a sent message in the Sent folder (manual mapping first). Gmail
/// does this itself. Fails with [`AppError::SpecialFolderMissing`] when no
/// Sent folder is known, so the interface can ask.
pub async fn append_sent<S: Stream>(
    session: &mut Session<S>,
    raw: &[u8],
    mapping: &SpecialFolders,
) -> AppResult<()> {
    let folders = list_folders_mapped(session, mapping).await?;
    let sent = require_role(&folders, SpecialRole::Sent)?;
    session
        .append(&sent.path, Some("(\\Seen)"), None, raw)
        .await?;
    Ok(())
}
