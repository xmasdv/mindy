//! Local, encrypted index of message headers.
//!
//! This is the only mail data Mindy keeps on disk, and it is deliberately
//! tiny. Per message only these fields are persisted (see [`StoredRow`]): UID,
//! sender, subject, date, the read/starred/answered flags and a short plain-text
//! preview. Recipients, sizes, bodies and attachments are never stored. Per
//! folder the index also keeps UIDVALIDITY and the highest UID and MODSEQ seen,
//! which the incremental sync needs.
//!
//! One file per account lives in `<app data dir>/cache/<account id>.bin`. The
//! file is `MAGIC | nonce (12 bytes) | AES-256-GCM ciphertext`. The key is 32
//! random bytes kept in the OS credential store (entry `cache-key`), a fresh
//! random nonce is used for every write, and the account id is bound to the
//! ciphertext as associated data, so a file copied to another account does not
//! decrypt. Files are replaced atomically. A file that is corrupt, tampered
//! with, or encrypted with another key is discarded and rebuilt from the
//! server; so is a folder whose UIDVALIDITY changed.
//!
//! The index can be switched off and erased from Settings. Every read and
//! write checks the persisted setting while holding the store lock, so no write
//! can follow a successful disable or erase, even from a second running
//! instance of the app.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};

use serde::{Deserialize, Serialize};

use crate::error::{AppError, AppResult};
use crate::keychain::SecretStore;
use crate::message_ref::{FolderRef, MessageRef};
use crate::model::{Address, MessageFlag, MessageSummary};
use crate::sealed_store::{self, KEY_LEN, open, seal};
use crate::store::write_atomic;
use crate::trusted::SenderState;

pub use crate::sealed_store::KeyProvider;

/// Newest messages kept per folder.
pub const FOLDER_CAP: usize = 2_000;
/// Most messages fetched above the watermark in one sync; a bigger gap rebuilds
/// the index from the newest ones and older rows load on demand through paging.
pub const MAX_NEW_FETCH: usize = 200;
/// Format version of the index file: a file of another version is discarded and
/// rebuilt from the server (the index only caches what the server says).
/// MDYC2 added `sender_verified` to the rows. MDYC3 adds the header fields of
/// the 2.0 index (Message-ID, References, List headers, keywords, sender state).
/// MDYC4 adds `has_attachments` to the rows.
const MAGIC: &[u8] = b"MDYC4";
/// Longest Message-ID or References entry kept; a longer one is dropped.
const ID_MAX: usize = 255;
/// Longest List-Id display value kept (cut on a character boundary).
pub(crate) const LIST_ID_MAX: usize = 256;
/// Longest List-Unsubscribe value kept (cut on a character boundary).
pub(crate) const LIST_UNSUBSCRIBE_MAX: usize = 1024;
/// Most References entries kept: the root and the last ten.
pub(crate) const REFS_KEEP: usize = 10;
/// Most custom keywords and labels kept per message.
const KEYWORDS_MAX: usize = 16;
/// Longest keyword or label name kept; a longer one is dropped.
const KEYWORD_MAX: usize = 64;
/// Credential-store entry holding the base64 index key.
pub const KEY_ENTRY: &str = "cache-key";
const DIR_NAME: &str = "cache";
const SETTINGS_FILE: &str = "cache-settings.json";
const PENDING_FILE: &str = "cache-pending-removal.json";

// ---------- Key ----------

/// The index key in the OS credential store (entry `cache-key`), created on first use.
pub struct KeychainKey(sealed_store::KeychainKey);

impl KeychainKey {
    pub fn new(secrets: Arc<dyn SecretStore>) -> Self {
        Self(sealed_store::KeychainKey::new(secrets, KEY_ENTRY))
    }
}

impl KeyProvider for KeychainKey {
    fn key(&self) -> AppResult<[u8; KEY_LEN]> {
        self.0.key()
    }
}

// ---------- Index data ----------

/// Cuts `text` to at most `max` bytes, on a character boundary.
pub(crate) fn cut_bytes(text: &str, max: usize) -> &str {
    if text.len() <= max {
        return text;
    }
    let mut end = max;
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    &text[..end]
}

/// A Message-ID or In-Reply-To value, or `None` when it is longer than the cap.
pub(crate) fn cap_id(id: &str) -> Option<String> {
    (id.len() <= ID_MAX).then(|| id.to_owned())
}

/// The root and the last [`REFS_KEEP`] References entries; over-long entries are dropped.
pub(crate) fn cap_references(refs: &[String]) -> Vec<String> {
    let kept: Vec<&String> = match refs.len() {
        n if n <= REFS_KEEP => refs.iter().collect(),
        n => refs
            .first()
            .into_iter()
            .chain(&refs[n - REFS_KEEP..])
            .collect(),
    };
    kept.into_iter()
        .filter(|id| id.len() <= ID_MAX)
        .cloned()
        .collect()
}

/// Custom keywords and label names within the caps: system flags and labels
/// (leading backslash), empty or over-long names and names holding control
/// characters are dropped, and at most
/// [`KEYWORDS_MAX`] remain, in order.
pub(crate) fn cap_keywords(words: &[String]) -> Vec<String> {
    words
        .iter()
        .filter(|w| {
            !w.is_empty()
                && w.len() <= KEYWORD_MAX
                && !w.starts_with('\\')
                && !w.chars().any(char::is_control)
        })
        .take(KEYWORDS_MAX)
        .cloned()
        .collect()
}

/// The only per-message data that reaches the disk. Anything not listed here
/// (recipients, size, attachments, bodies) is never persisted.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(test, derive(ts_rs::TS))]
#[cfg_attr(test, ts(rename = "CachedRow"))]
pub struct StoredRow {
    pub uid: u32,
    pub from: Vec<Address>,
    pub subject: String,
    pub date: Option<String>,
    pub seen: bool,
    pub flagged: bool,
    pub answered: bool,
    #[serde(default)]
    pub has_attachments: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(test, ts(optional))]
    pub preview: Option<String>,
    /// The sender verdict settled when the row was listed (see `MessageSummary`).
    #[serde(default)]
    pub sender_verified: bool,
    /// Message-ID without angle brackets, at most 255 bytes.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(test, ts(optional))]
    pub message_id: Option<String>,
    /// In-Reply-To, same rules as `message_id`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(test, ts(optional))]
    pub in_reply_to: Option<String>,
    /// References: the root and the last ten ids when there are more than ten.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    #[cfg_attr(test, ts(as = "Option<Vec<String>>", optional))]
    pub references: Vec<String>,
    /// List-Id display value, at most 256 bytes.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(test, ts(optional))]
    pub list_id: Option<String>,
    /// Raw List-Unsubscribe value, at most 1024 bytes.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(test, ts(optional))]
    pub list_unsubscribe: Option<String>,
    /// True when List-Unsubscribe-Post is exactly `List-Unsubscribe=One-Click`.
    #[serde(default)]
    #[cfg_attr(test, ts(as = "Option<bool>", optional))]
    pub list_unsubscribe_one_click: bool,
    /// Custom keywords and Gmail label names, at most 16 of at most 64 bytes.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    #[cfg_attr(test, ts(as = "Option<Vec<String>>", optional))]
    pub keywords: Vec<String>,
    /// Gmail thread id (X-GM-THRID); not read in 2.0.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(test, ts(optional, type = "number"))]
    pub gm_thread_id: Option<u64>,
    /// Sender state settled when the row was listed; absent means unknown.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(test, ts(optional))]
    pub sender_state: Option<SenderState>,
}

impl StoredRow {
    /// The persisted row of a listed message, with the caps applied again so
    /// the index never holds more than the format allows.
    pub fn from_summary(summary: &MessageSummary) -> Self {
        Self {
            uid: summary.uid,
            from: summary.from.clone(),
            subject: summary.subject.clone(),
            date: summary.date.clone(),
            seen: summary.seen,
            flagged: summary.flagged,
            answered: summary.answered,
            has_attachments: summary.has_attachments,
            preview: summary.preview.clone(),
            sender_verified: summary.sender_verified,
            message_id: summary.message_id.as_deref().and_then(cap_id),
            in_reply_to: summary.in_reply_to.as_deref().and_then(cap_id),
            references: cap_references(&summary.references),
            list_id: summary
                .list_id
                .as_deref()
                .map(|t| cut_bytes(t, LIST_ID_MAX).to_owned()),
            list_unsubscribe: summary
                .list_unsubscribe
                .as_deref()
                .map(|t| cut_bytes(t, LIST_UNSUBSCRIBE_MAX).to_owned()),
            list_unsubscribe_one_click: summary.list_unsubscribe_one_click,
            keywords: cap_keywords(&summary.keywords),
            gm_thread_id: summary.gm_thread_id,
            sender_state: summary.sender_state.clone(),
        }
    }
}

/// What the interface gets for a folder: rows plus the UIDVALIDITY they were
/// stored under. UIDs mean nothing without it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(test, derive(ts_rs::TS))]
pub struct CachedPage {
    pub uid_validity: u32,
    pub messages: Vec<StoredRow>,
}

/// New flag values of a message the server reported.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FlagUpdate {
    pub uid: u32,
    pub seen: bool,
    pub flagged: bool,
    pub answered: bool,
}

/// The UIDs the server still has from `from` upward.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Presence {
    pub from: u32,
    pub uids: HashSet<u32>,
}

/// What an incremental sync learned from the server.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Delta {
    /// Messages newer than the highest cached UID.
    pub fresh: Vec<MessageSummary>,
    pub flags: Vec<FlagUpdate>,
    /// When set, cached UIDs from `from` upward that are not in `uids` were removed.
    pub presence: Option<Presence>,
    pub highest_modseq: Option<u64>,
}

/// The newest `limit` UIDs above `highest` (newest first), and whether there
/// were more than that: then the cached rows no longer reach the newest ones.
pub fn newest_new_uids(
    found: impl IntoIterator<Item = u32>,
    highest: u32,
    limit: usize,
) -> (Vec<u32>, bool) {
    let mut uids: Vec<u32> = found.into_iter().filter(|&u| u > highest).collect();
    uids.sort_unstable_by(|a, b| b.cmp(a));
    uids.dedup();
    let overflow = uids.len() > limit;
    uids.truncate(limit);
    (uids, overflow)
}

/// The cached headers of one folder, newest (highest UID) first.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FolderIndex {
    pub uid_validity: u32,
    /// Highest UID ever seen, even if its message was trimmed or removed.
    pub highest_uid: u32,
    #[serde(default)]
    pub highest_modseq: Option<u64>,
    pub messages: Vec<StoredRow>,
}

impl FolderIndex {
    pub fn new(uid_validity: u32) -> Self {
        Self {
            uid_validity,
            highest_uid: 0,
            highest_modseq: None,
            messages: Vec::new(),
        }
    }

    /// Newest first, one row per UID, at most `cap` rows.
    pub fn trim(&mut self, cap: usize) {
        self.messages.sort_by_key(|a| std::cmp::Reverse(a.uid));
        self.messages.dedup_by_key(|m| m.uid);
        self.messages.truncate(cap);
        if let Some(first) = self.messages.first() {
            self.highest_uid = self.highest_uid.max(first.uid);
        }
    }

    /// Adds messages, replacing rows with the same UID, then trims to `cap`.
    pub fn upsert(&mut self, fresh: Vec<MessageSummary>, cap: usize) {
        let mut at: HashMap<u32, usize> = self
            .messages
            .iter()
            .enumerate()
            .map(|(i, m)| (m.uid, i))
            .collect();
        for summary in fresh {
            self.highest_uid = self.highest_uid.max(summary.uid);
            let row = StoredRow::from_summary(&summary);
            match at.get(&summary.uid) {
                Some(&i) => self.messages[i] = row,
                None => {
                    at.insert(summary.uid, self.messages.len());
                    self.messages.push(row);
                }
            }
        }
        self.trim(cap);
    }

    /// Merges an incremental sync: removed messages go, flags are refreshed,
    /// then the new messages are added.
    pub fn apply_delta(&mut self, delta: Delta, cap: usize) {
        if let Some(presence) = &delta.presence {
            self.messages
                .retain(|m| m.uid < presence.from || presence.uids.contains(&m.uid));
        }
        let flags: HashMap<u32, &FlagUpdate> = delta.flags.iter().map(|f| (f.uid, f)).collect();
        if !flags.is_empty() {
            for m in &mut self.messages {
                if let Some(f) = flags.get(&m.uid) {
                    m.seen = f.seen;
                    m.flagged = f.flagged;
                    m.answered = f.answered;
                }
            }
        }
        if let Some(modseq) = delta.highest_modseq {
            self.highest_modseq = Some(modseq);
        }
        self.upsert(delta.fresh, cap);
    }

    pub fn remove(&mut self, uids: &[u32]) {
        self.messages.retain(|m| !uids.contains(&m.uid));
    }

    /// Mirrors a flag change made on the server (`seen`, `flagged`, `answered`).
    pub fn set_flag(&mut self, uids: &[u32], flag: MessageFlag, enabled: bool) {
        for m in &mut self.messages {
            if !uids.contains(&m.uid) {
                continue;
            }
            match flag {
                MessageFlag::Seen => m.seen = enabled,
                MessageFlag::Flagged => m.flagged = enabled,
                MessageFlag::Answered => m.answered = enabled,
            }
        }
    }

    /// A message was opened, so the server now has it as read.
    pub fn opened(&mut self, uid: u32) {
        self.set_flag(&[uid], MessageFlag::Seen, true);
    }
}

#[derive(Default, Serialize, Deserialize)]
struct AccountData {
    folders: HashMap<String, FolderIndex>,
}

#[derive(Serialize, Deserialize)]
struct Settings {
    enabled: bool,
}

#[derive(Default, Serialize, Deserialize)]
struct Pending {
    accounts: Vec<String>,
}

/// An account's view of the store, handed to IMAP code while syncing.
pub struct CacheSync {
    pub store: CacheStore,
    pub account_id: String,
}

// ---------- Store ----------

struct Inner {
    root: PathBuf,
    keys: Arc<dyn KeyProvider>,
    enabled: AtomicBool,
    cap: usize,
    lock: Mutex<()>,
    /// Accounts removed in this run: a sync still in flight must not recreate their file.
    removed: Mutex<HashSet<String>>,
}

/// The encrypted header index on disk. Cheap to clone; clones share state.
#[derive(Clone)]
pub struct CacheStore {
    inner: Arc<Inner>,
}

/// Missing means on (the default); an unreadable file fails closed (off).
fn read_enabled(path: &Path) -> bool {
    match std::fs::read(path) {
        Ok(raw) => serde_json::from_slice::<Settings>(&raw)
            .map(|s| s.enabled)
            .unwrap_or(false),
        Err(e) => e.kind() == std::io::ErrorKind::NotFound,
    }
}

fn ignore_missing(result: std::io::Result<()>) -> AppResult<()> {
    match result {
        Ok(()) => Ok(()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(e) => Err(AppError::Storage(e.to_string())),
    }
}

impl CacheStore {
    /// `root` is the app data directory; files go in its `cache/` folder.
    pub fn new(root: &Path, keys: Arc<dyn KeyProvider>) -> Self {
        Self::with_cap(root, keys, FOLDER_CAP)
    }

    pub fn with_cap(root: &Path, keys: Arc<dyn KeyProvider>, cap: usize) -> Self {
        let enabled = read_enabled(&root.join(SETTINGS_FILE));
        Self {
            inner: Arc::new(Inner {
                root: root.to_path_buf(),
                keys,
                enabled: AtomicBool::new(enabled),
                cap,
                lock: Mutex::new(()),
                removed: Mutex::new(HashSet::new()),
            }),
        }
    }

    /// Last known state, for cheap checks. Operations re-check under the lock.
    pub fn enabled(&self) -> bool {
        self.inner.enabled.load(Ordering::SeqCst)
    }

    pub fn cap(&self) -> usize {
        self.inner.cap
    }

    /// A sync handle for an account, or `None` while the index is off or the
    /// account was removed.
    pub fn handle(&self, account_id: &str) -> Option<CacheSync> {
        (self.enabled() && !self.is_removed(account_id)).then(|| CacheSync {
            store: self.clone(),
            account_id: account_id.to_string(),
        })
    }

    fn guard(&self) -> MutexGuard<'_, ()> {
        crate::state::lock(&self.inner.lock)
    }

    /// Whether the index is on, read from the persisted setting so a switch
    /// made by another running instance counts. Call with the guard held.
    fn active(&self) -> bool {
        let on = read_enabled(&self.inner.root.join(SETTINGS_FILE));
        self.inner.enabled.store(on, Ordering::SeqCst);
        on
    }

    fn is_removed(&self, account_id: &str) -> bool {
        crate::state::lock(&self.inner.removed).contains(account_id)
    }

    fn dir(&self) -> PathBuf {
        self.inner.root.join(DIR_NAME)
    }

    fn file_for(&self, account_id: &str) -> AppResult<PathBuf> {
        let safe = !account_id.is_empty()
            && account_id
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_');
        if !safe {
            return Err(AppError::Invalid("Invalid account id".into()));
        }
        Ok(self.dir().join(format!("{account_id}.bin")))
    }

    /// Turns the index on or off. Turning it off erases every file; because the
    /// setting is persisted and every write re-checks it under the lock, no
    /// write can follow a successful return.
    pub fn set_enabled(&self, enabled: bool) -> AppResult<()> {
        let _guard = self.guard();
        let json = serde_json::to_vec(&Settings { enabled })
            .map_err(|e| AppError::Storage(e.to_string()))?;
        write_atomic(&self.inner.root.join(SETTINGS_FILE), &json)?;
        self.inner.enabled.store(enabled, Ordering::SeqCst);
        if enabled { Ok(()) } else { self.erase_all() }
    }

    /// Erases every cached header of every account.
    pub fn clear_all(&self) -> AppResult<()> {
        let _guard = self.guard();
        self.erase_all()
    }

    fn erase_all(&self) -> AppResult<()> {
        ignore_missing(std::fs::remove_dir_all(self.dir()))
    }

    fn read_pending(&self) -> Pending {
        std::fs::read(self.inner.root.join(PENDING_FILE))
            .ok()
            .and_then(|raw| serde_json::from_slice(&raw).ok())
            .unwrap_or_default()
    }

    fn write_pending(&self, pending: &Pending) -> AppResult<()> {
        let path = self.inner.root.join(PENDING_FILE);
        if pending.accounts.is_empty() {
            return ignore_missing(std::fs::remove_file(path));
        }
        let json = serde_json::to_vec(pending).map_err(|e| AppError::Storage(e.to_string()))?;
        write_atomic(&path, &json)
    }

    /// Deletes an account's file (the account was removed). When it cannot be
    /// deleted the account is recorded for a retry at the next start and the
    /// error is returned so the interface can say so.
    pub fn remove_account(&self, account_id: &str) -> AppResult<()> {
        let path = self.file_for(account_id)?;
        let _guard = self.guard();
        crate::state::lock(&self.inner.removed).insert(account_id.to_string());
        match ignore_missing(std::fs::remove_file(path)) {
            Ok(()) => Ok(()),
            Err(e) => {
                let mut pending = self.read_pending();
                if !pending.accounts.iter().any(|a| a == account_id) {
                    pending.accounts.push(account_id.to_string());
                }
                if let Err(pending_error) = self.write_pending(&pending) {
                    crate::logging::log_error(
                        account_id,
                        crate::logging::Stage::HeaderIndex,
                        &pending_error,
                    );
                }
                Err(AppError::Storage(format!(
                    "the local header index of the removed account could not be deleted ({e}); it will be retried at the next start"
                )))
            }
        }
    }

    /// Deletes files of accounts that no longer exist, stray temporary files and
    /// files recorded for retry. Every failure is collected and reported; what
    /// could not be deleted stays recorded for the next start.
    pub fn retain_accounts(&self, keep: &[String]) -> AppResult<()> {
        let _guard = self.guard();
        let mut failures = Vec::new();
        match std::fs::read_dir(self.dir()) {
            Ok(entries) => {
                for entry in entries.flatten() {
                    let name = entry.file_name().to_string_lossy().into_owned();
                    let kept = name
                        .strip_suffix(".bin")
                        .is_some_and(|id| keep.iter().any(|k| k == id));
                    if kept {
                        continue;
                    }
                    if let Err(e) = ignore_missing(std::fs::remove_file(entry.path())) {
                        failures.push(format!("{name}: {e}"));
                    }
                }
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(e) => failures.push(format!("{DIR_NAME}: {e}")),
        }
        let pending = self.read_pending();
        let remaining: Vec<String> = pending
            .accounts
            .into_iter()
            .filter(|id| self.file_for(id).map(|p| p.exists()).unwrap_or(false))
            .collect();
        if let Err(e) = self.write_pending(&Pending {
            accounts: remaining,
        }) {
            failures.push(format!("{PENDING_FILE}: {e}"));
        }
        if failures.is_empty() {
            Ok(())
        } else {
            Err(AppError::Storage(format!(
                "some local header index files could not be deleted: {}",
                failures.join("; ")
            )))
        }
    }

    /// Reads and decrypts an account's file. A missing file is empty; one that
    /// cannot be authenticated or parsed is deleted and read as empty. Only a
    /// key or disk failure is an error.
    fn read(&self, account_id: &str) -> AppResult<AccountData> {
        let path = self.file_for(account_id)?;
        let raw = match std::fs::read(&path) {
            Ok(raw) => raw,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(AccountData::default()),
            Err(e) => return Err(AppError::Storage(e.to_string())),
        };
        let key = self.inner.keys.key()?;
        let data = open(MAGIC, &key, account_id.as_bytes(), &raw)
            .and_then(|plain| serde_json::from_slice::<AccountData>(&plain).ok());
        match data {
            Some(data) => Ok(data),
            None => {
                // Unreadable (tampered, another key or format): rebuilt from the server.
                crate::logging::log_note(
                    account_id,
                    crate::logging::Stage::HeaderIndex,
                    "header-index: corrupt-or-unreadable-file: reset",
                );
                if let Err(e) = ignore_missing(std::fs::remove_file(&path)) {
                    crate::logging::log_error(account_id, crate::logging::Stage::HeaderIndex, &e);
                }
                Ok(AccountData::default())
            }
        }
    }

    /// [`read`](Self::read) for callers that treat a failure as "nothing cached"
    /// (the index only caches): the failure is logged, never silently dropped.
    fn read_logged(&self, account_id: &str) -> Option<AccountData> {
        match self.read(account_id) {
            Ok(data) => Some(data),
            Err(e) => {
                crate::logging::log_error(account_id, crate::logging::Stage::HeaderIndex, &e);
                None
            }
        }
    }

    fn write(&self, account_id: &str, data: &AccountData) -> AppResult<()> {
        let path = self.file_for(account_id)?;
        let key = self.inner.keys.key()?;
        let plain = serde_json::to_vec(data).map_err(|e| AppError::Storage(e.to_string()))?;
        write_atomic(&path, &seal(MAGIC, &key, account_id.as_bytes(), &plain)?)
    }

    /// The folder's index when its UIDVALIDITY still matches. A mismatch
    /// discards the stale rows (they are rebuilt from the server).
    pub fn folder(&self, account_id: &str, folder: &str, uid_validity: u32) -> Option<FolderIndex> {
        let _guard = self.guard();
        if !self.active() || self.is_removed(account_id) {
            return None;
        }
        let mut data = self.read_logged(account_id)?;
        let matches = data
            .folders
            .get(folder)
            .map(|i| i.uid_validity == uid_validity);
        match matches {
            Some(true) => data.folders.get(folder).cloned(),
            Some(false) => {
                data.folders.remove(folder);
                if let Err(e) = self.write(account_id, &data) {
                    crate::logging::log_error(account_id, crate::logging::Stage::HeaderIndex, &e);
                }
                None
            }
            None => None,
        }
    }

    /// The cached rows of a folder with their UIDVALIDITY, newest first; `None`
    /// when the index is off or the folder was never cached.
    pub fn snapshot(&self, account_id: &str, folder: &str) -> Option<CachedPage> {
        let _guard = self.guard();
        if !self.active() || self.is_removed(account_id) {
            return None;
        }
        let data = self.read_logged(account_id)?;
        data.folders.get(folder).map(|i| CachedPage {
            uid_validity: i.uid_validity,
            messages: i.messages.clone(),
        })
    }

    /// Saves a folder's index (trimmed to the cap). Does nothing while off.
    pub fn store_folder(
        &self,
        account_id: &str,
        folder: &str,
        mut index: FolderIndex,
    ) -> AppResult<()> {
        index.trim(self.cap());
        let _guard = self.guard();
        if !self.active() || self.is_removed(account_id) {
            return Ok(());
        }
        let mut data = self.read(account_id)?;
        data.folders.insert(folder.to_string(), index);
        self.write(account_id, &data)
    }

    /// Changes an existing folder index in place. The index is keyed by the
    /// folder AND its UIDVALIDITY: a change meant for another generation of
    /// the folder (its UIDs are other messages) touches nothing. Does nothing
    /// while off or when the folder is not cached.
    fn update_folder(
        &self,
        folder: &FolderRef,
        change: impl FnOnce(&mut FolderIndex),
    ) -> AppResult<()> {
        let _guard = self.guard();
        if !self.active() || self.is_removed(&folder.account_id) {
            return Ok(());
        }
        let mut data = self.read(&folder.account_id)?;
        match data.folders.get_mut(&folder.folder) {
            Some(index) if index.uid_validity == folder.uid_validity => change(index),
            _ => return Ok(()),
        }
        self.write(&folder.account_id, &data)
    }

    /// Messages were deleted or moved out of the folder.
    pub fn forget_messages(&self, folder: &FolderRef, uids: &[u32]) -> AppResult<()> {
        self.update_folder(folder, |i| i.remove(uids))
    }

    pub fn set_flag(
        &self,
        folder: &FolderRef,
        uids: &[u32],
        flag: MessageFlag,
        enabled: bool,
    ) -> AppResult<()> {
        self.update_folder(folder, |i| i.set_flag(uids, flag, enabled))
    }

    pub fn opened(&self, message: &MessageRef) -> AppResult<()> {
        self.update_folder(&message.folder_ref(), |i| i.opened(message.uid))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::keychain::MemoryStore;
    use crate::sealed_store::{SealedStore, decode_key};
    use crate::test_support::TempDir;
    use base64::Engine;

    /// A fresh directory under the system temp dir, removed on drop.
    struct FixedKey([u8; KEY_LEN]);

    impl KeyProvider for FixedKey {
        fn key(&self) -> AppResult<[u8; KEY_LEN]> {
            Ok(self.0)
        }
    }

    pub(super) fn keys(byte: u8) -> Arc<dyn KeyProvider> {
        Arc::new(FixedKey([byte; KEY_LEN]))
    }

    pub(super) fn msg(uid: u32) -> MessageSummary {
        MessageSummary {
            uid,
            subject: format!("Secret subject {uid}"),
            from: vec![Address {
                name: Some("Ana".into()),
                email: "ana@example.com".into(),
            }],
            to: vec![Address {
                name: None,
                email: "recipient@example.org".into(),
            }],
            date: Some("2025-07-01T10:00:00+00:00".into()),
            seen: false,
            flagged: false,
            answered: false,
            size: 123_456,
            preview: Some("preview text".into()),
            sender_verified: false,
            ..Default::default()
        }
    }

    fn index(validity: u32, uids: &[u32]) -> FolderIndex {
        let mut i = FolderIndex::new(validity);
        i.upsert(uids.iter().map(|&u| msg(u)).collect(), FOLDER_CAP);
        i
    }

    fn uids(index: &FolderIndex) -> Vec<u32> {
        index.messages.iter().map(|m| m.uid).collect()
    }

    fn fr_in(account: &str, folder: &str, validity: u32) -> FolderRef {
        FolderRef {
            account_id: account.into(),
            folder: folder.into(),
            uid_validity: validity,
        }
    }

    fn fr(account: &str, validity: u32) -> FolderRef {
        fr_in(account, "INBOX", validity)
    }

    fn file(dir: &TempDir, account: &str) -> PathBuf {
        dir.0.join(DIR_NAME).join(format!("{account}.bin"))
    }

    #[test]
    fn persisted_row_contains_only_authorized_metadata_and_sync_uid() {
        let dir = TempDir::new();
        let key = [7u8; KEY_LEN];
        let store = CacheStore::new(&dir.0, keys(7));
        store
            .store_folder("acc-1", "INBOX", index(11, &[3, 4]))
            .unwrap();

        let raw = std::fs::read(file(&dir, "acc-1")).unwrap();
        let plain = open(MAGIC, &key, b"acc-1", &raw).expect("decrypts with the right key");
        let text = String::from_utf8(plain.clone()).unwrap();
        let json: serde_json::Value = serde_json::from_slice(&plain).unwrap();
        let folder = &json["folders"]["INBOX"];

        let mut folder_keys: Vec<_> = folder.as_object().unwrap().keys().cloned().collect();
        folder_keys.sort();
        assert_eq!(
            folder_keys,
            vec!["highestModseq", "highestUid", "messages", "uidValidity"]
        );
        assert_eq!(folder["highestUid"], 4);

        let rows = folder["messages"].as_array().unwrap();
        assert_eq!(rows.len(), 2);
        for row in rows {
            let mut row_keys: Vec<_> = row.as_object().unwrap().keys().cloned().collect();
            row_keys.sort();
            assert_eq!(
                row_keys,
                vec![
                    "answered",
                    "date",
                    "flagged",
                    "from",
                    "hasAttachments",
                    "listUnsubscribeOneClick",
                    "preview",
                    "seen",
                    "senderVerified",
                    "subject",
                    "uid"
                ]
            );
        }
        for forbidden in [
            "recipient@example.org",
            "\"to\"",
            "\"size\"",
            "123456",
            "hasAttachments",
            "attachment",
        ] {
            assert!(
                !text.contains(forbidden),
                "{forbidden} must not be persisted"
            );
        }
    }

    #[test]
    fn encrypted_index_round_trips_through_a_new_store() {
        let dir = TempDir::new();
        let store = CacheStore::new(&dir.0, keys(7));
        let mut saved = index(11, &[3, 1, 2]);
        saved.highest_modseq = Some(42);
        store.store_folder("acc-1", "INBOX", saved.clone()).unwrap();

        let reopened = CacheStore::new(&dir.0, keys(7));
        assert_eq!(reopened.folder("acc-1", "INBOX", 11), Some(saved.clone()));
        let page = reopened.snapshot("acc-1", "INBOX").unwrap();
        assert_eq!(page.uid_validity, 11, "rows carry their UIDVALIDITY");
        assert_eq!(page.messages, saved.messages);
        assert_eq!(uids(&saved), vec![3, 2, 1]);
        assert_eq!(reopened.folder("acc-1", "Other", 11), None);
        assert_eq!(reopened.snapshot("acc-1", "Other"), None);
    }

    #[test]
    fn file_is_ciphertext_with_a_fresh_nonce_per_write() {
        let dir = TempDir::new();
        let store = CacheStore::new(&dir.0, keys(7));
        store
            .store_folder("acc-1", "INBOX", index(1, &[1]))
            .unwrap();
        let first = std::fs::read(file(&dir, "acc-1")).unwrap();
        assert!(first.starts_with(MAGIC));
        let text = String::from_utf8_lossy(&first);
        assert!(!text.contains("Secret subject"));
        assert!(!text.contains("ana@example.com"));
        assert!(!text.contains("preview text"));

        store
            .store_folder("acc-1", "INBOX", index(1, &[1]))
            .unwrap();
        let second = std::fs::read(file(&dir, "acc-1")).unwrap();
        assert_ne!(
            first[MAGIC.len()..MAGIC.len() + crate::sealed_store::NONCE_LEN],
            second[MAGIC.len()..MAGIC.len() + crate::sealed_store::NONCE_LEN]
        );
        let names: Vec<_> = std::fs::read_dir(dir.0.join(DIR_NAME))
            .unwrap()
            .map(|e| e.unwrap().file_name().into_string().unwrap())
            .collect();
        assert_eq!(names, vec!["acc-1.bin".to_string()]);
    }

    #[test]
    fn tampered_file_is_discarded() {
        let dir = TempDir::new();
        let store = CacheStore::new(&dir.0, keys(7));
        store
            .store_folder("acc-1", "INBOX", index(1, &[1, 2]))
            .unwrap();
        let path = file(&dir, "acc-1");
        let mut raw = std::fs::read(&path).unwrap();
        let last = raw.len() - 1;
        raw[last] ^= 0x01;
        std::fs::write(&path, &raw).unwrap();

        assert_eq!(store.folder("acc-1", "INBOX", 1), None);
        assert_eq!(store.snapshot("acc-1", "INBOX"), None);
        assert!(!path.exists(), "the unreadable file is deleted");
        store
            .store_folder("acc-1", "INBOX", index(1, &[5]))
            .unwrap();
        assert_eq!(uids(&store.folder("acc-1", "INBOX", 1).unwrap()), vec![5]);
    }

    #[test]
    fn garbage_truncated_and_wrong_key_files_are_discarded() {
        let dir = TempDir::new();
        let store = CacheStore::new(&dir.0, keys(7));
        let path = file(&dir, "acc-1");
        for bad in [b"not an index".to_vec(), MAGIC.to_vec(), Vec::new()] {
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(&path, &bad).unwrap();
            assert_eq!(store.snapshot("acc-1", "INBOX"), None);
            assert!(!path.exists());
        }
        store
            .store_folder("acc-1", "INBOX", index(1, &[1]))
            .unwrap();
        let other_key = CacheStore::new(&dir.0, keys(8));
        assert_eq!(other_key.folder("acc-1", "INBOX", 1), None);
        assert!(!path.exists());
    }

    /// Sealed by an independent AES-256-GCM implementation, so an index written
    /// by any earlier Mindy build keeps opening after a cipher crate upgrade.
    #[test]
    fn a_file_sealed_by_another_aes_gcm_implementation_opens() {
        let body = base64::engine::general_purpose::STANDARD
            .decode("AAECAwQFBgcICQoLa+SIHHht+SsS1Iruh3gNn5IR0e11QkcfJ/9/p2+N8buDdBosQATsvbuW")
            .unwrap();
        let file = [MAGIC, body.as_slice()].concat();
        assert_eq!(
            open(MAGIC, &[7; KEY_LEN], b"acc-1", &file).as_deref(),
            Some(b"sealed before aes-gcm 0.11".as_slice())
        );
        assert_eq!(open(MAGIC, &[7; KEY_LEN], b"acc-2", &file), None);
    }

    /// A file sealed by the shared module with the header index's magic and
    /// AAD is read by the index's own reader.
    #[test]
    fn a_file_sealed_by_the_shared_module_is_read_by_the_index() {
        let dir = TempDir::new();
        let store = CacheStore::new(&dir.0, keys(7));
        store
            .store_folder("acc-1", "INBOX", index(11, &[3, 4]))
            .unwrap();
        let before = uids(&store.folder("acc-1", "INBOX", 11).expect("written"));
        let path = file(&dir, "acc-1");
        let plain = open(
            MAGIC,
            &[7; KEY_LEN],
            b"acc-1",
            &std::fs::read(&path).unwrap(),
        )
        .expect("the index wrote it");
        SealedStore::new(path, MAGIC, b"acc-1", keys(7))
            .write(&plain)
            .unwrap();
        let folder = store
            .folder("acc-1", "INBOX", 11)
            .expect("the reader opens the new file");
        assert_eq!(uids(&folder), before);
    }

    #[test]
    fn a_file_copied_to_another_account_does_not_decrypt() {
        let dir = TempDir::new();
        let store = CacheStore::new(&dir.0, keys(7));
        store
            .store_folder("acc-1", "INBOX", index(1, &[1]))
            .unwrap();
        std::fs::copy(file(&dir, "acc-1"), file(&dir, "acc-2")).unwrap();
        assert_eq!(store.snapshot("acc-2", "INBOX"), None);
        assert_eq!(uids(&store.folder("acc-1", "INBOX", 1).unwrap()), vec![1]);
    }

    #[test]
    fn uidvalidity_change_discards_the_folder_and_keeps_the_others() {
        let dir = TempDir::new();
        let store = CacheStore::new(&dir.0, keys(7));
        store
            .store_folder("acc-1", "INBOX", index(1, &[1, 2]))
            .unwrap();
        store.store_folder("acc-1", "Sent", index(5, &[9])).unwrap();

        assert_eq!(store.folder("acc-1", "INBOX", 2), None);
        assert_eq!(
            store.snapshot("acc-1", "INBOX"),
            None,
            "stale rows are gone"
        );
        assert_eq!(uids(&store.folder("acc-1", "Sent", 5).unwrap()), vec![9]);

        store
            .store_folder("acc-1", "INBOX", index(2, &[7]))
            .unwrap();
        assert_eq!(uids(&store.folder("acc-1", "INBOX", 2).unwrap()), vec![7]);
    }

    #[test]
    fn folders_are_capped_to_the_newest_messages() {
        let dir = TempDir::new();
        let store = CacheStore::with_cap(&dir.0, keys(7), 3);
        let mut big = FolderIndex::new(1);
        big.upsert((1..=5).map(msg).collect(), 100);
        store.store_folder("acc-1", "INBOX", big).unwrap();
        let saved = store.folder("acc-1", "INBOX", 1).unwrap();
        assert_eq!(uids(&saved), vec![5, 4, 3]);
        assert_eq!(saved.highest_uid, 5);

        let mut grown = saved;
        grown.upsert(vec![msg(6), msg(7)], store.cap());
        assert_eq!(uids(&grown), vec![7, 6, 5]);
        assert_eq!(grown.highest_uid, 7);
    }

    #[test]
    fn incremental_sync_merges_new_messages_flags_and_removals() {
        let mut index = index(1, &[1, 2, 3, 4]);
        let mut changed = msg(2);
        changed.subject = "Edited".into();
        let delta = Delta {
            fresh: vec![msg(5), changed, msg(6)],
            flags: vec![
                FlagUpdate {
                    uid: 1,
                    seen: true,
                    flagged: true,
                    answered: false,
                },
                FlagUpdate {
                    uid: 99,
                    seen: true,
                    flagged: true,
                    answered: true,
                },
            ],
            // UID 4 was expunged; UID 1 is below the checked range.
            presence: Some(Presence {
                from: 2,
                uids: HashSet::from([2, 3, 5, 6]),
            }),
            highest_modseq: Some(77),
        };
        index.apply_delta(delta, FOLDER_CAP);

        assert_eq!(uids(&index), vec![6, 5, 3, 2, 1]);
        assert_eq!(index.highest_uid, 6);
        assert_eq!(index.highest_modseq, Some(77));
        let row = |uid: u32| index.messages.iter().find(|m| m.uid == uid).unwrap();
        assert!(row(1).seen && row(1).flagged);
        assert_eq!(row(2).subject, "Edited");
        assert!(!row(5).seen);
    }

    #[test]
    fn sync_without_presence_or_modseq_keeps_what_it_has() {
        let mut index = index(1, &[1, 2]);
        index.highest_modseq = Some(5);
        index.apply_delta(Delta::default(), FOLDER_CAP);
        assert_eq!(uids(&index), vec![2, 1]);
        assert_eq!(index.highest_modseq, Some(5));
    }

    #[test]
    fn new_messages_above_the_watermark_are_bounded() {
        let (few, overflow) = newest_new_uids([5, 9, 7, 3, 9], 4, 10);
        assert_eq!(few, vec![9, 7, 5]);
        assert!(!overflow, "UID 3 is not above the watermark");

        let (newest, overflow) = newest_new_uids(1..=500u32, 100, MAX_NEW_FETCH);
        assert_eq!(newest.len(), MAX_NEW_FETCH);
        assert_eq!(newest.first(), Some(&500));
        assert_eq!(newest.last(), Some(&301));
        assert!(
            overflow,
            "a bigger gap is reported so older rows are not trusted"
        );

        let (none, overflow) = newest_new_uids(Vec::<u32>::new(), 0, 10);
        assert!(none.is_empty() && !overflow);
    }

    #[test]
    fn local_changes_update_the_cached_rows() {
        let dir = TempDir::new();
        let store = CacheStore::new(&dir.0, keys(7));
        store
            .store_folder("acc-1", "INBOX", index(1, &[1, 2, 3]))
            .unwrap();
        store
            .set_flag(&fr("acc-1", 1), &[1, 2], MessageFlag::Seen, true)
            .unwrap();
        store
            .set_flag(&fr("acc-1", 1), &[2], MessageFlag::Flagged, true)
            .unwrap();
        store
            .set_flag(&fr("acc-1", 1), &[3], MessageFlag::Answered, true)
            .unwrap();
        store.forget_messages(&fr("acc-1", 1), &[1]).unwrap();
        store.opened(&fr("acc-1", 1).message(3)).unwrap();
        store
            .forget_messages(&fr_in("acc-1", "Nowhere", 1), &[1])
            .unwrap();

        let rows = store.snapshot("acc-1", "INBOX").unwrap().messages;
        assert_eq!(rows.iter().map(|m| m.uid).collect::<Vec<_>>(), vec![3, 2]);
        assert!(rows[0].answered && rows[0].seen);
        assert!(rows[1].seen && rows[1].flagged && !rows[1].answered);
    }

    #[test]
    fn changes_meant_for_another_generation_of_the_folder_touch_nothing() {
        let dir = TempDir::new();
        let store = CacheStore::new(&dir.0, keys(7));
        store
            .store_folder("acc-1", "INBOX", index(1, &[1, 2]))
            .unwrap();
        // UIDVALIDITY 2: these UIDs are other messages than the cached ones.
        store
            .set_flag(&fr("acc-1", 2), &[1, 2], MessageFlag::Seen, true)
            .unwrap();
        store.forget_messages(&fr("acc-1", 2), &[2]).unwrap();
        store.opened(&fr("acc-1", 2).message(1)).unwrap();
        let rows = store.snapshot("acc-1", "INBOX").unwrap().messages;
        assert_eq!(rows.iter().map(|m| m.uid).collect::<Vec<_>>(), vec![2, 1]);
        assert!(rows.iter().all(|m| !m.seen));
        // The same calls on the cached generation apply.
        store
            .set_flag(&fr("acc-1", 1), &[1], MessageFlag::Seen, true)
            .unwrap();
        store.forget_messages(&fr("acc-1", 1), &[2]).unwrap();
        let rows = store.snapshot("acc-1", "INBOX").unwrap().messages;
        assert_eq!(
            rows.iter().map(|m| (m.uid, m.seen)).collect::<Vec<_>>(),
            vec![(1, true)]
        );
    }

    #[test]
    fn removing_an_account_deletes_its_file_only() {
        let dir = TempDir::new();
        let store = CacheStore::new(&dir.0, keys(7));
        store
            .store_folder("acc-1", "INBOX", index(1, &[1]))
            .unwrap();
        store
            .store_folder("acc-2", "INBOX", index(1, &[2]))
            .unwrap();
        store.remove_account("acc-1").unwrap();
        assert!(!file(&dir, "acc-1").exists());
        assert!(file(&dir, "acc-2").exists());
        store.remove_account("acc-1").unwrap();
        assert!(store.remove_account("../escape").is_err());
    }

    #[test]
    fn a_sync_in_flight_cannot_recreate_a_removed_accounts_file() {
        let dir = TempDir::new();
        let store = CacheStore::new(&dir.0, keys(7));
        store
            .store_folder("acc-1", "INBOX", index(1, &[1]))
            .unwrap();
        store.remove_account("acc-1").unwrap();
        store
            .store_folder("acc-1", "INBOX", index(1, &[1, 2]))
            .unwrap();
        store
            .set_flag(&fr("acc-1", 1), &[1], MessageFlag::Seen, true)
            .unwrap();
        assert!(!file(&dir, "acc-1").exists());
    }

    #[test]
    fn a_removed_account_is_never_served_even_if_its_file_remains_on_disk() {
        let dir = TempDir::new();
        let store = CacheStore::new(&dir.0, keys(7));
        store
            .store_folder("acc-1", "INBOX", index(1, &[1]))
            .unwrap();
        store
            .store_folder("acc-2", "INBOX", index(1, &[2]))
            .unwrap();
        let saved = std::fs::read(file(&dir, "acc-1")).unwrap();

        store.remove_account("acc-1").unwrap();
        // Simulate a file that could not be deleted (e.g. locked on Windows).
        std::fs::write(file(&dir, "acc-1"), &saved).unwrap();

        assert!(store.handle("acc-1").is_none());
        assert_eq!(store.folder("acc-1", "INBOX", 1), None);
        assert_eq!(store.snapshot("acc-1", "INBOX"), None);

        store
            .store_folder("acc-1", "INBOX", index(1, &[1, 2]))
            .unwrap();
        store
            .set_flag(&fr("acc-1", 1), &[1], MessageFlag::Seen, true)
            .unwrap();
        assert_eq!(std::fs::read(file(&dir, "acc-1")).unwrap(), saved);

        // Other accounts remain readable and writable.
        assert!(store.handle("acc-2").is_some());
        assert!(store.folder("acc-2", "INBOX", 1).is_some());
        assert!(store.snapshot("acc-2", "INBOX").is_some());
    }

    #[test]
    fn failed_account_deletion_is_reported_recorded_and_retried_at_startup() {
        let dir = TempDir::new();
        let store = CacheStore::new(&dir.0, keys(7));
        store
            .store_folder("acc-1", "INBOX", index(1, &[1]))
            .unwrap();
        // A directory in place of the file makes the deletion fail.
        let path = file(&dir, "acc-1");
        std::fs::remove_file(&path).unwrap();
        std::fs::create_dir_all(path.join("blocker")).unwrap();

        let err = store.remove_account("acc-1").unwrap_err();
        assert!(err.to_string().contains("could not be deleted"), "{err}");
        assert!(
            err.to_string().contains("retried at the next start"),
            "{err}"
        );
        let pending = std::fs::read_to_string(dir.0.join(PENDING_FILE)).unwrap();
        assert!(pending.contains("acc-1"));

        // The retry at startup still fails while the obstacle remains, and says so.
        let restarted = CacheStore::new(&dir.0, keys(7));
        let err = restarted.retain_accounts(&[]).unwrap_err();
        assert!(err.to_string().contains("acc-1.bin"), "{err}");
        assert!(
            dir.0.join(PENDING_FILE).exists(),
            "still recorded for the next start"
        );

        // Once the obstacle is gone the retry succeeds and clears the record.
        std::fs::remove_dir_all(&path).unwrap();
        restarted.retain_accounts(&[]).unwrap();
        assert!(!path.exists());
        assert!(!dir.0.join(PENDING_FILE).exists());
    }

    #[test]
    fn startup_cleanup_removes_files_of_unknown_accounts() {
        let dir = TempDir::new();
        let store = CacheStore::new(&dir.0, keys(7));
        store
            .store_folder("acc-1", "INBOX", index(1, &[1]))
            .unwrap();
        store.store_folder("gone", "INBOX", index(1, &[1])).unwrap();
        std::fs::write(dir.0.join(DIR_NAME).join("stray.json.tmp"), b"x").unwrap();
        store.retain_accounts(&["acc-1".to_string()]).unwrap();
        assert!(file(&dir, "acc-1").exists());
        assert!(!file(&dir, "gone").exists());
        assert!(!dir.0.join(DIR_NAME).join("stray.json.tmp").exists());
    }

    #[test]
    fn turning_the_index_off_erases_it_and_stops_writing() {
        let dir = TempDir::new();
        let store = CacheStore::new(&dir.0, keys(7));
        assert!(store.enabled(), "on by default");
        store
            .store_folder("acc-1", "INBOX", index(1, &[1]))
            .unwrap();
        assert!(file(&dir, "acc-1").exists());

        store.set_enabled(false).unwrap();
        assert!(!store.enabled());
        assert!(!dir.0.join(DIR_NAME).exists());
        assert!(store.handle("acc-1").is_none());

        store
            .store_folder("acc-1", "INBOX", index(1, &[1]))
            .unwrap();
        store
            .set_flag(&fr("acc-1", 1), &[1], MessageFlag::Seen, true)
            .unwrap();
        assert!(
            !dir.0.join(DIR_NAME).exists(),
            "nothing is written while off"
        );
        assert_eq!(store.snapshot("acc-1", "INBOX"), None);
        assert_eq!(store.folder("acc-1", "INBOX", 1), None);

        assert!(!CacheStore::new(&dir.0, keys(7)).enabled());

        store.set_enabled(true).unwrap();
        assert!(store.handle("acc-1").is_some());
        store
            .store_folder("acc-1", "INBOX", index(1, &[1]))
            .unwrap();
        assert!(file(&dir, "acc-1").exists());
        assert!(CacheStore::new(&dir.0, keys(7)).enabled());
    }

    #[test]
    fn a_second_instance_stops_writing_once_the_setting_is_turned_off() {
        let dir = TempDir::new();
        let first = CacheStore::new(&dir.0, keys(7));
        let second = CacheStore::new(&dir.0, keys(7));
        first
            .store_folder("acc-1", "INBOX", index(1, &[1]))
            .unwrap();

        // The setting is switched off through the other instance.
        second.set_enabled(false).unwrap();
        assert!(first.enabled(), "the first instance has not noticed yet");

        first
            .store_folder("acc-1", "INBOX", index(1, &[1, 2]))
            .unwrap();
        first
            .set_flag(&fr("acc-1", 1), &[1], MessageFlag::Seen, true)
            .unwrap();
        assert!(!dir.0.join(DIR_NAME).exists(), "its write was refused");
        assert!(!first.enabled(), "and it now knows the index is off");
    }

    #[test]
    fn no_write_succeeds_after_a_disable_returns_even_with_concurrent_writers() {
        let dir = TempDir::new();
        let store = CacheStore::new(&dir.0, keys(7));
        store
            .store_folder("acc-1", "INBOX", index(1, &[1]))
            .unwrap();
        let stop = Arc::new(AtomicBool::new(false));

        let writers: Vec<_> = (0..4)
            .map(|n| {
                let (store, stop) = (store.clone(), stop.clone());
                std::thread::spawn(move || {
                    let mut round = 0u32;
                    while !stop.load(Ordering::SeqCst) {
                        round += 1;
                        let _ =
                            store.store_folder(&format!("acc-{n}"), "INBOX", index(1, &[round]));
                        let _ = store.set_flag(
                            &fr(&format!("acc-{n}"), 1),
                            &[round],
                            MessageFlag::Seen,
                            true,
                        );
                    }
                })
            })
            .collect();

        std::thread::sleep(std::time::Duration::from_millis(30));
        store.set_enabled(false).unwrap();
        // Writers keep trying after the disable returned.
        std::thread::sleep(std::time::Duration::from_millis(30));
        stop.store(true, Ordering::SeqCst);
        for w in writers {
            w.join().unwrap();
        }
        assert!(
            !dir.0.join(DIR_NAME).exists(),
            "nothing was written after the disable"
        );
    }

    #[test]
    fn clear_all_erases_every_account_but_keeps_the_setting() {
        let dir = TempDir::new();
        let store = CacheStore::new(&dir.0, keys(7));
        store
            .store_folder("acc-1", "INBOX", index(1, &[1]))
            .unwrap();
        store
            .store_folder("acc-2", "INBOX", index(1, &[1]))
            .unwrap();
        store.clear_all().unwrap();
        assert!(!dir.0.join(DIR_NAME).exists());
        store.clear_all().unwrap();
        assert!(store.enabled());
    }

    #[test]
    fn unreadable_settings_fail_closed() {
        let dir = TempDir::new();
        std::fs::write(dir.0.join(SETTINGS_FILE), b"{broken").unwrap();
        assert!(!CacheStore::new(&dir.0, keys(7)).enabled());
    }

    #[test]
    fn the_key_is_created_once_in_the_credential_store() {
        let secrets = Arc::new(MemoryStore::default());
        let provider = KeychainKey::new(secrets.clone());
        let key = provider.key().unwrap();
        assert_eq!(provider.key().unwrap(), key);
        let stored = secrets.get(KEY_ENTRY).unwrap().unwrap();
        assert_eq!(decode_key(&stored), Some(key));
        assert_ne!(key, [0u8; KEY_LEN]);

        assert_eq!(KeychainKey::new(secrets.clone()).key().unwrap(), key);

        secrets.set(KEY_ENTRY, "not base64!").unwrap();
        let fresh = KeychainKey::new(secrets.clone()).key().unwrap();
        assert_ne!(fresh, key);
        assert_eq!(
            decode_key(&secrets.get(KEY_ENTRY).unwrap().unwrap()),
            Some(fresh)
        );
    }
}

#[cfg(test)]
mod format_tests {
    use super::tests::{keys, msg};
    use super::*;
    use crate::test_support::TempDir;

    struct Key;
    impl KeyProvider for Key {
        fn key(&self) -> AppResult<[u8; KEY_LEN]> {
            Ok([9; KEY_LEN])
        }
    }

    fn summary(uid: u32, verified: bool) -> MessageSummary {
        MessageSummary {
            uid,
            subject: "s".into(),
            from: Vec::new(),
            to: Vec::new(),
            date: None,
            seen: false,
            flagged: false,
            answered: false,
            size: 0,
            preview: None,
            sender_verified: verified,
            ..Default::default()
        }
    }

    #[test]
    fn the_sender_verdict_is_stored_with_the_row() {
        let dir = TempDir::new();
        let store = CacheStore::new(&dir.0, Arc::new(Key));
        let mut index = FolderIndex::new(1);
        index.upsert(vec![summary(1, true), summary(2, false)], FOLDER_CAP);
        store.store_folder("acc-1", "INBOX", index).unwrap();
        let rows = store.snapshot("acc-1", "INBOX").unwrap().messages;
        assert_eq!(
            rows.iter()
                .map(|r| (r.uid, r.sender_verified))
                .collect::<Vec<_>>(),
            vec![(2, false), (1, true)]
        );
    }

    /// The index is rebuildable: a file of the previous format version reads as
    /// empty and is deleted, so no row without a verdict is ever shown as one.
    #[test]
    fn a_file_of_the_previous_format_version_is_discarded() {
        let dir = TempDir::new();
        let store = CacheStore::new(&dir.0, Arc::new(Key));
        let mut index = FolderIndex::new(1);
        index.upsert(vec![summary(1, true)], FOLDER_CAP);
        store.store_folder("acc-1", "INBOX", index).unwrap();
        let path = dir.0.join(DIR_NAME).join("acc-1.bin");
        let mut file = std::fs::read(&path).unwrap();
        file[MAGIC.len() - 1] = b'1';
        std::fs::write(&path, file).unwrap();
        assert!(store.snapshot("acc-1", "INBOX").is_none());
        assert!(!path.exists());
    }

    /// A real MDYC2 file (the previous format, same key and nonce layout) is
    /// discarded on read and deleted, so the index is rebuilt from the server.
    #[test]
    fn v2_file_is_discarded_and_rebuilt() {
        let dir = TempDir::new();
        let store = CacheStore::new(&dir.0, Arc::new(Key));
        let mut index = FolderIndex::new(1);
        index.upsert(vec![summary(1, true)], FOLDER_CAP);
        store.store_folder("acc-1", "INBOX", index).unwrap();
        let path = dir.0.join(DIR_NAME).join("acc-1.bin");
        let mut file = std::fs::read(&path).unwrap();
        file[..MAGIC.len()].copy_from_slice(b"MDYC2");
        std::fs::write(&path, file).unwrap();
        assert!(store.snapshot("acc-1", "INBOX").is_none());
        assert!(!path.exists());
    }

    #[test]
    fn v3_round_trip_keeps_threading_and_list_fields() {
        let dir = TempDir::new();
        let store = CacheStore::new(&dir.0, keys(7));
        let mut m = msg(1);
        m.message_id = Some("a@example.com".into());
        m.in_reply_to = Some("root@example.com".into());
        m.references = vec!["root@example.com".into(), "b@example.com".into()];
        m.list_id = Some("news <news.example.com>".into());
        m.list_unsubscribe = Some("<https://example.com/u?t=abc>".into());
        m.list_unsubscribe_one_click = true;
        m.keywords = vec!["Work".into(), "$Forwarded".into()];
        m.sender_state = Some(SenderState::Verified {
            domain: "example.com".into(),
        });
        let mut index = FolderIndex::new(11);
        index.upsert(vec![m], FOLDER_CAP);
        store.store_folder("acc-1", "INBOX", index).unwrap();

        let reopened = CacheStore::new(&dir.0, keys(7));
        let row = reopened
            .snapshot("acc-1", "INBOX")
            .unwrap()
            .messages
            .remove(0);
        assert_eq!(row.message_id.as_deref(), Some("a@example.com"));
        assert_eq!(row.in_reply_to.as_deref(), Some("root@example.com"));
        assert_eq!(row.references.len(), 2);
        assert_eq!(row.list_id.as_deref(), Some("news <news.example.com>"));
        assert_eq!(
            row.list_unsubscribe.as_deref(),
            Some("<https://example.com/u?t=abc>")
        );
        assert!(row.list_unsubscribe_one_click);
        assert_eq!(row.keywords, vec!["Work", "$Forwarded"]);
        assert_eq!(
            row.sender_state,
            Some(SenderState::Verified {
                domain: "example.com".into()
            })
        );
    }

    /// A real MDYC3 file (the previous format, same key and nonce layout) is
    /// discarded on read and deleted, so the index is rebuilt from the server.
    #[test]
    fn v3_file_is_discarded_and_rebuilt() {
        let dir = TempDir::new();
        let store = CacheStore::new(&dir.0, Arc::new(Key));
        let mut index = FolderIndex::new(1);
        index.upsert(vec![summary(1, true)], FOLDER_CAP);
        store.store_folder("acc-1", "INBOX", index).unwrap();
        let path = dir.0.join(DIR_NAME).join("acc-1.bin");
        let mut file = std::fs::read(&path).unwrap();
        file[..MAGIC.len()].copy_from_slice(b"MDYC3");
        std::fs::write(&path, file).unwrap();
        assert!(store.snapshot("acc-1", "INBOX").is_none());
        assert!(!path.exists());
    }

    #[test]
    fn v4_round_trip_keeps_has_attachments() {
        let dir = TempDir::new();
        let store = CacheStore::new(&dir.0, keys(7));
        let mut with_att = msg(1);
        with_att.has_attachments = true;
        let plain = msg(2);
        let mut index = FolderIndex::new(11);
        index.upsert(vec![with_att, plain], FOLDER_CAP);
        store.store_folder("acc-1", "INBOX", index).unwrap();

        let reopened = CacheStore::new(&dir.0, keys(7));
        let rows = reopened.snapshot("acc-1", "INBOX").unwrap().messages;
        // Rows are newest (highest UID) first.
        let by_uid = |uid: u32| rows.iter().find(|r| r.uid == uid).unwrap();
        assert!(by_uid(1).has_attachments);
        assert!(!by_uid(2).has_attachments);
    }

    /// Rows written before MDYC3 (only the old keys) load with the new fields empty.
    #[test]
    fn row_without_new_fields_deserialises() {
        let old = r#"{"uid":7,"from":[],"subject":"s","date":null,"seen":true,"flagged":false,"answered":false,"senderVerified":true}"#;
        let row: StoredRow = serde_json::from_str(old).unwrap();
        assert_eq!(row.uid, 7);
        assert!(row.sender_verified && row.seen);
        assert!(!row.has_attachments);
        assert!(row.message_id.is_none() && row.in_reply_to.is_none());
        assert!(row.references.is_empty() && row.keywords.is_empty());
        assert!(row.list_id.is_none() && row.list_unsubscribe.is_none());
        assert!(!row.list_unsubscribe_one_click);
        assert_eq!(row.gm_thread_id, None);
        assert_eq!(row.sender_state, None);
    }

    #[test]
    fn references_are_capped_to_last_ten() {
        let refs: Vec<String> = (0..12).map(|i| format!("r{i}@example.com")).collect();
        let mut m = msg(1);
        m.references = refs.clone();
        // The root (first) plus the last ten.
        let mut expected = vec![refs[0].clone()];
        expected.extend(refs[2..].iter().cloned());
        assert_eq!(StoredRow::from_summary(&m).references, expected);
        // Ten or fewer are kept whole.
        m.references = refs[..10].to_vec();
        assert_eq!(StoredRow::from_summary(&m).references, refs[..10].to_vec());
    }

    #[test]
    fn list_unsubscribe_truncates_on_char_boundary() {
        let mut m = msg(1);
        // "é" takes bytes 1023 and 1024, so the 1024-byte cut falls inside it.
        m.list_unsubscribe = Some(format!("{}é{}", "a".repeat(1023), "b".repeat(10)));
        let kept = StoredRow::from_summary(&m).list_unsubscribe.unwrap();
        assert_eq!(kept.len(), 1023);
        assert!(kept.chars().all(|c| c == 'a'));
        m.list_unsubscribe = Some("x".repeat(2000));
        let kept = StoredRow::from_summary(&m).list_unsubscribe.unwrap();
        assert_eq!(kept.len(), 1024);
    }

    #[test]
    fn keywords_drop_entries_over_limit() {
        let mut m = msg(1);
        let mut words = vec![
            "\\Seen".to_string(),
            "\\Flagged".into(),
            "k".repeat(65),
            "bad\u{7}".into(),
            "Ok".into(),
        ];
        words.extend((0..20).map(|i| format!("tag{i}")));
        m.keywords = words;
        let kept = StoredRow::from_summary(&m).keywords;
        // System flags, the over-long name, the control character and everything past sixteen are gone.
        assert_eq!(kept.len(), 16);
        assert_eq!(kept[0], "Ok");
        assert_eq!(kept[1], "tag0");
        assert!(kept.iter().all(|w| !w.starts_with('\\') && w.len() <= 64));
    }
}
