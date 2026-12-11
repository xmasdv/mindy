//! Moving a message to a folder of another account. IMAP has no such command,
//! so each message is copied (UID FETCH BODY.PEEK[] from the source, APPEND to
//! the target) and only then removed from the source by UID.
//!
//! Safety rules: the source is read with PEEK (never marks read); the source
//! copy is removed only after the target's tagged OK, only with UID EXPUNGE
//! (never a blanket EXPUNGE), and only when the folder's UIDVALIDITY is
//! unchanged. A source that cannot be removed safely is left untouched.

use std::sync::Arc;

use async_imap::Session;
use async_imap::types::Flag;
use futures::TryStreamExt;
use serde::Serialize;

use crate::drafts::{Stream, append_message};
use crate::error::{AppError, AppResult};
use crate::imap::select_bound;
use crate::message_ref::FolderRef;

/// Largest message copied between accounts (it is held in memory).
pub const MAX_MESSAGE_BYTES: u32 = 50 * 1024 * 1024;

pub const NO_UIDPLUS: &str = "copied but original kept because the server lacks UIDPLUS";
/// The reason shown for the messages not attempted once the source folder turned out to be another generation.
pub const STALE_FOLDER: &str =
    "The folder changed on the server since the list was loaded. Refresh the list and try again.";
const FOLDER_CHANGED: &str = "copied but original kept because the source folder changed";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum MoveStatus {
    Moved,
    /** Copied; the original was kept (or could not be removed) and is untouched. */
    CopiedOnly,
    /** Copied; the original is flagged \Deleted but the server refused to expunge it. */
    MarkedDeleted,
    /** Copied; the connection broke while removing the original, so its fate is unknown. */
    RemovalUnconfirmed,
    Failed,
}

/// Outcome for one message.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MoveResult {
    pub uid: u32,
    pub status: MoveStatus,
    pub reason: Option<String>,
}

/// A message read from the source, ready to be appended.
#[derive(Debug, Clone)]
pub struct SourceMessage {
    pub raw: Arc<Vec<u8>>,
    /// Flags to preserve: only `\Seen`, `\Flagged`, `\Answered`.
    pub flags: Vec<&'static str>,
    /// INTERNALDATE as `dd-Mon-yyyy hh:mm:ss +zzzz`.
    pub date: Option<String>,
    pub uid_validity: u32,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Removal {
    Removed,
    /// The source copy was left untouched, with the reason.
    Kept(&'static str),
    /// STORE \Deleted succeeded but UID EXPUNGE was refused (the server's reason).
    MarkedDeleted(String),
}

pub fn too_large(size: u32) -> AppError {
    AppError::TooLarge(format!(
        "This message is {:.1} MB; moving between accounts is limited to {} MB.",
        f64::from(size) / (1024.0 * 1024.0),
        MAX_MESSAGE_BYTES / (1024 * 1024)
    ))
}

/// Reads one message without marking it read. Refuses (before any fetch, with
/// [`AppError::StaleFolder`]) when the folder is not the generation the list
/// was read from, and refuses oversized or unsized messages before downloading
/// them. Only FETCH responses for the requested UID are used.
pub async fn read_source<S: Stream>(
    session: &mut Session<S>,
    folder: &FolderRef,
    uid: u32,
) -> AppResult<SourceMessage> {
    select_bound(session, folder, false).await?;
    let uid_validity = folder.uid_validity;
    let metas: Vec<_> = session
        .uid_fetch(uid.to_string(), "(FLAGS INTERNALDATE RFC822.SIZE)")
        .await?
        .try_collect()
        .await?;
    // Unsolicited FETCH data (for example FLAGS of another message) is ignored.
    let meta = metas
        .iter()
        .find(|f| f.uid == Some(uid))
        .ok_or_else(|| AppError::Imap("Message no longer exists".into()))?;
    let size = meta.size.ok_or_else(|| {
        AppError::Imap("The server did not report the message size, so it was not copied".into())
    })?;
    if size > MAX_MESSAGE_BYTES {
        return Err(too_large(size));
    }
    let flags = meta
        .flags()
        .filter_map(|f| match f {
            Flag::Seen => Some("\\Seen"),
            Flag::Flagged => Some("\\Flagged"),
            Flag::Answered => Some("\\Answered"),
            _ => None,
        })
        .collect();
    let date = meta
        .internal_date()
        .map(|d| d.format("%d-%b-%Y %H:%M:%S %z").to_string());
    let fetches: Vec<_> = session
        .uid_fetch(uid.to_string(), "(BODY.PEEK[])")
        .await?
        .try_collect()
        .await?;
    let raw = fetches
        .iter()
        .filter(|f| f.uid == Some(uid))
        .find_map(|f| f.body().map(<[u8]>::to_vec))
        .ok_or_else(|| AppError::Imap("Message no longer exists".into()))?;
    if raw.len() as u64 > u64::from(MAX_MESSAGE_BYTES) {
        return Err(too_large(u32::try_from(raw.len()).unwrap_or(u32::MAX)));
    }
    Ok(SourceMessage {
        raw: Arc::new(raw),
        flags,
        date,
        uid_validity,
    })
}

/// APPENDs the copy to the target folder, preserving flags and date.
pub async fn store_copy<S: Stream>(
    session: &mut Session<S>,
    folder: &str,
    message: &SourceMessage,
) -> AppResult<()> {
    append_message(
        session,
        folder,
        &message.flags.join(" "),
        message.date.as_deref(),
        &message.raw,
        "The destination server refused the message",
    )
    .await
    .map(|_| ())
}

/// Runs a command and reads its tagged completion ourselves: async-imap's
/// STORE/EXPUNGE streams end at the tag whatever its status, so a refused
/// command would look successful. Untagged data is skipped.
async fn run_checked<S: Stream>(session: &mut Session<S>, command: String) -> AppResult<()> {
    use async_imap::imap_proto::{Response, Status};
    let request = session.run_command(command).await?;
    loop {
        let response = session
            .read_response()
            .await?
            .ok_or_else(|| AppError::Network("server closed the connection".into()))?;
        match response.parsed() {
            Response::Done {
                tag,
                status,
                outcome,
            } if tag == &request => {
                if *status != Status::Ok {
                    let why = outcome.information.as_deref().unwrap_or("refused");
                    return Err(AppError::Imap(why.to_string()));
                }
                return Ok(());
            }
            Response::Done { .. } => {
                return Err(AppError::Network(
                    "unexpected response from the server".into(),
                ));
            }
            Response::Data {
                status: Status::Bye,
                ..
            } => return Err(AppError::Network("server closed the connection".into())),
            _ => {}
        }
    }
}

/// Removes the source copy by UID, only with UIDPLUS and an unchanged UIDVALIDITY
/// (checked by [`select_bound`]; the copy already exists, so another generation
/// keeps the original instead of failing). A refused STORE leaves the original
/// untouched (an `Imap` error); a refused EXPUNGE leaves it marked deleted
/// (`MarkedDeleted`); a broken connection is a `Network` error whose outcome is unknown.
pub async fn remove_source<S: Stream>(
    session: &mut Session<S>,
    folder: &FolderRef,
    uid: u32,
) -> AppResult<Removal> {
    if !session.capabilities().await?.has_str("UIDPLUS") {
        return Ok(Removal::Kept(NO_UIDPLUS));
    }
    match select_bound(session, folder, true).await {
        Ok(_) => {}
        Err(AppError::StaleFolder) => return Ok(Removal::Kept(FOLDER_CHANGED)),
        Err(e) => return Err(e),
    }
    run_checked(
        session,
        format!("UID STORE {uid} +FLAGS.SILENT (\\Deleted)"),
    )
    .await?;
    match run_checked(session, format!("UID EXPUNGE {uid}")).await {
        Ok(()) => Ok(Removal::Removed),
        Err(AppError::Imap(why)) => Ok(Removal::MarkedDeleted(why)),
        Err(e) => Err(e),
    }
}

/// A failure before or during the APPEND: the source is untouched. A broken
/// connection leaves it uncertain whether the copy was stored.
pub fn failed(uid: u32, error: &AppError) -> MoveResult {
    let mut reason = error.to_string();
    if matches!(error, AppError::Network(_)) {
        reason.push_str(" (the message may already have been copied)");
    }
    MoveResult {
        uid,
        status: MoveStatus::Failed,
        reason: Some(reason),
    }
}

/// A failure reading the source: nothing was copied, whatever the error.
pub fn failed_read(uid: u32, error: &AppError) -> MoveResult {
    MoveResult {
        uid,
        status: MoveStatus::Failed,
        reason: Some(error.to_string()),
    }
}

/// The copy is stored; decides the outcome from the removal of the original.
pub fn after_removal(uid: u32, removal: AppResult<Removal>) -> MoveResult {
    let (status, reason) = match removal {
        Ok(Removal::Removed) => (MoveStatus::Moved, None),
        Ok(Removal::Kept(why)) => (MoveStatus::CopiedOnly, Some(why.to_string())),
        Ok(Removal::MarkedDeleted(why)) => (
            MoveStatus::MarkedDeleted,
            Some(format!(
                "copied; the original is marked deleted but the server did not remove it: {why}"
            )),
        ),
        Err(e @ AppError::Network(_)) => (
            MoveStatus::RemovalUnconfirmed,
            Some(format!(
                "copied; removal of the original could not be confirmed, check the source folder: {e}"
            )),
        ),
        Err(e) => (
            MoveStatus::CopiedOnly,
            Some(format!("copied but original kept: {e}")),
        ),
    };
    MoveResult {
        uid,
        status,
        reason,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use async_imap::Client;
    use tokio::task::JoinHandle;

    #[derive(Clone)]
    struct Script {
        caps: &'static str,
        /// RFC822.SIZE reported for the message.
        size: u32,
        /// Answer the APPEND with a tagged NO after the literal.
        refuse_append: bool,
        validity: u32,
        /// UID the metadata FETCH answers for (the request is for 7).
        meta_uid: u32,
        /// Omit RFC822.SIZE from the metadata answer.
        omit_size: bool,
        /// UID the body FETCH answers for.
        body_uid: u32,
        /// Untagged lines sent before the metadata answer.
        unsolicited: &'static str,
        /// Command prefix answered with a tagged NO.
        refuse: &'static str,
        /// Command prefix after which the server closes the connection unanswered.
        drop_on: &'static str,
    }

    const BODY: &[u8] = b"Subject: x\r\n\r\nbody";

    fn fref(folder: &str, validity: u32) -> FolderRef {
        FolderRef {
            account_id: "a".into(),
            folder: folder.into(),
            uid_validity: validity,
        }
    }

    impl Script {
        fn new(caps: &'static str) -> Self {
            Script {
                caps,
                size: BODY.len() as u32,
                refuse_append: false,
                validity: 3,
                meta_uid: 7,
                omit_size: false,
                body_uid: 7,
                unsolicited: "",
                refuse: "",
                drop_on: "",
            }
        }
    }

    async fn spawn(script: Script) -> (Session<tokio::io::DuplexStream>, JoinHandle<Vec<String>>) {
        use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
        let (client, server) = tokio::io::duplex(65536);
        let handle = tokio::spawn(async move {
            let (read, mut write) = tokio::io::split(server);
            let mut read = BufReader::new(read);
            let mut commands = Vec::new();
            loop {
                let mut line = String::new();
                if read.read_line(&mut line).await.unwrap() == 0 {
                    break;
                }
                let (tag, command) = line.trim_end().split_once(' ').unwrap();
                commands.push(command.to_owned());
                if !script.drop_on.is_empty() && command.starts_with(script.drop_on) {
                    break;
                }
                let response = if !script.refuse.is_empty() && command.starts_with(script.refuse) {
                    format!("{tag} NO [CANNOT] refused\r\n")
                } else if command == "CAPABILITY" {
                    format!(
                        "* CAPABILITY IMAP4rev1 {}\r\n{tag} OK capability\r\n",
                        script.caps
                    )
                } else if command.starts_with("APPEND ") {
                    let size: usize = command
                        .rsplit_once('{')
                        .unwrap()
                        .1
                        .trim_end_matches('}')
                        .parse()
                        .unwrap();
                    write.write_all(b"+ go\r\n").await.unwrap();
                    let mut literal = vec![0; size + 2];
                    read.read_exact(&mut literal).await.unwrap();
                    commands.push(format!("literal {size}"));
                    if script.refuse_append {
                        format!("{tag} NO [OVERQUOTA] full\r\n")
                    } else {
                        format!("{tag} OK [APPENDUID 1 99] done\r\n")
                    }
                } else if command.starts_with("UID FETCH ") && command.contains("RFC822.SIZE") {
                    let size = if script.omit_size {
                        String::new()
                    } else {
                        format!(" RFC822.SIZE {}", script.size)
                    };
                    format!(
                        "{}* 1 FETCH (UID {} FLAGS (\\Seen \\Flagged \\Deleted \\Recent) INTERNALDATE \"17-Jul-2024 02:44:25 +0200\"{size})\r\n{tag} OK fetch\r\n",
                        script.unsolicited, script.meta_uid
                    )
                } else if command.starts_with("UID FETCH ") {
                    format!(
                        "* 1 FETCH (UID {} BODY[] {{{}}}\r\n{})\r\n{tag} OK fetch\r\n",
                        script.body_uid,
                        BODY.len(),
                        String::from_utf8_lossy(BODY)
                    )
                } else if command.starts_with("SELECT ") || command.starts_with("EXAMINE ") {
                    format!(
                        "* 1 EXISTS\r\n* OK [UIDVALIDITY {}] ok\r\n{tag} OK [READ-WRITE] selected\r\n",
                        script.validity
                    )
                } else {
                    format!("{tag} OK done\r\n")
                };
                write.write_all(response.as_bytes()).await.unwrap();
            }
            commands
        });
        let session = Client::new(client).login("user", "password").await.unwrap();
        (session, handle)
    }

    async fn finish(
        session: Session<tokio::io::DuplexStream>,
        handle: JoinHandle<Vec<String>>,
    ) -> Vec<String> {
        drop(session);
        let mut commands = handle.await.unwrap();
        assert!(commands.remove(0).starts_with("LOGIN "));
        commands
    }

    /// The same three steps the command runs for each message.
    async fn run(src: Script, dst: Script) -> (MoveResult, Vec<String>, Vec<String>) {
        let (mut s, sh) = spawn(src).await;
        let (mut d, dh) = spawn(dst).await;
        let result = match read_source(&mut s, &fref("INBOX", 3), 7).await {
            Err(e) => failed_read(7, &e),
            Ok(message) => match store_copy(&mut d, "Archive", &message).await {
                Err(e) => failed(7, &e),
                Ok(()) => after_removal(
                    7,
                    remove_source(&mut s, &fref("INBOX", message.uid_validity), 7).await,
                ),
            },
        };
        (result, finish(s, sh).await, finish(d, dh).await)
    }

    #[tokio::test]
    async fn successful_move_copies_with_flags_and_date_then_expunges_by_uid() {
        let (result, src, dst) = run(Script::new("UIDPLUS"), Script::new("")).await;
        assert_eq!(
            result,
            MoveResult {
                uid: 7,
                status: MoveStatus::Moved,
                reason: None
            }
        );
        assert_eq!(
            src,
            [
                "EXAMINE \"INBOX\"",
                "UID FETCH 7 (FLAGS INTERNALDATE RFC822.SIZE)",
                "UID FETCH 7 (BODY.PEEK[])",
                "CAPABILITY",
                "SELECT \"INBOX\"",
                "UID STORE 7 +FLAGS.SILENT (\\Deleted)",
                "UID EXPUNGE 7",
            ]
        );
        assert_eq!(
            dst,
            [
                "APPEND \"Archive\" (\\Seen \\Flagged) \"17-Jul-2024 02:44:25 +0200\" {18}",
                "literal 18",
            ]
        );
    }

    #[tokio::test]
    async fn refused_append_leaves_the_source_untouched() {
        let (result, src, dst) = run(
            Script::new("UIDPLUS"),
            Script {
                refuse_append: true,
                ..Script::new("")
            },
        )
        .await;
        assert_eq!(result.status, MoveStatus::Failed);
        assert_eq!(
            result.reason.as_deref(),
            Some("Mail server error: The destination server refused the message: [OVERQUOTA] full")
        );
        assert!(
            src.iter()
                .all(|c| !c.contains("STORE") && !c.contains("EXPUNGE") && c != "CAPABILITY")
        );
        assert_eq!(src.len(), 3);
        assert_eq!(dst.len(), 2);
    }

    #[tokio::test]
    async fn source_without_uidplus_is_copied_only_and_untouched() {
        let (result, src, dst) = run(Script::new("MOVE"), Script::new("")).await;
        assert_eq!(
            result,
            MoveResult {
                uid: 7,
                status: MoveStatus::CopiedOnly,
                reason: Some("copied but original kept because the server lacks UIDPLUS".into()),
            }
        );
        assert!(
            src.iter().all(|c| !c.contains("STORE")
                && !c.contains("EXPUNGE")
                && !c.starts_with("SELECT"))
        );
        assert_eq!(dst.len(), 2);
    }

    #[tokio::test]
    async fn changed_uidvalidity_keeps_the_original() {
        let (mut s, sh) = spawn(Script::new("UIDPLUS")).await;
        let removal = remove_source(&mut s, &fref("INBOX", 99), 7).await.unwrap();
        assert_eq!(removal, Removal::Kept(FOLDER_CHANGED));
        let src = finish(s, sh).await;
        assert!(
            src.iter()
                .all(|c| !c.contains("STORE") && !c.contains("EXPUNGE"))
        );
    }

    #[tokio::test]
    async fn oversize_message_is_refused_before_download_and_copy() {
        let big = Script {
            size: MAX_MESSAGE_BYTES + 1,
            ..Script::new("UIDPLUS")
        };
        let (result, src, dst) = run(big, Script::new("")).await;
        assert_eq!(result.status, MoveStatus::Failed);
        assert_eq!(
            result.reason.as_deref(),
            Some(
                "Too large: This message is 50.0 MB; moving between accounts is limited to 50 MB."
            )
        );
        assert_eq!(
            src,
            [
                "EXAMINE \"INBOX\"",
                "UID FETCH 7 (FLAGS INTERNALDATE RFC822.SIZE)"
            ]
        );
        assert!(dst.is_empty());
    }

    #[test]
    fn outcomes_distinguish_certain_and_uncertain_failures() {
        let r = failed(1, &AppError::Network("reset".into()));
        assert!(
            r.reason
                .unwrap()
                .ends_with("(the message may already have been copied)")
        );
        let r = after_removal(2, Err(AppError::Imap("no".into())));
        assert_eq!(
            (r.status, r.reason.as_deref()),
            (
                MoveStatus::CopiedOnly,
                Some("copied but original kept: Mail server error: no")
            )
        );
    }

    #[test]
    fn a_failed_source_read_never_claims_a_copy_may_exist() {
        let r = failed_read(1, &AppError::Network("reset".into()));
        assert_eq!(r.status, MoveStatus::Failed);
        assert_eq!(
            r.reason.as_deref(),
            Some("Could not reach the server: reset")
        );
    }

    #[test]
    fn statuses_serialize_in_camel_case() {
        let json = |s| serde_json::to_string(&s).unwrap();
        assert_eq!(json(MoveStatus::MarkedDeleted), "\"markedDeleted\"");
        assert_eq!(
            json(MoveStatus::RemovalUnconfirmed),
            "\"removalUnconfirmed\""
        );
        assert_eq!(json(MoveStatus::CopiedOnly), "\"copiedOnly\"");
    }

    const STORE: &str = "UID STORE 7 +FLAGS.SILENT (\\Deleted)";

    #[tokio::test]
    async fn refused_expunge_is_marked_deleted_not_moved() {
        let (result, src, dst) = run(
            Script {
                refuse: "UID EXPUNGE",
                ..Script::new("UIDPLUS")
            },
            Script::new(""),
        )
        .await;
        assert_eq!(result.status, MoveStatus::MarkedDeleted);
        assert_eq!(
            result.reason.as_deref(),
            Some(
                "copied; the original is marked deleted but the server did not remove it: [CANNOT] refused"
            )
        );
        assert_eq!(&src[src.len() - 2..], [STORE, "UID EXPUNGE 7"]);
        assert_eq!(dst.len(), 2);
    }

    #[tokio::test]
    async fn refused_store_keeps_the_original_and_never_expunges() {
        let (result, src, _) = run(
            Script {
                refuse: "UID STORE",
                ..Script::new("UIDPLUS")
            },
            Script::new(""),
        )
        .await;
        assert_eq!(result.status, MoveStatus::CopiedOnly);
        assert!(src.iter().all(|c| !c.contains("EXPUNGE")));
    }

    #[tokio::test]
    async fn lost_connection_while_removing_is_unconfirmed_not_kept() {
        let (result, src, dst) = run(
            Script {
                drop_on: "UID EXPUNGE",
                ..Script::new("UIDPLUS")
            },
            Script::new(""),
        )
        .await;
        assert_eq!(result.status, MoveStatus::RemovalUnconfirmed);
        assert!(
            result
                .reason
                .unwrap()
                .starts_with("copied; removal of the original could not be confirmed")
        );
        // Never retried: exactly one STORE and one EXPUNGE were sent.
        assert_eq!(
            src.iter()
                .filter(|c| c.contains("EXPUNGE") || c.contains("STORE"))
                .count(),
            2
        );
        assert_eq!(dst.len(), 2);
    }

    #[tokio::test]
    async fn another_folder_generation_is_refused_before_any_fetch_or_append() {
        let (mut s, sh) = spawn(Script {
            validity: 4,
            ..Script::new("UIDPLUS")
        })
        .await;
        let err = read_source(&mut s, &fref("INBOX", 3), 7).await.unwrap_err();
        assert_eq!(err.kind(), crate::error::ErrorKind::StaleFolder);
        assert_eq!(finish(s, sh).await, ["EXAMINE \"INBOX\""]);
    }

    #[tokio::test]
    async fn unsolicited_fetch_data_for_other_uids_is_ignored() {
        let src = Script {
            unsolicited: "* 2 FETCH (UID 9 FLAGS (\\Answered \\Draft) RFC822.SIZE 1)\r\n",
            ..Script::new("UIDPLUS")
        };
        let (result, _, dst) = run(src, Script::new("")).await;
        assert_eq!(result.status, MoveStatus::Moved);
        assert_eq!(
            dst[0],
            "APPEND \"Archive\" (\\Seen \\Flagged) \"17-Jul-2024 02:44:25 +0200\" {18}"
        );
    }

    #[tokio::test]
    async fn metadata_for_another_uid_means_the_message_is_gone() {
        let (result, src, dst) = run(
            Script {
                meta_uid: 9,
                ..Script::new("UIDPLUS")
            },
            Script::new(""),
        )
        .await;
        assert_eq!(result.status, MoveStatus::Failed);
        assert_eq!(
            result.reason.as_deref(),
            Some("Mail server error: Message no longer exists")
        );
        assert_eq!(src.len(), 2);
        assert!(dst.is_empty());
    }

    #[tokio::test]
    async fn missing_size_is_refused_without_downloading() {
        let (result, src, dst) = run(
            Script {
                omit_size: true,
                ..Script::new("UIDPLUS")
            },
            Script::new(""),
        )
        .await;
        assert_eq!(result.status, MoveStatus::Failed);
        assert!(
            result
                .reason
                .unwrap()
                .contains("did not report the message size")
        );
        assert_eq!(
            src,
            [
                "EXAMINE \"INBOX\"",
                "UID FETCH 7 (FLAGS INTERNALDATE RFC822.SIZE)"
            ]
        );
        assert!(dst.is_empty());
    }

    #[tokio::test]
    async fn a_body_for_another_uid_is_never_appended() {
        let (result, _, dst) = run(
            Script {
                body_uid: 9,
                ..Script::new("UIDPLUS")
            },
            Script::new(""),
        )
        .await;
        assert_eq!(result.status, MoveStatus::Failed);
        assert!(dst.is_empty());
    }
}
