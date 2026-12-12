//! Bounded preview-slice fetching for message summaries.

use async_imap::Session;

use super::bound::uid_fetch_all;
use super::{Stream, uid_set};
use crate::error::{AppError, AppResult};
use crate::model::MessageSummary;

/// Distinct-section FETCH commands allowed per round (hard cap), so a page
/// never costs an unbounded number of round trips. Sections are processed in
/// order, so one round covers up to 32 distinct sections, far more than a page
/// of real mail has; any beyond that stay unknown (`None`) and are retried.
const MAX_PREVIEW_GROUPS: usize = 32;

pub(super) fn part_node(
    bs: &async_imap::imap_proto::BodyStructure<'_>,
) -> crate::preview::PartNode {
    use crate::preview::PartNode;
    use async_imap::imap_proto::{
        BodyContentCommon, BodyContentSinglePart, BodyStructure, ContentEncoding,
    };
    fn leaf(common: &BodyContentCommon<'_>, other: &BodyContentSinglePart<'_>) -> PartNode {
        let charset = common
            .ty
            .params
            .as_ref()
            .and_then(|p| p.iter().find(|(k, _)| k.eq_ignore_ascii_case("charset")))
            .map(|(_, v)| v.to_string());
        let encoding = match &other.transfer_encoding {
            ContentEncoding::SevenBit => "7bit".to_string(),
            ContentEncoding::EightBit => "8bit".to_string(),
            ContentEncoding::Binary => "binary".to_string(),
            ContentEncoding::Base64 => "base64".to_string(),
            ContentEncoding::QuotedPrintable => "quoted-printable".to_string(),
            ContentEncoding::Other(o) => o.to_ascii_lowercase(),
        };
        PartNode::Leaf {
            ty: common.ty.ty.to_string(),
            subtype: common.ty.subtype.to_string(),
            charset,
            encoding,
            octets: other.octets,
            attachment: common
                .disposition
                .as_ref()
                .is_some_and(|d| d.ty.eq_ignore_ascii_case("attachment")),
        }
    }
    match bs {
        BodyStructure::Multipart { common, bodies, .. } => PartNode::Multipart {
            subtype: common.ty.subtype.to_string(),
            attachment: common
                .disposition
                .as_ref()
                .is_some_and(|d| d.ty.eq_ignore_ascii_case("attachment")),
            children: bodies.iter().map(part_node).collect(),
        },
        BodyStructure::Basic { common, other, .. }
        | BodyStructure::Text { common, other, .. }
        | BodyStructure::Message { common, other, .. } => leaf(common, other),
    }
}

/// Fetches `BODY.PEEK[section]<0.limit>` for each `(uid, candidate)`, one
/// FETCH per distinct section (messages sharing a section are batched).
/// Returns the slice read for every UID the server answered.
async fn fetch_part_slices<S: Stream>(
    session: &mut Session<S>,
    wanted: &[(u32, &crate::preview::Candidate)],
    limit: u32,
) -> AppResult<std::collections::HashMap<u32, Vec<u8>>> {
    use async_imap::imap_proto::SectionPath;
    let mut groups: std::collections::BTreeMap<String, Vec<u32>> =
        std::collections::BTreeMap::new();
    for (uid, c) in wanted {
        groups.entry(c.section_string()).or_default().push(*uid);
    }
    let mut out = std::collections::HashMap::new();
    for (section, uids) in groups.into_iter().take(MAX_PREVIEW_GROUPS) {
        let set = uid_set(&uids)?;
        let path = SectionPath::Part(
            section.split('.').filter_map(|n| n.parse().ok()).collect(),
            None,
        );
        let query = format!("(UID BODY.PEEK[{section}]<0.{limit}>)");
        // A refused FETCH leaves this section unknown; a broken connection is an error.
        let Some(fetches) = unless_refused(uid_fetch_all(session, &set, &query).await)? else {
            continue;
        };
        for fetch in &fetches {
            if let Some(uid) = fetch.uid {
                out.insert(uid, fetch.section(&path).unwrap_or_default().to_vec());
            }
        }
    }
    Ok(out)
}

/// A server refusal (NO/BAD, the connection is fine) as `None`; every other
/// error, a broken connection above all, still fails the caller so the dead
/// session is dropped instead of being reused.
pub(super) fn unless_refused<T>(result: AppResult<T>) -> AppResult<Option<T>> {
    match result {
        Ok(value) => Ok(Some(value)),
        Err(AppError::Imap(_)) => Ok(None),
        Err(other) => Err(other),
    }
}

/// Fills in `preview` for each message. One batched `FETCH BODYSTRUCTURE`
/// picks the best text part of every message (text/plain, else text/html;
/// never attachments or encrypted mail); then a bounded slice of exactly that
/// part is fetched per distinct section, decoded and cleaned to text. A
/// message with nothing safe to show gets `Some("")` (so the index does not
/// ask again); a message the server did not answer for keeps `None`.
/// `BODY.PEEK` never sets \Seen and nothing is stored but the snippet. A server
/// refusal leaves the previews unknown; a broken connection is an error.
pub(super) async fn attach_previews<S: Stream>(
    session: &mut Session<S>,
    messages: &mut [MessageSummary],
) -> AppResult<()> {
    use crate::preview::{Candidate, PART_SLICE_BYTES, PART_SLICE_RETRY_BYTES, preview_from_slice};
    if messages.is_empty() {
        return Ok(());
    }
    let uids: Vec<u32> = messages.iter().map(|m| m.uid).collect();
    let set = uid_set(&uids)?;
    let Some(fetches) = unless_refused(uid_fetch_all(session, &set, "(UID BODYSTRUCTURE)").await)?
    else {
        return Ok(());
    };
    let mut plan: std::collections::HashMap<u32, Vec<Candidate>> = std::collections::HashMap::new();
    for fetch in &fetches {
        if let (Some(uid), Some(bs)) = (fetch.uid, fetch.bodystructure()) {
            plan.insert(uid, crate::preview::candidates(&part_node(bs)));
        }
    }

    // Messages with no safe text part are settled now; the others once a slice answers.
    let mut result: std::collections::HashMap<u32, String> = plan
        .iter()
        .filter(|(_, c)| c.is_empty())
        .map(|(uid, _)| (*uid, String::new()))
        .collect();
    for rank in 0..2usize {
        let mut limit = PART_SLICE_BYTES;
        let mut pending: Vec<u32> = plan
            .iter()
            .filter(|(uid, c)| c.len() > rank && result.get(*uid).is_none_or(String::is_empty))
            .map(|(uid, _)| *uid)
            .collect();
        loop {
            if pending.is_empty() {
                break;
            }
            let wanted: Vec<(u32, &Candidate)> =
                pending.iter().map(|uid| (*uid, &plan[uid][rank])).collect();
            let slices = fetch_part_slices(session, &wanted, limit).await?;
            let mut retry = Vec::new();
            for (uid, candidate) in &wanted {
                let Some(data) = slices.get(uid) else {
                    // Not answered: stays unknown unless an earlier part already decided.
                    continue;
                };
                let truncated = data.len() as u32 >= limit;
                let text = preview_from_slice(candidate, data, truncated);
                if !text.is_empty() {
                    result.insert(*uid, text);
                } else {
                    result.entry(*uid).or_default();
                    if truncated && limit < PART_SLICE_RETRY_BYTES && candidate.html {
                        retry.push(*uid);
                    }
                }
            }
            if retry.is_empty() || limit >= PART_SLICE_RETRY_BYTES {
                break;
            }
            limit = PART_SLICE_RETRY_BYTES;
            pending = retry;
        }
    }
    for m in messages {
        m.preview = result.remove(&m.uid);
    }
    Ok(())
}
