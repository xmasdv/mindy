//! The local address book: one sealed book file and one sealed file per photo,
//! under `<root>/contacts`.
//!
//! Every mutation is one locked read-modify-write. A book that cannot be opened
//! refuses every write and is never erased by a read: only [`ContactStore::erase_all`]
//! removes it, and only when the user asks.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use chrono::{DateTime, Utc};

use super::model::{
    self, BookFile, Contact, FREQUENCY_CAP, Frequency, GROUP_MEMBERS, Group, MAX_CONTACTS,
    MAX_GROUPS,
};
use super::photo;
use crate::error::{AppError, AppResult};
use crate::keychain::SecretStore;
use crate::sealed_store::{KeyPolicy, KeychainKey, SealedStore};

/// The credential-store entry of the book key.
pub const KEY_ENTRY: &str = "contacts-key";
const BOOK_MAGIC: &[u8] = b"MDCT1";
const PHOTO_MAGIC: &[u8] = b"MDCP1";
const BOOK_AAD: &[u8] = b"contacts/book";
const BOOK_FILE: &str = "book.bin";
const PHOTO_DIR: &str = "photos";

/// What a save does with the contact's photo.
pub enum PhotoChange {
    Keep,
    Remove,
    /// Raw image bytes from the user; validated and re-encoded before storing.
    Replace(Vec<u8>),
}

/// A save's photo step, resolved before the book is written.
enum PhotoStep {
    Keep,
    Remove,
    Write(String),
}

pub struct ContactStore {
    dir: PathBuf,
    key: Arc<KeychainKey>,
    book: SealedStore,
    lock: Mutex<()>,
}

impl ContactStore {
    /// The store under `<root>/contacts`. Its key is created only when absent.
    pub fn new(root: &Path, secrets: Arc<dyn SecretStore>) -> Self {
        let dir = root.join("contacts");
        let key = Arc::new(KeychainKey::with_policy(
            secrets,
            KEY_ENTRY,
            KeyPolicy::CreateOnlyIfAbsent,
        ));
        let book = SealedStore::new(dir.join(BOOK_FILE), BOOK_MAGIC, BOOK_AAD, key.clone());
        Self {
            dir,
            key,
            book,
            lock: Mutex::new(()),
        }
    }

    /// The saved book; a missing book is empty. An unreadable book is an error.
    pub fn load(&self) -> AppResult<BookFile> {
        let _guard = crate::state::lock(&self.lock);
        self.read_book()
    }

    /// Adds or replaces a contact. Its group ids must exist.
    pub fn save_contact(&self, contact: Contact, change: PhotoChange) -> AppResult<Contact> {
        let mut contact = model::validate(contact)?;
        if contact.id.is_empty() {
            contact.id = model::new_id();
        }
        if !model::valid_id(&contact.id) {
            return Err(AppError::Invalid("the contact id is not valid".into()));
        }
        if contact.uid.is_empty() {
            contact.uid = model::new_id();
        }
        contact.updated = Utc::now();
        // The photo is prepared before anything changes: a refused photo writes nothing.
        let step = match change {
            PhotoChange::Keep => PhotoStep::Keep,
            PhotoChange::Remove => PhotoStep::Remove,
            PhotoChange::Replace(bytes) => PhotoStep::Write(photo::prepare_contact_photo(&bytes)?),
        };
        let saved = self.mutate(|book| {
            let position = book.contacts.iter().position(|c| c.id == contact.id);
            if position.is_none() && book.contacts.len() >= MAX_CONTACTS {
                return Err(AppError::TooLarge("the address book is full".into()));
            }
            contact.has_photo = match &step {
                PhotoStep::Keep => position.is_some_and(|i| book.contacts[i].has_photo),
                PhotoStep::Remove => false,
                PhotoStep::Write(_) => true,
            };
            set_membership(book, &contact.id, &contact.groups)?;
            match position {
                Some(i) => book.contacts[i] = contact.clone(),
                None => book.contacts.push(contact.clone()),
            }
            relink(book);
            Ok(contact)
        })?;
        // The file step runs only once the book is written.
        match step {
            PhotoStep::Keep => {}
            PhotoStep::Remove => self.photo_file(&saved.id).erase()?,
            PhotoStep::Write(uri) => self.photo_file(&saved.id).write(uri.as_bytes())?,
        }
        Ok(saved)
    }

    /// Runs an import's edits as one locked read-modify-write. The book is written
    /// only when `apply` returns `Ok`, so a refused row leaves the book unchanged.
    pub fn apply_import<R>(
        &self,
        apply: impl FnOnce(&mut BookFile) -> AppResult<R>,
    ) -> AppResult<R> {
        self.mutate(apply)
    }

    /// Stores the photos of contacts an import wrote, after the book is written.
    /// Returns how many could not be stored; the contacts themselves are kept.
    pub fn store_photos(&self, photos: &[(String, String)]) -> u32 {
        let mut failed = 0u32;
        for (id, uri) in photos {
            if self.photo_file(id).write(uri.as_bytes()).is_err() {
                failed = failed.saturating_add(1);
            }
        }
        failed
    }

    /// Removes contacts, their photos and their group memberships. Unknown ids are ignored.
    pub fn delete_contacts(&self, ids: &[String]) -> AppResult<()> {
        self.mutate(|book| {
            book.contacts.retain(|c| !ids.contains(&c.id));
            for group in &mut book.groups {
                group.members.retain(|m| !ids.contains(m));
            }
            relink(book);
            Ok(())
        })?;
        for id in ids.iter().filter(|id| model::valid_id(id)) {
            self.photo_file(id).erase()?;
        }
        Ok(())
    }

    /// Adds or replaces a group. Every member must be a contact in the book.
    pub fn save_group(&self, group: Group) -> AppResult<Group> {
        let mut group = model::validate_group(group)?;
        if group.id.is_empty() {
            group.id = model::new_id();
        }
        if !model::valid_id(&group.id) {
            return Err(AppError::Invalid("the group id is not valid".into()));
        }
        self.mutate(|book| {
            let known: HashSet<&str> = book.contacts.iter().map(|c| c.id.as_str()).collect();
            if group.members.iter().any(|m| !known.contains(m.as_str())) {
                return Err(AppError::Invalid(
                    "a group member is not in the address book".into(),
                ));
            }
            let position = book.groups.iter().position(|g| g.id == group.id);
            if position.is_none() && book.groups.len() >= MAX_GROUPS {
                return Err(AppError::TooLarge("there are too many groups".into()));
            }
            match position {
                Some(i) => book.groups[i] = group.clone(),
                None => book.groups.push(group.clone()),
            }
            relink(book);
            Ok(group)
        })
    }

    /// Removes a group. Its members stay in the book.
    pub fn delete_group(&self, id: &str) -> AppResult<()> {
        self.mutate(|book| {
            book.groups.retain(|g| g.id != id);
            relink(book);
            Ok(())
        })
    }

    /// Counts one sent message: each address once, whatever the number of
    /// times it appears in To, Cc and Bcc.
    pub fn record_sent(&self, addresses: &[String]) -> AppResult<()> {
        let now = Utc::now();
        // Only plain addresses are counted: lowercased, at most 254 characters.
        let keys: BTreeSet<String> = addresses
            .iter()
            .map(|a| a.trim().to_lowercase())
            .filter(|a| model::valid_email(a))
            .collect();
        if keys.is_empty() {
            return Ok(());
        }
        self.mutate(|book| {
            for key in keys {
                let entry = book
                    .frequency
                    .entry(key)
                    .or_insert(Frequency { sent: 0, last: now });
                entry.sent = entry.sent.saturating_add(1);
                entry.last = now;
            }
            cap_frequency(&mut book.frequency);
            Ok(())
        })
    }

    /// Drops every recipient count. Contacts and groups are kept. Used when
    /// the user switches counting off.
    pub fn clear_frequency(&self) -> AppResult<()> {
        self.mutate(|book| {
            book.frequency.clear();
            Ok(())
        })
    }

    /// The photo as a `data:` URI; `None` when the contact has none.
    pub fn photo(&self, id: &str) -> AppResult<Option<String>> {
        if !model::valid_id(id) {
            return Err(AppError::Invalid("the contact id is not valid".into()));
        }
        let file = self.photo_file(id);
        let Some(bytes) = file.read()? else {
            return Ok(None);
        };
        String::from_utf8(bytes)
            .map(Some)
            .map_err(|_| AppError::Unreadable {
                file: format!("{id}.bin"),
            })
    }

    /// Deletes the book, every photo and the book key. Reads nothing, so it
    /// also works when the book is unreadable. Explicit user action only.
    pub fn erase_all(&self) -> AppResult<()> {
        let _guard = crate::state::lock(&self.lock);
        match std::fs::remove_dir_all(&self.dir) {
            Ok(()) => {}
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(e) => return Err(AppError::Storage(e.to_string())),
        }
        self.key.delete_entry()
    }

    /// One locked read-modify-write. When `change` fails, nothing is written.
    fn mutate<R>(&self, change: impl FnOnce(&mut BookFile) -> AppResult<R>) -> AppResult<R> {
        let _guard = crate::state::lock(&self.lock);
        let mut book = self.read_book()?;
        let out = change(&mut book)?;
        self.write_book(&book)?;
        Ok(out)
    }

    fn read_book(&self) -> AppResult<BookFile> {
        let Some(plain) = self.book.read()? else {
            return Ok(BookFile::default());
        };
        serde_json::from_slice::<BookFile>(&plain)
            .ok()
            .filter(|book| (1..=model::BOOK_VERSION).contains(&book.version))
            .ok_or_else(|| AppError::Unreadable {
                file: BOOK_FILE.into(),
            })
    }

    fn write_book(&self, book: &BookFile) -> AppResult<()> {
        let json = serde_json::to_vec(book).map_err(|e| AppError::Storage(e.to_string()))?;
        self.book.write(&json)
    }

    /// The photo file of one contact. The AAD binds it to that contact's id.
    fn photo_file(&self, id: &str) -> SealedStore {
        let aad = format!("contacts/photo/{id}");
        SealedStore::new(
            self.dir.join(PHOTO_DIR).join(format!("{id}.bin")),
            PHOTO_MAGIC,
            aad.as_bytes(),
            self.key.clone(),
        )
    }
}

/// Puts `contact_id` into exactly the groups named in `groups`.
fn set_membership(book: &mut BookFile, contact_id: &str, groups: &[String]) -> AppResult<()> {
    for group in &mut book.groups {
        group.members.retain(|m| m != contact_id);
    }
    for id in groups {
        let group = book
            .groups
            .iter_mut()
            .find(|g| &g.id == id)
            .ok_or_else(|| AppError::Invalid("a group does not exist".into()))?;
        if group.members.len() >= GROUP_MEMBERS {
            return Err(AppError::TooLarge("a group is full".into()));
        }
        if !group.members.iter().any(|m| m == contact_id) {
            group.members.push(contact_id.to_string());
        }
    }
    Ok(())
}

/// Recomputes every contact's group ids from the groups' members.
fn relink(book: &mut BookFile) {
    let mut by_contact: HashMap<&str, Vec<String>> = HashMap::new();
    for group in &book.groups {
        for member in &group.members {
            by_contact
                .entry(member.as_str())
                .or_default()
                .push(group.id.clone());
        }
    }
    for contact in &mut book.contacts {
        contact.groups = by_contact
            .get(contact.id.as_str())
            .cloned()
            .unwrap_or_default();
    }
}

/// Keeps the newest `FREQUENCY_CAP` addresses; the least recently written go first.
fn cap_frequency(map: &mut BTreeMap<String, Frequency>) {
    if map.len() <= FREQUENCY_CAP {
        return;
    }
    let mut by_age: Vec<(DateTime<Utc>, String)> =
        map.iter().map(|(k, v)| (v.last, k.clone())).collect();
    by_age.sort();
    for (_, key) in by_age.into_iter().take(map.len() - FREQUENCY_CAP) {
        map.remove(&key);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::error::ErrorKind;
    use crate::keychain::MemoryStore;
    use crate::test_support::TempDir;

    fn secrets() -> Arc<dyn SecretStore> {
        Arc::new(MemoryStore::default())
    }

    fn person(name: &str, email: &str) -> Contact {
        Contact {
            id: String::new(),
            uid: String::new(),
            display_name: name.into(),
            given: None,
            family: None,
            emails: vec![model::LabeledValue {
                label: "work".into(),
                value: email.into(),
            }],
            phones: Vec::new(),
            org: None,
            title: None,
            notes: None,
            has_photo: false,
            groups: Vec::new(),
            source: model::ContactSource::Local,
            etag: None,
            read_only: false,
            favorite: false,
            nickname: None,
            birthday: None,
            anniversary: None,
            department: None,
            addresses: Vec::new(),
            websites: Vec::new(),
            handles: Vec::new(),
            related: Vec::new(),
            updated: Utc::now(),
        }
    }

    fn png() -> Vec<u8> {
        let image = image::RgbaImage::from_pixel(16, 16, image::Rgba([10, 120, 200, 255]));
        let mut out = Vec::new();
        image::DynamicImage::ImageRgba8(image)
            .write_to(&mut std::io::Cursor::new(&mut out), image::ImageFormat::Png)
            .unwrap();
        out
    }

    fn book_path(dir: &TempDir) -> PathBuf {
        dir.0.join("contacts").join(BOOK_FILE)
    }

    fn find<'a>(book: &'a BookFile, id: &str) -> &'a Contact {
        book.contacts
            .iter()
            .find(|c| c.id == id)
            .expect("the contact is stored")
    }

    #[test]
    fn contact_round_trip_through_sealed_store() {
        let dir = TempDir::new();
        let s = secrets();
        let saved = ContactStore::new(&dir.0, s.clone())
            .save_contact(person("Ana", "ana@example.com"), PhotoChange::Keep)
            .unwrap();
        let raw = std::fs::read(book_path(&dir)).unwrap();
        assert!(raw.starts_with(BOOK_MAGIC));
        assert!(!String::from_utf8_lossy(&raw).contains("ana@example.com"));
        let loaded = ContactStore::new(&dir.0, s).load().unwrap();
        assert_eq!(loaded.contacts.len(), 1);
        let got = find(&loaded, &saved.id);
        assert_eq!(got.display_name, "Ana");
        assert_eq!(got.emails, saved.emails);
        assert_eq!(got.uid, saved.uid);
        assert!(!got.uid.is_empty());
    }

    #[test]
    fn rejected_contact_leaves_file_unchanged() {
        let dir = TempDir::new();
        let store = ContactStore::new(&dir.0, secrets());
        store
            .save_contact(person("Ana", "ana@example.com"), PhotoChange::Keep)
            .unwrap();
        let before = std::fs::read(book_path(&dir)).unwrap();
        let bad = store.save_contact(person("Bad", "not-an-email"), PhotoChange::Keep);
        assert!(bad.is_err());
        assert_eq!(std::fs::read(book_path(&dir)).unwrap(), before);
        assert_eq!(store.load().unwrap().contacts.len(), 1);
    }

    #[test]
    fn garbled_key_entry_is_not_overwritten() {
        let dir = TempDir::new();
        let s = secrets();
        s.set(KEY_ENTRY, "not a key").unwrap();
        let store = ContactStore::new(&dir.0, s.clone());
        let saved = store.save_contact(person("Ana", "ana@example.com"), PhotoChange::Keep);
        assert!(saved.is_err());
        assert_eq!(s.get(KEY_ENTRY).unwrap().as_deref(), Some("not a key"));
        assert!(!book_path(&dir).exists());
    }

    #[test]
    fn unreadable_book_refuses_writes_and_is_not_erased() {
        let dir = TempDir::new();
        let s = secrets();
        let store = ContactStore::new(&dir.0, s.clone());
        store
            .save_contact(person("Ana", "ana@example.com"), PhotoChange::Keep)
            .unwrap();
        let mut raw = std::fs::read(book_path(&dir)).unwrap();
        let last = raw.len() - 1;
        raw[last] ^= 0x01;
        std::fs::write(book_path(&dir), &raw).unwrap();

        let err = store.load().unwrap_err();
        assert_eq!(err.kind(), ErrorKind::Storage);
        assert_eq!(err.detail().as_deref(), Some("unreadable"));
        assert!(
            store
                .save_contact(person("Bo", "bo@example.com"), PhotoChange::Keep)
                .is_err()
        );
        assert!(store.record_sent(&["ana@example.com".to_string()]).is_err());
        assert!(store.delete_contacts(&[]).is_err());
        assert_eq!(std::fs::read(book_path(&dir)).unwrap(), raw);
        assert!(s.get(KEY_ENTRY).unwrap().is_some());
    }

    #[test]
    fn erase_all_removes_book_photos_and_key_entry() {
        let dir = TempDir::new();
        let s = secrets();
        let store = ContactStore::new(&dir.0, s.clone());
        let ana = store
            .save_contact(
                person("Ana", "ana@example.com"),
                PhotoChange::Replace(png()),
            )
            .unwrap();
        assert!(store.photo(&ana.id).unwrap().is_some());
        store.erase_all().unwrap();
        assert!(!dir.0.join("contacts").exists());
        assert!(s.get(KEY_ENTRY).unwrap().is_none());
        assert!(store.load().unwrap().contacts.is_empty());
    }

    #[test]
    fn a_photo_file_that_is_gone_reads_as_no_photo() {
        let dir = TempDir::new();
        let store = ContactStore::new(&dir.0, secrets());
        let ana = store
            .save_contact(
                person("Ana", "ana@example.com"),
                PhotoChange::Replace(png()),
            )
            .unwrap();
        assert!(ana.has_photo);
        std::fs::remove_file(photo_path(&dir, &ana.id)).unwrap();
        assert_eq!(store.photo(&ana.id).unwrap(), None);
    }

    #[test]
    fn photo_round_trip_and_aad_swap_is_rejected() {
        let dir = TempDir::new();
        let store = ContactStore::new(&dir.0, secrets());
        let ana = store
            .save_contact(
                person("Ana", "ana@example.com"),
                PhotoChange::Replace(png()),
            )
            .unwrap();
        let bo = store
            .save_contact(person("Bo", "bo@example.com"), PhotoChange::Keep)
            .unwrap();
        let uri = store.photo(&ana.id).unwrap().unwrap();
        assert!(uri.starts_with("data:image/"));
        let photos = dir.0.join("contacts").join(PHOTO_DIR);
        std::fs::copy(
            photos.join(format!("{}.bin", ana.id)),
            photos.join(format!("{}.bin", bo.id)),
        )
        .unwrap();
        assert!(store.photo(&bo.id).is_err());
        assert!(store.photo(&ana.id).unwrap().is_some());
    }

    #[test]
    fn frequency_counts_each_address_once_per_message_and_is_capped() {
        let dir = TempDir::new();
        let store = ContactStore::new(&dir.0, secrets());
        let sent = [
            "Ana@Example.com".to_string(),
            "ana@example.com ".to_string(),
            "bo@example.com".to_string(),
        ];
        store.record_sent(&sent).unwrap();
        store.record_sent(&["ana@example.com".to_string()]).unwrap();
        let book = store.load().unwrap();
        assert_eq!(book.frequency["ana@example.com"].sent, 2);
        assert_eq!(book.frequency["bo@example.com"].sent, 1);

        let many: Vec<String> = (0..FREQUENCY_CAP + 10)
            .map(|i| format!("user{i}@example.com"))
            .collect();
        store.record_sent(&many).unwrap();
        assert_eq!(store.load().unwrap().frequency.len(), FREQUENCY_CAP);
    }

    #[test]
    fn group_membership_stays_in_step_with_contacts() {
        let dir = TempDir::new();
        let store = ContactStore::new(&dir.0, secrets());
        let ana = store
            .save_contact(person("Ana", "ana@example.com"), PhotoChange::Keep)
            .unwrap();
        let bo = store
            .save_contact(person("Bo", "bo@example.com"), PhotoChange::Keep)
            .unwrap();
        let unknown = Group {
            id: String::new(),
            name: "Ghosts".into(),
            members: vec![model::new_id()],
        };
        assert!(store.save_group(unknown).is_err());
        let team = store
            .save_group(Group {
                id: String::new(),
                name: "Team".into(),
                members: vec![ana.id.clone(), bo.id.clone()],
            })
            .unwrap();
        let book = store.load().unwrap();
        assert_eq!(find(&book, &ana.id).groups, vec![team.id.clone()]);
        store
            .delete_contacts(std::slice::from_ref(&ana.id))
            .unwrap();
        let book = store.load().unwrap();
        assert_eq!(book.groups[0].members, vec![bo.id.clone()]);
        assert!(find(&book, &bo.id).groups.contains(&team.id));
        assert_eq!(book.contacts.len(), 1);
        store.delete_group(&team.id).unwrap();
        assert!(find(&store.load().unwrap(), &bo.id).groups.is_empty());
    }

    fn photo_path(dir: &TempDir, id: &str) -> PathBuf {
        dir.0
            .join("contacts")
            .join(PHOTO_DIR)
            .join(format!("{id}.bin"))
    }

    #[test]
    fn a_refused_save_with_a_photo_change_writes_nothing() {
        let dir = TempDir::new();
        let store = ContactStore::new(&dir.0, secrets());
        let ana = store
            .save_contact(
                person("Ana", "ana@example.com"),
                PhotoChange::Replace(png()),
            )
            .unwrap();
        let book_before = std::fs::read(book_path(&dir)).unwrap();
        let photo_before = std::fs::read(photo_path(&dir, &ana.id)).unwrap();
        let mut edited = ana.clone();
        edited.groups = vec![model::new_id()];
        assert!(
            store
                .save_contact(edited.clone(), PhotoChange::Remove)
                .is_err()
        );
        assert!(
            store
                .save_contact(edited.clone(), PhotoChange::Replace(png()))
                .is_err()
        );
        assert!(store.save_contact(edited, PhotoChange::Keep).is_err());
        assert_eq!(std::fs::read(book_path(&dir)).unwrap(), book_before);
        assert_eq!(
            std::fs::read(photo_path(&dir, &ana.id)).unwrap(),
            photo_before
        );
        assert!(store.photo(&ana.id).unwrap().is_some());
    }

    #[test]
    fn a_new_contact_with_an_unknown_group_adds_no_photo_file() {
        let dir = TempDir::new();
        let store = ContactStore::new(&dir.0, secrets());
        store
            .save_contact(
                person("Ana", "ana@example.com"),
                PhotoChange::Replace(png()),
            )
            .unwrap();
        let mut bo = person("Bo", "bo@example.com");
        bo.id = model::new_id();
        bo.groups = vec![model::new_id()];
        assert!(store.save_contact(bo, PhotoChange::Replace(png())).is_err());
        let photos = std::fs::read_dir(dir.0.join("contacts").join(PHOTO_DIR)).unwrap();
        assert_eq!(photos.count(), 1);
        assert_eq!(store.load().unwrap().contacts.len(), 1);
    }

    #[test]
    fn unknown_group_refusals_write_nothing() {
        let dir = TempDir::new();
        let store = ContactStore::new(&dir.0, secrets());
        let ana = store
            .save_contact(person("Ana", "ana@example.com"), PhotoChange::Keep)
            .unwrap();
        let before = std::fs::read(book_path(&dir)).unwrap();
        let ghost = Group {
            id: String::new(),
            name: "Ghosts".into(),
            members: vec![ana.id.clone(), model::new_id()],
        };
        assert!(store.save_group(ghost).is_err());
        let mut edited = ana.clone();
        edited.groups = vec![model::new_id()];
        assert!(store.save_contact(edited, PhotoChange::Keep).is_err());
        assert_eq!(std::fs::read(book_path(&dir)).unwrap(), before);
    }

    #[test]
    fn a_book_from_a_newer_layout_is_unreadable() {
        let dir = TempDir::new();
        let s = secrets();
        let store = ContactStore::new(&dir.0, s.clone());
        store
            .save_contact(person("Ana", "ana@example.com"), PhotoChange::Keep)
            .unwrap();
        let key = Arc::new(KeychainKey::with_policy(
            s.clone(),
            KEY_ENTRY,
            KeyPolicy::CreateOnlyIfAbsent,
        ));
        SealedStore::new(book_path(&dir), BOOK_MAGIC, BOOK_AAD, key)
            .write(br#"{"version":2,"contacts":[],"groups":[],"frequency":{}}"#)
            .unwrap();
        let err = store.load().unwrap_err();
        assert_eq!(err.detail().as_deref(), Some("unreadable"));
        assert!(store.record_sent(&["ana@example.com".to_string()]).is_err());
    }

    #[test]
    fn notes_keep_line_breaks_and_refuse_nul() {
        let dir = TempDir::new();
        let store = ContactStore::new(&dir.0, secrets());
        let mut ana = person("Ana", "ana@example.com");
        ana.notes = Some("Line one\r\nLine two\r\tindented\n".into());
        let saved = store.save_contact(ana.clone(), PhotoChange::Keep).unwrap();
        assert_eq!(
            find(&store.load().unwrap(), &saved.id).notes.as_deref(),
            Some("Line one\nLine two\n\tindented")
        );
        ana.id = saved.id.clone();
        ana.notes = Some("bad\u{0}note".into());
        assert!(store.save_contact(ana, PhotoChange::Keep).is_err());
    }

    #[test]
    fn uid_etag_and_source_strings_are_capped() {
        let dir = TempDir::new();
        let store = ContactStore::new(&dir.0, secrets());
        let mut long_uid = person("Ana", "ana@example.com");
        long_uid.uid = "u".repeat(255);
        assert!(store.save_contact(long_uid, PhotoChange::Keep).is_err());
        let mut long_etag = person("Ana", "ana@example.com");
        long_etag.etag = Some("e".repeat(300));
        assert!(store.save_contact(long_etag, PhotoChange::Keep).is_err());
        let mut bad_source = person("Ana", "ana@example.com");
        bad_source.source = model::ContactSource::Online {
            source_id: "line\nbreak".into(),
        };
        assert!(store.save_contact(bad_source, PhotoChange::Keep).is_err());
        assert!(!book_path(&dir).exists());
    }

    #[test]
    fn record_sent_counts_only_plain_addresses() {
        let dir = TempDir::new();
        let store = ContactStore::new(&dir.0, secrets());
        let junk = [
            "not an address".to_string(),
            format!("{}@example.com", "a".repeat(300)),
            "Ana@Example.com".to_string(),
        ];
        store.record_sent(&junk).unwrap();
        let book = store.load().unwrap();
        assert_eq!(book.frequency.len(), 1);
        assert_eq!(book.frequency["ana@example.com"].sent, 1);
    }

    #[test]
    fn clearing_the_counts_keeps_contacts_and_groups() {
        let dir = TempDir::new();
        let store = ContactStore::new(&dir.0, secrets());
        let ana = store
            .save_contact(person("Ana", "ana@example.com"), PhotoChange::Keep)
            .unwrap();
        store
            .save_group(Group {
                id: String::new(),
                name: "Team".into(),
                members: vec![ana.id.clone()],
            })
            .unwrap();
        store.record_sent(&["ana@example.com".to_string()]).unwrap();
        store.clear_frequency().unwrap();
        let book = store.load().unwrap();
        assert!(book.frequency.is_empty());
        assert_eq!(book.contacts.len(), 1);
        assert_eq!(book.groups.len(), 1);
        assert_eq!(book.groups[0].members, vec![ana.id]);
    }

    #[test]
    fn an_import_that_fails_writes_nothing_and_one_that_succeeds_writes_all() {
        let dir = TempDir::new();
        let store = ContactStore::new(&dir.0, secrets());
        store
            .save_contact(person("Ana", "ana@example.com"), PhotoChange::Keep)
            .expect("saves");
        let before = store.load().expect("loads");

        let refused = store.apply_import(|book| {
            book.contacts.push(person("Bea", "bea@example.com"));
            Err::<(), AppError>(AppError::Invalid("refused".into()))
        });
        assert!(refused.is_err());
        assert_eq!(
            store.load().expect("loads"),
            before,
            "a refused import changes nothing"
        );

        let written = store.apply_import(|book| {
            book.contacts.push(person("Bea", "bea@example.com"));
            Ok(())
        });
        assert!(written.is_ok());
        assert_eq!(store.load().expect("loads").contacts.len(), 2);
    }
}
