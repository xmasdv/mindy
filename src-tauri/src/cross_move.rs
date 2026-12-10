//! Moving a message to a folder of another account. IMAP has no such command,
//! so each message is copied (UID FETCH BODY.PEEK[] from the source, APPEND to
//! the target) and only then removed from the source by UID.
//!
//! Safety rules: the source is read with PEEK (never marks read); the source
//! copy is removed only after the target's tagged OK, only with UID EXPUNGE
//! (never a blanket EXPUNGE), and only when the folder's UIDVALIDITY is
//! unchanged. A source that cannot be removed safely is left untouched.

use std::sync::Arc;

use async_imap::types::Flag;
use async_imap::Session;
use futures::TryStreamExt;
use serde::Serialize;

use crate::drafts::{append_message, Stream};
use crate::error::{AppError, AppResult};

/// Largest message copied between accounts (it is held in memory).
pub const MAX_MESSAGE_BYTES: u32 = 50 * 1024 * 1024;

pub const NO_UIDPLUS: &str = "copied but original kept because the server lacks UIDPLUS";
const FOLDER_CHANGED: &str = "copied but original kept because the source folder changed";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum MoveStatus {
    Moved,
    CopiedOnly,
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
}

pub fn too_large(size: u32) -> AppError {
    AppError::Invalid(format!(
        "This message is {:.1} MB; moving between accounts is limited to {} MB.",
        f64::from(size) / (1024.0 * 1024.0),
        MAX_MESSAGE_BYTES / (1024 * 1024)
    ))
}

/// Reads one message without marking it read. Refuses oversized messages
/// before downloading them.
pub async fn read_source<S: Stream>(session: &mut Session<S>, folder: &str, uid: u32) -> AppResult<SourceMessage> {
    let mailbox = session.examine(folder).await?;
    let uid_validity = mailbox
        .uid_validity
        .ok_or_else(|| AppError::Imap("The folder has no UIDVALIDITY".into()))?;
    let meta: Vec<_> = session
        .uid_fetch(uid.to_string(), "(FLAGS INTERNALDATE RFC822.SIZE)")
        .await?
        .try_collect()
        .await?;
    let meta = meta.first().ok_or_else(|| AppError::Imap("Message no longer exists".into()))?;
    if let Some(size) = meta.size {
        if size > MAX_MESSAGE_BYTES {
            return Err(too_large(size));
        }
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
    let date = meta.internal_date().map(|d| d.format("%d-%b-%Y %H:%M:%S %z").to_string());
    let fetches: Vec<_> = session.uid_fetch(uid.to_string(), "(BODY.PEEK[])").await?.try_collect().await?;
    let raw = fetches
        .iter()
        .find_map(|f| f.body().map(<[u8]>::to_vec))
        .ok_or_else(|| AppError::Imap("Message no longer exists".into()))?;
    if raw.len() as u64 > u64::from(MAX_MESSAGE_BYTES) {
        return Err(too_large(u32::try_from(raw.len()).unwrap_or(u32::MAX)));
    }
    Ok(SourceMessage { raw: Arc::new(raw), flags, date, uid_validity })
}

/// APPENDs the copy to the target folder, preserving flags and date.
pub async fn store_copy<S: Stream>(session: &mut Session<S>, folder: &str, message: &SourceMessage) -> AppResult<()> {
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

/// Removes the source copy by UID, only with UIDPLUS and an unchanged UIDVALIDITY.
pub async fn remove_source<S: Stream>(session: &mut Session<S>, folder: &str, uid: u32, uid_validity: u32) -> AppResult<Removal> {
    if !session.capabilities().await?.has_str("UIDPLUS") {
        return Ok(Removal::Kept(NO_UIDPLUS));
    }
    let mailbox = session.select(folder).await?;
    if mailbox.uid_validity != Some(uid_validity) {
        return Ok(Removal::Kept(FOLDER_CHANGED));
    }
    // uid_store's stream does not surface a tagged NO; check the completion
    // before the irreversible expunge.
    session.run_command_and_check_ok(format!("UID STORE {uid} +FLAGS.SILENT (\\Deleted)")).await?;
    let _: Vec<_> = session.uid_expunge(uid.to_string()).await?.try_collect().await?;
    Ok(Removal::Removed)
}

/// A failure before or during the APPEND: the source is untouched. A broken
/// connection leaves it uncertain whether the copy was stored.
pub fn failed(uid: u32, error: &AppError) -> MoveResult {
    let mut reason = error.to_string();
    if matches!(error, AppError::Network(_)) {
        reason.push_str(" (the message may already have been copied)");
    }
    MoveResult { uid, status: MoveStatus::Failed, reason: Some(reason) }
}

/// The copy is stored; decides the outcome from the removal of the original.
pub fn after_removal(uid: u32, removal: AppResult<Removal>) -> MoveResult {
    match removal {
        Ok(Removal::Removed) => MoveResult { uid, status: MoveStatus::Moved, reason: None },
        Ok(Removal::Kept(why)) => MoveResult { uid, status: MoveStatus::CopiedOnly, reason: Some(why.into()) },
        Err(e) => MoveResult {
            uid,
            status: MoveStatus::CopiedOnly,
            reason: Some(format!("copied but original kept: {e}")),
        },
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
    }

    const BODY: &[u8] = b"Subject: x\r\n\r\nbody";

    impl Script {
        fn new(caps: &'static str) -> Self {
            Script { caps, size: BODY.len() as u32, refuse_append: false, validity: 3 }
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
                if read.read_line(&mut line).await.unwrap() == 0 { break; }
                let (tag, command) = line.trim_end().split_once(' ').unwrap();
                commands.push(command.to_owned());
                let response = if command == "CAPABILITY" {
                    format!("* CAPABILITY IMAP4rev1 {}\r\n{tag} OK capability\r\n", script.caps)
                } else if command.starts_with("APPEND ") {
                    let size: usize = command.rsplit_once('{').unwrap().1.trim_end_matches('}').parse().unwrap();
                    write.write_all(b"+ go\r\n").await.unwrap();
                    let mut literal = vec![0; size + 2];
                    read.read_exact(&mut literal).await.unwrap();
                    commands.push(format!("literal {size}"));
                    if script.refuse_append { format!("{tag} NO [OVERQUOTA] full\r\n") }
                    else { format!("{tag} OK [APPENDUID 1 99] done\r\n") }
                } else if command.starts_with("UID FETCH ") && command.contains("RFC822.SIZE") {
                    format!(
                        "* 1 FETCH (UID 7 FLAGS (\\Seen \\Flagged \\Deleted \\Recent) INTERNALDATE \"17-Jul-2024 02:44:25 +0200\" RFC822.SIZE {})\r\n{tag} OK fetch\r\n",
                        script.size
                    )
                } else if command.starts_with("UID FETCH ") {
                    format!("* 1 FETCH (UID 7 BODY[] {{{}}}\r\n{})\r\n{tag} OK fetch\r\n", BODY.len(), String::from_utf8_lossy(BODY))
                } else if command.starts_with("SELECT ") || command.starts_with("EXAMINE ") {
                    format!("* 1 EXISTS\r\n* OK [UIDVALIDITY {}] ok\r\n{tag} OK [READ-WRITE] selected\r\n", script.validity)
                } else { format!("{tag} OK done\r\n") };
                write.write_all(response.as_bytes()).await.unwrap();
            }
            commands
        });
        let session = Client::new(client).login("user", "password").await.unwrap();
        (session, handle)
    }

    async fn finish(session: Session<tokio::io::DuplexStream>, handle: JoinHandle<Vec<String>>) -> Vec<String> {
        drop(session);
        let mut commands = handle.await.unwrap();
        assert!(commands.remove(0).starts_with("LOGIN "));
        commands
    }

    /// The same three steps the command runs for each message.
    async fn run(src: Script, dst: Script) -> (MoveResult, Vec<String>, Vec<String>) {
        let (mut s, sh) = spawn(src).await;
        let (mut d, dh) = spawn(dst).await;
        let result = match read_source(&mut s, "INBOX", 7).await {
            Err(e) => failed(7, &e),
            Ok(message) => match store_copy(&mut d, "Archive", &message).await {
                Err(e) => failed(7, &e),
                Ok(()) => after_removal(7, remove_source(&mut s, "INBOX", 7, message.uid_validity).await),
            },
        };
        (result, finish(s, sh).await, finish(d, dh).await)
    }

    #[tokio::test]
    async fn successful_move_copies_with_flags_and_date_then_expunges_by_uid() {
        let (result, src, dst) = run(Script::new("UIDPLUS"), Script::new("")).await;
        assert_eq!(result, MoveResult { uid: 7, status: MoveStatus::Moved, reason: None });
        assert_eq!(src, [
            "EXAMINE \"INBOX\"",
            "UID FETCH 7 (FLAGS INTERNALDATE RFC822.SIZE)",
            "UID FETCH 7 (BODY.PEEK[])",
            "CAPABILITY",
            "SELECT \"INBOX\"",
            "UID STORE 7 +FLAGS.SILENT (\\Deleted)",
            "UID EXPUNGE 7",
        ]);
        assert_eq!(dst, [
            "APPEND \"Archive\" (\\Seen \\Flagged) \"17-Jul-2024 02:44:25 +0200\" {18}",
            "literal 18",
        ]);
    }

    #[tokio::test]
    async fn refused_append_leaves_the_source_untouched() {
        let (result, src, dst) = run(Script::new("UIDPLUS"), Script { refuse_append: true, ..Script::new("") }).await;
        assert_eq!(result.status, MoveStatus::Failed);
        assert_eq!(result.reason.as_deref(), Some("Mail server error: The destination server refused the message: full"));
        assert!(src.iter().all(|c| !c.contains("STORE") && !c.contains("EXPUNGE") && c != "CAPABILITY"));
        assert_eq!(src.len(), 3);
        assert_eq!(dst.len(), 2);
    }

    #[tokio::test]
    async fn source_without_uidplus_is_copied_only_and_untouched() {
        let (result, src, dst) = run(Script::new("MOVE"), Script::new("")).await;
        assert_eq!(result, MoveResult {
            uid: 7,
            status: MoveStatus::CopiedOnly,
            reason: Some("copied but original kept because the server lacks UIDPLUS".into()),
        });
        assert!(src.iter().all(|c| !c.contains("STORE") && !c.contains("EXPUNGE") && !c.starts_with("SELECT")));
        assert_eq!(dst.len(), 2);
    }

    #[tokio::test]
    async fn changed_uidvalidity_keeps_the_original() {
        let (mut s, sh) = spawn(Script::new("UIDPLUS")).await;
        let removal = remove_source(&mut s, "INBOX", 7, 99).await.unwrap();
        assert_eq!(removal, Removal::Kept(FOLDER_CHANGED));
        let src = finish(s, sh).await;
        assert!(src.iter().all(|c| !c.contains("STORE") && !c.contains("EXPUNGE")));
    }

    #[tokio::test]
    async fn oversize_message_is_refused_before_download_and_copy() {
        let big = Script { size: MAX_MESSAGE_BYTES + 1, ..Script::new("UIDPLUS") };
        let (result, src, dst) = run(big, Script::new("")).await;
        assert_eq!(result.status, MoveStatus::Failed);
        assert_eq!(
            result.reason.as_deref(),
            Some("This message is 50.0 MB; moving between accounts is limited to 50 MB.")
        );
        assert_eq!(src, ["EXAMINE \"INBOX\"", "UID FETCH 7 (FLAGS INTERNALDATE RFC822.SIZE)"]);
        assert!(dst.is_empty());
    }

    #[test]
    fn outcomes_distinguish_certain_and_uncertain_failures() {
        let r = failed(1, &AppError::Network("reset".into()));
        assert!(r.reason.unwrap().ends_with("(the message may already have been copied)"));
        let r = after_removal(2, Err(AppError::Imap("no".into())));
        assert_eq!((r.status, r.reason.as_deref()), (MoveStatus::CopiedOnly, Some("copied but original kept: Mail server error: no")));
    }
}
