//! Unified inbox: merges the INBOX pages of every account, newest first.
//!
//! Everything here is pure so the ordering and cursor rules can be tested
//! without a server. The cursor maps each account to how many of its INBOX
//! messages (newest first) were already delivered, so "Load more" continues
//! every account from where it stopped.

use std::cmp::Ordering;
use std::collections::BTreeMap;

use chrono::{DateTime, FixedOffset};
use serde::Serialize;

use crate::model::MessageSummary;

/// The folder merged from every account.
pub const INBOX: &str = "INBOX";

/// Which virtual view a unified search builds.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Deserialize)]
#[serde(rename_all = "lowercase")]
#[cfg_attr(test, derive(ts_rs::TS))]
#[cfg_attr(test, ts(rename = "UnifiedSearchCriterion"))]
pub enum Criterion {
    Unseen,
    Flagged,
}

impl Criterion {
    /// The fixed IMAP SEARCH keyword; never built from user input.
    pub fn keyword(self) -> &'static str {
        match self {
            Criterion::Unseen => "UNSEEN",
            Criterion::Flagged => "FLAGGED",
        }
    }
}

/// Account id -> number of INBOX messages already delivered.
pub type Cursor = BTreeMap<String, u32>;

/// A message in the unified list, tagged with where it lives.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(test, derive(ts_rs::TS))]
pub struct UnifiedMessage {
    pub account_id: String,
    pub folder: String,
    /// UIDVALIDITY of the folder the list was read from; moves are bound to it.
    pub uid_validity: Option<u32>,
    #[serde(flatten)]
    pub summary: MessageSummary,
}

/// An account that could not be read; the rest of the list still loads.
#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(test, derive(ts_rs::TS))]
pub struct UnifiedFailure {
    pub account_id: String,
    /// English diagnostic for logs; the interface words `kind` and `detail`.
    pub error: String,
    pub kind: crate::error::ErrorKind,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(test, ts(optional))]
    pub detail: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(test, ts(optional))]
    pub retry_after: Option<u32>,
}

impl UnifiedFailure {
    /// The failure of one account, typed like any other IPC error.
    pub fn of(account_id: String, error: &crate::error::AppError) -> Self {
        Self {
            account_id,
            error: error.to_string(),
            kind: error.kind(),
            detail: error.detail(),
            retry_after: error
                .retry_after()
                .map(|d| u32::try_from(d.as_secs()).unwrap_or(u32::MAX)),
        }
    }
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(test, derive(ts_rs::TS))]
pub struct UnifiedPage {
    pub messages: Vec<UnifiedMessage>,
    /// Pass back to continue; `None` when every reachable account is exhausted.
    pub cursor: Option<Cursor>,
    pub failures: Vec<UnifiedFailure>,
    /// INBOX messages across the accounts that answered.
    pub total: u32,
    /// Server match count for a search (a lower bound when `complete` is false).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(test, ts(optional))]
    pub matches: Option<u32>,
    /// Whether a search scanned the entire folder (`false` when stopped at the window or scan cap).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(test, ts(optional))]
    pub complete: Option<bool>,
}

/// One account's slice of its INBOX, newest first, starting at `offset`.
#[derive(Debug, Clone)]
pub struct AccountPage {
    pub account_id: String,
    pub offset: u32,
    pub total: u32,
    pub uid_validity: Option<u32>,
    pub messages: Vec<MessageSummary>,
}

#[derive(Debug, Clone)]
pub struct Merged {
    pub messages: Vec<UnifiedMessage>,
    /// New offset of every account that was merged.
    pub offsets: Cursor,
    /// Whether any merged account still has older messages.
    pub more: bool,
}

fn timestamp(summary: &MessageSummary) -> Option<DateTime<FixedOffset>> {
    summary
        .date
        .as_deref()
        .and_then(|d| DateTime::parse_from_rfc3339(d).ok())
}

/// Newest first: later date, then higher UID, then account id for a stable
/// order. Messages without a date count as the oldest.
pub(crate) fn newest_first(
    a: &MessageSummary,
    a_account: &str,
    b: &MessageSummary,
    b_account: &str,
) -> Ordering {
    timestamp(b)
        .cmp(&timestamp(a))
        .then_with(|| b.uid.cmp(&a.uid))
        .then_with(|| a_account.cmp(b_account))
}

/// Merges per-account pages (each newest first) into one newest-first page
/// of at most `limit` messages. Each account's own order is kept, so what an
/// account contributed is always a prefix of its page.
pub fn merge(pages: Vec<AccountPage>, limit: usize) -> Merged {
    let mut heads = vec![0usize; pages.len()];
    let mut messages = Vec::new();
    while messages.len() < limit {
        let best = (0..pages.len())
            .filter(|&i| heads[i] < pages[i].messages.len())
            .min_by(|&x, &y| {
                let a = &pages[x].messages[heads[x]];
                let b = &pages[y].messages[heads[y]];
                newest_first(a, &pages[x].account_id, b, &pages[y].account_id)
            });
        let Some(i) = best else { break };
        let page = &pages[i];
        messages.push(UnifiedMessage {
            account_id: page.account_id.clone(),
            folder: INBOX.to_string(),
            uid_validity: page.uid_validity,
            summary: page.messages[heads[i]].clone(),
        });
        heads[i] += 1;
    }
    let mut offsets = Cursor::new();
    let mut more = false;
    for (page, taken) in pages.iter().zip(&heads) {
        let offset = page.offset.saturating_add(*taken as u32);
        more |= offset < page.total;
        offsets.insert(page.account_id.clone(), offset);
    }
    Merged {
        messages,
        offsets,
        more,
    }
}

/// The cursor for the next call. Accounts that failed keep their previous
/// offset so a retry resumes them correctly.
pub fn next_cursor(previous: &Cursor, merged: &Merged) -> Option<Cursor> {
    if !merged.more {
        return None;
    }
    let mut next = previous.clone();
    next.extend(merged.offsets.clone());
    Some(next)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn criteria_map_to_fixed_keywords_and_parse_lowercase() {
        assert_eq!(Criterion::Unseen.keyword(), "UNSEEN");
        assert_eq!(Criterion::Flagged.keyword(), "FLAGGED");
        assert_eq!(
            serde_json::from_str::<Criterion>("\"unseen\"").unwrap(),
            Criterion::Unseen
        );
        assert_eq!(
            serde_json::from_str::<Criterion>("\"flagged\"").unwrap(),
            Criterion::Flagged
        );
        assert!(serde_json::from_str::<Criterion>("\"all\"").is_err());
    }

    #[test]
    fn search_results_merge_newest_first_and_respect_the_limit() {
        let a = page(
            "a",
            0,
            2,
            vec![
                msg(5, Some("2025-07-03T00:00:00Z")),
                msg(1, Some("2025-07-01T00:00:00Z")),
            ],
        );
        let b = page("b", 0, 1, vec![msg(9, Some("2025-07-02T00:00:00Z"))]);
        let merged = merge(vec![a, b], 2);
        assert_eq!(ids(&merged), ["a:5", "b:9"]);
    }

    #[test]
    fn merge_preserves_has_attachments() {
        let mut a1 = msg(1, Some("2025-07-02T10:00:00+00:00"));
        a1.has_attachments = true;
        let b1 = msg(2, Some("2025-07-01T10:00:00+00:00"));
        let merged = merge(
            vec![page("a", 0, 1, vec![a1]), page("b", 0, 1, vec![b1])],
            10,
        );
        assert!(merged.messages[0].summary.has_attachments);
        assert!(!merged.messages[1].summary.has_attachments);
    }

    fn msg(uid: u32, date: Option<&str>) -> MessageSummary {
        MessageSummary {
            uid,
            subject: format!("s{uid}"),
            from: vec![],
            to: vec![],
            date: date.map(str::to_owned),
            seen: false,
            flagged: false,
            answered: false,
            size: 0,
            preview: None,
            sender_verified: false,
            ..Default::default()
        }
    }

    fn page(id: &str, offset: u32, total: u32, messages: Vec<MessageSummary>) -> AccountPage {
        AccountPage {
            account_id: id.into(),
            offset,
            total,
            uid_validity: Some(7),
            messages,
        }
    }

    #[test]
    fn every_unified_message_carries_its_folders_uidvalidity() {
        let a = page("a", 0, 1, vec![msg(1, Some("2025-07-01T00:00:00Z"))]);
        let b = AccountPage {
            uid_validity: Some(42),
            ..page("b", 0, 1, vec![msg(2, Some("2025-07-02T00:00:00Z"))])
        };
        let merged = merge(vec![a, b], 10);
        let validity: Vec<_> = merged
            .messages
            .iter()
            .map(|m| (m.account_id.as_str(), m.uid_validity))
            .collect();
        assert_eq!(validity, [("b", Some(42)), ("a", Some(7))]);
        let json = serde_json::to_value(&merged.messages[0]).unwrap();
        assert_eq!(json["uidValidity"], 42);
    }

    fn ids(m: &Merged) -> Vec<String> {
        m.messages
            .iter()
            .map(|x| format!("{}:{}", x.account_id, x.summary.uid))
            .collect()
    }

    #[test]
    fn merges_accounts_newest_first_across_time_zones() {
        let a = page(
            "a",
            0,
            2,
            vec![
                msg(2, Some("2025-07-01T12:00:00+00:00")),
                msg(1, Some("2025-07-01T08:00:00+00:00")),
            ],
        );
        // 11:00 at -02:00 is 13:00 UTC: newer than a:2.
        let b = page("b", 0, 1, vec![msg(9, Some("2025-07-01T11:00:00-02:00"))]);
        let merged = merge(vec![a, b], 10);
        assert_eq!(ids(&merged), ["b:9", "a:2", "a:1"]);
        assert!(merged.messages.iter().all(|m| m.folder == "INBOX"));
    }

    #[test]
    fn stops_at_the_limit_and_counts_what_each_account_gave() {
        let a = page(
            "a",
            0,
            3,
            vec![
                msg(3, Some("2025-07-03T00:00:00Z")),
                msg(2, Some("2025-07-02T00:00:00Z")),
                msg(1, Some("2025-07-01T00:00:00Z")),
            ],
        );
        let b = page(
            "b",
            0,
            2,
            vec![
                msg(6, Some("2025-07-02T12:00:00Z")),
                msg(5, Some("2025-06-01T00:00:00Z")),
            ],
        );
        let merged = merge(vec![a, b], 3);
        assert_eq!(ids(&merged), ["a:3", "b:6", "a:2"]);
        assert_eq!(merged.offsets.get("a"), Some(&2));
        assert_eq!(merged.offsets.get("b"), Some(&1));
        assert!(merged.more);
    }

    #[test]
    fn undated_messages_sort_after_dated_ones_then_by_uid() {
        let a = page("a", 0, 2, vec![msg(7, None), msg(6, None)]);
        let b = page("b", 0, 1, vec![msg(1, Some("2020-01-01T00:00:00Z"))]);
        assert_eq!(ids(&merge(vec![a, b], 10)), ["b:1", "a:7", "a:6"]);
    }

    #[test]
    fn equal_dates_break_ties_by_uid_then_account() {
        let a = page("a", 0, 1, vec![msg(4, Some("2025-07-01T00:00:00Z"))]);
        let b = page("b", 0, 1, vec![msg(4, Some("2025-07-01T00:00:00Z"))]);
        let c = page("c", 0, 1, vec![msg(5, Some("2025-07-01T00:00:00Z"))]);
        assert_eq!(ids(&merge(vec![b, a, c], 10)), ["c:5", "a:4", "b:4"]);
    }

    #[test]
    fn offsets_start_from_each_accounts_own_offset() {
        let a = page(
            "a",
            40,
            42,
            vec![
                msg(2, Some("2025-07-01T00:00:00Z")),
                msg(1, Some("2025-06-01T00:00:00Z")),
            ],
        );
        let merged = merge(vec![a], 50);
        assert_eq!(merged.offsets.get("a"), Some(&42));
        assert!(!merged.more, "everything was delivered");
    }

    #[test]
    fn empty_input_is_empty_and_has_no_more() {
        let merged = merge(vec![], 50);
        assert!(merged.messages.is_empty());
        assert!(!merged.more);
    }

    /// Serves `count` messages from `list` (newest first) starting at `offset`.
    fn serve(id: &str, list: &[MessageSummary], cursor: &Cursor, count: usize) -> AccountPage {
        let offset = cursor.get(id).copied().unwrap_or(0) as usize;
        let slice = list.iter().skip(offset).take(count).cloned().collect();
        page(id, offset as u32, list.len() as u32, slice)
    }

    #[test]
    fn load_more_walks_every_account_to_the_end_without_repeats() {
        let day = |d: u32| Some(format!("2025-07-{d:02}T00:00:00Z"));
        let a: Vec<_> = (1..=5)
            .rev()
            .map(|d| msg(d, day(d * 2).as_deref()))
            .collect(); // days 10,8,6,4,2
        let b: Vec<_> = (1..=4)
            .rev()
            .map(|d| msg(d + 10, day(d * 3).as_deref()))
            .collect(); // days 12,9,6,3

        let mut cursor = Cursor::new();
        let mut seen = Vec::new();
        for _ in 0..10 {
            let pages = vec![serve("a", &a, &cursor, 3), serve("b", &b, &cursor, 3)];
            let merged = merge(pages, 3);
            seen.extend(ids(&merged));
            match next_cursor(&cursor, &merged) {
                Some(next) => cursor = next,
                None => break,
            }
        }
        assert_eq!(seen.len(), 9);
        let mut unique = seen.clone();
        unique.sort();
        unique.dedup();
        assert_eq!(unique.len(), 9, "no repeats: {seen:?}");
        // Overall order is newest first (the two day-6 messages tie by uid).
        assert_eq!(
            seen,
            [
                "b:14", "a:5", "b:13", "a:4", "b:12", "a:3", "a:2", "b:11", "a:1"
            ]
            .map(String::from)
        );
    }

    #[test]
    fn unified_messages_serialize_flat_with_account_and_folder() {
        let merged = merge(
            vec![page("a", 0, 1, vec![msg(3, Some("2025-07-01T00:00:00Z"))])],
            10,
        );
        let json = serde_json::to_value(&merged.messages[0]).unwrap();
        assert_eq!(json["accountId"], "a");
        assert_eq!(json["folder"], "INBOX");
        assert_eq!(json["uid"], 3);
        assert_eq!(json["subject"], "s3");
    }

    #[test]
    fn exhausted_accounts_end_the_cursor() {
        let a = page("a", 0, 1, vec![msg(1, Some("2025-07-01T00:00:00Z"))]);
        let merged = merge(vec![a], 50);
        assert_eq!(next_cursor(&Cursor::new(), &merged), None);
    }

    #[test]
    fn failed_accounts_keep_their_previous_offset() {
        let previous: Cursor = [("a".to_string(), 50), ("down".to_string(), 30)].into();
        let a = page(
            "a",
            50,
            200,
            (0..50)
                .map(|i| msg(150 - i, Some("2025-07-01T00:00:00Z")))
                .collect(),
        );
        let merged = merge(vec![a], 50);
        let next = next_cursor(&previous, &merged).expect("a has more");
        assert_eq!(next.get("a"), Some(&100));
        assert_eq!(next.get("down"), Some(&30));
    }
}
