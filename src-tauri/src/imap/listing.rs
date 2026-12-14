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
    CacheSync, Delta, FlagUpdate, FolderIndex, MAX_NEW_FETCH, Presence, newest_new_uids,
};
use crate::error::{AppError, AppResult};
use crate::model::{
    Account, Address, Folder, FolderStatus, MessagePage, MessageSummary, SpecialFolders,
};
use crate::notifications::NewMessage;
use crate::paging::offset_sequence;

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

    /// The one sender verdict (`SenderCheck`), applied to a header block and
    /// granted only for the address the interface shows (`envelope_from`).
    pub(super) fn verified(&self, headers: &[u8], envelope_from: Option<&str>) -> bool {
        crate::trusted::SenderCheck::from_headers(headers, self.in_junk, self.authserv.as_deref())
            .for_displayed(envelope_from)
            .verified()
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
            self.verified(fetch.header().unwrap_or_default(), shown),
        )
    }
}

fn summary(fetch: &Fetch, sender_verified: bool) -> Option<MessageSummary> {
    let uid = fetch.uid?;
    let envelope = fetch.envelope();
    let flags: Vec<Flag<'_>> = fetch.flags().collect();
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
        size: fetch.size.unwrap_or(0),
        preview: None,
        sender_verified,
    })
}

/// What a listing FETCHes per message. The two header fields feed the sender
/// verdict (`From` and `Authentication-Results`); `BODY.PEEK` never sets \Seen.
pub(super) const SUMMARY_ITEMS: &str = "(UID FLAGS ENVELOPE INTERNALDATE RFC822.SIZE BODY.PEEK[HEADER.FIELDS (FROM AUTHENTICATION-RESULTS)])";

/// Newest-first messages `skip..skip + count` read from the server. Previews
/// already in the index (`known`) are reused; only the others are fetched.
async fn fetch_slice<S: Stream>(
    session: &mut Session<S>,
    exists: u32,
    skip: u32,
    count: u32,
    known: &std::collections::HashMap<u32, String>,
    verdict: &Verdict,
) -> AppResult<Vec<MessageSummary>> {
    let Some(seq) = offset_sequence(exists, skip, count) else {
        return Ok(Vec::new());
    };
    let fetches: Vec<Fetch> = session
        .fetch(seq, SUMMARY_ITEMS)
        .await?
        .try_collect()
        .await?;
    let (mut have, mut missing): (Vec<MessageSummary>, Vec<MessageSummary>) = verdict
        .summaries(&fetches)
        .into_iter()
        .partition(|m| known.contains_key(&m.uid));
    for m in &mut have {
        m.preview = known.get(&m.uid).cloned();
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
            let fetches = uid_fetch_all(session, &set, SUMMARY_ITEMS).await?;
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
        let messages = fetch_slice(session, exists, skip, count, &none, &verdict).await?;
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

    let known: std::collections::HashMap<u32, String> = index
        .messages
        .iter()
        .filter_map(|m| m.preview.clone().map(|p| (m.uid, p)))
        .collect();
    let messages = fetch_slice(session, exists, skip, count, &known, &verdict).await?;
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
