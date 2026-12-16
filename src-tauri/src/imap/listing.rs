//! Message listing, index synchronisation, sender verdicts and new-mail polling.

use async_imap::Session;
use async_imap::types::{Fetch, Flag, Mailbox};
use futures::TryStreamExt;

use super::bound::uid_fetch_all;
use super::capabilities::Capabilities;
use super::folders::is_junk;
use super::mutations::is_junk_folder;
use super::preview_fetch::attach_previews;
use super::{Stream, decode_header_value, uid_set};
use crate::cache::{
    CacheSync, Delta, FlagUpdate, FolderIndex, LIST_ID_MAX, LIST_UNSUBSCRIBE_MAX, MAX_NEW_FETCH,
    Presence, cap_id, cap_keywords, cap_references, cut_bytes, newest_new_uids,
};
use crate::error::{AppError, AppResult};
use crate::model::{
    Account, Address, Folder, FolderStatus, MessagePage, MessageSummary, SpecialFolders,
};
use crate::notifications::NewMessage;
use crate::paging::offset_sequence;
use crate::trusted::{SenderCheck, header_values};

fn addresses(list: Option<&Vec<async_imap::imap_proto::Address<'_>>>) -> Vec<Address> {
    list.map(|items| {
        items
            .iter()
            .filter_map(|a| {
                let mailbox = a
                    .mailbox
                    .as_deref()
                    .map(|m| String::from_utf8_lossy(m).into_owned())?;
                let email = match a.host.as_deref() {
                    Some(host) => format!("{}@{}", mailbox, String::from_utf8_lossy(host)),
                    None => mailbox,
                };
                let name = a
                    .name
                    .as_deref()
                    .map(decode_header_value)
                    .filter(|n| !n.trim().is_empty());
                Some(Address { name, email })
            })
            .collect()
    })
    .unwrap_or_default()
}

/// How a listing judges its senders: the account's authserv-id (`None` until
/// learned: then nobody is verified) and its special-folder mapping, which
/// tells whether the listed folder is Junk.
#[derive(Debug, Clone, Default)]
pub struct Judge {
    pub authserv: Option<String>,
    pub mapping: SpecialFolders,
    /// The account's folders as last listed; with them a listing tells Junk
    /// without asking the server. `None`: the listing looks them up.
    pub folders: Option<std::sync::Arc<Vec<Folder>>>,
}

impl Judge {
    pub fn of(account: &Account, folders: Option<std::sync::Arc<Vec<Folder>>>) -> Self {
        Self {
            authserv: account.authserv_id.clone(),
            mapping: account.special_folders.clone(),
            folders,
        }
    }
}

/// What one listing needs to settle `sender_verified`, resolved once: the
/// authserv-id in force and whether the folder is Junk. A listing never learns
/// the authserv-id: only the watcher does, from newly delivered mail.
pub(super) struct Verdict {
    pub(super) authserv: Option<String>,
    pub(super) in_junk: bool,
}

impl Verdict {
    /// For `folder`: its role comes from the folders the account holds, or
    /// from the server when it holds none yet (the INBOX never needs a lookup).
    pub(super) async fn resolve<S: Stream>(
        session: &mut Session<S>,
        caps: &Capabilities,
        folder: &str,
        judge: &Judge,
    ) -> AppResult<Self> {
        match &judge.folders {
            Some(folders) => Ok(Self::within(judge, folders, folder)),
            None => {
                let in_junk = is_junk_folder(session, caps, folder, &judge.mapping).await?;
                Ok(Self::new(judge, in_junk))
            }
        }
    }

    /// For `folder` out of folders already listed (no further lookup).
    pub(super) fn within(judge: &Judge, folders: &[Folder], folder: &str) -> Self {
        Self::new(judge, is_junk(folders, folder))
    }

    pub(super) fn new(judge: &Judge, in_junk: bool) -> Self {
        Self {
            authserv: judge.authserv.clone(),
            in_junk,
        }
    }

    /// The one sender check (`SenderCheck`), applied to a header block and
    /// granted only for the address the interface shows (`envelope_from`).
    pub(super) fn check(&self, headers: &[u8], envelope_from: Option<&str>) -> SenderCheck {
        SenderCheck::from_headers(headers, self.in_junk, self.authserv.as_deref())
            .for_displayed(envelope_from)
    }

    /// The sender verdict as a bool (the listing stores `SenderCheck::state`).
    #[cfg(test)]
    pub(super) fn verified(&self, headers: &[u8], envelope_from: Option<&str>) -> bool {
        self.check(headers, envelope_from).verified()
    }

    /// The summaries of FETCH responses, each judged by the one verdict function.
    pub(super) fn summaries(&self, fetches: &[Fetch]) -> Vec<MessageSummary> {
        fetches.iter().filter_map(|f| self.summary(f)).collect()
    }

    pub(super) fn summary(&self, fetch: &Fetch) -> Option<MessageSummary> {
        let from = addresses(fetch.envelope().and_then(|e| e.from.as_ref()));
        let shown = from.first().map(|a| a.email.as_str());
        summary(
            fetch,
            &self.check(fetch.header().unwrap_or_default(), shown),
        )
    }
}

/// The header facts the index keeps, read from a HEADER.FIELDS block and
/// sanitised (see [`header_facts`]).
#[derive(Debug, Default, PartialEq, Eq)]
struct HeaderFacts {
    message_id: Option<String>,
    in_reply_to: Option<String>,
    references: Vec<String>,
    list_id: Option<String>,
    list_unsubscribe: Option<String>,
    list_unsubscribe_one_click: bool,
}

/// One identifier from a header token: angle brackets stripped; `None` for an
/// empty token, a token with quotes, unbalanced or stray brackets (so a split
/// `<a b@x>` keeps nothing), whitespace or control characters, or one over the
/// length cap.
fn clean_id(token: &str) -> Option<String> {
    if token.starts_with('<') != token.ends_with('>') {
        return None;
    }
    let id = token.trim_start_matches('<').trim_end_matches('>');
    let clean = !id.is_empty()
        && !id
            .chars()
            .any(|c| c.is_whitespace() || c.is_control() || matches!(c, '"' | '<' | '>'));
    clean.then(|| cap_id(id)).flatten()
}

/// The first value of `name`, trimmed; `None` when absent or empty.
fn first_value(raw: &[u8], name: &str) -> Option<String> {
    header_values(raw, name)
        .into_iter()
        .next()
        .map(|v| v.trim().to_owned())
        .filter(|v| !v.is_empty())
}

/// [`first_value`] for free text (List-Id, List-Unsubscribe): `None` when the
/// value holds a control character other than tab (CR, LF, NUL, BEL...), which is never kept.
fn plain_value(raw: &[u8], name: &str) -> Option<String> {
    first_value(raw, name).filter(|v| !v.chars().any(|c| c.is_control() && c != '\t'))
}

/// Message-ID, In-Reply-To, References and the List headers of one message.
/// Every value is parsed here, from the bytes the server sent, and capped.
fn header_facts(raw: &[u8]) -> HeaderFacts {
    let id_of = |name: &str| {
        first_value(raw, name).and_then(|v| v.split_whitespace().next().and_then(clean_id))
    };
    // Each References token is cleaned alone: one bad id does not drop the rest.
    let references = first_value(raw, "references")
        .map(|v| {
            v.split_whitespace()
                .filter_map(clean_id)
                .collect::<Vec<_>>()
        })
        .map(|ids| cap_references(&ids))
        .unwrap_or_default();
    HeaderFacts {
        message_id: id_of("message-id"),
        in_reply_to: id_of("in-reply-to"),
        references,
        list_id: plain_value(raw, "list-id").map(|v| cut_bytes(&v, LIST_ID_MAX).to_owned()),
        list_unsubscribe: plain_value(raw, "list-unsubscribe")
            .map(|v| cut_bytes(&v, LIST_UNSUBSCRIBE_MAX).to_owned()),
        list_unsubscribe_one_click: plain_value(raw, "list-unsubscribe-post")
            .is_some_and(|v| v == "List-Unsubscribe=One-Click"),
    }
}

fn summary(fetch: &Fetch, check: &SenderCheck) -> Option<MessageSummary> {
    let uid = fetch.uid?;
    let envelope = fetch.envelope();
    let flags: Vec<Flag<'_>> = fetch.flags().collect();
    let facts = header_facts(fetch.header().unwrap_or_default());
    // Custom keywords from the flags, then Gmail label names (system ones are
    // dropped by `cap_keywords`).
    let custom = flags.iter().filter_map(|f| match f {
        Flag::Custom(name) => Some(name.to_string()),
        _ => None,
    });
    let labels = fetch
        .gmail_labels()
        .into_iter()
        .flatten()
        .map(|label| label.to_string());
    let names: Vec<String> = custom.chain(labels).collect();
    Some(MessageSummary {
        uid,
        subject: envelope
            .and_then(|e| e.subject.as_deref())
            .map(decode_header_value)
            .unwrap_or_default(),
        from: addresses(envelope.and_then(|e| e.from.as_ref())),
        to: addresses(envelope.and_then(|e| e.to.as_ref())),
        date: fetch.internal_date().map(|d| d.to_rfc3339()),
        seen: flags.contains(&Flag::Seen),
        flagged: flags.contains(&Flag::Flagged),
        answered: flags.contains(&Flag::Answered),
        has_attachments: false,
        size: fetch.size.unwrap_or(0),
        preview: None,
        sender_verified: check.verified(),
        message_id: facts.message_id,
        in_reply_to: facts.in_reply_to,
        references: facts.references,
        list_id: facts.list_id,
        list_unsubscribe: facts.list_unsubscribe,
        list_unsubscribe_one_click: facts.list_unsubscribe_one_click,
        keywords: cap_keywords(&names),
        gm_thread_id: None,
        sender_state: Some(check.state()),
    })
}

/// What a listing FETCHes per message. The header block feeds the sender
/// verdict (`From`, `Authentication-Results`) and the index facts (Message-ID,
/// threading, List headers). Gmail accounts add `X-GM-LABELS` (async-imap reads
/// it; `X-GM-THRID` has no accessor in async-imap 0.12, so it is not requested).
/// `BODY.PEEK` never sets \Seen.
pub(super) fn summary_items(caps: &Capabilities) -> String {
    let gmail = if caps.gmail_ext { " X-GM-LABELS" } else { "" };
    format!(
        "(UID FLAGS ENVELOPE INTERNALDATE RFC822.SIZE BODY.PEEK[HEADER.FIELDS (FROM AUTHENTICATION-RESULTS MESSAGE-ID IN-REPLY-TO REFERENCES LIST-ID LIST-UNSUBSCRIBE LIST-UNSUBSCRIBE-POST)]{gmail})"
    )
}

/// Newest-first messages `skip..skip + count` read from the server. Previews
/// already in the index (`known`) are reused; only the others are fetched.
async fn fetch_slice<S: Stream>(
    session: &mut Session<S>,
    caps: &Capabilities,
    exists: u32,
    skip: u32,
    count: u32,
    known: &std::collections::HashMap<u32, (String, bool)>,
    verdict: &Verdict,
) -> AppResult<Vec<MessageSummary>> {
    let Some(seq) = offset_sequence(exists, skip, count) else {
        return Ok(Vec::new());
    };
    let fetches: Vec<Fetch> = session
        .fetch(seq, summary_items(caps))
        .await?
        .try_collect()
        .await?;
    let (mut have, mut missing): (Vec<MessageSummary>, Vec<MessageSummary>) = verdict
        .summaries(&fetches)
        .into_iter()
        .partition(|m| known.contains_key(&m.uid));
    for m in &mut have {
        if let Some((preview, has_attachments)) = known.get(&m.uid) {
            m.preview = Some(preview.clone());
            m.has_attachments = *has_attachments;
        }
    }
    attach_previews(session, &mut missing).await?;
    have.extend(missing);
    have.sort_by_key(|a| std::cmp::Reverse(a.uid));
    Ok(have)
}

/// Flags of the cached UID range `lo:hi`, and the highest mod-sequence seen.
/// With CONDSTORE and a known mod-sequence only the changes since then come
/// back (CHANGEDSINCE); otherwise every flag in the range is read.
async fn fetch_flag_updates<S: Stream>(
    session: &mut Session<S>,
    caps: &Capabilities,
    lo: u32,
    hi: u32,
    prior_modseq: Option<u64>,
) -> AppResult<(Vec<FlagUpdate>, Option<u64>)> {
    let set = format!("{lo}:{hi}");
    let condstore = caps.condstore;
    let fetches = if condstore {
        let query = match prior_modseq {
            Some(modseq) => format!("(UID FLAGS) (CHANGEDSINCE {modseq})"),
            None => "(UID FLAGS MODSEQ)".to_string(),
        };
        match uid_fetch_all(session, &set, &query).await {
            Ok(fetches) => fetches,
            Err(e @ AppError::Network(_)) => return Err(e),
            // The folder may not keep mod-sequences: read every flag instead.
            Err(_) => uid_fetch_all(session, &set, "(UID FLAGS)").await?,
        }
    } else {
        uid_fetch_all(session, &set, "(UID FLAGS)").await?
    };
    let mut modseq: Option<u64> = None;
    let mut updates = Vec::new();
    for fetch in &fetches {
        let Some(uid) = fetch.uid else { continue };
        modseq = modseq.max(fetch.modseq);
        let flags: Vec<Flag<'_>> = fetch.flags().collect();
        updates.push(FlagUpdate {
            uid,
            seen: flags.contains(&Flag::Seen),
            flagged: flags.contains(&Flag::Flagged),
            answered: flags.contains(&Flag::Answered),
        });
    }
    Ok((updates, modseq))
}

/// A new, empty index for a folder generation.
fn empty_index(uid_validity: u32, mailbox: &Mailbox) -> FolderIndex {
    let mut index = FolderIndex::new(uid_validity);
    index.highest_modseq = mailbox.highest_modseq;
    index
}

/// Brings a cached folder index up to date on the selected folder: fetches
/// only UIDs above the highest cached one, refreshes the flags of the cached
/// range, and drops UIDs the server no longer has.
async fn sync_index<S: Stream>(
    session: &mut Session<S>,
    caps: &Capabilities,
    mailbox: &Mailbox,
    mut index: FolderIndex,
    cap: usize,
    verdict: &Verdict,
) -> AppResult<FolderIndex> {
    let mut delta = Delta::default();

    let nothing_new = mailbox
        .uid_next
        .is_some_and(|next| next <= index.highest_uid.saturating_add(1));
    if !nothing_new && mailbox.exists > 0 {
        // Find the new UIDs first (cheap), then read envelopes of only the newest few.
        let found = session
            .uid_search(format!("UID {}:*", index.highest_uid.saturating_add(1)))
            .await?;
        let (newest, overflow) = newest_new_uids(found, index.highest_uid, MAX_NEW_FETCH);
        if overflow {
            // So much arrived that the cached rows no longer reach the newest ones:
            // start over from the newest; older rows load on demand through paging.
            index.messages.clear();
            index.highest_modseq = mailbox.highest_modseq;
        }
        if !newest.is_empty() {
            let set = newest
                .iter()
                .map(u32::to_string)
                .collect::<Vec<_>>()
                .join(",");
            let fetches = uid_fetch_all(session, &set, &summary_items(caps)).await?;
            let mut fresh = verdict.summaries(&fetches);
            fresh.sort_by_key(|a| std::cmp::Reverse(a.uid));
            attach_previews(session, &mut fresh).await?;
            delta.fresh = fresh;
        }
    }

    let range = match (index.messages.first(), index.messages.last()) {
        (Some(newest), Some(oldest)) => Some((oldest.uid, newest.uid)),
        _ => None,
    };
    if let Some((lo, hi)) = range {
        let unchanged =
            mailbox.highest_modseq.is_some() && mailbox.highest_modseq == index.highest_modseq;
        if !unchanged {
            let (flags, seen_modseq) =
                fetch_flag_updates(session, caps, lo, hi, index.highest_modseq).await?;
            delta.flags = flags;
            // The EXAMINE value predates the fetch, so a concurrent change is seen again next time.
            delta.highest_modseq = mailbox
                .highest_modseq
                .or(seen_modseq.max(index.highest_modseq));
        }
        let present = session.uid_search(format!("UID {lo}:*")).await?;
        delta.presence = Some(Presence {
            from: lo,
            uids: present.into_iter().collect(),
        });
    }

    index.apply_delta(delta, cap);
    Ok(index)
}

/// A newest-first slice of a folder: its size, its UIDVALIDITY and the messages.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Slice {
    pub exists: u32,
    pub uid_validity: Option<u32>,
    pub messages: Vec<MessageSummary>,
}

impl Slice {
    /// The slice as the page `page` of `page_size` messages of `folder`.
    pub fn into_page(self, folder: &str, page: u32, page_size: u32) -> MessagePage {
        MessagePage {
            folder: folder.to_string(),
            total: self.exists,
            page,
            page_size,
            uid_validity: self.uid_validity,
            messages: self.messages,
            matches: None,
            complete: None,
        }
    }
}

/// Newest-first `skip..skip + count` of a folder, read from the server (always
/// the truth). With `cache` (the local header index on) the index is synced
/// incrementally first (new UIDs, flags, removals) and previews already in it
/// are not fetched again. The folder's role is resolved once for the whole
/// listing, and every message carries its `sender_verified` verdict.
pub async fn list_slice<S: Stream>(
    session: &mut Session<S>,
    caps: &Capabilities,
    folder: &str,
    skip: u32,
    count: u32,
    cache: Option<CacheSync>,
    judge: &Judge,
) -> AppResult<Slice> {
    let mailbox = session.examine(folder).await?;
    let exists = mailbox.exists;
    let verdict = Verdict::resolve(session, caps, folder, judge).await?;
    let none = std::collections::HashMap::new();
    let Some((cache, validity)) = cache.as_ref().zip(mailbox.uid_validity) else {
        // No index, or no UIDs to key it on: read from the server only.
        let messages = fetch_slice(session, caps, exists, skip, count, &none, &verdict).await?;
        return Ok(Slice {
            exists,
            uid_validity: mailbox.uid_validity,
            messages,
        });
    };
    let cap = cache.store.cap();
    let mut index = match cache.store.folder(&cache.account_id, folder, validity) {
        Some(prior) => match sync_index(session, caps, &mailbox, prior, cap, &verdict).await {
            Ok(index) => index,
            Err(e @ AppError::Network(_)) => return Err(e),
            // The server refused part of the sync: rebuild from its answer.
            Err(_) => empty_index(validity, &mailbox),
        },
        None => empty_index(validity, &mailbox),
    };

    let known: std::collections::HashMap<u32, (String, bool)> = index
        .messages
        .iter()
        .filter_map(|m| m.preview.clone().map(|p| (m.uid, (p, m.has_attachments))))
        .collect();
    let messages = fetch_slice(session, caps, exists, skip, count, &known, &verdict).await?;
    // Rows are added only next to what the index already holds, so it always
    // covers the newest messages without holes.
    if (skip as usize) <= index.messages.len() {
        index.upsert(messages.clone(), cap);
    }
    if let Err(e) = cache.store.store_folder(&cache.account_id, folder, index) {
        crate::logging::log_error(&cache.account_id, crate::logging::Stage::HeaderIndex, &e);
    }
    Ok(Slice {
        exists,
        uid_validity: Some(validity),
        messages,
    })
}

/// Unread and total counts through STATUS, which does not select the
/// folder. Folders the server refuses (for example non-selectable ones) are
/// left out; a broken connection is an error.
pub async fn folder_status<S: Stream>(
    session: &mut Session<S>,
    folders: &[String],
) -> AppResult<Vec<FolderStatus>> {
    let mut out = Vec::with_capacity(folders.len());
    for path in folders {
        match session.status(path, "(MESSAGES UNSEEN)").await {
            Ok(mailbox) => out.push(FolderStatus {
                path: path.clone(),
                unseen: mailbox.unseen.unwrap_or(0),
                total: mailbox.exists,
            }),
            Err(e) => {
                if let err @ AppError::Network(_) = AppError::from(e) {
                    return Err(err);
                }
            }
        }
    }
    Ok(out)
}

/// The sender as shown in notifications: the name when there is one.
fn sender_label(from: &[Address]) -> String {
    from.first()
        .map(|a| {
            a.name
                .clone()
                .filter(|n| !n.trim().is_empty())
                .unwrap_or_else(|| a.email.clone())
        })
        .unwrap_or_default()
}

/// The highest UID in the selected folder (0 when it is empty).
pub async fn highest_uid<S: Stream>(session: &mut Session<S>) -> AppResult<u32> {
    let fetches: Vec<Fetch> = session.uid_fetch("*", "(UID)").await?.try_collect().await?;
    Ok(fetches.iter().filter_map(|f| f.uid).max().unwrap_or(0))
}

/// What the watcher fetches for new mail: the envelope, the first bytes for
/// the notification preview and the headers the sender check reads (`From`,
/// `Authentication-Results`); `BODY.PEEK` never sets \Seen.
pub const NEW_MAIL_ITEMS: &str = "(UID FLAGS ENVELOPE BODY.PEEK[HEADER.FIELDS (CONTENT-TYPE CONTENT-TRANSFER-ENCODING MIME-VERSION FROM AUTHENTICATION-RESULTS)] BODY.PEEK[TEXT]<0.4096>)";

/// Envelopes and previews of the messages above `last_seen` in the selected folder.
/// `uid_validity` is what the SELECT/EXAMINE of this very selection reported;
/// every message carries it so a notification can name the folder generation
/// its UID belongs to. `authserv` is the account's authserv-id (`None` until
/// learned: nobody is verified).
pub async fn fetch_new<S: Stream>(
    session: &mut Session<S>,
    last_seen: u32,
    uid_validity: Option<u32>,
    authserv: Option<&str>,
) -> AppResult<Vec<NewMessage>> {
    let set = format!("{}:*", last_seen.saturating_add(1));
    let fetches: Vec<Fetch> = session
        .uid_fetch(set, NEW_MAIL_ITEMS)
        .await?
        .try_collect()
        .await?;
    let mut found: std::collections::HashMap<u32, NewMessage> = fetches
        .iter()
        .filter_map(|f| {
            let uid = f.uid?;
            if is_deleted(f) {
                return None;
            }
            let envelope = f.envelope();
            let from = addresses(envelope.and_then(|e| e.from.as_ref()));
            Some((
                uid,
                NewMessage {
                    uid,
                    from: sender_label(&from),
                    email: from.first().map(|a| a.email.clone()).unwrap_or_default(),
                    subject: envelope
                        .and_then(|e| e.subject.as_deref())
                        .map(decode_header_value)
                        .unwrap_or_default(),
                    preview: crate::preview::preview_from_parts(
                        f.header().unwrap_or_default(),
                        f.text().unwrap_or_default(),
                    ),
                    // New mail arrives in the INBOX, which is never Junk.
                    check: crate::trusted::SenderCheck::from_headers(
                        f.header().unwrap_or_default(),
                        false,
                        authserv,
                    )
                    .for_displayed(from.first().map(|a| a.email.as_str())),
                    uid_validity,
                },
            ))
        })
        .collect();
    let uids: Vec<u32> = found.keys().copied().collect();
    let fresh: Vec<NewMessage> = crate::watch::new_uids(last_seen, &uids)
        .into_iter()
        .filter_map(|uid| found.remove(&uid))
        .collect();
    Ok(fresh)
}

/// Whether a message is marked `\Deleted` (waiting for an expunge): rules and
/// notifications treat it as gone.
fn is_deleted(fetch: &Fetch) -> bool {
    fetch.flags().any(|f| f == Flag::Deleted)
}

/// The sender, recipients and subject of messages, for evaluating rules
/// (messages marked `\Deleted` are left out).
pub async fn fetch_rule_facts<S: Stream>(
    session: &mut Session<S>,
    uids: &[u32],
) -> AppResult<std::collections::HashMap<u32, crate::rules::Facts>> {
    let mut out = std::collections::HashMap::new();
    for chunk in uids.chunks(200) {
        let fetches: Vec<Fetch> = session
            .uid_fetch(uid_set(chunk)?, "(UID FLAGS ENVELOPE)")
            .await?
            .try_collect()
            .await?;
        for f in &fetches {
            let Some(uid) = f.uid else { continue };
            if is_deleted(f) {
                continue;
            }
            let envelope = f.envelope();
            out.insert(
                uid,
                crate::rules::Facts {
                    from: addresses(envelope.and_then(|e| e.from.as_ref())),
                    to: addresses(envelope.and_then(|e| e.to.as_ref())),
                    subject: envelope
                        .and_then(|e| e.subject.as_deref())
                        .map(decode_header_value)
                        .unwrap_or_default(),
                },
            );
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    const PLAIN_ITEMS: &str = "(UID FLAGS ENVELOPE INTERNALDATE RFC822.SIZE BODY.PEEK[HEADER.FIELDS (FROM AUTHENTICATION-RESULTS MESSAGE-ID IN-REPLY-TO REFERENCES LIST-ID LIST-UNSUBSCRIBE LIST-UNSUBSCRIBE-POST)])";
    const GMAIL_ITEMS: &str = "(UID FLAGS ENVELOPE INTERNALDATE RFC822.SIZE BODY.PEEK[HEADER.FIELDS (FROM AUTHENTICATION-RESULTS MESSAGE-ID IN-REPLY-TO REFERENCES LIST-ID LIST-UNSUBSCRIBE LIST-UNSUBSCRIBE-POST)] X-GM-LABELS)";

    /// The header block of one message holding the given header lines.
    fn block(lines: &str) -> Vec<u8> {
        format!("{lines}\r\n\r\n").into_bytes()
    }

    #[test]
    fn summary_items_requests_exact_header_fields() {
        assert_eq!(summary_items(&Capabilities::default()), PLAIN_ITEMS);
    }

    /// Gmail adds the labels only when the server advertised X-GM-EXT-1. The
    /// thread id is not requested: async-imap 0.12 has no accessor for it.
    #[test]
    fn gmail_adds_labels_only_when_advertised() {
        let gmail = Capabilities {
            gmail_ext: true,
            ..Default::default()
        };
        assert_eq!(summary_items(&gmail), GMAIL_ITEMS);
        assert!(!summary_items(&gmail).contains("X-GM-THRID"));
        assert_eq!(summary_items(&Capabilities::default()), PLAIN_ITEMS);
    }

    #[test]
    fn message_id_is_sanitised() {
        let id = |value: &str| header_facts(&block(&format!("Message-ID: {value}"))).message_id;
        assert_eq!(id("<ok@example.com>"), Some("ok@example.com".into()));
        assert_eq!(id("bare@example.com"), Some("bare@example.com".into()));
        assert_eq!(id("<first@x> <second@x>"), Some("first@x".into()));
        assert_eq!(id("\"<quoted@x>\""), None);
        assert_eq!(id("<nul\0@x>"), None);
        assert_eq!(id(&format!("<{}@x>", "a".repeat(300))), None);
    }

    #[test]
    fn references_drop_only_the_unsafe_ids() {
        let facts = header_facts(&block("References: <a@x>\t<b\0@x> <c@x>"));
        assert_eq!(facts.references, vec!["a@x", "c@x"]);
    }

    #[test]
    fn list_headers_are_read_and_one_click_needs_the_exact_value() {
        let facts = header_facts(&block(
            "List-Id: News <news.example.com>\r\nList-Unsubscribe: <https://example.com/u?t=1>\r\nList-Unsubscribe-Post: List-Unsubscribe=One-Click",
        ));
        assert_eq!(facts.list_id.as_deref(), Some("News <news.example.com>"));
        assert_eq!(
            facts.list_unsubscribe.as_deref(),
            Some("<https://example.com/u?t=1>")
        );
        assert!(facts.list_unsubscribe_one_click);
        let other = header_facts(&block("List-Unsubscribe-Post: One-Click-Extra"));
        assert!(!other.list_unsubscribe_one_click);
        // RFC 8058 names the exact value: another case is not one-click.
        let lower = header_facts(&block("List-Unsubscribe-Post: list-unsubscribe=one-click"));
        assert!(!lower.list_unsubscribe_one_click);
        let bell = header_facts(&block("List-Id: News\x07 <news.example.com>"));
        assert_eq!(bell.list_id, None);
    }

    #[test]
    fn message_id_split_by_whitespace_keeps_nothing() {
        let facts = header_facts(&block("Message-ID: <a b@example.com>"));
        assert_eq!(facts.message_id, None);
    }
}
