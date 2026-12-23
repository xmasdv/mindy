//! Pure conversation grouping and cursor paging for #211.
//!
//! No IMAP calls happen here: callers supply cached [`StoredRow`]s from a
//! single folder generation ([`FolderRef`]) and optional server-provided thread
//! metadata (`X-GM-THRID` or RFC 5256 trees). Messages without shared thread
//! metadata are never merged by subject guess.

use std::cmp::Ordering;
use std::collections::{HashMap, HashSet};

use chrono::DateTime;
use serde::{Deserialize, Serialize};

use crate::cache::StoredRow;
use crate::imap::{MAX_SENT_IDS, validate_header_id};
use crate::message_ref::{FolderRef, MessageRef};
use crate::model::{Address, MessageSummary};

/// Stable identifier of one conversation inside an account.
///
/// Gmail thread ids are stored as decimal strings because `X-GM-THRID` values
/// are 64-bit integers that exceed JavaScript's `Number.MAX_SAFE_INTEGER`.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", tag = "kind")]
#[cfg_attr(test, derive(ts_rs::TS))]
pub enum ThreadKey {
    /// Gmail `X-GM-THRID` as a decimal string.
    Gmail {
        #[serde(rename = "threadId")]
        thread_id: String,
    },
    /// Server `THREAD=REFERENCES` root or header-fallback root Message-ID.
    Server { root: String },
    /// No grouping known: one message, never merged by guess.
    Single { uid: u32 },
}

/// Which grouping strategy produced a [`ConversationRow`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
#[cfg_attr(test, derive(ts_rs::TS))]
pub enum ThreadSource {
    ThreadRefs,
    GmailThrid,
    HeaderFallback,
    Single,
}

/// One grouped conversation row in a folder listing.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(test, derive(ts_rs::TS))]
pub struct ConversationRow {
    pub key: ThreadKey,
    pub source: ThreadSource,
    /// Newest member in this folder.
    pub latest: StoredRow,
    /// Recipients of the newest member, when it was fetched in this listing (never stored in the index).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    #[cfg_attr(test, ts(as = "Option<Vec<Address>>", optional))]
    pub to: Vec<Address>,
    /// Whether the newest member has attachments, when it was fetched in this listing.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    #[cfg_attr(test, ts(as = "Option<bool>", optional))]
    pub has_attachments: bool,
    pub count: u32,
    /// True when any member in this folder is unread.
    pub unread: bool,
    /// Members in this folder, newest first.
    pub members: Vec<MessageRef>,
    /// False when the cached folder window may have cut earlier ancestors.
    pub complete: bool,
}

/// Cursor pointing to the last returned [`ConversationRow`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(test, derive(ts_rs::TS))]
pub struct ConversationCursor {
    pub date: Option<String>,
    pub uid: u32,
    pub key: ThreadKey,
}

/// One page of grouped conversations.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(test, derive(ts_rs::TS))]
pub struct ConversationPage {
    pub rows: Vec<ConversationRow>,
    pub next: Option<ConversationCursor>,
}

/// Action applied to every member of a conversation in one folder.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(test, derive(ts_rs::TS))]
pub enum ConversationAction {
    MarkRead,
    MarkUnread,
    Flag,
    Unflag,
    Move,
    Archive,
    Delete,
    Junk,
}

/// Outcome of applying a [`ConversationAction`] to a folder's thread members.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(test, derive(ts_rs::TS))]
pub struct ConversationActionResult {
    pub applied: u32,
    pub folder: FolderRef,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(test, ts(optional))]
    pub undo: Option<u32>,
}

struct Dsu {
    parent: Vec<usize>,
    rank: Vec<u8>,
}

impl Dsu {
    fn new(len: usize) -> Self {
        Self {
            parent: (0..len).collect(),
            rank: vec![0; len],
        }
    }

    fn find(&mut self, mut x: usize) -> usize {
        while self.parent[x] != x {
            let gp = self.parent[self.parent[x]];
            self.parent[x] = gp;
            x = gp;
        }
        x
    }

    fn union(&mut self, a: usize, b: usize) {
        let ra = self.find(a);
        let rb = self.find(b);
        if ra == rb {
            return;
        }
        match self.rank[ra].cmp(&self.rank[rb]) {
            Ordering::Less => self.parent[ra] = rb,
            Ordering::Greater => self.parent[rb] = ra,
            Ordering::Equal => {
                self.parent[rb] = ra;
                self.rank[ra] = self.rank[ra].saturating_add(1);
            }
        }
    }
}

fn timestamp_ms(date: Option<&str>) -> Option<i64> {
    date.and_then(|d| DateTime::parse_from_rfc3339(d).ok())
        .map(|dt| dt.timestamp_millis())
}

/// Newest-first ordering for rows inside a single folder.
fn cmp_row_newest_first(a: &StoredRow, b: &StoredRow) -> Ordering {
    timestamp_ms(b.date.as_deref())
        .cmp(&timestamp_ms(a.date.as_deref()))
        .then_with(|| b.uid.cmp(&a.uid))
}

fn cmp_row_key(a: &ConversationRow, b: &ConversationRow) -> Ordering {
    timestamp_ms(b.latest.date.as_deref())
        .cmp(&timestamp_ms(a.latest.date.as_deref()))
        .then_with(|| b.latest.uid.cmp(&a.latest.uid))
        .then_with(|| a.key.cmp(&b.key))
}

fn cmp_after_cursor(row: &ConversationRow, cursor: &ConversationCursor) -> Ordering {
    timestamp_ms(cursor.date.as_deref())
        .cmp(&timestamp_ms(row.latest.date.as_deref()))
        .then_with(|| cursor.uid.cmp(&row.latest.uid))
        .then_with(|| row.key.cmp(&cursor.key))
}

fn norm_id(id: &str) -> Option<String> {
    let trimmed = id
        .trim()
        .trim_start_matches('<')
        .trim_end_matches('>')
        .trim();
    if trimmed.is_empty() {
        None
    } else {
        Some(trimmed.to_ascii_lowercase())
    }
}

fn build_row(
    folder: &FolderRef,
    key: ThreadKey,
    source: ThreadSource,
    mut members: Vec<&StoredRow>,
    complete: bool,
) -> ConversationRow {
    members.sort_by(|a, b| cmp_row_newest_first(a, b));
    let latest = members[0].clone();
    let unread = members.iter().any(|r| !r.seen);
    let count = u32::try_from(members.len()).unwrap_or(u32::MAX);
    let refs = members.iter().map(|r| folder.message(r.uid)).collect();
    ConversationRow {
        key,
        source,
        latest,
        to: Vec::new(),
        has_attachments: false,
        count,
        unread,
        members: refs,
        complete,
    }
}

/// Populates `to` and `has_attachments` on each [`ConversationRow`] from the
/// matching freshly fetched [`MessageSummary`] of its `latest.uid`. Rows whose
/// latest message is older than the fetched slice keep empty recipients and
/// `has_attachments: false` because the local header index does not store them.
pub fn enrich_from_summaries(rows: &mut [ConversationRow], summaries: &[MessageSummary]) {
    if rows.is_empty() || summaries.is_empty() {
        return;
    }
    let by_uid: HashMap<u32, &MessageSummary> = summaries.iter().map(|s| (s.uid, s)).collect();
    for row in rows {
        if let Some(summary) = by_uid.get(&row.latest.uid) {
            row.to = summary.to.clone();
            row.has_attachments = summary.has_attachments;
        }
    }
}

/// Groups folder rows using `Message-ID`, `In-Reply-To`, and `References`
/// headers (union-find). Messages without threading headers remain [`ThreadKey::Single`]
/// and are never merged by subject.
pub fn group_header_fallback(
    folder: &FolderRef,
    rows: &[StoredRow],
    folder_capped: bool,
) -> Vec<ConversationRow> {
    if rows.is_empty() {
        return Vec::new();
    }
    let mut dsu = Dsu::new(rows.len());
    let mut id_owner: HashMap<String, usize> = HashMap::new();
    let mut present_ids: HashSet<String> = HashSet::new();

    for (idx, row) in rows.iter().enumerate() {
        if let Some(mid) = row.message_id.as_deref().and_then(norm_id) {
            present_ids.insert(mid.clone());
            if let Some(&prev) = id_owner.get(&mid) {
                dsu.union(idx, prev);
            } else {
                id_owner.insert(mid, idx);
            }
        }
        if let Some(irt) = row.in_reply_to.as_deref().and_then(norm_id) {
            if let Some(&prev) = id_owner.get(&irt) {
                dsu.union(idx, prev);
            } else {
                id_owner.insert(irt, idx);
            }
        }
        for raw in &row.references {
            if let Some(r) = norm_id(raw) {
                if let Some(&prev) = id_owner.get(&r) {
                    dsu.union(idx, prev);
                } else {
                    id_owner.insert(r, idx);
                }
            }
        }
    }

    let mut groups: HashMap<usize, Vec<&StoredRow>> = HashMap::new();
    for (idx, row) in rows.iter().enumerate() {
        groups.entry(dsu.find(idx)).or_default().push(row);
    }

    groups
        .into_values()
        .map(|members| {
            let has_missing_ancestor = members.iter().any(|row| {
                row.in_reply_to
                    .as_deref()
                    .and_then(norm_id)
                    .is_some_and(|id| !present_ids.contains(&id))
                    || row
                        .references
                        .iter()
                        .filter_map(|r| norm_id(r))
                        .any(|id| !present_ids.contains(&id))
            });
            let complete = !(folder_capped && has_missing_ancestor);

            if members.len() == 1 {
                let row = members[0];
                let root = row
                    .references
                    .first()
                    .and_then(|r| norm_id(r))
                    .or_else(|| row.in_reply_to.as_deref().and_then(norm_id))
                    .or_else(|| row.message_id.as_deref().and_then(norm_id));
                return match root {
                    Some(root) if has_missing_ancestor => build_row(
                        folder,
                        ThreadKey::Server { root },
                        ThreadSource::HeaderFallback,
                        members,
                        complete,
                    ),
                    _ => build_row(
                        folder,
                        ThreadKey::Single { uid: row.uid },
                        ThreadSource::Single,
                        members,
                        complete,
                    ),
                };
            }

            // Oldest member's earliest reference/in-reply-to/message-id gives a stable root key.
            let mut oldest_first = members.clone();
            oldest_first.sort_by(|a, b| cmp_row_newest_first(b, a));
            let root = oldest_first
                .iter()
                .find_map(|r| r.references.first().and_then(|id| norm_id(id)))
                .or_else(|| {
                    oldest_first
                        .iter()
                        .find_map(|r| r.in_reply_to.as_deref().and_then(norm_id))
                })
                .or_else(|| {
                    oldest_first
                        .iter()
                        .find_map(|r| r.message_id.as_deref().and_then(norm_id))
                })
                .unwrap_or_else(|| format!("uid:{}", oldest_first[0].uid));
            build_row(
                folder,
                ThreadKey::Server { root },
                ThreadSource::HeaderFallback,
                members,
                complete,
            )
        })
        .collect()
}

/// Groups folder rows by Gmail `X-GM-THRID` (from `thrids` or cached
/// `row.gm_thread_id`). Rows without a Gmail thread id stay [`ThreadKey::Single`].
pub fn group_gmail_threads(
    folder: &FolderRef,
    rows: &[StoredRow],
    thrids: &HashMap<u32, u64>,
    folder_capped: bool,
) -> Vec<ConversationRow> {
    let mut by_thrid: HashMap<u64, Vec<&StoredRow>> = HashMap::new();
    let mut singles = Vec::new();
    for row in rows {
        match thrids.get(&row.uid).copied().or(row.gm_thread_id) {
            Some(thrid) => by_thrid.entry(thrid).or_default().push(row),
            None => singles.push(row),
        }
    }
    let mut out: Vec<ConversationRow> = by_thrid
        .into_iter()
        .map(|(thrid, members)| {
            build_row(
                folder,
                ThreadKey::Gmail {
                    thread_id: thrid.to_string(),
                },
                ThreadSource::GmailThrid,
                members,
                !folder_capped,
            )
        })
        .collect();
    for row in singles {
        out.push(build_row(
            folder,
            ThreadKey::Single { uid: row.uid },
            ThreadSource::Single,
            vec![row],
            true,
        ));
    }
    out
}

/// Groups folder rows according to server-supplied RFC 5256 thread UID trees.
/// Rows not present in any tree stay [`ThreadKey::Single`].
pub fn group_server_threads(
    folder: &FolderRef,
    rows: &[StoredRow],
    trees: &[Vec<u32>],
    folder_capped: bool,
) -> Vec<ConversationRow> {
    let by_uid: HashMap<u32, &StoredRow> = rows.iter().map(|r| (r.uid, r)).collect();
    let mut used = HashSet::new();
    let mut out = Vec::new();

    for tree in trees {
        let mut members = Vec::new();
        for &uid in tree {
            if used.insert(uid)
                && let Some(&row) = by_uid.get(&uid)
            {
                members.push(row);
            }
        }
        if members.is_empty() {
            continue;
        }
        let root_uid = tree[0];
        let complete = !folder_capped || tree.iter().all(|uid| by_uid.contains_key(uid));
        out.push(build_row(
            folder,
            ThreadKey::Server {
                root: format!("uid:{root_uid}"),
            },
            ThreadSource::ThreadRefs,
            members,
            complete,
        ));
    }
    for row in rows {
        if !used.contains(&row.uid) {
            out.push(build_row(
                folder,
                ThreadKey::Single { uid: row.uid },
                ThreadSource::Single,
                vec![row],
                true,
            ));
        }
    }
    out
}

/// Sorts conversation rows newest-first and returns one page of at most `limit`
/// rows strictly after `cursor`.
pub fn page(
    mut groups: Vec<ConversationRow>,
    cursor: Option<&ConversationCursor>,
    limit: usize,
) -> ConversationPage {
    groups.sort_by(cmp_row_key);
    let filtered: Vec<ConversationRow> = match cursor {
        Some(c) => groups
            .into_iter()
            .filter(|row| cmp_after_cursor(row, c) == Ordering::Greater)
            .collect(),
        None => groups,
    };
    if limit == 0 || filtered.is_empty() {
        return ConversationPage {
            rows: Vec::new(),
            next: None,
        };
    }
    let has_more = filtered.len() > limit;
    let rows: Vec<ConversationRow> = filtered.into_iter().take(limit).collect();
    let next = if has_more {
        rows.last().map(|last| ConversationCursor {
            date: last.latest.date.clone(),
            uid: last.latest.uid,
            key: last.key.clone(),
        })
    } else {
        None
    };
    ConversationPage { rows, next }
}

/// Collects up to [`MAX_SENT_IDS`] unique validated Message-IDs from `members`
/// (from `message_id`, `in_reply_to`, and `references`) for a Sent-folder lookup.
/// Invalid or unsafe header values are silently skipped.
pub fn thread_header_ids(members: &[&StoredRow]) -> Vec<String> {
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    let mut push = |raw: &str| {
        if out.len() >= MAX_SENT_IDS {
            return;
        }
        let cleaned = raw
            .trim()
            .trim_start_matches('<')
            .trim_end_matches('>')
            .trim();
        if let Ok(valid) = validate_header_id(cleaned)
            && seen.insert(valid.to_ascii_lowercase())
        {
            out.push(valid.to_owned());
        }
    };
    for row in members {
        if let Some(mid) = row.message_id.as_deref() {
            push(mid);
        }
        if let Some(irt) = row.in_reply_to.as_deref() {
            push(irt);
        }
        for r in &row.references {
            push(r);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Address;

    fn folder() -> FolderRef {
        FolderRef {
            account_id: "acc-1".into(),
            folder: "INBOX".into(),
            uid_validity: 7,
        }
    }

    fn row(uid: u32, subject: &str, date: &str, seen: bool) -> StoredRow {
        StoredRow {
            uid,
            from: vec![Address {
                name: Some("Ana".into()),
                email: "ana@example.com".into(),
            }],
            subject: subject.into(),
            date: Some(date.into()),
            seen,
            flagged: false,
            answered: false,
            preview: None,
            sender_verified: false,
            message_id: None,
            in_reply_to: None,
            references: Vec::new(),
            list_id: None,
            list_unsubscribe: None,
            list_unsubscribe_one_click: false,
            keywords: Vec::new(),
            gm_thread_id: None,
            sender_state: None,
        }
    }

    #[test]
    fn header_fallback_groups_reply_chain_without_server_thread() {
        let mut r1 = row(1, "Plan", "2026-12-10T10:00:00Z", true);
        r1.message_id = Some("m1@example.com".into());

        let mut r2 = row(2, "Re: Plan", "2026-12-10T11:00:00Z", false);
        r2.message_id = Some("m2@example.com".into());
        r2.in_reply_to = Some("m1@example.com".into());

        let mut r3 = row(3, "Re: Plan", "2026-12-10T12:00:00Z", true);
        r3.message_id = Some("m3@example.com".into());
        r3.references = vec!["m1@example.com".into(), "m2@example.com".into()];

        let grouped = group_header_fallback(&folder(), &[r1, r2, r3], false);
        assert_eq!(grouped.len(), 1);
        let conv = &grouped[0];
        assert_eq!(conv.source, ThreadSource::HeaderFallback);
        assert_eq!(
            conv.key,
            ThreadKey::Server {
                root: "m1@example.com".into()
            }
        );
        assert_eq!(conv.count, 3);
        assert!(conv.unread);
        assert_eq!(conv.latest.uid, 3);
        assert_eq!(
            conv.members.iter().map(|m| m.uid).collect::<Vec<_>>(),
            vec![3, 2, 1]
        );
        assert!(conv.complete);
    }

    #[test]
    fn header_fallback_keeps_unrelated_messages_apart() {
        let r1 = row(1, "Invoice", "2026-12-10T10:00:00Z", true);
        let r2 = row(2, "Invoice", "2026-12-10T11:00:00Z", true);
        let grouped = group_header_fallback(&folder(), &[r1, r2], false);
        assert_eq!(grouped.len(), 2);
        assert!(grouped.iter().all(|c| c.source == ThreadSource::Single));
        assert!(grouped.iter().all(|c| c.count == 1));
    }

    #[test]
    fn incomplete_window_marks_row_incomplete_when_ancestor_missing() {
        let mut reply = row(50, "Re: Old", "2026-12-10T12:00:00Z", true);
        reply.message_id = Some("m50@example.com".into());
        reply.in_reply_to = Some("missing-root@example.com".into());

        let capped = group_header_fallback(&folder(), std::slice::from_ref(&reply), true);
        assert_eq!(capped.len(), 1);
        assert!(!capped[0].complete);

        let uncapped = group_header_fallback(&folder(), &[reply], false);
        assert!(uncapped[0].complete);
    }

    #[test]
    fn gmail_groups_by_thrid_and_preserves_64bit_id_as_string() {
        let r1 = row(10, "Hi", "2026-12-10T10:00:00Z", true);
        let r2 = row(11, "Re: Hi", "2026-12-10T11:00:00Z", false);
        let r3 = row(12, "Solo", "2026-12-10T09:00:00Z", true);
        let thrids = HashMap::from([(10, 1278455344230334865_u64), (11, 1278455344230334865_u64)]);
        let grouped = group_gmail_threads(&folder(), &[r1, r2, r3], &thrids, false);
        let p = page(grouped, None, 10);
        assert_eq!(p.rows.len(), 2);
        assert_eq!(
            p.rows[0].key,
            ThreadKey::Gmail {
                thread_id: "1278455344230334865".into()
            }
        );
        assert_eq!(p.rows[0].count, 2);
        assert!(p.rows[0].unread);
        assert_eq!(p.rows[1].key, ThreadKey::Single { uid: 12 });
    }

    #[test]
    fn paging_orders_newest_first_and_advances_cursor_cleanly() {
        let rows = vec![
            row(1, "A", "2026-12-10T08:00:00Z", true),
            row(2, "B", "2026-12-10T12:00:00Z", true),
            row(3, "C", "2026-12-10T10:00:00Z", true),
        ];
        let grouped = group_header_fallback(&folder(), &rows, false);
        let p1 = page(grouped.clone(), None, 2);
        assert_eq!(
            p1.rows.iter().map(|r| r.latest.uid).collect::<Vec<_>>(),
            vec![2, 3]
        );
        assert!(p1.next.is_some());

        let p2 = page(grouped, p1.next.as_ref(), 2);
        assert_eq!(
            p2.rows.iter().map(|r| r.latest.uid).collect::<Vec<_>>(),
            vec![1]
        );
        assert!(p2.next.is_none());
    }

    #[test]
    fn thread_header_ids_deduplicates_and_filters_unsafe_values() {
        let mut r = row(1, "Hi", "2026-12-10T10:00:00Z", true);
        r.message_id = Some("<A@example.com>".into());
        r.in_reply_to = Some("a@example.com".into());
        r.references = vec!["bad\r\nid".into(), "b@example.com".into()];
        let ids = thread_header_ids(&[&r]);
        assert_eq!(ids, vec!["A@example.com", "b@example.com"]);
    }

    #[test]
    fn enrich_from_summaries_populates_to_and_has_attachments_from_latest() {
        let r1 = row(10, "Old", "2026-12-10T10:00:00Z", true);
        let r2 = row(20, "New", "2026-12-10T11:00:00Z", true);
        let mut grouped = group_header_fallback(&folder(), &[r1, r2], false);

        let summary = MessageSummary {
            uid: 20,
            subject: "New".into(),
            to: vec![Address {
                name: Some("Bob".into()),
                email: "bob@example.com".into(),
            }],
            has_attachments: true,
            ..Default::default()
        };
        enrich_from_summaries(&mut grouped, &[summary]);

        let newest = grouped.iter().find(|g| g.latest.uid == 20).unwrap();
        assert_eq!(newest.to.len(), 1);
        assert_eq!(newest.to[0].email, "bob@example.com");
        assert!(newest.has_attachments);

        let older = grouped.iter().find(|g| g.latest.uid == 10).unwrap();
        assert!(older.to.is_empty());
        assert!(!older.has_attachments);
    }
}
