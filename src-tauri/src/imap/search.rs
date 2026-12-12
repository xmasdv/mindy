//! IMAP UID search across one folder or an account.

use async_imap::Session;
use async_imap::imap_proto::{MailboxDatum, Response, Status};
use async_imap::types::Fetch;
use futures::TryStreamExt;
use std::cmp::Reverse;

use super::folders::list_folders_mapped;
use super::listing::{Judge, SUMMARY_ITEMS, Verdict};
use super::preview_fetch::attach_previews;
use super::{Stream, quote};
use crate::error::{AppError, AppResult};
use crate::model::{MessagePage, MessageSummary};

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
    // Read the answer response by response, keeping only the newest `limit`.
    let tag = session
        .run_command(format!("UID SEARCH {criteria}"))
        .await?;
    let mut newest = std::collections::BinaryHeap::with_capacity(limit.saturating_add(1).min(1024));
    loop {
        let response = session
            .read_response()
            .await
            .map_err(async_imap::error::Error::Io)?
            .ok_or(async_imap::error::Error::ConnectionLost)?;
        match response.parsed() {
            Response::MailboxData(MailboxDatum::Search(ids)) => {
                ids.iter()
                    .for_each(|id| keep_newest(&mut newest, limit, *id));
            }
            Response::Done {
                tag: done,
                status,
                outcome,
            } if *done == tag => {
                return match status {
                    Status::Ok => {
                        let mut uids: Vec<u32> =
                            newest.into_iter().map(|Reverse(uid)| uid).collect();
                        uids.sort_unstable_by(|a, b| b.cmp(a));
                        Ok((uids, mailbox.uid_validity))
                    }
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
/// Returns the number of matches and the newest `limit` of them.
pub async fn search_flag<S: Stream>(
    session: &mut Session<S>,
    folder: &str,
    keyword: &str,
    limit: usize,
    judge: &Judge,
) -> AppResult<(u32, Option<u32>, Vec<MessageSummary>)> {
    let verdict = Verdict::resolve(session, folder, judge).await?;
    search_criteria(session, folder, keyword, limit, &verdict).await
}

/// Server-side search with a complete SEARCH program (built by `search::build_criteria`).
/// Returns the number of matches, the folder's UIDVALIDITY and the newest `limit` matches.
async fn search_criteria<S: Stream>(
    session: &mut Session<S>,
    folder: &str,
    criteria: &str,
    limit: usize,
    verdict: &Verdict,
) -> AppResult<(u32, Option<u32>, Vec<MessageSummary>)> {
    let mailbox = session.examine(folder).await?;
    let mut uids: Vec<u32> = session.uid_search(criteria).await?.into_iter().collect();
    let found = uids.len() as u32;
    uids.sort_unstable_by(|a, b| b.cmp(a));
    uids.truncate(limit);
    let mut messages = Vec::new();
    if !uids.is_empty() {
        let set = uids
            .iter()
            .map(u32::to_string)
            .collect::<Vec<_>>()
            .join(",");
        let fetches: Vec<Fetch> = session
            .uid_fetch(set, SUMMARY_ITEMS)
            .await?
            .try_collect()
            .await?;
        messages = verdict.summaries(&fetches);
        messages.sort_by_key(|a| std::cmp::Reverse(a.uid));
    }
    Ok((found, mailbox.uid_validity, messages))
}

/// Runs one search over the folders chosen by `scope` in a single account.
/// A failing INBOX fails the call; another folder failing is reported in the
/// second element (its typed error) so the other folders still count.
pub async fn search_account<S: Stream>(
    session: &mut Session<S>,
    account_id: &str,
    scope: crate::search::SearchScope,
    criteria: &str,
    limit: usize,
    judge: &Judge,
) -> AppResult<(Vec<crate::search::FolderHits>, Vec<AppError>)> {
    let folders = match scope {
        crate::search::SearchScope::Inboxes => Vec::new(),
        crate::search::SearchScope::All => list_folders_mapped(session, &judge.mapping).await?,
    };
    let mut hits = Vec::new();
    let mut errors = Vec::new();
    for path in crate::search::folders_to_search(&folders, scope) {
        let verdict = Verdict::within(judge, &folders, &path);
        match search_criteria(session, &path, criteria, limit, &verdict).await {
            Ok((found, uid_validity, messages)) => hits.push(crate::search::FolderHits {
                account_id: account_id.to_string(),
                folder: path,
                uid_validity,
                found,
                messages,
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
    folder: &str,
    query: &str,
    limit: usize,
    judge: &Judge,
) -> AppResult<MessagePage> {
    let mailbox = session.examine(folder).await?;
    let verdict = Verdict::resolve(session, folder, judge).await?;
    let mut uids: Vec<u32> = session
        .uid_search(format!("CHARSET UTF-8 TEXT {}", quote(query)))
        .await?
        .into_iter()
        .collect();
    uids.sort_unstable_by(|a, b| b.cmp(a));
    uids.truncate(limit);
    let mut messages = Vec::new();
    if !uids.is_empty() {
        let set = uids
            .iter()
            .map(u32::to_string)
            .collect::<Vec<_>>()
            .join(",");
        let fetches: Vec<Fetch> = session
            .uid_fetch(set, SUMMARY_ITEMS)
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
    })
}
