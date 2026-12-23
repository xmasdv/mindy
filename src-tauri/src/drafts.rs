//! Server-side drafts. A draft lives only in the account's Drafts folder on the
//! IMAP server (resolved like every role: manual mapping, SPECIAL-USE, name);
//! nothing is written to disk.

use async_imap::Session;
use serde::Serialize;

use crate::error::{AppError, AppResult, Capability, NetCause, invalid};
use crate::imap::{self, Capabilities, MoveError, Stream, quote};
use crate::model::{Address, DraftRef, MessageDetail, SpecialRole, same_mailbox};
use crate::smtp::IDENTITY_HEADER;

/// Result of replacing a draft on the server.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(test, derive(ts_rs::TS))]
pub struct DraftSaved {
    /// The new draft; absent when the server did not let us identify it with certainty.
    pub draft: Option<DraftRef>,
    /// Whether the previous draft was removed (false when none, or kept for safety).
    pub previous_removed: bool,
}

/// A draft opened for editing.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(test, derive(ts_rs::TS))]
pub struct DraftDetail {
    pub draft: DraftRef,
    pub message: MessageDetail,
    pub bcc: Vec<Address>,
    pub in_reply_to: Option<String>,
    pub identity_id: Option<String>,
}

/// The Drafts folder, from the one shared resolver (manual mapping >
/// SPECIAL-USE > name such as "Borradores"). A folder the user mapped to
/// another role (Trash, say) never receives drafts. When no selectable folder
/// resolves to Drafts the error is [`AppError::SpecialFolderMissing`] so the
/// interface can ask.
pub async fn drafts_folder_for<S: Stream>(
    session: &mut Session<S>,
    caps: &Capabilities,
    mapping: &crate::model::SpecialFolders,
) -> AppResult<String> {
    let folders = imap::list_folders_mapped(session, caps, mapping).await?;
    imap::require_role(&folders, SpecialRole::Drafts).map(|f| f.path.clone())
}

/// APPENDs and returns `(UIDVALIDITY, UID)` from the tagged `[APPENDUID]` code
/// when the server (UIDPLUS) provides it. async-imap's `append` drops that
/// response, so the exchange is done here.
async fn append<S: Stream>(
    session: &mut Session<S>,
    folder: &str,
    raw: &[u8],
) -> AppResult<Option<(u32, u32)>> {
    imap::append_message(
        session,
        folder,
        "\\Draft \\Seen",
        None,
        raw,
        "Server refused to store the draft",
    )
    .await
}

/// Appends a raw draft to the already resolved Drafts folder and returns the
/// new [`DraftRef`] when the server provided `APPENDUID`.
pub async fn append_draft_in<S: Stream>(
    session: &mut Session<S>,
    folder: &str,
    account_id: &str,
    raw: &[u8],
) -> AppResult<Option<DraftRef>> {
    Ok(append(session, folder, raw)
        .await?
        .map(|(uid_validity, uid)| DraftRef {
            account_id: account_id.into(),
            folder: folder.into(),
            uid,
            uid_validity,
        }))
}

/// Locates a single `\Draft`-flagged message in `folder` by `Message-ID`.
/// Connection failures propagate as [`AppError::Network`] so callers can drop
/// the dead session and retry on a fresh one; server refusals (`NO`/`BAD`) or
/// missing/ambiguous matches return `Ok(None)`.
pub async fn find_draft_in<S: Stream>(
    session: &mut Session<S>,
    folder: &str,
    account_id: &str,
    message_id: &str,
) -> AppResult<Option<DraftRef>> {
    Ok(find_by_message_id(session, folder, message_id)
        .await?
        .map(|(uid_validity, uid)| DraftRef {
            account_id: account_id.into(),
            folder: folder.into(),
            uid,
            uid_validity,
        }))
}

pub(crate) type SessionFuture<'a, T> =
    std::pin::Pin<Box<dyn std::future::Future<Output = AppResult<T>> + Send + 'a>>;

/// Session runner used by [`replace_draft`] so the non-idempotent `APPEND`
/// phase runs once (`run_once`) while the idempotent lookup and cleanup phases
/// can retry on a fresh session (`run_retry`) without replaying `APPEND`.
pub(crate) trait DraftSession: Sync {
    type Stream: Stream;

    fn run_once<T, F>(&self, op: F) -> impl std::future::Future<Output = AppResult<T>> + Send
    where
        F: for<'s> FnMut(&'s mut Session<Self::Stream>, &'s Capabilities) -> SessionFuture<'s, T>
            + Send;

    fn run_retry<T, F>(&self, op: F) -> impl std::future::Future<Output = AppResult<T>> + Send
    where
        F: for<'s> FnMut(&'s mut Session<Self::Stream>, &'s Capabilities) -> SessionFuture<'s, T>
            + Send;
}

/// Inputs for [`replace_draft`].
pub(crate) struct ReplaceDraft<'a> {
    pub account_id: &'a str,
    pub mapping: &'a crate::model::SpecialFolders,
    pub raw: &'a [u8],
    pub message_id: &'a str,
    pub previous: Option<&'a DraftRef>,
}

/// Replaces a server draft in three phases so a dropped connection after
/// `APPEND` never discards the new draft or invites a duplicate:
/// 1. `run_once`: resolve the Drafts folder and `APPEND` (never replayed).
/// 2. `run_retry` (when the server returned no `APPENDUID`): locate the
///    appended draft by `Message-ID`.
/// 3. `run_retry` (when replacing a previous draft of the same account):
///    remove the previous copy by exact UID and `UIDVALIDITY`.
pub(crate) async fn replace_draft<R: DraftSession>(
    runner: &R,
    req: ReplaceDraft<'_>,
) -> AppResult<DraftSaved> {
    let account_id = req.account_id.to_owned();
    let mapping = req.mapping.clone();
    let raw = req.raw.to_vec();
    let (folder, appended) = runner
        .run_once(|s, caps| {
            let (account_id, mapping, raw) = (account_id.clone(), mapping.clone(), raw.clone());
            Box::pin(async move {
                let folder = drafts_folder_for(s, caps, &mapping).await?;
                let draft = append_draft_in(s, &folder, &account_id, &raw).await?;
                Ok((folder, draft))
            })
        })
        .await?;

    let draft = match appended {
        Some(draft) => Some(draft),
        None => {
            let message_id = req.message_id.to_owned();
            match runner
                .run_retry(|s, _| {
                    let (folder, account_id, message_id) =
                        (folder.clone(), account_id.clone(), message_id.clone());
                    Box::pin(
                        async move { find_draft_in(s, &folder, &account_id, &message_id).await },
                    )
                })
                .await
            {
                Ok(found) => found,
                Err(e) => {
                    crate::logging::log_error(&account_id, crate::logging::Stage::Send, &e);
                    None
                }
            }
        }
    };

    let mut previous_removed = false;
    if let (Some(old), Some(new)) = (req.previous, &draft)
        && old.account_id == account_id
        && old != new
    {
        let old = old.clone();
        previous_removed = match runner
            .run_retry(|s, caps| {
                let (folder, account_id, old) = (folder.clone(), account_id.clone(), old.clone());
                Box::pin(async move { delete_draft_in(s, caps, &folder, &account_id, &old).await })
            })
            .await
        {
            Ok(removed) => removed,
            Err(e) => {
                crate::logging::log_error(&account_id, crate::logging::Stage::Send, &e);
                false
            }
        };
    }

    Ok(DraftSaved {
        draft,
        previous_removed,
    })
}

/// Appends the new draft to the already resolved Drafts folder, then removes
/// the previous one by UID. The previous draft is untouched whenever the APPEND
/// fails, belongs to another account, or cannot be matched to the new draft's
/// mailbox generation.
pub async fn save_draft_in<S: Stream>(
    session: &mut Session<S>,
    caps: &Capabilities,
    folder: &str,
    account_id: &str,
    raw: &[u8],
    message_id: &str,
    previous: Option<&DraftRef>,
) -> AppResult<DraftSaved> {
    let appended = append_draft_in(session, folder, account_id, raw).await?;
    // The message is stored. Without APPENDUID, find it again; if that is not
    // certain, adopt nothing and keep the previous draft rather than lose it.
    let draft = match appended {
        Some(draft) => Some(draft),
        None => find_draft_in(session, folder, account_id, message_id).await?,
    };
    let mut previous_removed = false;
    if let (Some(old), Some(new)) = (previous, &draft)
        && old.account_id == account_id
        && *old != *new
    {
        // The new draft is stored either way. A broken connection is the
        // caller's to see (it drops the session); any other refusal is logged
        // and the old draft is reported as kept.
        previous_removed = match delete_in(session, caps, folder, old).await {
            Ok(removed) => removed,
            Err(e @ AppError::Network(_)) => return Err(e),
            Err(e) => {
                crate::logging::log_error(account_id, crate::logging::Stage::Send, &e);
                false
            }
        };
    }
    Ok(DraftSaved {
        draft,
        previous_removed,
    })
}

/// Exactly one DRAFT-flagged message with this Message-ID, as `(UIDVALIDITY, UID)`.
/// Connection failures propagate as [`AppError::Network`]; server refusals or
/// missing/ambiguous matches return `Ok(None)`.
async fn find_by_message_id<S: Stream>(
    session: &mut Session<S>,
    folder: &str,
    message_id: &str,
) -> AppResult<Option<(u32, u32)>> {
    use async_imap::imap_proto::{MailboxDatum, Response, Status};
    let mailbox = match session.select(folder).await {
        Ok(mailbox) => mailbox,
        Err(err) => {
            let app_err: AppError = err.into();
            return if crate::state::is_connection_error(&app_err) {
                Err(app_err)
            } else {
                Ok(None)
            };
        }
    };
    let Some(validity) = mailbox.uid_validity else {
        return Ok(None);
    };
    let id = message_id.trim_matches(|c| c == '<' || c == '>');
    // async-imap's search stream ignores the tagged status, so a refused
    // SEARCH could look like a match. Read the completion ourselves.
    let request = match session
        .run_command(format!(
            "UID SEARCH DRAFT HEADER Message-ID {}",
            quote(&format!("<{id}>"))
        ))
        .await
    {
        Ok(request) => request,
        Err(err) => {
            let app_err: AppError = err.into();
            return if crate::state::is_connection_error(&app_err) {
                Err(app_err)
            } else {
                Ok(None)
            };
        }
    };
    let mut found = Vec::new();
    loop {
        let response = match session.read_response().await {
            Ok(Some(response)) => response,
            Ok(None) => return Err(AppError::closed()),
            Err(err) => {
                let app_err: AppError = err.into();
                return if crate::state::is_connection_error(&app_err) {
                    Err(app_err)
                } else {
                    Ok(None)
                };
            }
        };
        match response.parsed() {
            Response::MailboxData(MailboxDatum::Search(ids)) => found.extend(ids.iter().copied()),
            Response::Done { tag, status, .. } if tag == &request => {
                if *status != Status::Ok {
                    return Ok(None);
                }
                break;
            }
            Response::Done { .. } => {
                return Err(AppError::network(
                    NetCause::Other,
                    "unexpected response from the server",
                ));
            }
            Response::Data {
                status: Status::Bye,
                ..
            } => return Err(AppError::closed()),
            _ => {}
        }
    }
    let mut uids = found.into_iter();
    Ok(match (uids.next(), uids.next()) {
        (Some(uid), None) => Some((validity, uid)),
        _ => None,
    })
}

/// Removes exactly one draft through `imap::remove_exact`, and only when the
/// ref names the given folder. `false` means it was kept for safety (another
/// folder, or the server lacks UIDPLUS). A changed UIDVALIDITY is
/// [`AppError::StaleFolder`] (nothing is changed) and a refused EXPUNGE is an
/// error: the draft would stay marked \Deleted, which must not look like success.
async fn delete_in<S: Stream>(
    session: &mut Session<S>,
    caps: &Capabilities,
    folder: &str,
    draft: &DraftRef,
) -> AppResult<bool> {
    if draft.uid == 0 || !same_mailbox(&draft.folder, folder) {
        return Ok(false);
    }
    match imap::remove_exact(session, caps, &draft.folder_ref(), &[draft.uid]).await {
        Ok(()) => Ok(true),
        Err(MoveError::Failed(AppError::Unsupported(Capability::Uidplus))) => Ok(false),
        Err(e) => Err(e.into()),
    }
}

/// Deletes one draft of the already resolved Drafts folder. Refuses (error)
/// one that belongs to another account or whose folder generation changed
/// ([`AppError::StaleFolder`]), and returns false when it was kept for safety
/// (no UIDPLUS, or another folder).
pub async fn delete_draft_in<S: Stream>(
    session: &mut Session<S>,
    caps: &Capabilities,
    folder: &str,
    account_id: &str,
    draft: &DraftRef,
) -> AppResult<bool> {
    if draft.account_id != account_id {
        return Err(AppError::rejected(
            invalid::DRAFT_FOREIGN_ACCOUNT,
            "That draft belongs to another account; it was kept.",
        ));
    }
    delete_in(session, caps, folder, draft).await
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
) -> AppResult<DraftDetail> {
    if !same_mailbox(&draft.folder, folder) {
        return Err(AppError::rejected(
            invalid::DRAFT_NOT_IN_FOLDER,
            "That message is not in this account's Drafts folder",
        ));
    }
    // Bound to the folder generation and size-capped like every read of a message.
    let raw = imap::fetch_raw(session, draft, true).await?;
    parse_draft(&raw, draft.clone(), allow_remote_images)
}

/// Reads a raw draft back into composer fields. Remote images stay blocked,
/// as in the reader, unless approved. A draft is the user's own message, never
/// authenticated by a receiving server, so no trusted sender applies to it.
pub fn parse_draft(
    raw: &[u8],
    draft: DraftRef,
    allow_remote_images: bool,
) -> AppResult<DraftDetail> {
    let message = imap::parse_draft_message(raw, &draft, allow_remote_images)?;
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
    use crate::test_support::fake_imap::{Action, Script as ImapScript};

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
        /// Close the connection without answering a command with this prefix.
        hang_up_on: &'static str,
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
                hang_up_on: "",
                before_done: "",
            }
        }
        fn into_imap(self) -> ImapScript {
            ImapScript::new()
                .caps(self.caps)
                .list(self.list)
                .validity(self.validity)
                .drop_on(self.hang_up_on)
                .on_command_async(move |tag, command, conn| {
                    let tag = tag.to_owned();
                    let command = command.to_owned();
                    Box::pin(async move {
                        let refused = !self.fail.is_empty() && command.starts_with(self.fail);
                        if command.starts_with("APPEND ") {
                            let size: usize = command
                                .rsplit_once('{')
                                .unwrap()
                                .1
                                .trim_end_matches('}')
                                .parse()
                                .unwrap();
                            if self.bye_before_continue {
                                conn.write(b"* BYE server going down\r\n").await;
                                return Action::Drop;
                            }
                            if self.refuse_before_continue {
                                return Action::Reply(format!("{tag} NO [OVERQUOTA] no room\r\n"));
                            }
                            conn.write(format!("{}+ go\r\n", self.before_continue).as_bytes())
                                .await;
                            let mut literal = vec![0; size + 2];
                            conn.read_exact(&mut literal).await.unwrap();
                            conn.commands.push(if literal.ends_with(b"\r\n") {
                                format!("literal {size}")
                            } else {
                                "literal BAD".into()
                            });
                            conn.write(self.before_done.as_bytes()).await;
                            if refused {
                                Action::Reply(format!("{tag} NO [OVERQUOTA] full\r\n"))
                            } else if self.appenduid {
                                Action::Reply(format!("{tag} OK [APPENDUID 1 99] done\r\n"))
                            } else {
                                Action::Reply(format!("{tag} OK done\r\n"))
                            }
                        } else if command.starts_with("UID SEARCH ") {
                            Action::Reply(format!(
                                "{}{tag} {} search\r\n",
                                self.search, self.search_status
                            ))
                        } else if refused {
                            Action::Reply(format!("{tag} NO refused\r\n"))
                        } else {
                            Action::Default
                        }
                    })
                })
        }
    }

    /// Scripted server: records every command and, for APPEND, the literal.
    async fn transcript<T, F, Fut>(script: Script, run: F) -> (T, Vec<String>)
    where
        F: FnOnce(Session<tokio::io::DuplexStream>) -> Fut,
        Fut: std::future::Future<Output = (T, Session<tokio::io::DuplexStream>)>,
    {
        script.into_imap().run(run).await
    }

    /// [`transcript`] for a session opened the way the app opens one: `run` also
    /// gets the capabilities, read once after LOGIN.
    async fn transcript_connected<T, F, Fut>(script: Script, run: F) -> (T, Vec<String>)
    where
        F: FnOnce(Session<tokio::io::DuplexStream>, Capabilities) -> Fut,
        Fut: std::future::Future<Output = (T, Session<tokio::io::DuplexStream>)>,
    {
        script.into_imap().run_connected(run).await
    }

    /// Mirrors `state::run_on_session` over scripted `fake_imap` sessions so
    /// phased draft replacement can be tested end-to-end without Tauri `State`.
    struct ScriptedRunner {
        slot: tokio::sync::Mutex<Option<(Session<tokio::io::DuplexStream>, Capabilities)>>,
        scripts: tokio::sync::Mutex<std::collections::VecDeque<Script>>,
        handles: tokio::sync::Mutex<Vec<tokio::task::JoinHandle<Vec<String>>>>,
    }

    impl ScriptedRunner {
        fn new(scripts: impl IntoIterator<Item = Script>) -> Self {
            Self {
                slot: tokio::sync::Mutex::new(None),
                scripts: tokio::sync::Mutex::new(scripts.into_iter().collect()),
                handles: tokio::sync::Mutex::new(Vec::new()),
            }
        }

        async fn run<T, F>(&self, mut op: F, allow_retry: bool) -> AppResult<T>
        where
            F: for<'s> FnMut(
                    &'s mut Session<tokio::io::DuplexStream>,
                    &'s Capabilities,
                ) -> SessionFuture<'s, T>
                + Send,
        {
            let mut slot = self.slot.lock().await;
            let mut retried = false;
            loop {
                let conn = match slot.as_mut() {
                    Some(conn) => conn,
                    None => {
                        let script = self
                            .scripts
                            .lock()
                            .await
                            .pop_front()
                            .expect("unexpected extra session");
                        let (mut session, handle) = script.into_imap().spawn().await;
                        self.handles.lock().await.push(handle);
                        let caps = crate::imap::read_capabilities(&mut session).await.unwrap();
                        slot.insert((session, caps))
                    }
                };
                match op(&mut conn.0, &conn.1).await {
                    Ok(value) => return Ok(value),
                    Err(err) if crate::state::is_connection_error(&err) => {
                        *slot = None;
                        if retried || !allow_retry {
                            return Err(err);
                        }
                        retried = true;
                    }
                    Err(err) => return Err(err),
                }
            }
        }

        async fn finish(self) -> Vec<Vec<String>> {
            drop(self.slot.into_inner());
            let mut transcripts = Vec::new();
            for handle in self.handles.into_inner() {
                let mut commands = handle.await.unwrap();
                assert!(
                    commands.first().is_some_and(|c| c.starts_with("LOGIN ")),
                    "expected LOGIN first, got {commands:?}"
                );
                commands.remove(0);
                transcripts.push(commands);
            }
            transcripts
        }
    }

    impl DraftSession for ScriptedRunner {
        type Stream = tokio::io::DuplexStream;

        async fn run_once<T, F>(&self, op: F) -> AppResult<T>
        where
            F: for<'s> FnMut(
                    &'s mut Session<Self::Stream>,
                    &'s Capabilities,
                ) -> SessionFuture<'s, T>
                + Send,
        {
            self.run(op, false).await
        }

        async fn run_retry<T, F>(&self, op: F) -> AppResult<T>
        where
            F: for<'s> FnMut(
                    &'s mut Session<Self::Stream>,
                    &'s Capabilities,
                ) -> SessionFuture<'s, T>
                + Send,
        {
            self.run(op, true).await
        }
    }

    const LIST: &str = "* LIST (\\HasNoChildren) \"/\" \"INBOX\"\r\n* LIST (\\Drafts \\HasNoChildren) \"/\" \"Entw\u{fc}rfe\"\r\n";
    const LIST_NAME_ONLY: &str =
        "* LIST (\\HasNoChildren) \"/\" \"INBOX\"\r\n* LIST (\\HasNoChildren) \"/\" \"Drafts\"\r\n";
    const LIST_NO_DRAFTS: &str = "* LIST (\\HasNoChildren) \"/\" \"INBOX\"\r\n";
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
    /// What the commands do: resolve the Drafts folder with the account's
    /// mapping (none here), then act on it.
    async fn save_draft<S: Stream>(
        session: &mut Session<S>,
        caps: &Capabilities,
        account_id: &str,
        raw: &[u8],
        message_id: &str,
        previous: Option<&DraftRef>,
    ) -> AppResult<DraftSaved> {
        let folder = drafts_folder_for(session, caps, &Default::default()).await?;
        save_draft_in(
            session, caps, &folder, account_id, raw, message_id, previous,
        )
        .await
    }
    async fn delete_draft<S: Stream>(
        session: &mut Session<S>,
        caps: &Capabilities,
        account_id: &str,
        draft: &DraftRef,
    ) -> AppResult<bool> {
        let folder = drafts_folder_for(session, caps, &Default::default()).await?;
        delete_draft_in(session, caps, &folder, account_id, draft).await
    }
    fn has_mutation(commands: &[String]) -> bool {
        commands
            .iter()
            .any(|c| c.contains("STORE") || c.contains("EXPUNGE"))
    }

    #[tokio::test]
    async fn explicit_drafts_mapping_cannot_override_manual_trash_on_the_same_path() {
        let (result, _) =
            transcript_connected(Script::new("SPECIAL-USE"), |mut s, caps| async move {
                let mut mapping = crate::model::SpecialFolders::default();
                assert!(mapping.set(crate::model::SpecialRole::Trash, Some("Entwürfe".into())));
                assert!(mapping.set(crate::model::SpecialRole::Drafts, Some("Entwürfe".into())));
                (drafts_folder_for(&mut s, &caps, &mapping).await, s)
            })
            .await;
        assert!(matches!(
            result,
            Err(AppError::SpecialFolderMissing(SpecialRole::Drafts))
        ));
    }

    #[tokio::test]
    async fn drafts_cannot_be_saved_in_the_manually_mapped_trash() {
        let (result, _) =
            transcript_connected(Script::new("SPECIAL-USE"), |mut s, caps| async move {
                let mut mapping = crate::model::SpecialFolders::default();
                assert!(mapping.set(crate::model::SpecialRole::Trash, Some("Entwürfe".into())));
                (drafts_folder_for(&mut s, &caps, &mapping).await, s)
            })
            .await;
        assert!(matches!(
            result,
            Err(AppError::SpecialFolderMissing(SpecialRole::Drafts))
        ));
    }

    #[tokio::test]
    async fn folder_resolves_from_special_use_then_from_its_name() {
        let (result, commands) =
            transcript_connected(Script::new("SPECIAL-USE"), |mut s, caps| async move {
                (
                    drafts_folder_for(&mut s, &caps, &Default::default()).await,
                    s,
                )
            })
            .await;
        assert_eq!(result.unwrap(), "Entw\u{fc}rfe");
        assert_eq!(commands, ["CAPABILITY", "LIST \"\" * RETURN (SPECIAL-USE)"]);
        // No \Drafts attribute: the name table still finds "Drafts".
        let (result, _) = transcript_connected(
            Script {
                list: LIST_NAME_ONLY,
                ..Script::new("SPECIAL-USE")
            },
            |mut s, caps| async move {
                (
                    drafts_folder_for(&mut s, &caps, &Default::default()).await,
                    s,
                )
            },
        )
        .await;
        assert_eq!(result.unwrap(), "Drafts");
    }

    #[tokio::test]
    async fn appenduid_identifies_the_new_draft_without_searching() {
        let (result, commands) = transcript_connected(
            Script::new("SPECIAL-USE UIDPLUS"),
            |mut s, caps| async move {
                (
                    save_draft(
                        &mut s,
                        &caps,
                        "a",
                        BODY,
                        "abc@mindy",
                        saved("a", 7).as_ref(),
                    )
                    .await,
                    s,
                )
            },
        )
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
        let (result, commands) = transcript_connected(script, |mut s, caps| async move {
            (
                save_draft(&mut s, &caps, "a", BODY, "abc@mindy", None).await,
                s,
            )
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
            let (result, commands) = transcript_connected(script, |mut s, caps| async move {
                (
                    save_draft(
                        &mut s,
                        &caps,
                        "a",
                        BODY,
                        "abc@mindy",
                        saved("a", 7).as_ref(),
                    )
                    .await,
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
        let (result, commands) =
            transcript_connected(Script::new("SPECIAL-USE"), |mut s, caps| async move {
                (
                    save_draft(
                        &mut s,
                        &caps,
                        "a",
                        BODY,
                        "abc@mindy",
                        saved("a", 7).as_ref(),
                    )
                    .await,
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
        let (result, commands) = transcript_connected(
            Script {
                fail: "APPEND",
                ..Script::new("SPECIAL-USE UIDPLUS")
            },
            |mut s, caps| async move {
                (
                    save_draft(
                        &mut s,
                        &caps,
                        "a",
                        BODY,
                        "abc@mindy",
                        saved("a", 7).as_ref(),
                    )
                    .await,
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
        let (result, commands) = transcript_connected(
            Script {
                list: LIST_NO_DRAFTS,
                ..Script::new("SPECIAL-USE UIDPLUS")
            },
            |mut s, caps| async move {
                (
                    save_draft(&mut s, &caps, "a", b"x", "abc@mindy", None).await,
                    s,
                )
            },
        )
        .await;
        assert!(matches!(
            result,
            Err(AppError::SpecialFolderMissing(SpecialRole::Drafts))
        ));
        assert_eq!(commands, ["CAPABILITY", "LIST \"\" * RETURN (SPECIAL-USE)"]);
    }

    #[tokio::test]
    async fn first_save_has_no_previous_to_remove() {
        let (result, commands) = transcript_connected(
            Script::new("SPECIAL-USE UIDPLUS"),
            |mut s, caps| async move {
                (
                    save_draft(&mut s, &caps, "a", b"x", "abc@mindy", None).await,
                    s,
                )
            },
        )
        .await;
        assert!(!result.unwrap().previous_removed);
        assert!(!has_mutation(&commands));
    }

    #[tokio::test]
    async fn a_connection_lost_while_removing_the_previous_draft_is_a_network_error() {
        let (result, _) = transcript_connected(
            Script {
                hang_up_on: "UID STORE",
                ..Script::new("SPECIAL-USE UIDPLUS")
            },
            |mut s, caps| async move {
                (
                    save_draft(
                        &mut s,
                        &caps,
                        "a",
                        b"x",
                        "abc@mindy",
                        saved("a", 7).as_ref(),
                    )
                    .await,
                    s,
                )
            },
        )
        .await;
        let err = result.unwrap_err();
        assert!(matches!(err, AppError::Network(_)), "{err:?}");
        assert!(crate::state::is_connection_error(&err));
    }

    #[tokio::test]
    async fn failed_store_never_expunges_and_does_not_fail_the_save() {
        let (result, commands) = transcript_connected(
            Script {
                fail: "UID STORE",
                ..Script::new("SPECIAL-USE UIDPLUS")
            },
            |mut s, caps| async move {
                (
                    save_draft(
                        &mut s,
                        &caps,
                        "a",
                        b"x",
                        "abc@mindy",
                        saved("a", 7).as_ref(),
                    )
                    .await,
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
        let (result, commands) = transcript_connected(
            Script::new("SPECIAL-USE UIDPLUS"),
            |mut s, caps| async move {
                (
                    save_draft(
                        &mut s,
                        &caps,
                        "b",
                        BODY,
                        "abc@mindy",
                        saved("a", 7).as_ref(),
                    )
                    .await,
                    s,
                )
            },
        )
        .await;
        let r = result.unwrap();
        assert_eq!(
            (r.draft.map(|d| (d.account_id, d.uid)), r.previous_removed),
            (Some(("b".to_string(), 99)), false)
        );
        assert!(!has_mutation(&commands), "{commands:?}");
        // The folder was recreated: UIDVALIDITY differs, so UID 7 is a different message.
        let (result, commands) = transcript_connected(
            Script {
                validity: 2,
                ..Script::new("SPECIAL-USE UIDPLUS")
            },
            |mut s, caps| async move {
                (
                    save_draft(
                        &mut s,
                        &caps,
                        "a",
                        BODY,
                        "abc@mindy",
                        saved("a", 7).as_ref(),
                    )
                    .await,
                    s,
                )
            },
        )
        .await;
        assert!(!result.unwrap().previous_removed);
        assert!(!has_mutation(&commands), "{commands:?}");
    }

    /// The EXPUNGE is refused after the STORE worked: that is an error the caller
    /// sees, never a success that leaves the draft hidden but present.
    #[tokio::test]
    async fn a_refused_expunge_is_an_error_not_a_silent_success() {
        let (result, commands) = transcript_connected(
            Script {
                fail: "UID EXPUNGE",
                ..Script::new("SPECIAL-USE UIDPLUS")
            },
            |mut s, caps| async move { (delete_draft(&mut s, &caps, "a", &old("a", 7)).await, s) },
        )
        .await;
        assert!(matches!(result, Err(AppError::Imap(_))), "{result:?}");
        assert!(
            commands.iter().any(|c| c == "UID EXPUNGE 7"),
            "{commands:?}"
        );
    }

    #[tokio::test]
    async fn delete_checks_account_folder_and_validity_before_touching_anything() {
        let script = Script::new("SPECIAL-USE UIDPLUS");
        let (result, commands) = transcript_connected(script.clone(), |mut s, caps| async move {
            (delete_draft(&mut s, &caps, "a", &old("a", 7)).await, s)
        })
        .await;
        assert!(result.unwrap());
        assert_eq!(
            &commands[2..],
            [
                "SELECT \"Entw\u{fc}rfe\"",
                "UID STORE 7 +FLAGS.SILENT (\\Deleted)",
                "UID EXPUNGE 7"
            ]
        );
        // Same UID number, other account: refused before any command but the
        // CAPABILITY of the connection itself.
        let (result, commands) = transcript_connected(script.clone(), |mut s, caps| async move {
            (
                delete_draft_in(&mut s, &caps, "Entw\u{fc}rfe", "b", &old("a", 7)).await,
                s,
            )
        })
        .await;
        assert!(result.is_err());
        assert_eq!(commands, ["CAPABILITY"], "{commands:?}");
        // A folder that is not this account's Drafts.
        let other = DraftRef {
            folder: "INBOX".into(),
            ..old("a", 7)
        };
        let (result, commands) = transcript_connected(script.clone(), |mut s, caps| async move {
            (delete_draft(&mut s, &caps, "a", &other).await, s)
        })
        .await;
        assert!(!result.unwrap());
        assert!(
            !has_mutation(&commands) && !commands.iter().any(|c| c.starts_with("SELECT")),
            "{commands:?}"
        );
        // UIDVALIDITY changed: a typed refusal, nothing flagged or expunged.
        let (result, commands) = transcript_connected(
            Script {
                validity: 9,
                ..script
            },
            |mut s, caps| async move { (delete_draft(&mut s, &caps, "a", &old("a", 7)).await, s) },
        )
        .await;
        assert_eq!(
            result.unwrap_err().kind(),
            crate::error::ErrorKind::StaleFolder
        );
        assert!(!has_mutation(&commands), "{commands:?}");
        // Without UIDPLUS nothing is flagged or expunged.
        let (result, commands) =
            transcript_connected(Script::new("SPECIAL-USE"), |mut s, caps| async move {
                (delete_draft(&mut s, &caps, "a", &old("a", 7)).await, s)
            })
            .await;
        assert!(!result.unwrap());
        assert!(!has_mutation(&commands));
    }

    const RAW: &[u8] = b"X-Mindy-Identity: alias-1\r\nFrom: a@example.com\r\nTo: Bob <bob@example.com>\r\nCc: c@example.com\r\nBcc: hidden@example.com\r\nSubject: Plan\r\nIn-Reply-To: <orig@example.com>\r\nReferences: <r1@example.com> <orig@example.com>\r\nContent-Type: text/html; charset=utf-8\r\n\r\n<p>Hello <b>there</b></p><img src=\"https://img.example/x.png\">\r\n";

    #[test]
    fn parses_draft_fields_bcc_and_identity() {
        let d = parse_draft(RAW, old("a", 5), true).unwrap();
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
    fn resumed_drafts_block_remote_images_until_approved() {
        use crate::model::RemoteImages;
        let blocked = parse_draft(RAW, old("a", 5), false).unwrap();
        assert_eq!(blocked.message.remote_images, RemoteImages::Blocked);
        assert!(
            !blocked.message.html.contains("img.example"),
            "{}",
            blocked.message.html
        );
        let tracker = b"From: a@example.com\r\nSubject: t\r\nContent-Type: text/html; charset=utf-8\r\n\r\n<p>x</p><img src=\"https://track.example/p.gif\" width=1 height=1>\r\n";
        let d = parse_draft(tracker, old("a", 5), false).unwrap();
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
            authserv_id: None,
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
            source: None,
        };
        let raw = crate::smtp::build_draft(&account, &out, &[], None).unwrap();
        let d = parse_draft(&raw, old("a1", 1), true).unwrap();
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
        let d = parse_draft(&raw, old("a1", 1), true).unwrap();
        assert_eq!(d.bcc[0].email, "hidden@example.com");
        assert_eq!(d.identity_id.as_deref(), Some("alias-1"));
        assert!(d.message.html.contains("Draft text"));

        out.html = Some(
            r#"<p>Body</p><div data-mindy-signature="sig-1"><table><tr><td>Ana</td></tr></table></div>"#
                .into(),
        );
        let draft_raw = crate::smtp::build_draft(&account, &out, &[], Some(&identity)).unwrap();
        let reopened = parse_draft(&draft_raw, old("a1", 2), false).unwrap();
        assert!(
            reopened
                .message
                .html
                .contains(r#"data-mindy-signature="sig-1""#),
            "{}",
            reopened.message.html
        );
        let incoming = imap::parse_message(&draft_raw, &old("a1", 2), false, &[], false).unwrap();
        assert!(
            !incoming.html.contains("data-mindy-signature"),
            "{}",
            incoming.html
        );
    }

    fn append_count(sessions: &[Vec<String>]) -> usize {
        sessions
            .iter()
            .flat_map(|s| s.iter())
            .filter(|c| c.starts_with("APPEND "))
            .count()
    }

    #[tokio::test]
    async fn drop_during_previous_delete_retries_on_fresh_session_without_reappending() {
        let runner = ScriptedRunner::new([
            Script {
                hang_up_on: "UID STORE",
                ..Script::new("SPECIAL-USE UIDPLUS")
            },
            Script::new("SPECIAL-USE UIDPLUS"),
        ]);
        let mapping = crate::model::SpecialFolders::default();
        let previous = old("a", 7);
        let result = replace_draft(
            &runner,
            ReplaceDraft {
                account_id: "a",
                mapping: &mapping,
                raw: BODY,
                message_id: "abc@mindy",
                previous: Some(&previous),
            },
        )
        .await
        .unwrap();
        let sessions = runner.finish().await;
        assert_eq!(result.draft, saved("a", 99));
        assert!(result.previous_removed);
        assert_eq!(sessions.len(), 2, "{sessions:?}");
        assert_eq!(append_count(&sessions), 1, "{sessions:?}");
        assert!(
            sessions[1].iter().any(|c| c == "UID EXPUNGE 7"),
            "{sessions:?}"
        );
    }

    #[tokio::test]
    async fn repeated_drop_during_previous_delete_still_returns_new_draft_without_reappending() {
        let runner = ScriptedRunner::new([
            Script {
                hang_up_on: "UID STORE",
                ..Script::new("SPECIAL-USE UIDPLUS")
            },
            Script {
                hang_up_on: "UID STORE",
                ..Script::new("SPECIAL-USE UIDPLUS")
            },
        ]);
        let mapping = crate::model::SpecialFolders::default();
        let previous = old("a", 7);
        let result = replace_draft(
            &runner,
            ReplaceDraft {
                account_id: "a",
                mapping: &mapping,
                raw: BODY,
                message_id: "abc@mindy",
                previous: Some(&previous),
            },
        )
        .await
        .unwrap();
        let sessions = runner.finish().await;
        assert_eq!(result.draft, saved("a", 99));
        assert!(!result.previous_removed);
        assert_eq!(sessions.len(), 2, "{sessions:?}");
        assert_eq!(append_count(&sessions), 1, "{sessions:?}");
    }

    #[tokio::test]
    async fn drop_during_find_without_appenduid_retries_and_removes_previous() {
        let runner = ScriptedRunner::new([
            Script {
                appenduid: false,
                hang_up_on: "UID SEARCH",
                ..Script::new("SPECIAL-USE UIDPLUS")
            },
            Script {
                appenduid: false,
                ..Script::new("SPECIAL-USE UIDPLUS")
            },
        ]);
        let mapping = crate::model::SpecialFolders::default();
        let previous = old("a", 7);
        let result = replace_draft(
            &runner,
            ReplaceDraft {
                account_id: "a",
                mapping: &mapping,
                raw: BODY,
                message_id: "abc@mindy",
                previous: Some(&previous),
            },
        )
        .await
        .unwrap();
        let sessions = runner.finish().await;
        assert_eq!(result.draft, saved("a", 42));
        assert!(result.previous_removed);
        assert_eq!(sessions.len(), 2, "{sessions:?}");
        assert_eq!(append_count(&sessions), 1, "{sessions:?}");
        assert!(
            sessions[1].iter().any(|c| c == "UID EXPUNGE 7"),
            "{sessions:?}"
        );
    }

    #[tokio::test]
    async fn drop_during_append_fails_without_replaying_or_touching_previous() {
        let runner = ScriptedRunner::new([Script {
            hang_up_on: "APPEND",
            ..Script::new("SPECIAL-USE UIDPLUS")
        }]);
        let mapping = crate::model::SpecialFolders::default();
        let previous = old("a", 7);
        let result = replace_draft(
            &runner,
            ReplaceDraft {
                account_id: "a",
                mapping: &mapping,
                raw: BODY,
                message_id: "abc@mindy",
                previous: Some(&previous),
            },
        )
        .await;
        let sessions = runner.finish().await;
        assert!(matches!(result, Err(AppError::Network(_))), "{result:?}");
        assert_eq!(sessions.len(), 1, "{sessions:?}");
        assert_eq!(append_count(&sessions), 1, "{sessions:?}");
        assert!(!has_mutation(&sessions[0]), "{sessions:?}");
    }
}
