//! AES-256-GCM sealed files, shared by every encrypted store (the header index
//! in `cache.rs`, and the address book of 2.0).
//!
//! A sealed file is `MAGIC | nonce (12 bytes) | ciphertext and tag`. The magic
//! names the format, the AAD binds the file to its owner (an account id, or a
//! store name), and each purpose has its own key entry in the OS credential
//! store, so a file cannot be opened with another store's key or moved to
//! another store. A fresh random nonce is used for every write.

use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use aes_gcm::aead::{Aead, KeyInit, Payload};
use aes_gcm::{Aes256Gcm, Nonce};
use base64::Engine;

use crate::error::{AppError, AppResult};
use crate::keychain::SecretStore;
use crate::store::write_atomic;

pub(crate) const KEY_LEN: usize = 32;
pub(crate) const NONCE_LEN: usize = 12;
const TAG_LEN: usize = 16;

// ---------- Key ----------

/// Supplies the 32-byte key of one store. Production reads the OS credential
/// store; tests inject a fixed key.
pub trait KeyProvider: Send + Sync {
    fn key(&self) -> AppResult<[u8; KEY_LEN]>;
}

/// What a [`KeychainKey`] does when its entry exists but cannot be decoded.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KeyPolicy {
    /// Replace the entry with a new key. The header index uses this: its files
    /// are rebuilt from the server.
    ReplaceUnreadable,
    /// Create a key only when the entry is absent. An entry that exists but
    /// cannot be decoded is an error and is never overwritten, because the
    /// files it protects cannot be rebuilt (the address book).
    CreateOnlyIfAbsent,
}

/// The key of one store in the OS credential store, created on first use.
pub struct KeychainKey {
    secrets: Arc<dyn SecretStore>,
    entry: &'static str,
    policy: KeyPolicy,
    loaded: Mutex<Option<[u8; KEY_LEN]>>,
}

impl KeychainKey {
    /// `entry` is the credential-store name of this store's key, for example `cache-key`.
    /// Uses [`KeyPolicy::ReplaceUnreadable`].
    pub fn new(secrets: Arc<dyn SecretStore>, entry: &'static str) -> Self {
        Self::with_policy(secrets, entry, KeyPolicy::ReplaceUnreadable)
    }

    pub fn with_policy(
        secrets: Arc<dyn SecretStore>,
        entry: &'static str,
        policy: KeyPolicy,
    ) -> Self {
        Self {
            secrets,
            entry,
            policy,
            loaded: Mutex::new(None),
        }
    }

    /// A new random key, stored in the credential store.
    fn create(&self) -> AppResult<[u8; KEY_LEN]> {
        let key = random_bytes::<KEY_LEN>()?;
        let text = base64::engine::general_purpose::STANDARD.encode(key);
        self.secrets.set(self.entry, &text)?;
        Ok(key)
    }

    /// Deletes the key from the credential store and from memory. The next
    /// [`key`](KeyProvider::key) creates a new one, so files sealed with the
    /// old key can no longer be opened: this is the erase of the store.
    pub fn delete_entry(&self) -> AppResult<()> {
        let mut loaded = crate::state::lock(&self.loaded);
        self.secrets.delete(self.entry)?;
        *loaded = None;
        Ok(())
    }
}

pub(crate) fn decode_key(text: &str) -> Option<[u8; KEY_LEN]> {
    let bytes = base64::engine::general_purpose::STANDARD
        .decode(text.trim())
        .ok()?;
    <[u8; KEY_LEN]>::try_from(bytes).ok()
}

fn random_bytes<const N: usize>() -> AppResult<[u8; N]> {
    let mut bytes = [0u8; N];
    getrandom::fill(&mut bytes).map_err(|e| AppError::Secret(format!("no random numbers: {e}")))?;
    Ok(bytes)
}

impl KeyProvider for KeychainKey {
    fn key(&self) -> AppResult<[u8; KEY_LEN]> {
        let mut loaded = crate::state::lock(&self.loaded);
        if let Some(key) = *loaded {
            return Ok(key);
        }
        let key = match self.secrets.get(self.entry)? {
            Some(text) => match decode_key(&text) {
                Some(key) => key,
                None if self.policy == KeyPolicy::CreateOnlyIfAbsent => {
                    return Err(AppError::Secret(format!(
                        "the key {} is unreadable and was not replaced",
                        self.entry
                    )));
                }
                // Files made with a lost key cannot be read and are rebuilt or erased.
                None => self.create()?,
            },
            // First use: a new key.
            None => self.create()?,
        };
        *loaded = Some(key);
        Ok(key)
    }
}

// ---------- Encryption ----------

/// Seals `plain` as `magic | nonce | ciphertext`, bound to `aad`.
pub(crate) fn seal(
    magic: &[u8],
    key: &[u8; KEY_LEN],
    aad: &[u8],
    plain: &[u8],
) -> AppResult<Vec<u8>> {
    let storage = |m: &str| AppError::Storage(m.to_string());
    let cipher = Aes256Gcm::new_from_slice(key).map_err(|_| storage("invalid sealed-store key"))?;
    let nonce_bytes = random_bytes::<NONCE_LEN>()?;
    let sealed = cipher
        .encrypt(&Nonce::from(nonce_bytes), Payload { msg: plain, aad })
        .map_err(|_| storage("could not encrypt the sealed file"))?;
    let mut out = Vec::with_capacity(magic.len() + NONCE_LEN + sealed.len());
    out.extend_from_slice(magic);
    out.extend_from_slice(&nonce_bytes);
    out.extend_from_slice(&sealed);
    Ok(out)
}

/// `None` for anything that is not a valid, untampered file with this magic,
/// key and AAD.
pub(crate) fn open(magic: &[u8], key: &[u8; KEY_LEN], aad: &[u8], file: &[u8]) -> Option<Vec<u8>> {
    let rest = file.strip_prefix(magic)?;
    if rest.len() < NONCE_LEN + TAG_LEN {
        return None;
    }
    let (nonce, sealed) = rest.split_at(NONCE_LEN);
    let nonce = Nonce::try_from(nonce).ok()?;
    let cipher = Aes256Gcm::new_from_slice(key).ok()?;
    cipher.decrypt(&nonce, Payload { msg: sealed, aad }).ok()
}

// ---------- File ----------

/// One sealed file of one store.
pub struct SealedStore {
    path: PathBuf,
    magic: &'static [u8],
    aad: Vec<u8>,
    keys: Arc<dyn KeyProvider>,
}

impl SealedStore {
    pub fn new(
        path: PathBuf,
        magic: &'static [u8],
        aad: &[u8],
        keys: Arc<dyn KeyProvider>,
    ) -> Self {
        Self {
            path,
            magic,
            aad: aad.to_vec(),
            keys,
        }
    }

    /// The decrypted content. A missing file is `None`. A file that cannot be
    /// authenticated (wrong key, wrong magic or AAD, tampered, or not sealed at
    /// all) is [`AppError::Unreadable`] and is never read as empty, so a later
    /// write cannot silently replace it; the caller decides whether to reset.
    pub fn read(&self) -> AppResult<Option<Vec<u8>>> {
        let raw = match std::fs::read(&self.path) {
            Ok(raw) => raw,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
            Err(e) => return Err(AppError::Storage(e.to_string())),
        };
        let key = self.keys.key()?;
        open(self.magic, &key, &self.aad, &raw)
            .map(Some)
            .ok_or_else(|| AppError::Unreadable {
                file: self.file_name(),
            })
    }

    fn file_name(&self) -> String {
        self.path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default()
    }

    /// Seals `plain` with a fresh nonce and replaces the file atomically.
    pub fn write(&self, plain: &[u8]) -> AppResult<()> {
        let key = self.keys.key()?;
        let sealed = seal(self.magic, &key, &self.aad, plain)?;
        write_atomic(&self.path, &sealed)
    }

    /// Deletes the file. A missing file is not an error.
    pub fn erase(&self) -> AppResult<()> {
        match std::fs::remove_file(&self.path) {
            Ok(()) => Ok(()),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
            Err(e) => Err(AppError::Storage(e.to_string())),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::keychain::{MemoryStore, SecretStore};
    use crate::test_support::TempDir;

    const MAGIC_A: &[u8] = b"MDTST1";
    const MAGIC_B: &[u8] = b"MDTST2";

    struct FixedKey([u8; KEY_LEN]);

    impl KeyProvider for FixedKey {
        fn key(&self) -> AppResult<[u8; KEY_LEN]> {
            Ok(self.0)
        }
    }

    fn fixed(byte: u8) -> Arc<dyn KeyProvider> {
        Arc::new(FixedKey([byte; KEY_LEN]))
    }

    fn store(dir: &TempDir, magic: &'static [u8], aad: &[u8], byte: u8) -> SealedStore {
        SealedStore::new(dir.0.join("sealed.bin"), magic, aad, fixed(byte))
    }

    #[test]
    fn round_trip_returns_the_written_bytes() {
        let dir = TempDir::new();
        let s = store(&dir, MAGIC_A, b"contacts/book", 1);
        s.write(b"hello book").unwrap();
        assert_eq!(s.read().unwrap().as_deref(), Some(b"hello book".as_slice()));
    }

    #[test]
    fn wrong_aad_fails() {
        let dir = TempDir::new();
        store(&dir, MAGIC_A, b"contacts/book", 1)
            .write(b"x")
            .unwrap();
        assert!(store(&dir, MAGIC_A, b"contacts/photo", 1).read().is_err());
    }

    #[test]
    fn wrong_magic_fails() {
        let dir = TempDir::new();
        store(&dir, MAGIC_A, b"aad", 1).write(b"x").unwrap();
        assert!(store(&dir, MAGIC_B, b"aad", 1).read().is_err());
    }

    #[test]
    fn wrong_key_fails() {
        let dir = TempDir::new();
        store(&dir, MAGIC_A, b"aad", 1).write(b"x").unwrap();
        assert!(store(&dir, MAGIC_A, b"aad", 2).read().is_err());
    }

    #[test]
    fn tampered_byte_fails() {
        let dir = TempDir::new();
        let s = store(&dir, MAGIC_A, b"aad", 1);
        s.write(b"x").unwrap();
        let mut raw = std::fs::read(&s.path).unwrap();
        let last = raw.len() - 1;
        raw[last] ^= 0x01;
        std::fs::write(&s.path, raw).unwrap();
        assert!(s.read().is_err());
    }

    #[test]
    fn fresh_nonce_per_write() {
        let dir = TempDir::new();
        let s = store(&dir, MAGIC_A, b"aad", 1);
        s.write(b"same").unwrap();
        let first = std::fs::read(&s.path).unwrap();
        s.write(b"same").unwrap();
        let second = std::fs::read(&s.path).unwrap();
        let nonce = MAGIC_A.len()..MAGIC_A.len() + NONCE_LEN;
        assert_ne!(first[nonce.clone()], second[nonce]);
        assert_eq!(s.read().unwrap().as_deref(), Some(b"same".as_slice()));
    }

    #[test]
    fn missing_file_reads_none() {
        let dir = TempDir::new();
        assert_eq!(store(&dir, MAGIC_A, b"aad", 1).read().unwrap(), None);
    }

    #[test]
    fn erase_removes_the_file_and_is_repeatable() {
        let dir = TempDir::new();
        let s = store(&dir, MAGIC_A, b"aad", 1);
        s.write(b"x").unwrap();
        s.erase().unwrap();
        assert!(!s.path.exists());
        assert_eq!(s.read().unwrap(), None);
        s.erase().unwrap();
    }

    #[test]
    fn separate_key_entries_are_independent() {
        let dir = TempDir::new();
        let secrets: Arc<dyn SecretStore> = Arc::new(MemoryStore::default());
        let cache_key = KeychainKey::new(secrets.clone(), "cache-key");
        let contacts_key = KeychainKey::new(secrets.clone(), "contacts-key");
        let a = cache_key.key().unwrap();
        let b = contacts_key.key().unwrap();
        assert_ne!(a, b);
        assert!(secrets.get("cache-key").unwrap().is_some());
        assert!(secrets.get("contacts-key").unwrap().is_some());

        let file = dir.0.join("sealed.bin");
        SealedStore::new(file.clone(), MAGIC_A, b"aad", Arc::new(cache_key))
            .write(b"x")
            .unwrap();
        let other = SealedStore::new(file, MAGIC_A, b"aad", Arc::new(contacts_key));
        assert!(other.read().is_err());
    }

    #[test]
    fn delete_entry_removes_the_key_and_old_files_stop_opening() {
        let dir = TempDir::new();
        let secrets: Arc<dyn SecretStore> = Arc::new(MemoryStore::default());
        let key = Arc::new(KeychainKey::new(secrets.clone(), "contacts-key"));
        let file = dir.0.join("sealed.bin");
        SealedStore::new(file.clone(), MAGIC_A, b"aad", key.clone())
            .write(b"x")
            .unwrap();
        key.delete_entry().unwrap();
        assert!(secrets.get("contacts-key").unwrap().is_none());
        assert!(SealedStore::new(file, MAGIC_A, b"aad", key).read().is_err());
    }

    #[test]
    fn decode_key_rejects_wrong_length_and_garbage() {
        assert_eq!(decode_key("not base64!"), None);
        assert_eq!(
            decode_key(&base64::engine::general_purpose::STANDARD.encode([1u8; 8])),
            None
        );
    }

    #[test]
    fn garbled_key_entry_is_not_overwritten_under_create_only_if_absent() {
        let secrets: Arc<dyn SecretStore> = Arc::new(MemoryStore::default());
        secrets.set("contacts-key", "not a key").unwrap();
        let key = KeychainKey::with_policy(
            secrets.clone(),
            "contacts-key",
            KeyPolicy::CreateOnlyIfAbsent,
        );
        assert!(key.key().is_err());
        assert_eq!(
            secrets.get("contacts-key").unwrap().as_deref(),
            Some("not a key")
        );
    }

    #[test]
    fn create_only_if_absent_creates_a_missing_key() {
        let secrets: Arc<dyn SecretStore> = Arc::new(MemoryStore::default());
        let key = KeychainKey::with_policy(
            secrets.clone(),
            "contacts-key",
            KeyPolicy::CreateOnlyIfAbsent,
        );
        assert!(key.key().is_ok());
        assert!(secrets.get("contacts-key").unwrap().is_some());
    }

    #[test]
    fn replace_unreadable_policy_still_replaces_a_garbled_entry() {
        let secrets: Arc<dyn SecretStore> = Arc::new(MemoryStore::default());
        secrets.set("cache-key", "not a key").unwrap();
        let key = KeychainKey::new(secrets.clone(), "cache-key");
        assert!(key.key().is_ok());
        assert_ne!(
            secrets.get("cache-key").unwrap().as_deref(),
            Some("not a key")
        );
    }

    #[test]
    fn a_file_that_does_not_open_is_unreadable_and_names_the_file() {
        let dir = TempDir::new();
        store(&dir, MAGIC_A, b"aad", 1).write(b"x").unwrap();
        let other = store(&dir, MAGIC_A, b"other", 1);
        assert!(matches!(
            other.read(),
            Err(AppError::Unreadable { file }) if file == "sealed.bin"
        ));
    }

    #[test]
    fn short_or_magic_only_file_fails() {
        let dir = TempDir::new();
        let s = store(&dir, MAGIC_A, b"aad", 1);
        std::fs::write(&s.path, MAGIC_A).unwrap();
        assert!(s.read().is_err());
        let mut short = MAGIC_A.to_vec();
        short.extend_from_slice(&[0u8; NONCE_LEN + TAG_LEN - 1]);
        std::fs::write(&s.path, short).unwrap();
        assert!(s.read().is_err());
    }
}
