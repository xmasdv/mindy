//! Search across every account ("Búsqueda en todas las cuentas").
//!
//! Everything here is pure so criteria building, folder selection and merging
//! are testable without a server. Results are searched on the server each
//! time and never stored; the header index rules of `cache.rs` are untouched.

use chrono::{Datelike, NaiveDate};
use serde::Deserialize;

use crate::error::{AppError, AppResult, invalid};
use crate::imap::quote;
use crate::model::{Folder, MessageSummary, SpecialRole};
use crate::unified::{INBOX, UnifiedMessage, newest_first};

/// Most results kept after merging every account and folder.
pub const MAX_RESULTS: usize = 200;

/// Where to search in each account.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
#[cfg_attr(test, derive(ts_rs::TS))]
pub enum SearchScope {
    /// Only the INBOX of every account.
    Inboxes,
    /// Every selectable folder except Trash, Junk and Gmail's "All Mail" (duplicates).
    All,
}

/// Optional filters, combined with AND.
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
#[cfg_attr(test, derive(ts_rs::TS))]
pub struct SearchFilters {
    /// Sender contains this text.
    pub from: Option<String>,
    /// Only messages received on or after this day, `YYYY-MM-DD`.
    pub since: Option<String>,
    /// Approximation: the top-level Content-Type is multipart/mixed.
    pub has_attachments: bool,
    pub unread: bool,
}

const MONTHS: [&str; 12] = [
    "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
];

/// `2025-07-01` -> `1-Jul-2025` (IMAP date, English month regardless of locale).
pub fn imap_date(day: &str) -> AppResult<String> {
    let date = NaiveDate::parse_from_str(day.trim(), "%Y-%m-%d").map_err(|_| {
        AppError::rejected(
            invalid::SEARCH_DATE,
            "The date filter must look like 2025-07-01.",
        )
    })?;
    Ok(format!(
        "{}-{}-{}",
        date.day(),
        MONTHS[date.month0() as usize],
        date.year()
    ))
}

/// The IMAP SEARCH program for a query and filters. Every user string is quoted.
/// Fails when there is nothing to search for.
pub fn build_criteria(query: &str, filters: &SearchFilters) -> AppResult<String> {
    let mut parts: Vec<String> = Vec::new();
    if filters.unread {
        parts.push("UNSEEN".into());
    }
    if let Some(day) = filters
        .since
        .as_deref()
        .map(str::trim)
        .filter(|d| !d.is_empty())
    {
        parts.push(format!("SINCE {}", imap_date(day)?));
    }
    if let Some(from) = filters
        .from
        .as_deref()
        .map(str::trim)
        .filter(|f| !f.is_empty())
    {
        parts.push(format!("FROM {}", quote(from)));
    }
    if filters.has_attachments {
        parts.push("HEADER Content-Type \"multipart/mixed\"".into());
    }
    let query = query.trim();
    if !query.is_empty() {
        parts.push(format!("TEXT {}", quote(query)));
    }
    if parts.is_empty() {
        return Err(AppError::rejected(
            invalid::SEARCH_EMPTY,
            "Type something to search for or choose a filter.",
        ));
    }
    Ok(format!("CHARSET UTF-8 {}", parts.join(" ")))
}

/// The folders to search in one account.
pub fn folders_to_search(folders: &[Folder], scope: SearchScope) -> Vec<String> {
    match scope {
        SearchScope::Inboxes => vec![INBOX.to_string()],
        SearchScope::All => {
            let mut paths: Vec<String> = folders
                .iter()
                .filter(|f| {
                    f.selectable
                        && !matches!(
                            f.role,
                            Some(SpecialRole::Trash | SpecialRole::Junk | SpecialRole::All)
                        )
                })
                .map(|f| f.path.clone())
                .collect();
            if !paths.iter().any(|p| p == INBOX) {
                paths.insert(0, INBOX.to_string());
            }
            paths
        }
    }
}

/// What one folder of one account returned.
#[derive(Debug, Clone)]
pub struct FolderHits {
    pub account_id: String,
    pub folder: String,
    pub uid_validity: Option<u32>,
    /// Matches on the server (more than `messages` when capped).
    pub found: u32,
    pub messages: Vec<MessageSummary>,
    /// True when the search stopped at the result or server-scan cap.
    pub capped: bool,
    /// Number of newest messages scanned in this folder.
    pub scanned: u32,
}

/// Merges every folder's hits newest first, keeping at most `limit`.
pub fn merge_hits(hits: Vec<FolderHits>, limit: usize) -> Vec<UnifiedMessage> {
    let mut all: Vec<UnifiedMessage> = hits
        .into_iter()
        .flat_map(|h| {
            let FolderHits {
                account_id,
                folder,
                uid_validity,
                messages,
                ..
            } = h;
            messages.into_iter().map(move |summary| UnifiedMessage {
                account_id: account_id.clone(),
                folder: folder.clone(),
                uid_validity,
                summary,
            })
        })
        .collect();
    all.sort_by(|a, b| {
        newest_first(&a.summary, &a.account_id, &b.summary, &b.account_id)
            .then_with(|| a.folder.cmp(&b.folder))
    });
    all.truncate(limit);
    all
}

#[cfg(test)]
mod tests {
    use super::*;

    fn filters() -> SearchFilters {
        SearchFilters::default()
    }

    fn folder(path: &str, role: Option<SpecialRole>, selectable: bool) -> Folder {
        Folder {
            path: path.into(),
            name: path.into(),
            delimiter: Some("/".into()),
            role,
            selectable,
        }
    }

    fn msg(uid: u32, date: &str) -> MessageSummary {
        MessageSummary {
            uid,
            subject: format!("s{uid}"),
            from: vec![],
            to: vec![],
            date: Some(date.into()),
            seen: false,
            flagged: false,
            answered: false,
            size: 0,
            preview: None,
            sender_verified: false,
        }
    }

    fn hits(
        account: &str,
        folder: &str,
        validity: u32,
        messages: Vec<MessageSummary>,
    ) -> FolderHits {
        let len = messages.len() as u32;
        FolderHits {
            account_id: account.into(),
            folder: folder.into(),
            uid_validity: Some(validity),
            found: len,
            messages,
            capped: false,
            scanned: len,
        }
    }

    #[test]
    fn query_only_searches_text() {
        assert_eq!(
            build_criteria("  invoice ", &filters()).unwrap(),
            "CHARSET UTF-8 TEXT \"invoice\""
        );
    }

    #[test]
    fn every_filter_is_combined_and_quoted() {
        let f = SearchFilters {
            from: Some("a\"b".into()),
            since: Some("2025-07-01".into()),
            has_attachments: true,
            unread: true,
        };
        assert_eq!(
            build_criteria("hola", &f).unwrap(),
            "CHARSET UTF-8 UNSEEN SINCE 1-Jul-2025 FROM \"a\\\"b\" HEADER Content-Type \"multipart/mixed\" TEXT \"hola\""
        );
    }

    #[test]
    fn filters_alone_are_enough_and_blank_ones_are_ignored() {
        let f = SearchFilters {
            from: Some("  ".into()),
            since: Some("".into()),
            unread: true,
            ..filters()
        };
        assert_eq!(build_criteria("", &f).unwrap(), "CHARSET UTF-8 UNSEEN");
    }

    #[test]
    fn nothing_to_search_is_rejected() {
        assert!(matches!(
            build_criteria("  ", &filters()),
            Err(AppError::Rejected {
                code: invalid::SEARCH_EMPTY,
                ..
            })
        ));
    }

    #[test]
    fn dates_are_validated_and_use_english_months() {
        assert_eq!(imap_date("2025-12-31").unwrap(), "31-Dec-2025");
        assert_eq!(imap_date("2025-02-09").unwrap(), "9-Feb-2025");
        assert!(imap_date("01/07/2025").is_err());
        assert!(imap_date("2025-13-01").is_err());
        let bad = SearchFilters {
            since: Some("x\" ALL".into()),
            ..filters()
        };
        assert!(
            build_criteria("q", &bad).is_err(),
            "a date can never inject criteria"
        );
    }

    #[test]
    fn line_breaks_cannot_split_the_command() {
        let c = build_criteria("a\r\nb", &filters()).unwrap();
        assert!(!c.contains('\r') && !c.contains('\n'));
    }

    #[test]
    fn inbox_scope_searches_only_the_inbox() {
        let folders = [
            folder("INBOX", Some(SpecialRole::Inbox), true),
            folder("Work", None, true),
        ];
        assert_eq!(folders_to_search(&folders, SearchScope::Inboxes), ["INBOX"]);
    }

    #[test]
    fn all_scope_skips_unselectable_trash_junk_and_all_mail() {
        let folders = [
            folder("INBOX", Some(SpecialRole::Inbox), true),
            folder("Work", None, true),
            folder("[Gmail]", None, false),
            folder("Trash", Some(SpecialRole::Trash), true),
            folder("Spam", Some(SpecialRole::Junk), true),
            folder("[Gmail]/All Mail", Some(SpecialRole::All), true),
            folder("Sent", Some(SpecialRole::Sent), true),
        ];
        assert_eq!(
            folders_to_search(&folders, SearchScope::All),
            ["INBOX", "Work", "Sent"]
        );
    }

    #[test]
    fn all_scope_always_includes_the_inbox() {
        assert_eq!(
            folders_to_search(&[folder("Work", None, true)], SearchScope::All),
            ["INBOX", "Work"]
        );
    }

    #[test]
    fn scope_and_filters_parse_from_the_interface() {
        assert_eq!(
            serde_json::from_str::<SearchScope>("\"inboxes\"").unwrap(),
            SearchScope::Inboxes
        );
        assert_eq!(
            serde_json::from_str::<SearchScope>("\"all\"").unwrap(),
            SearchScope::All
        );
        assert!(serde_json::from_str::<SearchScope>("\"everything\"").is_err());
        let f: SearchFilters =
            serde_json::from_str(r#"{"from":"ana","hasAttachments":true}"#).unwrap();
        assert_eq!(
            f,
            SearchFilters {
                from: Some("ana".into()),
                has_attachments: true,
                ..filters()
            }
        );
        assert_eq!(
            serde_json::from_str::<SearchFilters>("{}").unwrap(),
            filters()
        );
    }

    #[test]
    fn merge_orders_newest_first_across_folders_and_keeps_identity() {
        let a = hits("a", "INBOX", 7, vec![msg(2, "2025-07-01T00:00:00Z")]);
        let b = hits(
            "b",
            "Work",
            9,
            vec![
                msg(5, "2025-07-03T00:00:00Z"),
                msg(4, "2025-06-01T00:00:00Z"),
            ],
        );
        let merged = merge_hits(vec![a, b], 10);
        let ids: Vec<_> = merged
            .iter()
            .map(|m| {
                (
                    m.account_id.as_str(),
                    m.folder.as_str(),
                    m.summary.uid,
                    m.uid_validity,
                )
            })
            .collect();
        assert_eq!(
            ids,
            [
                ("b", "Work", 5, Some(9)),
                ("a", "INBOX", 2, Some(7)),
                ("b", "Work", 4, Some(9))
            ]
        );
    }

    #[test]
    fn merge_caps_the_total() {
        let many: Vec<_> = (1..=300).map(|i| msg(i, "2025-07-01T00:00:00Z")).collect();
        let merged = merge_hits(vec![hits("a", "INBOX", 1, many)], MAX_RESULTS);
        assert_eq!(merged.len(), MAX_RESULTS);
        assert_eq!(merged[0].summary.uid, 300, "higher UIDs win ties");
    }

    #[test]
    fn same_uid_in_different_folders_stays_distinct_and_ordered() {
        let a = hits("a", "INBOX", 1, vec![msg(1, "2025-07-01T00:00:00Z")]);
        let b = hits("a", "Archive", 2, vec![msg(1, "2025-07-01T00:00:00Z")]);
        let merged = merge_hits(vec![a, b], 10);
        assert_eq!(
            merged.iter().map(|m| m.folder.as_str()).collect::<Vec<_>>(),
            ["Archive", "INBOX"]
        );
    }
}
