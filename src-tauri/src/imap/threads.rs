//! Server-assisted threading primitives for #211:
//! - RFC 5256 `* THREAD` response parser (pure; `imap-proto` 0.17 does not yet
//!   parse `MailboxDatum::Thread`, so `UID THREAD` is not issued on an
//!   `async_imap::Session` until upstream adds support — callers use
//!   `X-GM-THRID` on Gmail and `MDYC3` header grouping everywhere else).
//! - Gmail `X-GM-THRID` fetch (`caps.gmail_ext`).
//! - RFC 5256 `UID SORT (REVERSE DATE)` member ordering (`caps.sort`).
//! - Bounded `Sent`-folder lookup by validated `Message-ID` / `References` /
//!   `In-Reply-To` headers.

use std::collections::HashSet;

use async_imap::Session;
use async_imap::imap_proto::{AttributeValue, MailboxDatum, Response, Status};

use super::capabilities::Capabilities;
use super::folders::by_role;
use super::{Stream, quote, uid_ranges};
use crate::error::{AppError, AppResult};
use crate::model::{Folder, SpecialRole};

/// Most message-ids included in a single Sent-folder lookup.
pub const MAX_SENT_IDS: usize = 20;
/// Maximum accepted byte length of a Message-ID used in IMAP SEARCH criteria.
pub const MAX_ID_BYTES: usize = 255;
/// Maximum parenthesis nesting depth accepted by [`parse_thread`].
const MAX_THREAD_DEPTH: usize = 256;

/// Result of a Sent-folder thread lookup: folder path, UIDVALIDITY and matched UIDs (newest first).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SentThreadHits {
    pub folder: String,
    pub uid_validity: Option<u32>,
    pub uids: Vec<u32>,
}

/// Validates a Message-ID before it is ever interpolated into an IMAP `SEARCH`
/// command. Rejects empty values, overlong values, control characters (CR, LF,
/// NUL), whitespace, quotes, backslashes, parentheses and IMAP wildcards so
/// untrusted headers can never inject IMAP syntax.
pub fn validate_header_id(id: &str) -> AppResult<&str> {
    if id.is_empty() || id.len() > MAX_ID_BYTES {
        return Err(AppError::Invalid("invalid message id".into()));
    }
    let ok = id.bytes().all(|b| {
        b.is_ascii_graphic() && !matches!(b, b'"' | b'\\' | b'(' | b')' | b'{' | b'}' | b'*' | b'%')
    });
    if !ok {
        return Err(AppError::Invalid("invalid message id".into()));
    }
    Ok(id)
}

/// Parses an RFC 5256 `* THREAD ...` untagged response line into one flat UID
/// list per top-level thread tree (traversal order, root first). Any malformed
/// syntax, zero UID, empty group, or excessive nesting returns `Err(AppError::Imap)`
/// so callers fall back cleanly to header-based grouping rather than trusting
/// partial trees.
pub fn parse_thread(raw: &[u8]) -> AppResult<Vec<Vec<u32>>> {
    let text = std::str::from_utf8(raw)
        .map_err(|_| AppError::Imap("malformed THREAD response".into()))?
        .trim();
    let rest = text
        .strip_prefix('*')
        .map(str::trim_start)
        .and_then(|s| {
            let prefix = s.get(..6)?;
            if prefix.eq_ignore_ascii_case("THREAD") {
                Some(&s[6..])
            } else {
                None
            }
        })
        .ok_or_else(|| AppError::Imap("malformed THREAD response".into()))?;
    if !rest.is_empty() && !rest.starts_with([' ', '(']) {
        return Err(AppError::Imap("malformed THREAD response".into()));
    }
    let bytes = rest.trim().as_bytes();
    if bytes.is_empty() {
        return Ok(Vec::new());
    }

    let mut pos = 0;
    let mut trees = Vec::new();
    while pos < bytes.len() {
        while pos < bytes.len() && bytes[pos] == b' ' {
            pos += 1;
        }
        if pos >= bytes.len() {
            break;
        }
        if bytes[pos] != b'(' {
            return Err(AppError::Imap("malformed THREAD response".into()));
        }
        let mut uids = Vec::new();
        parse_thread_group(bytes, &mut pos, 0, &mut uids)?;
        if uids.is_empty() {
            return Err(AppError::Imap("empty THREAD group".into()));
        }
        trees.push(uids);
    }
    Ok(trees)
}

fn parse_thread_group(
    bytes: &[u8],
    pos: &mut usize,
    depth: usize,
    out: &mut Vec<u32>,
) -> AppResult<()> {
    if depth > MAX_THREAD_DEPTH {
        return Err(AppError::Imap("THREAD nesting too deep".into()));
    }
    if *pos >= bytes.len() || bytes[*pos] != b'(' {
        return Err(AppError::Imap("expected '(' in THREAD response".into()));
    }
    *pos += 1;
    let before = out.len();
    loop {
        while *pos < bytes.len() && bytes[*pos] == b' ' {
            *pos += 1;
        }
        if *pos >= bytes.len() {
            return Err(AppError::Imap("unclosed '(' in THREAD response".into()));
        }
        match bytes[*pos] {
            b')' => {
                *pos += 1;
                if out.len() == before {
                    return Err(AppError::Imap("empty group in THREAD response".into()));
                }
                return Ok(());
            }
            b'(' => parse_thread_group(bytes, pos, depth + 1, out)?,
            b'0'..=b'9' => {
                let start = *pos;
                while *pos < bytes.len() && bytes[*pos].is_ascii_digit() {
                    *pos += 1;
                }
                let uid: u32 = std::str::from_utf8(&bytes[start..*pos])
                    .ok()
                    .and_then(|s| s.parse().ok())
                    .filter(|&n| n > 0)
                    .ok_or_else(|| AppError::Imap("invalid UID in THREAD response".into()))?;
                out.push(uid);
                // Adjacent numbers must be separated by whitespace or delimiters.
                if *pos < bytes.len() && !matches!(bytes[*pos], b' ' | b'(' | b')') {
                    return Err(AppError::Imap("unexpected token in THREAD response".into()));
                }
            }
            _ => return Err(AppError::Imap("unexpected byte in THREAD response".into())),
        }
    }
}

/// Fetches `(uid, x_gm_thrid)` pairs for `uids` in the currently selected or
/// examined mailbox. Returns an empty list without talking to the server when
/// `X-GM-EXT-1` is not advertised or `uids` is empty.
pub async fn gmail_thread_ids<S: Stream>(
    session: &mut Session<S>,
    caps: &Capabilities,
    uids: &[u32],
) -> AppResult<Vec<(u32, u64)>> {
    if !caps.gmail_ext || uids.is_empty() {
        return Ok(Vec::new());
    }
    let ranges = uid_ranges(uids);
    let tag = session
        .run_command(format!("UID FETCH {ranges} (UID X-GM-THRID)"))
        .await?;
    let mut out = Vec::new();
    loop {
        let response = session
            .read_response()
            .await?
            .ok_or_else(AppError::closed)?;
        match response.parsed() {
            Response::Fetch(_, attrs) => {
                let mut uid = None;
                let mut thrid = None;
                for attr in attrs {
                    match attr {
                        AttributeValue::Uid(u) => uid = Some(*u),
                        AttributeValue::GmailThrId(t) => thrid = Some(*t),
                        _ => {}
                    }
                }
                if let (Some(u), Some(t)) = (uid, thrid) {
                    out.push((u, t));
                }
            }
            Response::Data {
                status: Status::Bye,
                ..
            } => return Err(AppError::closed()),
            Response::Done {
                tag: done,
                status,
                outcome,
            } if *done == tag => {
                return match status {
                    Status::Ok => Ok(out),
                    _ => Err(AppError::Imap(
                        outcome
                            .information
                            .as_deref()
                            .unwrap_or("X-GM-THRID fetch refused")
                            .to_owned(),
                    )),
                };
            }
            _ => {}
        }
    }
}

/// Orders `uids` newest-first using RFC 5256 `UID SORT (REVERSE DATE) UTF-8`
/// when the server advertises `SORT`. Returns `Ok(None)` without sending a
/// command when `SORT` is not advertised or `uids` is empty.
pub async fn sort_members<S: Stream>(
    session: &mut Session<S>,
    caps: &Capabilities,
    uids: &[u32],
) -> AppResult<Option<Vec<u32>>> {
    if !caps.sort || uids.is_empty() {
        return Ok(None);
    }
    let ranges = uid_ranges(uids);
    let tag = session
        .run_command(format!("UID SORT (REVERSE DATE) UTF-8 UID {ranges}"))
        .await?;
    let mut sorted = Vec::new();
    loop {
        let response = session
            .read_response()
            .await?
            .ok_or_else(AppError::closed)?;
        match response.parsed() {
            Response::MailboxData(MailboxDatum::Sort(ids)) => {
                sorted.extend_from_slice(ids);
            }
            Response::Data {
                status: Status::Bye,
                ..
            } => return Err(AppError::closed()),
            Response::Done {
                tag: done,
                status,
                outcome,
            } if *done == tag => {
                return match status {
                    Status::Ok => Ok(Some(sorted)),
                    _ => Err(AppError::Imap(
                        outcome
                            .information
                            .as_deref()
                            .unwrap_or("UID SORT refused")
                            .to_owned(),
                    )),
                };
            }
            _ => {}
        }
    }
}

/// Builds an RFC 3501 `OR`-chained header search expression over validated
/// message ids (matching `Message-ID`, `References`, and `In-Reply-To`).
fn sent_search_criteria(ids: &[&str]) -> Option<String> {
    let mut terms = Vec::with_capacity(ids.len() * 3);
    for id in ids {
        let quoted = quote(id);
        terms.push(format!("HEADER Message-ID {quoted}"));
        terms.push(format!("HEADER References {quoted}"));
        terms.push(format!("HEADER In-Reply-To {quoted}"));
    }
    terms
        .into_iter()
        .rev()
        .reduce(|acc, term| format!("OR {term} {acc}"))
}

/// Searches the account's `Sent` folder (read-only `EXAMINE`) for messages
/// belonging to the conversation identified by `root_ids`. Every id is
/// validated before any IMAP command is sent; at most [`MAX_SENT_IDS`] unique
/// ids are queried. Returns `Ok(None)` when the account has no Sent folder or
/// `root_ids` is empty.
pub async fn sent_members<S: Stream>(
    session: &mut Session<S>,
    folders: &[Folder],
    root_ids: &[String],
) -> AppResult<Option<SentThreadHits>> {
    // Validate every caller-supplied id before issuing any IMAP command.
    let mut seen = HashSet::new();
    let mut unique: Vec<&str> = Vec::new();
    for raw in root_ids {
        let valid = validate_header_id(raw)?;
        if seen.insert(valid) && unique.len() < MAX_SENT_IDS {
            unique.push(valid);
        }
    }
    let Some(criteria) = sent_search_criteria(&unique) else {
        return Ok(None);
    };
    let Some(sent) = by_role(folders, SpecialRole::Sent) else {
        return Ok(None);
    };

    let mailbox = session.examine(&sent.path).await?;
    let tag = session
        .run_command(format!("UID SEARCH {criteria}"))
        .await?;
    let mut uids = Vec::new();
    loop {
        let response = session
            .read_response()
            .await?
            .ok_or_else(AppError::closed)?;
        match response.parsed() {
            Response::MailboxData(MailboxDatum::Search(ids)) => {
                uids.extend_from_slice(ids);
            }
            Response::Data {
                status: Status::Bye,
                ..
            } => return Err(AppError::closed()),
            Response::Done {
                tag: done,
                status,
                outcome,
            } if *done == tag => {
                return match status {
                    Status::Ok => {
                        uids.sort_unstable_by(|a, b| b.cmp(a));
                        uids.dedup();
                        Ok(Some(SentThreadHits {
                            folder: sent.path.clone(),
                            uid_validity: mailbox.uid_validity,
                            uids,
                        }))
                    }
                    _ => Err(AppError::Imap(
                        outcome
                            .information
                            .as_deref()
                            .unwrap_or("Sent thread search refused")
                            .to_owned(),
                    )),
                };
            }
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::fake_imap::{Action, Script as ImapScript};

    fn sent_folder() -> Vec<Folder> {
        vec![Folder {
            path: "Sent".into(),
            name: "Sent".into(),
            delimiter: Some("/".into()),
            role: Some(SpecialRole::Sent),
            selectable: true,
        }]
    }

    #[test]
    fn parse_thread_handles_nested_and_flat_trees() {
        assert_eq!(parse_thread(b"* THREAD").unwrap(), Vec::<Vec<u32>>::new());
        assert_eq!(
            parse_thread(b"* THREAD (1 2)(3 (4 5) (6 (7 8)))\r\n").unwrap(),
            vec![vec![1, 2], vec![3, 4, 5, 6, 7, 8]]
        );
        assert_eq!(
            parse_thread(b"* thread (10) (20 21)").unwrap(),
            vec![vec![10], vec![20, 21]]
        );
    }

    #[test]
    fn malformed_thread_response_is_rejected() {
        for bad in [
            b"* SEARCH 1 2".as_slice(),
            b"* THREAD (1 2",
            b"* THREAD ()",
            b"* THREAD (0)",
            b"* THREAD (1 abc)",
            b"* THREAD 1 2",
            b"* THREAD (1)(2))",
        ] {
            assert!(
                matches!(parse_thread(bad), Err(AppError::Imap(_))),
                "expected error for {:?}",
                String::from_utf8_lossy(bad)
            );
        }
    }

    #[test]
    fn header_id_validation_rejects_injection_characters() {
        assert_eq!(
            validate_header_id("msg-1@example.com").unwrap(),
            "msg-1@example.com"
        );
        for bad in [
            "",
            "id\r\nTAG LOGOUT",
            "id\nfoo",
            "id\0bar",
            "id\"quote",
            "id\\slash",
            "id(paren)",
            "id with space",
            "id*wild",
        ] {
            assert!(
                matches!(validate_header_id(bad), Err(AppError::Invalid(_))),
                "expected rejection for {bad:?}"
            );
        }
    }

    #[tokio::test]
    async fn gmail_groups_by_thrid_only_when_gmail_ext() {
        let caps_off = Capabilities::default();
        let (empty, cmds) = ImapScript::new()
            .run(|mut session| async move {
                let res = gmail_thread_ids(&mut session, &caps_off, &[1, 2]).await;
                (res, session)
            })
            .await;
        assert_eq!(empty.unwrap(), Vec::new());
        assert!(cmds.is_empty());

        let caps_on = Capabilities {
            gmail_ext: true,
            ..Capabilities::default()
        };
        let (pairs, cmds) = ImapScript::new()
            .on_command(|tag, cmd| {
                if cmd.starts_with("UID FETCH ") {
                    Action::Reply(format!(
                        "* 1 FETCH (UID 10 X-GM-THRID 1278455344230334865)\r\n\
                         * 2 FETCH (UID 11 X-GM-THRID 1278455344230334865)\r\n\
                         {tag} OK done\r\n"
                    ))
                } else {
                    Action::Default
                }
            })
            .run(|mut session| async move {
                let res = gmail_thread_ids(&mut session, &caps_on, &[10, 11]).await;
                (res, session)
            })
            .await;
        assert_eq!(
            pairs.unwrap(),
            vec![(10, 1278455344230334865), (11, 1278455344230334865)]
        );
        assert_eq!(cmds, ["UID FETCH 10:11 (UID X-GM-THRID)"]);
    }

    #[tokio::test]
    async fn sort_orders_members_newest_first_with_sort_capability() {
        let caps_off = Capabilities::default();
        let (none, cmds) = ImapScript::new()
            .run(|mut session| async move {
                let res = sort_members(&mut session, &caps_off, &[1, 2, 3]).await;
                (res, session)
            })
            .await;
        assert_eq!(none.unwrap(), None);
        assert!(cmds.is_empty());

        let caps_on = Capabilities {
            sort: true,
            ..Capabilities::default()
        };
        let (sorted, cmds) = ImapScript::new()
            .on_command(|tag, cmd| {
                if cmd.starts_with("UID SORT ") {
                    Action::Reply(format!("* SORT 9 4 2\r\n{tag} OK done\r\n"))
                } else {
                    Action::Default
                }
            })
            .run(|mut session| async move {
                let res = sort_members(&mut session, &caps_on, &[2, 4, 9]).await;
                (res, session)
            })
            .await;
        assert_eq!(sorted.unwrap(), Some(vec![9, 4, 2]));
        assert_eq!(cmds, ["UID SORT (REVERSE DATE) UTF-8 UID 2,4,9"]);
    }

    #[tokio::test]
    async fn sent_lookup_uses_message_id_references_and_in_reply_to() {
        let folders = sent_folder();
        let ids = vec!["root-1@example.com".to_string()];
        let (hits, cmds) = ImapScript::new()
            .validity(42)
            .on_command(|tag, cmd| {
                if cmd.starts_with("UID SEARCH ") {
                    Action::Reply(format!("* SEARCH 5 12 5\r\n{tag} OK done\r\n"))
                } else {
                    Action::Default
                }
            })
            .run(|mut session| async move {
                let res = sent_members(&mut session, &folders, &ids).await;
                (res, session)
            })
            .await;
        assert_eq!(
            hits.unwrap(),
            Some(SentThreadHits {
                folder: "Sent".into(),
                uid_validity: Some(42),
                uids: vec![12, 5],
            })
        );
        assert_eq!(cmds.len(), 2);
        assert_eq!(cmds[0], r#"EXAMINE "Sent""#);
        assert_eq!(
            cmds[1],
            r#"UID SEARCH OR HEADER Message-ID "root-1@example.com" OR HEADER References "root-1@example.com" HEADER In-Reply-To "root-1@example.com""#
        );
    }

    #[tokio::test]
    async fn references_with_crlf_is_rejected_before_any_command() {
        let folders = sent_folder();
        let bad = vec!["bad\r\nLOGOUT".to_string()];
        let (res, cmds) = ImapScript::new()
            .run(|mut session| async move {
                let res = sent_members(&mut session, &folders, &bad).await;
                (res, session)
            })
            .await;
        assert!(matches!(res, Err(AppError::Invalid(_))));
        assert!(cmds.is_empty());
    }
}
