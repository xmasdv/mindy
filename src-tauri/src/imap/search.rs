//! IMAP UID search across one folder or an account.

use async_imap::Session;
use async_imap::imap_proto::{MailboxDatum, Response, Status};
use async_imap::types::Fetch;
use futures::TryStreamExt;
use std::cmp::Reverse;

use super::capabilities::Capabilities;
use super::folders::list_folders_mapped;
use super::listing::{Judge, Verdict, addresses, summary_items};
use super::preview_fetch::{attach_attachments, attach_previews};
use super::{Stream, quote, uid_ranges};
use crate::error::{AppError, AppResult};
use crate::model::{MessagePage, MessageSummary};

/// Maximum message sequence range per server-side `UID SEARCH` command.
const SEARCH_WINDOW: u32 = 10_000;
/// Maximum newest messages scanned in a very large folder so one search never
/// scans hundreds of thousands of messages unboundedly on the server.
const MAX_SEARCH_SCAN: u32 = 50_000;

/// Inserts an RFC 3501 sequence-set `range` into `criteria`, immediately after
/// any leading `CHARSET <charset>` prefix (RFC 3501 Section 6.4.4 requires
/// `CHARSET` before all search keys) or at the start otherwise.
fn scoped_criteria(range: &str, criteria: &str) -> String {
    let trimmed = criteria.trim_start();
    if let Some(after_kw) = trimmed
        .get(..8)
        .filter(|prefix| prefix.eq_ignore_ascii_case("CHARSET "))
        .and_then(|_| trimmed.get(8..))
    {
        let after_kw = after_kw.trim_start();
        if let Some((charset, rest)) = after_kw.split_once(' ') {
            let rest = rest.trim_start();
            if !rest.is_empty() {
                return format!("CHARSET {charset} {range} {rest}");
            }
        }
    }
    format!("{range} {trimmed}")
}

/// Runs one `UID SEARCH` command, streaming `* SEARCH` responses into `newest`
/// via `keep_newest` so memory stays bounded regardless of match count.
async fn uid_search_once<S: Stream>(
    session: &mut Session<S>,
    criteria: &str,
    limit: usize,
    newest: &mut std::collections::BinaryHeap<Reverse<u32>>,
) -> AppResult<u32> {
    let tag = session
        .run_command(format!("UID SEARCH {criteria}"))
        .await?;
    let mut found: u32 = 0;
    loop {
        let response = session
            .read_response()
            .await
            .map_err(async_imap::error::Error::Io)?
            .ok_or_else(AppError::closed)?;
        match response.parsed() {
            Response::MailboxData(MailboxDatum::Search(ids)) => {
                found = found.saturating_add(u32::try_from(ids.len()).unwrap_or(u32::MAX));
                for &id in ids {
                    keep_newest(newest, limit, id);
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
                    Status::Ok => Ok(found),
                    _ => Err(AppError::Imap(
                        outcome
                            .information
                            .as_deref()
                            .unwrap_or("the search was refused")
                            .to_string(),
                    )),
                };
            }
            _ => {}
        }
    }
}

/// Outcome of a bounded server-side `UID SEARCH`.
#[derive(Debug, Clone, PartialEq, Eq)]
struct SearchOutcome {
    uids: Vec<u32>,
    found: u32,
    complete: bool,
}

/// Result of searching a single folder with a complete IMAP SEARCH program.
pub struct CriteriaHits {
    pub found: u32,
    pub uid_validity: Option<u32>,
    pub messages: Vec<MessageSummary>,
    pub complete: bool,
}

/// Runs a streaming, server-bounded `UID SEARCH` over the currently selected or
/// examined mailbox.
async fn bounded_uid_search<S: Stream>(
    session: &mut Session<S>,
    exists: u32,
    criteria: &str,
    limit: usize,
) -> AppResult<SearchOutcome> {
    bounded_uid_search_with(
        session,
        exists,
        criteria,
        limit,
        SEARCH_WINDOW,
        MAX_SEARCH_SCAN,
    )
    .await
}

async fn bounded_uid_search_with<S: Stream>(
    session: &mut Session<S>,
    exists: u32,
    criteria: &str,
    limit: usize,
    window: u32,
    max_scan: u32,
) -> AppResult<SearchOutcome> {
    if exists == 0 || limit == 0 {
        return Ok(SearchOutcome {
            uids: Vec::new(),
            found: 0,
            complete: exists == 0,
        });
    }

    let mut newest = std::collections::BinaryHeap::with_capacity(limit.saturating_add(1).min(1024));
    let mut found: u32 = 0;
    let scanned: u32;

    if exists <= window {
        found = uid_search_once(session, criteria, limit, &mut newest).await?;
        scanned = exists;
    } else {
        let window = window.max(1);
        let mut high = exists;
        let mut total_scanned: u32 = 0;

        while high > 0 && total_scanned < max_scan && newest.len() < limit {
            let remaining = max_scan - total_scanned;
            let span = window.min(remaining).min(high);
            let low = high - span + 1;
            let range = format!("{low}:{high}");
            let slice_criteria = scoped_criteria(&range, criteria);
            let slice_found = uid_search_once(session, &slice_criteria, limit, &mut newest).await?;
            found = found.saturating_add(slice_found);
            total_scanned = total_scanned.saturating_add(span);
            high = low - 1;
        }
        scanned = total_scanned;
    }

    let mut uids: Vec<u32> = newest.into_iter().map(|Reverse(uid)| uid).collect();
    uids.sort_unstable_by(|a, b| b.cmp(a));
    let complete = scanned >= exists;
    Ok(SearchOutcome {
        uids,
        found,
        complete,
    })
}

/// One exact-sender match from a server-side IMAP `UID SEARCH FROM`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SenderHit {
    pub folder: String,
    pub uid_validity: u32,
    pub uid: u32,
    /// RFC 3339 internal date for ordering newest first across folders.
    pub date: Option<String>,
}

/// Runs server-side IMAP `UID SEARCH FROM "<sender_email>"` in `folder`, then
/// fetches `(UID ENVELOPE INTERNALDATE)` in chunks and filters to exact sender
/// email matches so substring overlaps in IMAP `SEARCH FROM` are excluded.
pub async fn search_sender_in_folder<S: Stream>(
    session: &mut Session<S>,
    folder: &str,
    sender_email: &str,
    limit: usize,
) -> AppResult<(Vec<SenderHit>, bool)> {
    let mailbox = session.examine(folder).await?;
    let Some(uid_validity) = mailbox.uid_validity else {
        return Ok((Vec::new(), true));
    };
    let criteria = if sender_email.is_ascii() {
        format!("FROM {}", quote(sender_email))
    } else {
        format!("CHARSET UTF-8 FROM {}", quote(sender_email))
    };
    let outcome = bounded_uid_search(session, mailbox.exists, &criteria, limit).await?;
    if outcome.uids.is_empty() {
        return Ok((Vec::new(), outcome.complete));
    }
    let mut hits = Vec::new();
    for chunk in outcome.uids.chunks(500) {
        let set = uid_ranges(chunk);
        let fetches: Vec<Fetch> = session
            .uid_fetch(set, "(UID ENVELOPE INTERNALDATE)")
            .await?
            .try_collect()
            .await?;
        for fetch in &fetches {
            let Some(uid) = fetch.uid else { continue };
            let from = addresses(fetch.envelope().and_then(|e| e.from.as_ref()));
            if crate::subscriptions::matches_exact_sender(&from, sender_email) {
                hits.push(SenderHit {
                    folder: folder.to_string(),
                    uid_validity,
                    uid,
                    date: fetch.internal_date().map(|d| d.to_rfc3339()),
                });
            }
        }
    }
    Ok((hits, outcome.complete))
}

/// The newest `limit` UIDs in `folder` matching a complete SEARCH program
/// (newest first), with the UIDVALIDITY of the selection they were found in.
/// Only `limit` UIDs are kept and sorted, however many the server reports.
pub async fn search_uids<S: Stream>(
    session: &mut Session<S>,
    folder: &str,
    criteria: &str,
    limit: usize,
) -> AppResult<(Vec<u32>, Option<u32>)> {
    let mailbox = session.select(folder).await?;
    let outcome = bounded_uid_search(session, mailbox.exists, criteria, limit).await?;
    Ok((outcome.uids, mailbox.uid_validity))
}

/// Adds `uid` to a min-heap holding the `limit` largest UIDs seen so far.
pub(super) fn keep_newest(
    heap: &mut std::collections::BinaryHeap<Reverse<u32>>,
    limit: usize,
    uid: u32,
) {
    if limit == 0 {
        return;
    }
    heap.push(Reverse(uid));
    if heap.len() > limit {
        heap.pop();
    }
}

/// Server-side search for a fixed flag keyword (`UNSEEN` or `FLAGGED`).
/// Returns the number of matches, the newest `limit` of them, and whether the whole folder was scanned.
pub async fn search_flag<S: Stream>(
    session: &mut Session<S>,
    caps: &Capabilities,
    folder: &str,
    keyword: &str,
    limit: usize,
    judge: &Judge,
) -> AppResult<CriteriaHits> {
    let verdict = Verdict::resolve(session, caps, folder, judge).await?;
    search_criteria(session, caps, folder, keyword, limit, &verdict).await
}

/// Server-side search with a complete SEARCH program (built by `search::build_criteria`).
/// Returns the number of matches, the folder's UIDVALIDITY, the newest `limit` matches,
/// and whether the whole folder was scanned.
async fn search_criteria<S: Stream>(
    session: &mut Session<S>,
    caps: &Capabilities,
    folder: &str,
    criteria: &str,
    limit: usize,
    verdict: &Verdict,
) -> AppResult<CriteriaHits> {
    let mailbox = session.examine(folder).await?;
    let outcome = bounded_uid_search(session, mailbox.exists, criteria, limit).await?;
    let mut messages = Vec::new();
    if !outcome.uids.is_empty() {
        let set = outcome
            .uids
            .iter()
            .map(u32::to_string)
            .collect::<Vec<_>>()
            .join(",");
        let fetches: Vec<Fetch> = session
            .uid_fetch(set, summary_items(caps))
            .await?
            .try_collect()
            .await?;
        messages = verdict.summaries(&fetches);
        messages.sort_by_key(|a| std::cmp::Reverse(a.uid));
        attach_attachments(session, &mut messages).await?;
    }
    Ok(CriteriaHits {
        found: outcome.found,
        uid_validity: mailbox.uid_validity,
        messages,
        complete: outcome.complete,
    })
}

/// Runs one search over the folders chosen by `scope` in a single account.
/// A failing INBOX fails the call; another folder failing is reported in the
/// second element (its typed error) so the other folders still count.
pub async fn search_account<S: Stream>(
    session: &mut Session<S>,
    caps: &Capabilities,
    account_id: &str,
    scope: crate::search::SearchScope,
    criteria: &str,
    limit: usize,
    judge: &Judge,
) -> AppResult<(Vec<crate::search::FolderHits>, Vec<AppError>)> {
    let folders = match scope {
        crate::search::SearchScope::Inboxes => Vec::new(),
        crate::search::SearchScope::All => {
            list_folders_mapped(session, caps, &judge.mapping).await?
        }
    };
    let mut hits = Vec::new();
    let mut errors = Vec::new();
    for path in crate::search::folders_to_search(&folders, scope) {
        let verdict = Verdict::within(judge, &folders, &path);
        match search_criteria(session, caps, &path, criteria, limit, &verdict).await {
            Ok(found_hits) => hits.push(crate::search::FolderHits {
                account_id: account_id.to_string(),
                folder: path,
                uid_validity: found_hits.uid_validity,
                found: found_hits.found,
                messages: found_hits.messages,
                complete: found_hits.complete,
            }),
            Err(e) if path == crate::unified::INBOX || matches!(e, AppError::Network(_)) => {
                return Err(e);
            }
            Err(e) => errors.push(e),
        }
    }
    Ok((hits, errors))
}

/// Searches the folder on the server and returns the newest matches.
pub async fn search<S: Stream>(
    session: &mut Session<S>,
    caps: &Capabilities,
    folder: &str,
    query: &str,
    limit: usize,
    judge: &Judge,
) -> AppResult<MessagePage> {
    let mailbox = session.examine(folder).await?;
    let verdict = Verdict::resolve(session, caps, folder, judge).await?;
    let criteria = format!("CHARSET UTF-8 TEXT {}", quote(query));
    let outcome = bounded_uid_search(session, mailbox.exists, &criteria, limit).await?;
    let mut messages = Vec::new();
    if !outcome.uids.is_empty() {
        let set = outcome
            .uids
            .iter()
            .map(u32::to_string)
            .collect::<Vec<_>>()
            .join(",");
        let fetches: Vec<Fetch> = session
            .uid_fetch(set, summary_items(caps))
            .await?
            .try_collect()
            .await?;
        messages = verdict.summaries(&fetches);
        messages.sort_by_key(|a| std::cmp::Reverse(a.uid));
        attach_previews(session, &mut messages).await?;
    }
    Ok(MessagePage {
        folder: folder.to_string(),
        total: messages.len() as u32,
        page: 0,
        page_size: limit as u32,
        uid_validity: mailbox.uid_validity,
        messages,
        matches: Some(outcome.found),
        complete: Some(outcome.complete),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use async_imap::Client;
    use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};

    async fn run_search_transcript<F>(
        exists: u32,
        criteria: &str,
        limit: usize,
        window: u32,
        max_scan: u32,
        mut respond: F,
    ) -> (AppResult<SearchOutcome>, Vec<String>)
    where
        F: FnMut(&str, &str) -> Option<String> + Send + 'static,
    {
        let (client, server) = tokio::io::duplex(4096);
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
                if command.starts_with("LOGIN ") {
                    write
                        .write_all(format!("{tag} OK logged in\r\n").as_bytes())
                        .await
                        .unwrap();
                } else if let Some(reply) = respond(tag, command) {
                    write.write_all(reply.as_bytes()).await.unwrap();
                } else {
                    break;
                }
            }
            commands
        });

        let mut session = Client::new(client).login("user", "pass").await.unwrap();
        let result =
            bounded_uid_search_with(&mut session, exists, criteria, limit, window, max_scan).await;
        drop(session);
        let mut commands = server.await.unwrap();
        assert!(commands.remove(0).starts_with("LOGIN "));
        (result, commands)
    }

    #[test]
    fn scoped_criteria_places_sequence_range_after_charset() {
        assert_eq!(
            scoped_criteria("40001:50000", "CHARSET UTF-8 TEXT \"foo\""),
            "CHARSET UTF-8 40001:50000 TEXT \"foo\""
        );
        assert_eq!(
            scoped_criteria("40001:50000", "UNSEEN"),
            "40001:50000 UNSEEN"
        );
        assert_eq!(
            scoped_criteria(
                "40001:50000",
                "CHARSET UTF-8 UNDELETED OR (FROM \"a\") (TO \"b\")"
            ),
            "CHARSET UTF-8 40001:50000 UNDELETED OR (FROM \"a\") (TO \"b\")"
        );
    }

    #[tokio::test]
    async fn empty_folder_sends_no_search_command() {
        let (result, commands) = run_search_transcript(0, "UNSEEN", 50, 100, 500, |tag, _| {
            Some(format!("{tag} OK\r\n"))
        })
        .await;
        assert_eq!(
            result.unwrap(),
            SearchOutcome {
                uids: Vec::new(),
                found: 0,
                complete: true,
            }
        );
        assert!(commands.is_empty());
    }

    #[tokio::test]
    async fn normal_folder_within_limit_is_complete() {
        let (result, commands) =
            run_search_transcript(80, "CHARSET UTF-8 TEXT \"hi\"", 10, 100, 500, |tag, _| {
                Some(format!("* SEARCH 10 50\r\n{tag} OK search completed\r\n"))
            })
            .await;
        assert_eq!(
            result.unwrap(),
            SearchOutcome {
                uids: vec![50, 10],
                found: 2,
                complete: true,
            }
        );
        assert_eq!(commands, ["UID SEARCH CHARSET UTF-8 TEXT \"hi\""]);
    }

    #[tokio::test]
    async fn normal_folder_runs_single_unbounded_search_and_keeps_newest() {
        let (result, commands) =
            run_search_transcript(80, "CHARSET UTF-8 TEXT \"hi\"", 3, 100, 500, |tag, _| {
                Some(format!(
                    "* SEARCH 10 50 20 90 40\r\n{tag} OK search completed\r\n"
                ))
            })
            .await;
        assert_eq!(
            result.unwrap(),
            SearchOutcome {
                uids: vec![90, 50, 40],
                found: 5,
                complete: true,
            }
        );
        assert_eq!(commands, ["UID SEARCH CHARSET UTF-8 TEXT \"hi\""]);
    }

    #[tokio::test]
    async fn large_folder_walks_newest_first_and_stops_once_limit_reached() {
        let (result, commands) =
            run_search_transcript(500, "CHARSET UTF-8 TEXT \"hi\"", 3, 100, 500, |tag, cmd| {
                let ids = if cmd.contains("401:500") {
                    "410 490"
                } else if cmd.contains("301:400") {
                    "320 380"
                } else {
                    panic!("older slice should not be scanned: {cmd}");
                };
                Some(format!("* SEARCH {ids}\r\n{tag} OK\r\n"))
            })
            .await;
        assert_eq!(
            result.unwrap(),
            SearchOutcome {
                uids: vec![490, 410, 380],
                found: 4,
                complete: false,
            }
        );
        assert_eq!(
            commands,
            [
                "UID SEARCH CHARSET UTF-8 401:500 TEXT \"hi\"",
                "UID SEARCH CHARSET UTF-8 301:400 TEXT \"hi\"",
            ]
        );
    }

    #[tokio::test]
    async fn large_folder_stopping_early_at_exact_limit_marks_incomplete() {
        let (result, commands) =
            run_search_transcript(500, "CHARSET UTF-8 TEXT \"hi\"", 2, 100, 500, |tag, cmd| {
                if cmd.contains("401:500") {
                    Some(format!("* SEARCH 410 490\r\n{tag} OK\r\n"))
                } else {
                    panic!("older slice should not be scanned: {cmd}");
                }
            })
            .await;
        assert_eq!(
            result.unwrap(),
            SearchOutcome {
                uids: vec![490, 410],
                found: 2,
                complete: false,
            }
        );
        assert_eq!(commands, ["UID SEARCH CHARSET UTF-8 401:500 TEXT \"hi\""]);
    }

    #[tokio::test]
    async fn large_folder_stops_at_max_scan_cap() {
        let (result, commands) =
            run_search_transcript(1_000, "UNSEEN", 10, 100, 250, |tag, cmd| {
                let ids = if cmd.contains("901:1000") {
                    "950"
                } else if cmd.contains("751:800") {
                    "770"
                } else {
                    ""
                };
                let search = if ids.is_empty() {
                    "* SEARCH\r\n".to_string()
                } else {
                    format!("* SEARCH {ids}\r\n")
                };
                Some(format!("{search}{tag} OK\r\n"))
            })
            .await;
        assert_eq!(
            result.unwrap(),
            SearchOutcome {
                uids: vec![950, 770],
                found: 2,
                complete: false,
            }
        );
        assert_eq!(
            commands,
            [
                "UID SEARCH 901:1000 UNSEEN",
                "UID SEARCH 801:900 UNSEEN",
                "UID SEARCH 751:800 UNSEEN",
            ]
        );
    }

    #[tokio::test]
    async fn search_populates_matches_and_complete_metadata() {
        async fn run_page(exists: u32, matches: &'static str, limit: usize) -> MessagePage {
            let (client, server) = tokio::io::duplex(4096);
            let server = tokio::spawn(async move {
                let (read, mut write) = tokio::io::split(server);
                let mut read = BufReader::new(read);
                loop {
                    let mut line = String::new();
                    if read.read_line(&mut line).await.unwrap() == 0 {
                        break;
                    }
                    let (tag, command) = line.trim_end().split_once(' ').unwrap();
                    let reply = if command.starts_with("LOGIN ") {
                        format!("{tag} OK logged in\r\n")
                    } else if command.starts_with("EXAMINE ") {
                        format!(
                            "* {exists} EXISTS\r\n* OK [UIDVALIDITY 7]\r\n{tag} OK [READ-ONLY]\r\n"
                        )
                    } else if command.starts_with("UID SEARCH ") {
                        format!("* SEARCH {matches}\r\n{tag} OK\r\n")
                    } else if command.starts_with("UID FETCH ") && command.contains("ENVELOPE") {
                        let uids: Vec<&str> = command
                            .strip_prefix("UID FETCH ")
                            .unwrap()
                            .split_once(' ')
                            .unwrap()
                            .0
                            .split(',')
                            .collect();
                        let mut out = String::new();
                        for (i, uid) in uids.iter().enumerate() {
                            out.push_str(&format!(
                                "* {} FETCH (UID {uid} FLAGS (\\Seen) RFC822.SIZE 42)\r\n",
                                i + 1
                            ));
                        }
                        out.push_str(&format!("{tag} OK\r\n"));
                        out
                    } else {
                        format!("{tag} OK\r\n")
                    };
                    write.write_all(reply.as_bytes()).await.unwrap();
                }
            });

            let mut session = Client::new(client).login("user", "pass").await.unwrap();
            // INBOX never needs a folder lookup, so no capability is consulted here.
            let page = search(
                &mut session,
                &crate::imap::Capabilities::default(),
                "INBOX",
                "hi",
                limit,
                &Judge::default(),
            )
            .await
            .unwrap();
            drop(session);
            server.await.unwrap();
            page
        }

        let small_within_limit = run_page(5, "10 20", 10).await;
        assert_eq!(small_within_limit.total, 2);
        assert_eq!(small_within_limit.matches, Some(2));
        assert_eq!(small_within_limit.complete, Some(true));
        let json = serde_json::to_value(&small_within_limit).unwrap();
        assert_eq!(json["matches"], 2);
        assert_eq!(json["complete"], true);

        let small_over_limit = run_page(5, "10 20 30", 2).await;
        assert_eq!(small_over_limit.total, 2);
        assert_eq!(small_over_limit.matches, Some(3));
        assert_eq!(small_over_limit.complete, Some(true));
        let json = serde_json::to_value(&small_over_limit).unwrap();
        assert_eq!(json["matches"], 3);
        assert_eq!(json["complete"], true);

        let large_capped = run_page(SEARCH_WINDOW + 5_000, "10 20 30", 2).await;
        assert_eq!(large_capped.total, 2);
        assert_eq!(large_capped.matches, Some(3));
        assert_eq!(large_capped.complete, Some(false));
        let json = serde_json::to_value(&large_capped).unwrap();
        assert_eq!(json["matches"], 3);
        assert_eq!(json["complete"], false);
    }

    #[tokio::test]
    async fn server_refusal_and_unexpected_eof_map_to_typed_errors() {
        let (refused, _) = run_search_transcript(50, "UNSEEN", 10, 100, 500, |tag, _| {
            Some(format!("{tag} NO search disabled\r\n"))
        })
        .await;
        assert!(matches!(refused, Err(AppError::Imap(_))));

        let (eof, _) = run_search_transcript(50, "UNSEEN", 10, 100, 500, |_, _| None).await;
        assert!(matches!(eof, Err(AppError::Network(_))));
    }
}
