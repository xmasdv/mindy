//! Server-side drafts. A draft lives only in the account's SPECIAL-USE
//! `\Drafts` folder on the IMAP server; nothing is written to disk.

use async_imap::Session;
use async_imap::types::NameAttribute;
use serde::Serialize;
use tokio::io::{AsyncRead, AsyncWrite};

use crate::error::{AppError, AppResult};
use crate::imap::{self, quote};
use crate::model::{Address, DraftRef, MessageDetail};
use crate::smtp::IDENTITY_HEADER;

pub const NO_DRAFTS_FOLDER: &str = "This account's server does not advertise a Drafts folder (SPECIAL-USE \\Drafts). Mark a folder as Drafts in your mail provider's settings, then try again.";

/// Result of replacing a draft on the server.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DraftSaved {
    /// The new draft; absent when the server did not let us identify it with certainty.
    pub draft: Option<DraftRef>,
    /// Whether the previous draft was removed (false when none, or kept for safety).
    pub previous_removed: bool,
}

/// A draft opened for editing.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DraftDetail {
    pub draft: DraftRef,
    pub message: MessageDetail,
    pub bcc: Vec<Address>,
    pub in_reply_to: Option<String>,
    pub identity_id: Option<String>,
}

pub trait Stream: AsyncRead + AsyncWrite + Unpin + Send + std::fmt::Debug {}
impl<T: AsyncRead + AsyncWrite + Unpin + Send + std::fmt::Debug> Stream for T {}

/// Finds the folder the server marks `\Drafts`. Names are never guessed.
pub async fn drafts_folder<S: Stream>(session: &mut Session<S>) -> AppResult<String> {
    use async_imap::imap_proto::{MailboxDatum, Response, Status};

    if !session.capabilities().await?.has_str("SPECIAL-USE") {
        return Err(AppError::Imap(NO_DRAFTS_FOLDER.into()));
    }
    // async-imap's LIST stream drops the tagged status, so read it directly.
    let request = session
        .run_command("LIST \"\" * RETURN (SPECIAL-USE)")
        .await?;
    let mut found = None;
    loop {
        let response = session
            .read_response()
            .await?
            .ok_or_else(|| AppError::Network("server closed the connection".into()))?;
        match response.parsed() {
            Response::MailboxData(MailboxDatum::List(row)) => {
                let usable = !row
                    .name_attributes
                    .iter()
                    .any(|a| matches!(a, NameAttribute::NoSelect));
                let drafts = row
                    .name_attributes
                    .iter()
                    .any(|a| matches!(a, NameAttribute::Drafts));
                if usable && drafts && found.is_none() {
                    found = Some(row.name.to_string());
                }
            }
            Response::Done { tag, status, .. } if tag == &request => {
                if *status != Status::Ok {
                    return Err(AppError::Imap("Server refused the folder list".into()));
                }
                break;
            }
            Response::Data {
                status: Status::Bye,
                ..
            } => return Err(AppError::Network("server closed the connection".into())),
            _ => {}
        }
    }
    found.ok_or_else(|| AppError::Imap(NO_DRAFTS_FOLDER.into()))
}

/// The Drafts folder, from the one shared resolver (manual mapping >
/// SPECIAL-USE > name such as "Borradores"). A folder the user mapped to
/// another role (Trash, say) never receives drafts. When no selectable folder
/// resolves to Drafts the error is [`AppError::SpecialFolderMissing`] so the
/// interface can ask.
pub async fn drafts_folder_for<S: Stream>(
    session: &mut Session<S>,
    mapping: &crate::model::SpecialFolders,
) -> AppResult<String> {
    crate::imap::list_folders_mapped(session, mapping)
        .await?
        .into_iter()
        .find(|f| f.role.as_deref() == Some("drafts") && f.selectable)
        .map(|f| f.path)
        .ok_or_else(|| AppError::SpecialFolderMissing("drafts".into()))
}

/// APPENDs and returns `(UIDVALIDITY, UID)` from the tagged `[APPENDUID]` code
/// when the server (UIDPLUS) provides it. async-imap's `append` drops that
/// response, so the exchange is done here.
async fn append<S: Stream>(
    session: &mut Session<S>,
    folder: &str,
    raw: &[u8],
) -> AppResult<Option<(u32, u32)>> {
    append_message(
        session,
        folder,
        "\\Draft \\Seen",
        None,
        raw,
        "Server refused to store the draft",
    )
    .await
}

/// The manual APPEND exchange shared by drafts and cross-account moves.
/// `flags` is the space-separated flag list (without parentheses), `date` an
/// already formatted IMAP date-time (`dd-Mon-yyyy hh:mm:ss +zzzz`) and
/// `refusal` the error prefix used when the server answers NO/BAD.
pub(crate) async fn append_message<S: Stream>(
    session: &mut Session<S>,
    folder: &str,
    flags: &str,
    date: Option<&str>,
    raw: &[u8],
    refusal: &str,
) -> AppResult<Option<(u32, u32)>> {
    use async_imap::imap_proto::{Response, ResponseCode, Status, rfc4315::UidSetMember};
    use tokio::io::AsyncWriteExt;

    let date = date.map(|d| format!(" {}", quote(d))).unwrap_or_default();
    let request = session
        .run_command(format!(
            "APPEND {} ({flags}){date} {{{}}}",
            quote(folder),
            raw.len()
        ))
        .await?;
    // RFC 3501 allows untagged responses before the continuation request; they
    // are skipped (this client keeps no state that depends on them). The literal
    // is written only after `+`. Anything unexpected leaves the stream in an
    // unknown state, so it is a Network error and state.rs drops the session.
    loop {
        let response = session
            .read_response()
            .await?
            .ok_or_else(|| AppError::Network("server closed the connection".into()))?;
        match response.parsed() {
            Response::Continue(_) => break,
            Response::Done {
                tag,
                status,
                outcome,
            } if tag == &request => {
                if *status == Status::Ok {
                    return Err(AppError::Network(
                        "server completed APPEND without asking for the message".into(),
                    ));
                }
                // NO/BAD: nothing was sent, the connection is still in sync.
                let why = outcome.information.as_deref().unwrap_or("refused");
                return Err(AppError::Imap(format!("{refusal}: {why}")));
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
    let stream = session.get_mut();
    stream.write_all(raw).await?;
    stream.write_all(b"\r\n").await?;
    stream.flush().await?;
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
                    return Err(AppError::Imap(format!("{refusal}: {why}")));
                }
                return Ok(match &outcome.code {
                    Some(ResponseCode::AppendUid(validity, uids)) => match uids.as_slice() {
                        [UidSetMember::Uid(uid)] => Some((*validity, *uid)),
                        _ => None,
                    },
                    _ => None,
                });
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

/// Appends the new draft, then removes the previous one by UID. The previous
/// draft is untouched whenever the APPEND fails, belongs to another account,
/// or cannot be matched to the new draft's mailbox generation.
pub async fn save_draft<S: Stream>(
    session: &mut Session<S>,
    account_id: &str,
    raw: &[u8],
    message_id: &str,
    previous: Option<&DraftRef>,
) -> AppResult<DraftSaved> {
    let folder = drafts_folder(session).await?;
    save_draft_in(session, &folder, account_id, raw, message_id, previous).await
}

/// [`save_draft`] into an already resolved Drafts folder.
pub async fn save_draft_in<S: Stream>(
    session: &mut Session<S>,
    folder: &str,
    account_id: &str,
    raw: &[u8],
    message_id: &str,
    previous: Option<&DraftRef>,
) -> AppResult<DraftSaved> {
    let folder = folder.to_owned();
    let appended = append(session, &folder, raw).await?;
    // The message is stored. Without APPENDUID, find it again; if that is not
    // certain, adopt nothing and keep the previous draft rather than lose it.
    let found = match appended {
        Some(found) => Some(found),
        None => find_by_message_id(session, &folder, message_id).await,
    };
    let draft = found.map(|(uid_validity, uid)| DraftRef {
        account_id: account_id.into(),
        folder: folder.clone(),
        uid,
        uid_validity,
    });
    let mut previous_removed = false;
    if let (Some(old), Some(new)) = (previous, &draft) {
        if old.account_id == account_id && *old != *new {
            previous_removed = delete_in(session, &folder, old).await.unwrap_or(false);
        }
    }
    Ok(DraftSaved {
        draft,
        previous_removed,
    })
}

/// Exactly one DRAFT-flagged message with this Message-ID, as `(UIDVALIDITY, UID)`.
async fn find_by_message_id<S: Stream>(
    session: &mut Session<S>,
    folder: &str,
    message_id: &str,
) -> Option<(u32, u32)> {
    use async_imap::imap_proto::{MailboxDatum, Response, Status};
    let validity = session.select(folder).await.ok()?.uid_validity?;
    let id = message_id.trim_matches(|c| c == '<' || c == '>');
    // async-imap's search stream ignores the tagged status, so a refused
    // SEARCH could look like a match. Read the completion ourselves.
    let request = session
        .run_command(format!(
            "UID SEARCH DRAFT HEADER Message-ID {}",
            quote(&format!("<{id}>"))
        ))
        .await
        .ok()?;
    let mut found = Vec::new();
    loop {
        let response = session.read_response().await.ok()??;
        match response.parsed() {
            Response::MailboxData(MailboxDatum::Search(ids)) => found.extend(ids.iter().copied()),
            Response::Done { tag, status, .. } if tag == &request => {
                if *status != Status::Ok {
                    return None;
                }
                break;
            }
            Response::Data {
                status: Status::Bye,
                ..
            } => return None,
            _ => {}
        }
    }
    let mut uids = found.into_iter();
    match (uids.next(), uids.next()) {
        (Some(uid), None) => Some((validity, uid)),
        _ => None,
    }
}

/// Flags and expunges exactly one UID, and only when the server supports UID
/// EXPUNGE and the folder is the given one. Its UIDVALIDITY is checked by
/// `select_bound` (a changed one is [`AppError::StaleFolder`], nothing is
/// changed). A mailbox-wide EXPUNGE could delete other clients' messages.
async fn delete_in<S: Stream>(
    session: &mut Session<S>,
    folder: &str,
    draft: &DraftRef,
) -> AppResult<bool> {
    if draft.uid == 0 || draft.folder != folder {
        return Ok(false);
    }
    if !session.capabilities().await?.has_str("UIDPLUS") {
        return Ok(false);
    }
    imap::select_bound(session, &draft.folder_ref(), true).await?;
    let uid = draft.uid;
    session
        .run_command_and_check_ok(format!("UID STORE {uid} +FLAGS.SILENT (\\Deleted)"))
        .await?;
    let _: Vec<_> =
        futures::TryStreamExt::try_collect(session.uid_expunge(uid.to_string()).await?).await?;
    Ok(true)
}

/// Deletes one draft. Refuses (error) one that belongs to another account or
/// whose folder generation changed ([`AppError::StaleFolder`]), and returns
/// false when it was kept for safety (no UIDPLUS, or another folder).
pub async fn delete_draft<S: Stream>(
    session: &mut Session<S>,
    account_id: &str,
    draft: &DraftRef,
) -> AppResult<bool> {
    if draft.account_id != account_id {
        return Err(AppError::Invalid(
            "That draft belongs to another account; it was kept.".into(),
        ));
    }
    let folder = drafts_folder(session).await?;
    delete_draft_in(session, &folder, account_id, draft).await
}

/// [`delete_draft`] from an already resolved Drafts folder.
pub async fn delete_draft_in<S: Stream>(
    session: &mut Session<S>,
    folder: &str,
    account_id: &str,
    draft: &DraftRef,
) -> AppResult<bool> {
    if draft.account_id != account_id {
        return Err(AppError::Invalid(
            "That draft belongs to another account; it was kept.".into(),
        ));
    }
    delete_in(session, folder, draft).await
}

/// Fetches a draft from the account's Drafts folder (already resolved as
/// `folder`). The ref must name that very folder and is bound to its
/// generation by `select_bound`, so a UID of another folder or generation never
/// opens some other message as a draft.
pub async fn read_draft_in<S: Stream>(
    session: &mut Session<S>,
    folder: &str,
    draft: &DraftRef,
    allow_remote_images: bool,
    trusted: &[String],
) -> AppResult<DraftDetail> {
    if !crate::model::same_mailbox(&draft.folder, folder) {
        return Err(AppError::Refused(
            "That message is not in this account's Drafts folder".into(),
        ));
    }
    imap::select_bound(session, &draft.folder_ref(), false).await?;
    let fetches: Vec<_> = futures::TryStreamExt::try_collect(
        session
            .uid_fetch(draft.uid.to_string(), "BODY.PEEK[]")
            .await?,
    )
    .await?;
    let raw = fetches
        .iter()
        .find_map(|f| f.body().map(<[u8]>::to_vec))
        .ok_or_else(|| AppError::NotFound("Message no longer exists".into()))?;
    parse_draft(&raw, draft.clone(), allow_remote_images, trusted)
}

/// Reads a raw draft back into composer fields. Remote images stay blocked,
/// as in the reader, unless approved or the sender is trusted.
pub fn parse_draft(
    raw: &[u8],
    draft: DraftRef,
    allow_remote_images: bool,
    trusted: &[String],
) -> AppResult<DraftDetail> {
    let message = imap::parse_message(raw, &draft, allow_remote_images, trusted)?;
    let parsed = mail_parser::MessageParser::default()
        .parse(raw)
        .ok_or_else(|| AppError::Imap("Could not read the draft".into()))?;
    Ok(DraftDetail {
        draft,
        message,
        bcc: imap::parsed_addresses(parsed.bcc()),
        in_reply_to: parsed.in_reply_to().as_text().map(str::to_owned),
        identity_id: parsed
            .header_raw(IDENTITY_HEADER)
            .map(|v| v.trim().to_owned())
            .filter(|v| !v.is_empty()),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use async_imap::Client;

    /// What the scripted server does.
    #[derive(Clone)]
    struct Script {
        caps: &'static str,
        list: &'static str,
        /// Command prefix answered with NO.
        fail: &'static str,
        /// Whether APPEND's tagged OK carries `[APPENDUID 1 99]`.
        appenduid: bool,
        /// Untagged lines answering UID SEARCH (the tagged status follows).
        search: &'static str,
        search_status: &'static str,
        validity: u32,
        /// Untagged lines sent before the APPEND continuation request.
        before_continue: &'static str,
        /// Answer the APPEND with a tagged NO instead of `+`.
        refuse_before_continue: bool,
        /// Send `* BYE` and close the connection instead of answering the APPEND.
        bye_before_continue: bool,
        /// Untagged lines sent after the literal, before the tagged completion.
        before_done: &'static str,
    }

    impl Script {
        fn new(caps: &'static str) -> Self {
            Script {
                caps,
                list: LIST,
                fail: "",
                appenduid: true,
                search: "* SEARCH 42\r\n",
                search_status: "OK",
                validity: 1,
                before_continue: "",
                refuse_before_continue: false,
                bye_before_continue: false,
                before_done: "",
            }
        }
    }

    /// Scripted server: records every command and, for APPEND, the literal.
    async fn transcript<T, F, Fut>(script: Script, run: F) -> (T, Vec<String>)
    where
        F: FnOnce(Session<tokio::io::DuplexStream>) -> Fut,
        Fut: std::future::Future<Output = (T, Session<tokio::io::DuplexStream>)>,
    {
        use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
        let (client, server) = tokio::io::duplex(65536);
        let server = tokio::spawn(async move {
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
                let refused = !script.fail.is_empty() && command.starts_with(script.fail);
                let response = if command == "CAPABILITY" {
                    format!(
                        "* CAPABILITY IMAP4rev1 {}\r\n{tag} OK capability\r\n",
                        script.caps
                    )
                } else if command.starts_with("LIST ") {
                    format!("{}{tag} OK list\r\n", script.list)
                } else if command.starts_with("APPEND ") {
                    let size: usize = command
                        .rsplit_once('{')
                        .unwrap()
                        .1
                        .trim_end_matches('}')
                        .parse()
                        .unwrap();
                    if script.bye_before_continue {
                        write
                            .write_all(b"* BYE server going down\r\n")
                            .await
                            .unwrap();
                        break;
                    }
                    if script.refuse_before_continue {
                        write
                            .write_all(format!("{tag} NO [OVERQUOTA] no room\r\n").as_bytes())
                            .await
                            .unwrap();
                        continue;
                    }
                    write
                        .write_all(format!("{}+ go\r\n", script.before_continue).as_bytes())
                        .await
                        .unwrap();
                    let mut literal = vec![0; size + 2];
                    read.read_exact(&mut literal).await.unwrap();
                    commands.push(if literal.ends_with(b"\r\n") {
                        format!("literal {size}")
                    } else {
                        "literal BAD".into()
                    });
                    write
                        .write_all(script.before_done.as_bytes())
                        .await
                        .unwrap();
                    if refused {
                        format!("{tag} NO [OVERQUOTA] full\r\n")
                    } else if script.appenduid {
                        format!("{tag} OK [APPENDUID 1 99] done\r\n")
                    } else {
                        format!("{tag} OK done\r\n")
                    }
                } else if command.starts_with("UID SEARCH ") {
                    format!("{}{tag} {} search\r\n", script.search, script.search_status)
                } else if refused {
                    format!("{tag} NO refused\r\n")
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
        let (result, session) = run(session).await;
        drop(session);
        let mut commands = server.await.unwrap();
        assert!(commands.remove(0).starts_with("LOGIN "));
        (result, commands)
    }

    const LIST: &str = "* LIST (\\HasNoChildren) \"/\" \"INBOX\"\r\n* LIST (\\Drafts \\HasNoChildren) \"/\" \"Entw\u{fc}rfe\"\r\n";
    const LIST_NAME_ONLY: &str =
        "* LIST (\\HasNoChildren) \"/\" \"INBOX\"\r\n* LIST (\\HasNoChildren) \"/\" \"Drafts\"\r\n";
    const FIND: &str = "UID SEARCH DRAFT HEADER Message-ID \"<abc@mindy>\"";
    const BODY: &[u8] = b"Subject: x\r\n\r\nbody";

    fn old(account: &str, uid: u32) -> DraftRef {
        DraftRef {
            account_id: account.into(),
            folder: "Entw\u{fc}rfe".into(),
            uid,
            uid_validity: 1,
        }
    }
    fn saved(account: &str, uid: u32) -> Option<DraftRef> {
        Some(old(account, uid))
    }
    fn has_mutation(commands: &[String]) -> bool {
        commands
            .iter()
            .any(|c| c.contains("STORE") || c.contains("EXPUNGE"))
    }

    #[tokio::test]
    async fn explicit_drafts_mapping_cannot_override_manual_trash_on_the_same_path() {
        let (result, _) = transcript(Script::new("SPECIAL-USE"), |mut s| async move {
            let mut mapping = crate::model::SpecialFolders::default();
            assert!(mapping.set("trash", Some("Entwürfe".into())));
            assert!(mapping.set("drafts", Some("Entwürfe".into())));
            (drafts_folder_for(&mut s, &mapping).await, s)
        })
        .await;
        assert!(matches!(result, Err(AppError::SpecialFolderMissing(role)) if role == "drafts"));
    }

    #[tokio::test]
    async fn drafts_cannot_be_saved_in_the_manually_mapped_trash() {
        let (result, _) = transcript(Script::new("SPECIAL-USE"), |mut s| async move {
            let mut mapping = crate::model::SpecialFolders::default();
            assert!(mapping.set("trash", Some("Entwürfe".into())));
            (drafts_folder_for(&mut s, &mapping).await, s)
        })
        .await;
        assert!(matches!(result, Err(AppError::SpecialFolderMissing(role)) if role == "drafts"));
    }

    #[tokio::test]
    async fn folder_comes_only_from_special_use() {
        let (result, commands) = transcript(Script::new("SPECIAL-USE"), |mut s| async move {
            (drafts_folder(&mut s).await, s)
        })
        .await;
        assert_eq!(result.unwrap(), "Entw\u{fc}rfe");
        assert_eq!(commands, ["CAPABILITY", "LIST \"\" * RETURN (SPECIAL-USE)"]);
        let (result, _) = transcript(
            Script {
                list: LIST_NAME_ONLY,
                ..Script::new("SPECIAL-USE")
            },
            |mut s| async move { (drafts_folder(&mut s).await, s) },
        )
        .await;
        assert!(matches!(result, Err(AppError::Imap(ref m)) if m == NO_DRAFTS_FOLDER));
        let (result, commands) = transcript(Script::new(""), |mut s| async move {
            (drafts_folder(&mut s).await, s)
        })
        .await;
        assert!(matches!(result, Err(AppError::Imap(ref m)) if m == NO_DRAFTS_FOLDER));
        assert_eq!(commands, ["CAPABILITY"]);
    }

    #[tokio::test]
    async fn appenduid_identifies_the_new_draft_without_searching() {
        let (result, commands) =
            transcript(Script::new("SPECIAL-USE UIDPLUS"), |mut s| async move {
                (
                    save_draft(&mut s, "a", BODY, "abc@mindy", saved("a", 7).as_ref()).await,
                    s,
                )
            })
            .await;
        let r = result.unwrap();
        assert_eq!(
            r.draft,
            Some(DraftRef {
                account_id: "a".into(),
                folder: "Entw\u{fc}rfe".into(),
                uid: 99,
                uid_validity: 1
            })
        );
        assert!(r.previous_removed);
        assert_eq!(
            commands,
            [
                "CAPABILITY",
                "LIST \"\" * RETURN (SPECIAL-USE)",
                "APPEND \"Entw\u{fc}rfe\" (\\Draft \\Seen) {18}",
                "literal 18",
                "CAPABILITY",
                "SELECT \"Entw\u{fc}rfe\"",
                "UID STORE 7 +FLAGS.SILENT (\\Deleted)",
                "UID EXPUNGE 7",
            ]
        );
    }

    #[tokio::test]
    async fn without_appenduid_a_single_exact_draft_match_is_adopted() {
        let script = Script {
            appenduid: false,
            validity: 5,
            ..Script::new("SPECIAL-USE UIDPLUS")
        };
        let (result, commands) = transcript(script, |mut s| async move {
            (save_draft(&mut s, "a", BODY, "abc@mindy", None).await, s)
        })
        .await;
        let r = result.unwrap();
        assert_eq!(r.draft.map(|d| (d.uid, d.uid_validity)), Some((42, 5)));
        assert_eq!(
            commands,
            [
                "CAPABILITY",
                "LIST \"\" * RETURN (SPECIAL-USE)",
                "APPEND \"Entw\u{fc}rfe\" (\\Draft \\Seen) {18}",
                "literal 18",
                "SELECT \"Entw\u{fc}rfe\"",
                FIND,
            ]
        );
    }

    #[tokio::test]
    async fn ambiguous_missing_or_rejected_search_adopts_nothing_and_keeps_the_previous_draft() {
        for (search, status) in [
            ("", "OK"),
            ("* SEARCH 42 43\r\n", "OK"),
            ("* SEARCH 42\r\n", "NO"),
        ] {
            let script = Script {
                appenduid: false,
                search,
                search_status: status,
                ..Script::new("SPECIAL-USE UIDPLUS")
            };
            let (result, commands) = transcript(script, |mut s| async move {
                (
                    save_draft(&mut s, "a", BODY, "abc@mindy", saved("a", 7).as_ref()).await,
                    s,
                )
            })
            .await;
            let r = result.unwrap();
            assert_eq!(
                (r.draft, r.previous_removed),
                (None, false),
                "{search:?} {status}"
            );
            assert!(!has_mutation(&commands), "{commands:?}");
        }
    }

    #[tokio::test]
    async fn without_uidplus_the_previous_copy_is_kept_and_nothing_is_expunged() {
        let (result, commands) = transcript(Script::new("SPECIAL-USE"), |mut s| async move {
            (
                save_draft(&mut s, "a", BODY, "abc@mindy", saved("a", 7).as_ref()).await,
                s,
            )
        })
        .await;
        let r = result.unwrap();
        assert_eq!(
            (r.draft.map(|d| d.uid), r.previous_removed),
            (Some(99), false)
        );
        assert!(commands.iter().any(|c| c.starts_with("APPEND ")));
        assert!(!has_mutation(&commands), "{commands:?}");
    }

    #[tokio::test]
    async fn failed_append_keeps_previous_and_is_not_repeated() {
        let (result, commands) = transcript(
            Script {
                fail: "APPEND",
                ..Script::new("SPECIAL-USE UIDPLUS")
            },
            |mut s| async move {
                (
                    save_draft(&mut s, "a", BODY, "abc@mindy", saved("a", 7).as_ref()).await,
                    s,
                )
            },
        )
        .await;
        assert!(result.is_err());
        assert_eq!(
            commands.iter().filter(|c| c.starts_with("APPEND ")).count(),
            1
        );
        assert!(
            !has_mutation(&commands) && !commands.iter().any(|c| c.starts_with("SELECT")),
            "{commands:?}"
        );
    }

    async fn append_then_noop(
        script: Script,
    ) -> ((AppResult<Option<(u32, u32)>>, bool), Vec<String>) {
        transcript(script, |mut s| async move {
            let appended = append(&mut s, "Drafts", b"abc").await;
            let noop = s.noop().await.is_ok();
            ((appended, noop), s)
        })
        .await
    }

    #[tokio::test]
    async fn untagged_data_before_the_continuation_is_skipped_and_the_literal_is_written_once() {
        let script = Script {
            before_continue: "* OK notification\r\n* 3 EXISTS\r\n",
            before_done: "* 4 EXISTS\r\n",
            ..Script::new("UIDPLUS")
        };
        let ((appended, noop), commands) = append_then_noop(script).await;
        assert_eq!(appended.unwrap(), Some((1, 99)));
        assert!(noop, "the session stays in sync for the next command");
        assert_eq!(
            commands,
            [
                "APPEND \"Drafts\" (\\Draft \\Seen) {3}",
                "literal 3",
                "NOOP"
            ]
        );
    }

    #[tokio::test]
    async fn an_immediate_tagged_refusal_writes_no_literal_and_keeps_the_session_usable() {
        let ((appended, noop), commands) = append_then_noop(Script {
            refuse_before_continue: true,
            ..Script::new("UIDPLUS")
        })
        .await;
        assert!(
            matches!(appended, Err(AppError::Imap(ref m)) if m.contains("no room")),
            "{appended:?}"
        );
        assert!(noop);
        assert_eq!(commands, ["APPEND \"Drafts\" (\\Draft \\Seen) {3}", "NOOP"]);
    }

    #[tokio::test]
    async fn bye_or_eof_before_the_continuation_marks_the_session_unusable() {
        let ((appended, noop), commands) = append_then_noop(Script {
            bye_before_continue: true,
            ..Script::new("UIDPLUS")
        })
        .await;
        // Network errors are the ones state.rs treats as connection-fatal: the session is dropped, never reused.
        assert!(
            matches!(appended, Err(AppError::Network(_))),
            "{appended:?}"
        );
        assert!(crate::state::is_connection_error(&appended.unwrap_err()));
        assert!(!noop);
        assert_eq!(commands, ["APPEND \"Drafts\" (\\Draft \\Seen) {3}"]);
    }

    #[tokio::test]
    async fn missing_drafts_folder_fails_before_append() {
        let (result, commands) = transcript(
            Script {
                list: LIST_NAME_ONLY,
                ..Script::new("SPECIAL-USE UIDPLUS")
            },
            |mut s| async move { (save_draft(&mut s, "a", b"x", "abc@mindy", None).await, s) },
        )
        .await;
        assert!(matches!(result, Err(AppError::Imap(ref m)) if m == NO_DRAFTS_FOLDER));
        assert_eq!(commands, ["CAPABILITY", "LIST \"\" * RETURN (SPECIAL-USE)"]);
    }

    #[tokio::test]
    async fn first_save_has_no_previous_to_remove() {
        let (result, commands) =
            transcript(Script::new("SPECIAL-USE UIDPLUS"), |mut s| async move {
                (save_draft(&mut s, "a", b"x", "abc@mindy", None).await, s)
            })
            .await;
        assert_eq!(result.unwrap().previous_removed, false);
        assert!(!has_mutation(&commands));
    }

    #[tokio::test]
    async fn failed_store_never_expunges_and_does_not_fail_the_save() {
        let (result, commands) = transcript(
            Script {
                fail: "UID STORE",
                ..Script::new("SPECIAL-USE UIDPLUS")
            },
            |mut s| async move {
                (
                    save_draft(&mut s, "a", b"x", "abc@mindy", saved("a", 7).as_ref()).await,
                    s,
                )
            },
        )
        .await;
        let r = result.unwrap();
        assert_eq!(
            (r.draft.map(|d| d.uid), r.previous_removed),
            (Some(99), false)
        );
        assert!(
            !commands.iter().any(|c| c.contains("EXPUNGE")),
            "{commands:?}"
        );
    }

    #[tokio::test]
    async fn previous_draft_of_another_account_or_validity_is_never_deleted() {
        // Account B's save must not touch account A's UID 7.
        let (result, commands) =
            transcript(Script::new("SPECIAL-USE UIDPLUS"), |mut s| async move {
                (
                    save_draft(&mut s, "b", BODY, "abc@mindy", saved("a", 7).as_ref()).await,
                    s,
                )
            })
            .await;
        let r = result.unwrap();
        assert_eq!(
            (r.draft.map(|d| (d.account_id, d.uid)), r.previous_removed),
            (Some(("b".to_string(), 99)), false)
        );
        assert!(!has_mutation(&commands), "{commands:?}");
        // The folder was recreated: UIDVALIDITY differs, so UID 7 is a different message.
        let (result, commands) = transcript(
            Script {
                validity: 2,
                ..Script::new("SPECIAL-USE UIDPLUS")
            },
            |mut s| async move {
                (
                    save_draft(&mut s, "a", BODY, "abc@mindy", saved("a", 7).as_ref()).await,
                    s,
                )
            },
        )
        .await;
        assert!(!result.unwrap().previous_removed);
        assert!(!has_mutation(&commands), "{commands:?}");
    }

    #[tokio::test]
    async fn delete_checks_account_folder_and_validity_before_touching_anything() {
        let script = Script::new("SPECIAL-USE UIDPLUS");
        let (result, commands) = transcript(script.clone(), |mut s| async move {
            (delete_draft(&mut s, "a", &old("a", 7)).await, s)
        })
        .await;
        assert!(result.unwrap());
        assert_eq!(
            &commands[2..],
            [
                "CAPABILITY",
                "SELECT \"Entw\u{fc}rfe\"",
                "UID STORE 7 +FLAGS.SILENT (\\Deleted)",
                "UID EXPUNGE 7"
            ]
        );
        // Same UID number, other account: refused without any command.
        let (result, commands) = transcript(script.clone(), |mut s| async move {
            (delete_draft(&mut s, "b", &old("a", 7)).await, s)
        })
        .await;
        assert!(result.is_err());
        assert!(commands.is_empty(), "{commands:?}");
        // A folder that is not this account's Drafts.
        let other = DraftRef {
            folder: "INBOX".into(),
            ..old("a", 7)
        };
        let (result, commands) = transcript(script.clone(), |mut s| async move {
            (delete_draft(&mut s, "a", &other).await, s)
        })
        .await;
        assert!(!result.unwrap());
        assert!(
            !has_mutation(&commands) && !commands.iter().any(|c| c.starts_with("SELECT")),
            "{commands:?}"
        );
        // UIDVALIDITY changed: a typed refusal, nothing flagged or expunged.
        let (result, commands) = transcript(
            Script {
                validity: 9,
                ..script
            },
            |mut s| async move { (delete_draft(&mut s, "a", &old("a", 7)).await, s) },
        )
        .await;
        assert_eq!(
            result.unwrap_err().kind(),
            crate::error::ErrorKind::StaleFolder
        );
        assert!(!has_mutation(&commands), "{commands:?}");
        // Without UIDPLUS nothing is flagged or expunged.
        let (result, commands) = transcript(Script::new("SPECIAL-USE"), |mut s| async move {
            (delete_draft(&mut s, "a", &old("a", 7)).await, s)
        })
        .await;
        assert!(!result.unwrap());
        assert!(!has_mutation(&commands));
    }

    const RAW: &[u8] = b"X-Mindy-Identity: alias-1\r\nFrom: a@example.com\r\nTo: Bob <bob@example.com>\r\nCc: c@example.com\r\nBcc: hidden@example.com\r\nSubject: Plan\r\nIn-Reply-To: <orig@example.com>\r\nReferences: <r1@example.com> <orig@example.com>\r\nContent-Type: text/html; charset=utf-8\r\n\r\n<p>Hello <b>there</b></p><img src=\"https://img.example/x.png\">\r\n";

    #[test]
    fn parses_draft_fields_bcc_and_identity() {
        let d = parse_draft(RAW, old("a", 5), true, &[]).unwrap();
        assert_eq!(d.draft, old("a", 5));
        assert_eq!(d.message.message.uid, 5);
        assert_eq!(d.message.subject, "Plan");
        assert_eq!(d.message.to[0].email, "bob@example.com");
        assert_eq!(d.message.cc[0].email, "c@example.com");
        assert_eq!(d.bcc[0].email, "hidden@example.com");
        assert_eq!(d.in_reply_to.as_deref(), Some("orig@example.com"));
        assert_eq!(d.message.references, ["r1@example.com", "orig@example.com"]);
        assert_eq!(d.identity_id.as_deref(), Some("alias-1"));
        assert!(d.message.html.contains("<b>there</b>"));
        assert!(
            d.message.html.contains("https://img.example/x.png"),
            "approved images are kept"
        );
    }

    #[test]
    fn resumed_drafts_block_remote_images_until_approved_or_trusted() {
        use crate::model::RemoteImages;
        let blocked = parse_draft(RAW, old("a", 5), false, &[]).unwrap();
        assert_eq!(blocked.message.remote_images, RemoteImages::Blocked);
        assert!(
            !blocked.message.html.contains("img.example"),
            "{}",
            blocked.message.html
        );
        let trusted = parse_draft(RAW, old("a", 5), false, &["a@example.com".to_string()]).unwrap();
        assert_eq!(trusted.message.remote_images, RemoteImages::Shown);
        assert!(trusted.message.html.contains("https://img.example/x.png"));
        let tracker = b"From: a@example.com\r\nSubject: t\r\nContent-Type: text/html; charset=utf-8\r\n\r\n<p>x</p><img src=\"https://track.example/p.gif\" width=1 height=1>\r\n";
        let d = parse_draft(tracker, old("a", 5), false, &[]).unwrap();
        assert!(!d.message.html.contains("track.example"));
    }

    #[test]
    fn built_draft_round_trips_without_recipients_and_keeps_bcc() {
        use crate::identities::Identity;
        use crate::model::{Account, AuthMethod, OutgoingMessage, Security, ServerConfig};
        let account = Account {
            id: "a1".into(),
            display_name: "Ana".into(),
            email: "ana@example.com".into(),
            username: "ana@example.com".into(),
            imap: ServerConfig {
                host: "i".into(),
                port: 993,
                security: Security::Tls,
            },
            smtp: ServerConfig {
                host: "s".into(),
                port: 465,
                security: Security::Tls,
            },
            auth: AuthMethod::Password,
            check_minutes: None,
            special_folders: Default::default(),
            credential_version: 0,
        };
        let mut out = OutgoingMessage {
            account_id: "a1".into(),
            identity_id: None,
            to: vec![],
            cc: vec![],
            bcc: vec![],
            subject: "Idea".into(),
            body: String::new(),
            html: Some("<p>Draft text</p>".into()),
            in_reply_to: Some("orig@example.com".into()),
            references: vec![],
            attachments: vec![],
            forward_attachments: None,
            draft: None,
        };
        let raw = crate::smtp::build_draft(&account, &out, &[], None).unwrap();
        let d = parse_draft(&raw, old("a1", 1), true, &[]).unwrap();
        assert_eq!(d.message.subject, "Idea");
        assert!(d.message.to.is_empty() && d.bcc.is_empty());
        assert_eq!(d.identity_id, None);
        out.bcc = vec!["hidden@example.com".into()];
        out.identity_id = Some("alias-1".into());
        let identity = Identity {
            id: "alias-1".into(),
            display_name: "Work".into(),
            email: "work@example.com".into(),
            reply_to: None,
        };
        let raw = crate::smtp::build_draft(&account, &out, &[], Some(&identity)).unwrap();
        assert!(raw.starts_with(b"X-Mindy-Identity: alias-1\r\n"));
        let d = parse_draft(&raw, old("a1", 1), true, &[]).unwrap();
        assert_eq!(d.bcc[0].email, "hidden@example.com");
        assert_eq!(d.identity_id.as_deref(), Some("alias-1"));
        assert!(d.message.html.contains("Draft text"));
    }
}
