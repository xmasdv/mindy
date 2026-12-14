//! UIDPLUS (RFC 4315) response codes that async-imap drops. `APPENDUID` is
//! read by hand for APPEND (drafts and cross-account moves). `COPYUID` is read
//! for `UID COPY` and `UID MOVE`; the existing move and copy callers do not use
//! it yet (#218 undo will).

use async_imap::Session;
use async_imap::imap_proto::{Response, ResponseCode, Status, rfc4315::UidSetMember};

use super::{Stream, quote};
use crate::error::{AppError, AppResult, NetCause};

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
            .ok_or_else(AppError::closed)?;
        match response.parsed() {
            Response::Continue(_) => break,
            Response::Done {
                tag,
                status,
                outcome,
            } if tag == &request => {
                if *status == Status::Ok {
                    return Err(AppError::network(
                        NetCause::Other,
                        "server completed APPEND without asking for the message",
                    ));
                }
                // NO/BAD: nothing was sent, the connection is still in sync.
                let why = outcome.information.as_deref().unwrap_or("refused");
                return Err(AppError::Imap(format!("{refusal}: {why}")));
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
    let stream = session.get_mut();
    stream.write_all(raw).await?;
    stream.write_all(b"\r\n").await?;
    stream.flush().await?;
    loop {
        let response = session
            .read_response()
            .await?
            .ok_or_else(AppError::closed)?;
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
}

/// Most UIDs a COPYUID set may expand to. A larger answer is refused, never truncated.
pub const MAX_EXPANDED_UIDS: usize = 10_000;

/// The destination UIDs the server reported for a COPY or MOVE.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CopyUid {
    /// UIDVALIDITY of the destination folder.
    pub uid_validity: u32,
    /// (source UID, destination UID), in the order the server listed them.
    pub pairs: Vec<(u32, u32)>,
}

/// `UID COPY` that also returns the `COPYUID` mapping. `Ok(None)` when the
/// server sent none (no UIDPLUS) or the two sets differ in size.
pub async fn uid_copy_tracked<S: Stream>(
    session: &mut Session<S>,
    set: &str,
    target: &str,
) -> AppResult<Option<CopyUid>> {
    copy_tracked(session, format!("UID COPY {set} {}", quote(target))).await
}

/// `UID MOVE` that also returns the `COPYUID` mapping. The server sends it as
/// an untagged OK before the `EXPUNGE` lines, so the exchange is read to its
/// tagged completion instead of stopping at the first untagged answer.
pub async fn uid_move_tracked<S: Stream>(
    session: &mut Session<S>,
    set: &str,
    target: &str,
) -> AppResult<Option<CopyUid>> {
    copy_tracked(session, format!("UID MOVE {set} {}", quote(target))).await
}

/// Sends one command and reads it to its tagged completion, keeping the
/// `COPYUID` code seen last (untagged or tagged). A refusal is an error.
async fn copy_tracked<S: Stream>(
    session: &mut Session<S>,
    command: String,
) -> AppResult<Option<CopyUid>> {
    let request = session.run_command(command).await?;
    let mut copied = None;
    loop {
        let response = session
            .read_response()
            .await?
            .ok_or_else(AppError::closed)?;
        match response.parsed() {
            Response::Data {
                status: Status::Ok,
                outcome,
            } => {
                if let Some(ResponseCode::CopyUid(validity, source, destination)) = &outcome.code {
                    copied = copy_uid(*validity, source, destination)?;
                }
            }
            Response::Done {
                tag,
                status,
                outcome,
            } if tag == &request => {
                if *status != Status::Ok {
                    let why = outcome.information.as_deref().unwrap_or("refused");
                    return Err(AppError::Imap(format!("server refused the copy: {why}")));
                }
                if let Some(ResponseCode::CopyUid(validity, source, destination)) = &outcome.code {
                    copied = copy_uid(*validity, source, destination)?;
                }
                return Ok(copied);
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
}

/// Pairs the source and destination UIDs by position. Unequal sizes give
/// `None`: no reliable mapping, so nothing is guessed.
fn copy_uid(
    uid_validity: u32,
    source: &[UidSetMember],
    destination: &[UidSetMember],
) -> AppResult<Option<CopyUid>> {
    let source = expand(source)?;
    let destination = expand(destination)?;
    if source.len() != destination.len() {
        return Ok(None);
    }
    Ok(Some(CopyUid {
        uid_validity,
        pairs: source.into_iter().zip(destination).collect(),
    }))
}

/// The UIDs of a set, in order. Refused before allocating past
/// [`MAX_EXPANDED_UIDS`].
fn expand(set: &[UidSetMember]) -> AppResult<Vec<u32>> {
    let mut uids: Vec<u32> = Vec::new();
    for member in set {
        let range = match member {
            UidSetMember::Uid(uid) => *uid..=*uid,
            UidSetMember::UidRange(range) => range.clone(),
        };
        if range.is_empty() {
            continue;
        }
        let count = u64::from(range.end() - range.start()) + 1;
        if uids.len() as u64 + count > MAX_EXPANDED_UIDS as u64 {
            return Err(AppError::Imap(format!(
                "COPYUID names more than {MAX_EXPANDED_UIDS} UIDs"
            )));
        }
        uids.extend(range);
    }
    Ok(uids)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::fake_imap::{Action, Script as ImapScript};

    /// Runs `UID COPY 1:3 "Dest"` (or `UID MOVE`) against a server that answers
    /// with `reply`, where `{tag}` stands for the request tag. Returns the
    /// result and the commands the server received.
    async fn tracked(
        is_move: bool,
        reply: &'static str,
    ) -> (AppResult<Option<CopyUid>>, Vec<String>) {
        ImapScript::new()
            .on_command(move |tag, command| {
                if command.starts_with("UID COPY ") || command.starts_with("UID MOVE ") {
                    Action::Reply(reply.replace("{tag}", tag))
                } else {
                    Action::Default
                }
            })
            .run(|mut session| async move {
                let result = if is_move {
                    uid_move_tracked(&mut session, "1:3", "Dest").await
                } else {
                    uid_copy_tracked(&mut session, "1:3", "Dest").await
                };
                (result, session)
            })
            .await
    }

    #[tokio::test]
    async fn copyuid_pairs_follow_response_order() {
        let (result, _) = tracked(false, "{tag} OK [COPYUID 7 3,1 20,21] copied\r\n").await;
        assert_eq!(
            result.unwrap(),
            Some(CopyUid {
                uid_validity: 7,
                pairs: vec![(3, 20), (1, 21)],
            })
        );
    }

    #[tokio::test]
    async fn copyuid_ranges_expand_with_gaps() {
        let (result, _) = tracked(false, "{tag} OK [COPYUID 7 2,4:5 20:22] copied\r\n").await;
        assert_eq!(
            result.unwrap(),
            Some(CopyUid {
                uid_validity: 7,
                pairs: vec![(2, 20), (4, 21), (5, 22)],
            })
        );
    }

    #[tokio::test]
    async fn copy_without_copyuid_returns_none() {
        let (result, commands) = tracked(false, "{tag} OK copied\r\n").await;
        assert_eq!(result.unwrap(), None);
        assert_eq!(commands, [r#"UID COPY 1:3 "Dest""#]);
    }

    #[tokio::test]
    async fn copyuid_over_cap_is_refused() {
        let (result, _) = tracked(false, "{tag} OK [COPYUID 1 1:20000 1:20000] copied\r\n").await;
        assert!(matches!(result, Err(AppError::Imap(_))));
        // Exactly the cap is still accepted.
        let (result, _) = tracked(false, "{tag} OK [COPYUID 1 1:10000 1:10000] copied\r\n").await;
        assert_eq!(result.unwrap().unwrap().pairs.len(), MAX_EXPANDED_UIDS);
    }

    #[tokio::test]
    async fn mismatched_counts_return_none() {
        let (result, _) = tracked(false, "{tag} OK [COPYUID 1 1:3 10:11] copied\r\n").await;
        assert_eq!(result.unwrap(), None);
    }

    #[tokio::test]
    async fn move_reads_copyuid_before_expunge_lines() {
        let (result, commands) = tracked(
            true,
            "* OK [COPYUID 9 5 77] moved\r\n* 3 EXPUNGE\r\n{tag} OK done\r\n",
        )
        .await;
        assert_eq!(
            result.unwrap(),
            Some(CopyUid {
                uid_validity: 9,
                pairs: vec![(5, 77)],
            })
        );
        assert_eq!(commands, [r#"UID MOVE 1:3 "Dest""#]);
    }

    #[tokio::test]
    async fn uid_copy_refused_is_error() {
        let (result, _) = tracked(false, "{tag} NO [CANNOT] nope\r\n").await;
        assert!(matches!(result, Err(AppError::Imap(_))));
    }

    #[tokio::test]
    async fn move_tagged_copyuid_is_read() {
        let (result, _) = tracked(true, "* 3 EXPUNGE\r\n{tag} OK [COPYUID 9 5 77] done\r\n").await;
        assert_eq!(
            result.unwrap(),
            Some(CopyUid {
                uid_validity: 9,
                pairs: vec![(5, 77)],
            })
        );
    }
}
