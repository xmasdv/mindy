//! Subscriptions management: RFC 2369 / RFC 8058 `List-Unsubscribe` parsing,
//! safe one-click HTTPS POST execution, header-index subscription grouping,
//! and sweep target selection.

use std::collections::{HashMap, HashSet};
use std::time::Duration;

use serde::{Deserialize, Serialize};

use crate::cache::StoredRow;
use crate::error::{AppError, AppResult};
use crate::message_ref::MessageRef;
use crate::model::Address;
use crate::os_open::{MailtoDraft, parse_mailto};
use crate::rules::Rule;
use crate::safe_http::{self, Policy};
use crate::trusted::{SenderCheck, SenderState, header_values};

/// Required RFC 8058 `List-Unsubscribe-Post` header value.
pub const ONE_CLICK_HEADER_VALUE: &str = "List-Unsubscribe=One-Click";
/// Required RFC 8058 POST request body.
pub const ONE_CLICK_BODY: &str = "List-Unsubscribe=One-Click";
/// Max response body bytes read from an unsubscribe endpoint.
const ONE_CLICK_MAX_BYTES: usize = 64 * 1024;
/// Overall timeout for a one-click unsubscribe POST.
const ONE_CLICK_TIMEOUT: Duration = Duration::from_secs(15);

/// Parsed `List-Unsubscribe` / `List-Unsubscribe-Post` information for a message.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(test, derive(ts_rs::TS))]
pub struct UnsubscribeInfo {
    /// First valid `https://` URI from `List-Unsubscribe`, if any.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(test, ts(optional))]
    pub https_url: Option<String>,
    /// Destination host of `https_url`, shown in confirmation dialogs.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(test, ts(optional))]
    pub https_host: Option<String>,
    /// First valid `mailto:` target from `List-Unsubscribe`, if any.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(test, ts(optional))]
    pub mailto: Option<MailtoDraft>,
    /// True when `List-Unsubscribe-Post: List-Unsubscribe=One-Click` is present
    /// alongside a valid `https://` URI.
    pub one_click: bool,
    /// True when Mindy allows in-app one-click POST for this message: requires
    /// `one_click`, not in Junk, and a verified sender (`SenderState::Verified`).
    pub one_click_allowed: bool,
}

/// One grouped mailing list / subscription sender built from the local header index.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(test, derive(ts_rs::TS))]
pub struct SubscriptionGroup {
    /// Stable group identifier (`<accountId>::list:<id>` or `<accountId>::from:<email>`).
    pub key: String,
    pub account_id: String,
    /// Display name (List-Id description, sender display name, or sender email).
    pub name: String,
    /// Primary sender email address (lowercase).
    pub sender_email: String,
    /// Raw `List-Id` value when grouped by `List-Id`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(test, ts(optional))]
    pub list_id: Option<String>,
    /// Number of indexed messages in this group.
    pub message_count: u32,
    /// RFC 3339 date of the newest message in this group, if known.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(test, ts(optional))]
    pub latest_date: Option<String>,
    /// Newest indexed message in this group (used as the target for one-click unsubscribe).
    pub sample_message: MessageRef,
    /// Parsed unsubscribe metadata from the newest message carrying `List-Unsubscribe`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(test, ts(optional))]
    pub unsubscribe: Option<UnsubscribeInfo>,
    /// True when the sender already has an enabled Junk block rule in this account.
    pub blocked: bool,
}

/// Subscriptions list returned to the UI.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(test, derive(ts_rs::TS))]
pub struct SubscriptionsList {
    pub groups: Vec<SubscriptionGroup>,
    pub index_enabled: bool,
}

/// Outcome of blocking a sender (creates at most one deduplicated rule).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(test, derive(ts_rs::TS))]
pub struct BlockSenderResult {
    pub rule: Rule,
    pub created: bool,
}

/// Server-backed preview of a sender sweep before the user confirms.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(test, derive(ts_rs::TS))]
pub struct SweepPreview {
    pub account_id: String,
    pub sender_email: String,
    /// Exact count of matching messages found on the server.
    pub total_count: u32,
    /// Matching messages bound to their folder UIDVALIDITY, newest first.
    pub messages: Vec<MessageRef>,
    /// False if a very large folder hit the IMAP search scan cap.
    pub complete: bool,
}

/// Action to execute for a confirmed sender sweep.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
#[cfg_attr(test, derive(ts_rs::TS))]
pub enum SweepAction {
    Delete,
    Move {
        #[serde(rename = "targetFolder")]
        target_folder: String,
    },
}

/// Result of executing a confirmed sender sweep.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(test, derive(ts_rs::TS))]
pub struct SweepResult {
    pub affected: u32,
    pub kept_latest: bool,
}

// ---------------------------------------------------------------------------
// List-Unsubscribe parsing (RFC 2369 / RFC 8058)
// ---------------------------------------------------------------------------

/// Extracts all `<...>` angle-bracketed URI tokens from a `List-Unsubscribe`
/// header value, ignoring RFC 5322 comments outside angle brackets and skipping
/// unclosed or nested brackets.
fn extract_angle_uris(header: &str) -> Vec<&str> {
    let mut out = Vec::new();
    let bytes = header.as_bytes();
    let mut i = 0;
    let mut comment_depth: usize = 0;
    while i < bytes.len() {
        match bytes[i] {
            b'\\' if comment_depth > 0 => {
                i = (i + 2).min(bytes.len());
            }
            b'(' => {
                comment_depth += 1;
                i += 1;
            }
            b')' if comment_depth > 0 => {
                comment_depth -= 1;
                i += 1;
            }
            b'<' if comment_depth == 0 => {
                let start = i + 1;
                let mut end = start;
                let mut closed = false;
                while end < bytes.len() {
                    if bytes[end] == b'>' {
                        closed = true;
                        break;
                    }
                    if bytes[end] == b'<' {
                        // Malformed nested `<`; discard the unclosed prefix and restart here.
                        break;
                    }
                    end += 1;
                }
                if closed {
                    out.push(&header[start..end]);
                    i = end + 1;
                } else {
                    i = end;
                }
            }
            _ => {
                i += 1;
            }
        }
    }
    out
}

/// Parses a `List-Unsubscribe` header value together with whether
/// `List-Unsubscribe-Post: List-Unsubscribe=One-Click` is present and whether
/// the message is eligible for in-app one-click POST (not in Junk and verified).
pub fn parse_list_unsubscribe(
    list_unsubscribe: Option<&str>,
    one_click_header: bool,
    one_click_eligible: bool,
) -> Option<UnsubscribeInfo> {
    let raw = list_unsubscribe?;
    let mut https_url: Option<String> = None;
    let mut https_host: Option<String> = None;
    let mut mailto: Option<MailtoDraft> = None;

    for token in extract_angle_uris(raw) {
        let candidate = token.trim();
        if candidate.is_empty() || candidate.chars().any(char::is_control) {
            continue;
        }
        if candidate
            .get(..7)
            .is_some_and(|prefix| prefix.eq_ignore_ascii_case("mailto:"))
        {
            if mailto.is_none()
                && let Some(draft) = parse_mailto(candidate)
                && !draft.to.is_empty()
            {
                mailto = Some(draft);
            }
            continue;
        }
        if https_url.is_none()
            && let Ok(parsed) = url::Url::parse(candidate)
            && parsed.scheme() == "https"
            && parsed.username().is_empty()
            && parsed.password().is_none()
            && let Some(host) = parsed.host_str()
        {
            let host = host.trim_end_matches('.').to_ascii_lowercase();
            if !host.is_empty() {
                https_url = Some(parsed.to_string());
                https_host = Some(host);
            }
        }
    }

    if https_url.is_none() && mailto.is_none() {
        return None;
    }

    let one_click = one_click_header && https_url.is_some();
    let one_click_allowed = one_click && one_click_eligible;

    Some(UnsubscribeInfo {
        https_url,
        https_host,
        mailto,
        one_click,
        one_click_allowed,
    })
}

/// Parses `List-Unsubscribe` and `List-Unsubscribe-Post` directly from a raw
/// RFC 5322 message (or header block).
pub fn parse_message_unsubscribe(
    raw: &[u8],
    in_junk: bool,
    sender_state: &SenderState,
) -> Option<UnsubscribeInfo> {
    let list_unsub = header_values(raw, "list-unsubscribe").into_iter().next();
    let one_click_header = header_values(raw, "list-unsubscribe-post")
        .into_iter()
        .next()
        .is_some_and(|v| v.trim() == ONE_CLICK_HEADER_VALUE);
    let one_click_eligible = !in_junk && matches!(sender_state, SenderState::Verified { .. });
    parse_list_unsubscribe(list_unsub.as_deref(), one_click_header, one_click_eligible)
}

// ---------------------------------------------------------------------------
// RFC 8058 One-Click Unsubscribe HTTPS POST
// ---------------------------------------------------------------------------

/// Production HTTP policy for one-click unsubscribe: HTTPS only, public
/// internet destinations only (no loopback/private/link-local), no cookies,
/// no proxy, bounded redirects, timeout and size cap.
pub fn one_click_policy() -> Policy {
    Policy::new(ONE_CLICK_MAX_BYTES, ONE_CLICK_TIMEOUT)
}

/// Executes an RFC 8058 one-click unsubscribe POST for a raw message after
/// enforcing every security precondition:
/// 1. Message is NOT in Junk/Spam.
/// 2. Sender is verified (`SenderState::Verified`, i.e. DMARC pass + not spoofed).
/// 3. `List-Unsubscribe-Post` is `List-Unsubscribe=One-Click`.
/// 4. Target URI is `https://` (or allowed by `policy`) and passes `safe_http::post_form`
///    (public IP check, DNS pinning, redirect vetting, no cookies, exact body).
///
/// Returns the destination host that accepted the POST.
pub async fn execute_one_click_with_policy(
    raw: &[u8],
    in_junk: bool,
    check: &SenderCheck,
    policy: &Policy,
) -> AppResult<String> {
    if in_junk {
        return Err(AppError::Refused(
            "One-click unsubscribe is not allowed for messages in Junk".into(),
        ));
    }
    if !matches!(check.state(), SenderState::Verified { .. }) {
        return Err(AppError::Refused(
            "One-click unsubscribe requires a verified sender".into(),
        ));
    }
    let one_click_header = header_values(raw, "list-unsubscribe-post")
        .into_iter()
        .next()
        .is_some_and(|v| v.trim() == ONE_CLICK_HEADER_VALUE);
    if !one_click_header {
        return Err(AppError::Refused(
            "This message does not support RFC 8058 one-click unsubscribe".into(),
        ));
    }
    let list_unsub = header_values(raw, "list-unsubscribe")
        .into_iter()
        .next()
        .ok_or_else(|| AppError::Refused("This message has no List-Unsubscribe header".into()))?;

    // Find the first HTTP(S) URI inside `<...>` so we can hand it to `safe_http::post_form`
    // (which enforces `https_only` in production while allowing loopback tests to inject
    // a custom `DestinationPolicy`).
    let target = extract_angle_uris(&list_unsub)
        .into_iter()
        .map(str::trim)
        .find_map(|token| {
            if token.is_empty() || token.chars().any(char::is_control) {
                return None;
            }
            let parsed = url::Url::parse(token).ok()?;
            matches!(parsed.scheme(), "https" | "http").then_some(parsed)
        })
        .ok_or_else(|| AppError::Refused("No valid https unsubscribe URL was found".into()))?;

    // Explicitly refuse plain http unless the test destination policy allows it.
    if target.scheme() != "https" && !policy.destinations.plain_http(&target) {
        return Err(AppError::Refused(
            "Only https addresses are supported for one-click unsubscribe".into(),
        ));
    }

    let host = target
        .host_str()
        .map(|h| h.trim_end_matches('.').to_ascii_lowercase())
        .ok_or_else(|| AppError::Refused("Invalid unsubscribe destination host".into()))?;

    safe_http::post_form(target.as_str(), ONE_CLICK_BODY, policy).await?;
    Ok(host)
}

/// Production entry point for RFC 8058 one-click unsubscribe using
/// [`one_click_policy`] (`PublicInternet`, `https_only = true`).
pub async fn execute_one_click(
    raw: &[u8],
    in_junk: bool,
    check: &SenderCheck,
) -> AppResult<String> {
    execute_one_click_with_policy(raw, in_junk, check, &one_click_policy()).await
}

// ---------------------------------------------------------------------------
// Subscriptions grouping from the local header index
// ---------------------------------------------------------------------------

/// Parses a `List-Id` header into `(optional display name, normalized identifier)`.
/// Example: `Weekly News <news.example.com>` -> `(Some("Weekly News"), "news.example.com")`.
pub fn parse_list_id(raw: &str) -> (Option<String>, String) {
    let trimmed = raw.trim();
    if let (Some(open), Some(close)) = (trimmed.find('<'), trimmed.rfind('>'))
        && open < close
    {
        let id = trimmed[open + 1..close].trim().to_ascii_lowercase();
        let label = trimmed[..open].trim().trim_matches('"').trim();
        let display = (!label.is_empty()).then(|| label.to_string());
        if !id.is_empty() {
            return (display, id);
        }
    }
    (None, trimmed.to_ascii_lowercase())
}

/// Returns true when `a` is strictly newer than `b` by RFC 3339 date string
/// (or by UID when dates are equal or absent).
fn is_newer(date_a: Option<&str>, uid_a: u32, date_b: Option<&str>, uid_b: u32) -> bool {
    match (date_a, date_b) {
        (Some(a), Some(b)) if a != b => a > b,
        (Some(_), None) => true,
        (None, Some(_)) => false,
        _ => uid_a > uid_b,
    }
}

struct GroupAcc {
    key: String,
    account_id: String,
    name: String,
    has_list_display_name: bool,
    sender_email: String,
    list_id: Option<String>,
    message_count: u32,
    latest_date: Option<String>,
    latest_uid: u32,
    sample_message: MessageRef,
    unsubscribe: Option<UnsubscribeInfo>,
    unsubscribe_date: Option<String>,
    unsubscribe_uid: u32,
    blocked: bool,
}

/// Cached rows for one folder of an account: `(folder_path, uid_validity, rows)`.
pub type CachedFolderRows = (String, u32, Vec<StoredRow>);

/// Per-account input to [`build_subscriptions`].
pub struct AccountSubscriptionsInput {
    pub account_id: String,
    pub folders: Vec<CachedFolderRows>,
    pub blocked_senders: HashSet<String>,
}

/// Groups indexed messages by `List-Id` (falling back to sender email when
/// `List-Unsubscribe` is present without `List-Id`), sorted by message volume
/// descending, then newest date descending, then name ascending.
pub fn build_subscriptions(accounts: &[AccountSubscriptionsInput]) -> Vec<SubscriptionGroup> {
    let mut groups: HashMap<String, GroupAcc> = HashMap::new();

    for input in accounts {
        let account_id = &input.account_id;
        let folders = &input.folders;
        let blocked_senders = &input.blocked_senders;
        for (folder, uid_validity, rows) in folders {
            for row in rows {
                if row.list_id.is_none() && row.list_unsubscribe.is_none() {
                    continue;
                }
                let Some(from) = row.from.first() else {
                    continue;
                };
                let sender_email = from.email.trim().to_ascii_lowercase();
                if sender_email.is_empty() {
                    continue;
                }
                let sender_name = from
                    .name
                    .as_deref()
                    .map(str::trim)
                    .filter(|n| !n.is_empty())
                    .map(str::to_string);

                let (key, list_display, list_id_raw) = match row
                    .list_id
                    .as_deref()
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                {
                    Some(raw_list_id) => {
                        let (display, norm_id) = parse_list_id(raw_list_id);
                        (
                            format!("{account_id}::list:{norm_id}"),
                            display,
                            Some(raw_list_id.to_string()),
                        )
                    }
                    None => (format!("{account_id}::from:{sender_email}"), None, None),
                };

                let one_click_eligible = match &row.sender_state {
                    Some(state) => matches!(state, SenderState::Verified { .. }),
                    None => row.sender_verified,
                };
                let unsub = parse_list_unsubscribe(
                    row.list_unsubscribe.as_deref(),
                    row.list_unsubscribe_one_click,
                    one_click_eligible,
                );
                let msg_ref = MessageRef {
                    account_id: account_id.clone(),
                    folder: folder.clone(),
                    uid_validity: *uid_validity,
                    uid: row.uid,
                };
                let blocked = blocked_senders.contains(&sender_email);

                match groups.get_mut(&key) {
                    Some(acc) => {
                        acc.message_count = acc.message_count.saturating_add(1);
                        acc.blocked |= blocked;
                        if !acc.has_list_display_name
                            && let Some(display) = list_display
                        {
                            acc.name = display;
                            acc.has_list_display_name = true;
                        }
                        if is_newer(
                            row.date.as_deref(),
                            row.uid,
                            acc.latest_date.as_deref(),
                            acc.latest_uid,
                        ) {
                            acc.latest_date = row.date.clone();
                            acc.latest_uid = row.uid;
                            acc.sample_message = msg_ref.clone();
                            acc.sender_email = sender_email;
                            if !acc.has_list_display_name
                                && let Some(name) = sender_name
                            {
                                acc.name = name;
                            }
                        }
                        if let Some(info) = unsub
                            && (acc.unsubscribe.is_none()
                                || is_newer(
                                    row.date.as_deref(),
                                    row.uid,
                                    acc.unsubscribe_date.as_deref(),
                                    acc.unsubscribe_uid,
                                ))
                        {
                            acc.unsubscribe = Some(info);
                            acc.unsubscribe_date = row.date.clone();
                            acc.unsubscribe_uid = row.uid;
                            acc.sample_message = msg_ref;
                        }
                    }
                    None => {
                        let has_list_display_name = list_display.is_some();
                        let name = list_display
                            .or(sender_name)
                            .unwrap_or_else(|| sender_email.clone());
                        groups.insert(
                            key.clone(),
                            GroupAcc {
                                key,
                                account_id: account_id.clone(),
                                name,
                                has_list_display_name,
                                sender_email,
                                list_id: list_id_raw,
                                message_count: 1,
                                latest_date: row.date.clone(),
                                latest_uid: row.uid,
                                sample_message: msg_ref,
                                unsubscribe_date: unsub.as_ref().and_then(|_| row.date.clone()),
                                unsubscribe_uid: if unsub.is_some() { row.uid } else { 0 },
                                unsubscribe: unsub,
                                blocked,
                            },
                        );
                    }
                }
            }
        }
    }

    let mut result: Vec<SubscriptionGroup> = groups
        .into_values()
        .map(|acc| SubscriptionGroup {
            key: acc.key,
            account_id: acc.account_id,
            name: acc.name,
            sender_email: acc.sender_email,
            list_id: acc.list_id,
            message_count: acc.message_count,
            latest_date: acc.latest_date,
            sample_message: acc.sample_message,
            unsubscribe: acc.unsubscribe,
            blocked: acc.blocked,
        })
        .collect();

    result.sort_by(|a, b| {
        b.message_count
            .cmp(&a.message_count)
            .then_with(|| b.latest_date.cmp(&a.latest_date))
            .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
    });
    result
}

// ---------------------------------------------------------------------------
// Sweep helpers
// ---------------------------------------------------------------------------

/// Returns true when `from` contains an address whose email matches
/// `sender_email` exactly (case-insensitive). Used to filter IMAP `SEARCH FROM`
/// substring matches so sweep only targets the exact sender.
pub fn matches_exact_sender(from: &[Address], sender_email: &str) -> bool {
    let wanted = sender_email.trim();
    !wanted.is_empty()
        && from
            .iter()
            .any(|a| a.email.trim().eq_ignore_ascii_case(wanted))
}

/// Selects the target messages for a sweep execution. `messages` is expected
/// newest-first; when `keep_latest` is true, the single newest message is kept
/// and all older messages are returned.
pub fn select_sweep_targets(messages: &[MessageRef], keep_latest: bool) -> Vec<MessageRef> {
    if keep_latest {
        messages.iter().skip(1).cloned().collect()
    } else {
        messages.to_vec()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::safe_http::test_destinations::Loopback;
    use crate::test_support::fake_http::{Reply, counting_listener, serve_recording};
    use std::sync::atomic::Ordering;

    fn verified_raw(list_unsub: &str, post_header: Option<&str>) -> Vec<u8> {
        let mut raw = String::from(
            "Authentication-Results: mx.receiver.example; dmarc=pass header.from=news.example.com\r\n\
             From: News <news@news.example.com>\r\n\
             Subject: Weekly digest\r\n",
        );
        raw.push_str(&format!("List-Unsubscribe: {list_unsub}\r\n"));
        if let Some(post) = post_header {
            raw.push_str(&format!("List-Unsubscribe-Post: {post}\r\n"));
        }
        raw.push_str("\r\nHello\r\n");
        raw.into_bytes()
    }

    fn unverified_raw(list_unsub: &str, post_header: Option<&str>) -> Vec<u8> {
        let mut raw = String::from(
            "Authentication-Results: mx.receiver.example; dmarc=fail header.from=news.example.com\r\n\
             From: News <news@news.example.com>\r\n\
             Subject: Weekly digest\r\n",
        );
        raw.push_str(&format!("List-Unsubscribe: {list_unsub}\r\n"));
        if let Some(post) = post_header {
            raw.push_str(&format!("List-Unsubscribe-Post: {post}\r\n"));
        }
        raw.push_str("\r\nHello\r\n");
        raw.into_bytes()
    }

    #[test]
    fn parses_multiple_uris_with_one_click() {
        let header = "<mailto:unsub@news.example.com?subject=unsubscribe>, <https://unsub.news.example.com/optout?id=42>";
        let info = parse_list_unsubscribe(Some(header), true, true).unwrap();
        assert_eq!(
            info.https_url.as_deref(),
            Some("https://unsub.news.example.com/optout?id=42")
        );
        assert_eq!(info.https_host.as_deref(), Some("unsub.news.example.com"));
        assert_eq!(
            info.mailto.as_ref().map(|m| m.to.clone()),
            Some(vec!["unsub@news.example.com".to_string()])
        );
        assert_eq!(
            info.mailto.as_ref().map(|m| m.subject.clone()),
            Some("unsubscribe".to_string())
        );
        assert!(info.one_click);
        assert!(info.one_click_allowed);
    }

    #[test]
    fn parses_mailto_only_and_https_only_variants() {
        let mailto_only =
            parse_list_unsubscribe(Some("<mailto:leave@lists.example.org>"), false, true).unwrap();
        assert!(mailto_only.https_url.is_none());
        assert!(mailto_only.mailto.is_some());
        assert!(!mailto_only.one_click);
        assert!(!mailto_only.one_click_allowed);

        let https_only =
            parse_list_unsubscribe(Some("<https://lists.example.org/u/1>"), false, true).unwrap();
        assert_eq!(
            https_only.https_url.as_deref(),
            Some("https://lists.example.org/u/1")
        );
        assert!(https_only.mailto.is_none());
        assert!(!https_only.one_click);
        assert!(!https_only.one_click_allowed);
    }

    #[test]
    fn ignores_malformed_http_and_comment_wrapped_values() {
        // Plain http:// and javascript: are ignored; valid https:// after malformed token is picked.
        let messy = "(comment with <https://ignored.example>) <http://insecure.example/u>, <javascript:alert(1)>, <unclosed, <https://safe.example.com/u?k=1>";
        let info = parse_list_unsubscribe(Some(messy), true, true).unwrap();
        assert_eq!(
            info.https_url.as_deref(),
            Some("https://safe.example.com/u?k=1")
        );
        assert_eq!(info.https_host.as_deref(), Some("safe.example.com"));
        assert!(info.one_click);

        // Only malformed or plain http values -> None.
        assert!(parse_list_unsubscribe(Some("<http://plain.example/u>"), true, true).is_none());
        assert!(
            parse_list_unsubscribe(Some("not-bracketed https://a.example"), true, true).is_none()
        );
        assert!(
            parse_list_unsubscribe(Some("<https://user:pass@a.example/u>"), true, true).is_none()
        );
    }

    #[test]
    fn one_click_allowed_is_false_when_not_eligible() {
        let info =
            parse_list_unsubscribe(Some("<https://safe.example.com/u>"), true, false).unwrap();
        assert!(info.one_click);
        assert!(!info.one_click_allowed);
    }

    #[tokio::test]
    async fn one_click_post_refused_for_unverified_sender_with_zero_hits() {
        let (base, hits, _) = serve_recording(vec![("/u", Reply::text(b"ok"))]).await;
        let raw = unverified_raw(&format!("<{base}/u>"), Some(ONE_CLICK_HEADER_VALUE));
        let check = SenderCheck::from_headers(&raw, false, Some("mx.receiver.example"));
        let policy =
            Policy::new(ONE_CLICK_MAX_BYTES, ONE_CLICK_TIMEOUT).with_destinations(Loopback::rule());

        let err = execute_one_click_with_policy(&raw, false, &check, &policy)
            .await
            .unwrap_err();
        assert!(matches!(err, AppError::Refused(_)));
        assert_eq!(hits.load(Ordering::SeqCst), 0);
    }

    #[tokio::test]
    async fn one_click_post_refused_in_junk_folder_with_zero_hits() {
        let (base, hits, _) = serve_recording(vec![("/u", Reply::text(b"ok"))]).await;
        let raw = verified_raw(&format!("<{base}/u>"), Some(ONE_CLICK_HEADER_VALUE));
        let check = SenderCheck::from_headers(&raw, true, Some("mx.receiver.example"));
        let policy =
            Policy::new(ONE_CLICK_MAX_BYTES, ONE_CLICK_TIMEOUT).with_destinations(Loopback::rule());

        let err = execute_one_click_with_policy(&raw, true, &check, &policy)
            .await
            .unwrap_err();
        assert!(matches!(err, AppError::Refused(_)));
        assert_eq!(hits.load(Ordering::SeqCst), 0);
    }

    #[tokio::test]
    async fn one_click_post_refused_for_plain_http_with_zero_hits() {
        let (port, hits) = counting_listener().await;
        let raw = verified_raw(
            &format!("<http://127.0.0.1:{port}/u>"),
            Some(ONE_CLICK_HEADER_VALUE),
        );
        let check = SenderCheck::from_headers(&raw, false, Some("mx.receiver.example"));

        let err = execute_one_click(&raw, false, &check).await.unwrap_err();
        assert!(matches!(err, AppError::Refused(_)));
        assert_eq!(hits.load(Ordering::SeqCst), 0);
    }

    #[tokio::test]
    async fn one_click_post_refused_for_loopback_and_private_ip_with_zero_hits() {
        let (port, hits) = counting_listener().await;
        let raw_loopback = verified_raw(
            &format!("<https://127.0.0.1:{port}/u>"),
            Some(ONE_CLICK_HEADER_VALUE),
        );
        let check_loopback =
            SenderCheck::from_headers(&raw_loopback, false, Some("mx.receiver.example"));
        let err = execute_one_click(&raw_loopback, false, &check_loopback)
            .await
            .unwrap_err();
        assert!(matches!(err, AppError::Refused(_)));
        assert_eq!(hits.load(Ordering::SeqCst), 0);

        let raw_private = verified_raw("<https://10.0.0.5/u>", Some(ONE_CLICK_HEADER_VALUE));
        let check_private =
            SenderCheck::from_headers(&raw_private, false, Some("mx.receiver.example"));
        let err = execute_one_click(&raw_private, false, &check_private)
            .await
            .unwrap_err();
        assert!(matches!(err, AppError::Refused(_)));
    }

    #[tokio::test]
    async fn one_click_post_sends_exact_rfc8058_body_when_verified() {
        let (base, hits, requests) = serve_recording(vec![("/u", Reply::text(b"ok"))]).await;
        let raw = verified_raw(&format!("<{base}/u>"), Some(ONE_CLICK_HEADER_VALUE));
        let check = SenderCheck::from_headers(&raw, false, Some("mx.receiver.example"));
        let policy =
            Policy::new(ONE_CLICK_MAX_BYTES, ONE_CLICK_TIMEOUT).with_destinations(Loopback::rule());

        let host = execute_one_click_with_policy(&raw, false, &check, &policy)
            .await
            .unwrap();
        assert_eq!(host, "127.0.0.1");
        assert_eq!(hits.load(Ordering::SeqCst), 1);
        let req = requests.lock().unwrap()[0].clone();
        assert!(req.starts_with("POST /u HTTP/1.1\r\n"));
        assert!(
            req.to_ascii_lowercase()
                .contains("content-type: application/x-www-form-urlencoded")
        );
        assert!(!req.to_ascii_lowercase().contains("\r\ncookie:"));
        assert!(req.ends_with(ONE_CLICK_BODY));
    }

    #[test]
    fn sweep_targets_only_exact_sender_and_respects_keep_latest() {
        let sender_a = vec![Address {
            name: Some("News".into()),
            email: "news@example.com".into(),
        }];
        let sender_b = vec![Address {
            name: Some("Other".into()),
            email: "other-news@example.com".into(),
        }];
        assert!(matches_exact_sender(&sender_a, "NEWS@example.com"));
        assert!(!matches_exact_sender(&sender_b, "news@example.com"));

        let refs = vec![
            MessageRef {
                account_id: "acc-1".into(),
                folder: "INBOX".into(),
                uid_validity: 1,
                uid: 30,
            },
            MessageRef {
                account_id: "acc-1".into(),
                folder: "INBOX".into(),
                uid_validity: 1,
                uid: 20,
            },
            MessageRef {
                account_id: "acc-1".into(),
                folder: "INBOX".into(),
                uid_validity: 1,
                uid: 10,
            },
        ];
        assert_eq!(select_sweep_targets(&refs, false).len(), 3);
        let kept = select_sweep_targets(&refs, true);
        assert_eq!(kept.len(), 2);
        assert_eq!(kept[0].uid, 20);
        assert_eq!(kept[1].uid, 10);
    }

    #[test]
    fn block_sender_creates_single_deduplicated_rule() {
        let dir = std::env::temp_dir().join(format!("mindy-sub-test-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let store = crate::rules::RuleStore::new(&dir);
        let (first, created1) = store.block_sender("acc-1", "News@Example.com").unwrap();
        assert!(created1);
        assert_eq!(first.conditions[0].value, "news@example.com");
        assert_eq!(first.actions, vec![crate::rules::Action::Junk]);

        let (second, created2) = store.block_sender("acc-1", "news@example.com").unwrap();
        assert!(!created2);
        assert_eq!(second.id, first.id);
        assert_eq!(store.list("acc-1").unwrap().len(), 1);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn build_subscriptions_groups_and_sorts_by_volume() {
        let row = |uid: u32, email: &str, list_id: Option<&str>, date: &str| StoredRow {
            uid,
            from: vec![Address {
                name: Some("Sender".into()),
                email: email.into(),
            }],
            subject: "Hi".into(),
            date: Some(date.into()),
            seen: true,
            flagged: false,
            answered: false,
            preview: None,
            sender_verified: true,
            message_id: None,
            in_reply_to: None,
            references: Vec::new(),
            list_id: list_id.map(str::to_string),
            list_unsubscribe: Some("<https://unsub.example.com/u>".into()),
            list_unsubscribe_one_click: true,
            keywords: Vec::new(),
            gm_thread_id: None,
            sender_state: Some(SenderState::Verified {
                domain: "example.com".into(),
            }),
        };

        let rows = vec![
            row(
                1,
                "a@example.com",
                Some("Alpha <alpha.example.com>"),
                "2026-01-01T00:00:00Z",
            ),
            row(
                2,
                "b@example.com",
                Some("Beta <beta.example.com>"),
                "2026-01-02T00:00:00Z",
            ),
            row(
                3,
                "b@example.com",
                Some("Beta <beta.example.com>"),
                "2026-01-03T00:00:00Z",
            ),
        ];
        let mut blocked = HashSet::new();
        blocked.insert("a@example.com".to_string());

        let groups = build_subscriptions(&[AccountSubscriptionsInput {
            account_id: "acc-1".into(),
            folders: vec![("INBOX".into(), 10, rows)],
            blocked_senders: blocked,
        }]);
        assert_eq!(groups.len(), 2);
        assert_eq!(groups[0].name, "Beta");
        assert_eq!(groups[0].message_count, 2);
        assert!(!groups[0].blocked);
        assert_eq!(groups[1].name, "Alpha");
        assert_eq!(groups[1].message_count, 1);
        assert!(groups[1].blocked);
    }
}
