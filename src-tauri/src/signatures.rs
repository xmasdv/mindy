//! Saved signatures. They are settings, not mail: `signatures.json` in the
//! app config directory holds the signatures and the default one per account.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use serde::{Deserialize, Serialize};

use crate::error::{AppError, AppResult};
use crate::sanitize::sanitize_signature_html;
use crate::store::write_atomic;

const FILE_NAME: &str = "signatures.json";
/// Longest signature name, in characters.
const MAX_NAME_CHARS: usize = 80;
/// Largest signature HTML (inline images are base64 in it).
pub const MAX_HTML_BYTES: usize = 512 * 1024;

/// A named HTML signature.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Signature {
    /// Empty when creating; the store assigns one.
    #[serde(default)]
    pub id: String,
    pub name: String,
    pub html: String,
}

/// Everything in `signatures.json`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Signatures {
    pub signatures: Vec<Signature>,
    /// Default signature id by account id.
    #[serde(default)]
    pub defaults: BTreeMap<String, String>,
    /// Default signature id by account id for replies and forwards. Files
    /// written before this existed have none; their single default applies to
    /// replies too (see `read`).
    #[serde(default)]
    pub reply_defaults: BTreeMap<String, String>,
}

/// Which message kinds a default applies to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DefaultScope {
    New,
    Reply,
    Both,
}

impl DefaultScope {
    /// `None` (an older caller) sets both.
    pub fn parse(value: Option<&str>) -> AppResult<Self> {
        match value {
            None | Some("both") => Ok(Self::Both),
            Some("new") => Ok(Self::New),
            Some("reply") => Ok(Self::Reply),
            Some(_) => Err(AppError::Invalid("Unknown signature default kind".into())),
        }
    }
}

/// The file shape; `reply_defaults` is optional so old files can be told apart.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct RawSignatures {
    signatures: Vec<Signature>,
    #[serde(default)]
    defaults: BTreeMap<String, String>,
    #[serde(default)]
    reply_defaults: Option<BTreeMap<String, String>>,
}

pub struct SignatureStore {
    path: PathBuf,
    /// Serializes read-modify-write cycles on the file.
    lock: Mutex<()>,
}

impl SignatureStore {
    pub fn new(dir: &Path) -> Self {
        Self { path: dir.join(FILE_NAME), lock: Mutex::new(()) }
    }

    fn guard(&self) -> std::sync::MutexGuard<'_, ()> {
        self.lock.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Reads the file; a missing file means nothing saved yet.
    fn read(&self) -> AppResult<Signatures> {
        let raw = match std::fs::read(&self.path) {
            Ok(raw) => raw,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Signatures::default()),
            Err(e) => return Err(AppError::Storage(format!("{FILE_NAME} is unreadable: {e}"))),
        };
        let raw: RawSignatures = serde_json::from_slice(&raw)
            .map_err(|e| AppError::Storage(format!("{FILE_NAME} is unreadable: {e}")))?;
        // An old file has one default per account: it applies to replies too.
        let reply_defaults = raw.reply_defaults.unwrap_or_else(|| raw.defaults.clone());
        Ok(Signatures { signatures: raw.signatures, defaults: raw.defaults, reply_defaults })
    }

    fn write(&self, data: &Signatures) -> AppResult<()> {
        let json = serde_json::to_vec_pretty(data).map_err(|e| AppError::Storage(e.to_string()))?;
        write_atomic(&self.path, &json)
    }

    pub fn list(&self) -> AppResult<Signatures> {
        let _guard = self.guard();
        self.read()
    }

    /// Creates (empty id) or updates a signature; its HTML is sanitized.
    pub fn save(&self, signature: Signature) -> AppResult<Signature> {
        let name = signature.name.trim().to_string();
        if name.is_empty() {
            return Err(AppError::Invalid("Signature name is required".into()));
        }
        if name.chars().count() > MAX_NAME_CHARS {
            return Err(AppError::Invalid("Signature name is too long".into()));
        }
        let too_large = || AppError::Invalid("Signature is too large".into());
        if signature.html.len() > MAX_HTML_BYTES {
            return Err(too_large());
        }
        let html = sanitize_signature_html(&signature.html);
        if html.len() > MAX_HTML_BYTES {
            return Err(too_large());
        }

        let _guard = self.guard();
        let mut data = self.read()?;
        let id = signature.id.trim();
        let saved = if id.is_empty() {
            let saved = Signature { id: uuid::Uuid::new_v4().to_string(), name, html };
            data.signatures.push(saved.clone());
            saved
        } else {
            let existing = data
                .signatures
                .iter_mut()
                .find(|s| s.id == id)
                .ok_or_else(not_found)?;
            existing.name = name;
            existing.html = html;
            existing.clone()
        };
        self.write(&data)?;
        Ok(saved)
    }

    /// Deletes a signature and clears the defaults that pointed at it.
    pub fn delete(&self, id: &str) -> AppResult<()> {
        let _guard = self.guard();
        let mut data = self.read()?;
        if !data.signatures.iter().any(|s| s.id == id) {
            return Err(not_found());
        }
        data.signatures.retain(|s| s.id != id);
        data.defaults.retain(|_, default| default != id);
        data.reply_defaults.retain(|_, default| default != id);
        self.write(&data)
    }

    /// Sets or clears (`None`) the default signature of an account for both
    /// new messages and replies.
    pub fn set_default(&self, account_id: &str, signature_id: Option<&str>) -> AppResult<()> {
        self.set_default_for(account_id, signature_id, DefaultScope::Both)
    }

    /// Sets or clears (`None`) the default signature of an account for new
    /// messages, for replies and forwards, or both.
    pub fn set_default_for(&self, account_id: &str, signature_id: Option<&str>, scope: DefaultScope) -> AppResult<()> {
        let _guard = self.guard();
        let mut data = self.read()?;
        if let Some(id) = signature_id {
            if !data.signatures.iter().any(|s| s.id == id) {
                return Err(not_found());
            }
        }
        let apply = |map: &mut BTreeMap<String, String>| match signature_id {
            Some(id) => {
                map.insert(account_id.to_string(), id.to_string());
            }
            None => {
                map.remove(account_id);
            }
        };
        if scope != DefaultScope::Reply {
            apply(&mut data.defaults);
        }
        if scope != DefaultScope::New {
            apply(&mut data.reply_defaults);
        }
        self.write(&data)
    }

    /// Forgets the default of a removed account.
    pub fn forget_account(&self, account_id: &str) -> AppResult<()> {
        let _guard = self.guard();
        let mut data = self.read()?;
        let new = data.defaults.remove(account_id).is_some();
        let reply = data.reply_defaults.remove(account_id).is_some();
        if new || reply {
            self.write(&data)?;
        }
        Ok(())
    }
}

fn not_found() -> AppError {
    AppError::Invalid("Signature not found".into())
}

#[cfg(test)]
mod tests {
    use super::*;

    struct TempDir(PathBuf);

    impl TempDir {
        fn new() -> Self {
            let dir = std::env::temp_dir().join(format!("mindy-test-{}", uuid::Uuid::new_v4()));
            std::fs::create_dir_all(&dir).unwrap();
            Self(dir)
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn sig(id: &str, name: &str, html: &str) -> Signature {
        Signature { id: id.into(), name: name.into(), html: html.into() }
    }

    fn file(dir: &TempDir) -> Vec<u8> {
        std::fs::read(dir.0.join(FILE_NAME)).unwrap()
    }

    #[test]
    fn missing_file_lists_nothing() {
        let dir = TempDir::new();
        let data = SignatureStore::new(&dir.0).list().unwrap();
        assert_eq!(data, Signatures::default());
    }

    #[test]
    fn signatures_round_trip_and_get_ids() {
        let dir = TempDir::new();
        let store = SignatureStore::new(&dir.0.join("nested"));
        let work = store.save(sig("", " Work ", "<p>Ana<br>Acme</p>")).unwrap();
        let home = store.save(sig("", "Home", "<p>Ana</p>")).unwrap();
        assert!(!work.id.is_empty() && work.id != home.id);
        assert_eq!(work.name, "Work", "names are trimmed");

        let reopened = SignatureStore::new(&dir.0.join("nested"));
        let data = reopened.list().unwrap();
        assert_eq!(data.signatures, vec![work.clone(), home]);
        assert!(data.defaults.is_empty());

        let edited = reopened.save(sig(&work.id, "Work 2", "<p>New</p>")).unwrap();
        let data = reopened.list().unwrap();
        assert_eq!(data.signatures.len(), 2);
        assert_eq!(data.signatures[0], edited);
        // No temporary file is left behind.
        let names: Vec<_> = std::fs::read_dir(dir.0.join("nested"))
            .unwrap()
            .map(|e| e.unwrap().file_name().into_string().unwrap())
            .collect();
        assert_eq!(names, vec![FILE_NAME.to_string()]);
    }

    #[test]
    fn file_uses_camel_case_keys() {
        let dir = TempDir::new();
        let store = SignatureStore::new(&dir.0);
        let s = store.save(sig("", "Work", "<p>x</p>")).unwrap();
        store.set_default("a1", Some(&s.id)).unwrap();
        let raw = String::from_utf8(file(&dir)).unwrap();
        assert!(raw.contains("\"signatures\""), "{raw}");
        assert!(raw.contains("\"defaults\""), "{raw}");
        assert!(raw.contains("\"a1\""), "{raw}");
    }

    #[test]
    fn html_is_sanitized_on_save() {
        let dir = TempDir::new();
        let store = SignatureStore::new(&dir.0);
        let saved = store
            .save(sig(
                "",
                "Work",
                r#"<p onclick="x()">Ana</p><script>alert(1)</script><img src="https://ok.example/l.png"><img src="http://plain.example/l.png"><iframe src="https://x.example"></iframe>"#,
            ))
            .unwrap();
        assert!(saved.html.contains("Ana"));
        assert!(saved.html.contains("https://ok.example/l.png"));
        for bad in ["script", "onclick", "plain.example", "iframe", "alert"] {
            assert!(!saved.html.contains(bad), "{bad}: {}", saved.html);
        }
        assert_eq!(store.list().unwrap().signatures[0], saved);
        assert!(!String::from_utf8(file(&dir)).unwrap().contains("onclick"));
    }

    #[test]
    fn defaults_are_per_account_and_can_be_cleared() {
        let dir = TempDir::new();
        let store = SignatureStore::new(&dir.0);
        let a = store.save(sig("", "A", "<p>a</p>")).unwrap();
        let b = store.save(sig("", "B", "<p>b</p>")).unwrap();
        store.set_default("acc1", Some(&a.id)).unwrap();
        store.set_default("acc2", Some(&b.id)).unwrap();
        store.set_default("acc1", Some(&b.id)).unwrap();
        let defaults = store.list().unwrap().defaults;
        assert_eq!(defaults.get("acc1"), Some(&b.id));
        assert_eq!(defaults.get("acc2"), Some(&b.id));

        store.set_default("acc1", None).unwrap();
        let defaults = store.list().unwrap().defaults;
        assert_eq!(defaults.get("acc1"), None);
        assert_eq!(defaults.get("acc2"), Some(&b.id));
    }

    #[test]
    fn deleting_a_signature_clears_defaults_pointing_at_it() {
        let dir = TempDir::new();
        let store = SignatureStore::new(&dir.0);
        let a = store.save(sig("", "A", "<p>a</p>")).unwrap();
        let b = store.save(sig("", "B", "<p>b</p>")).unwrap();
        store.set_default("acc1", Some(&a.id)).unwrap();
        store.set_default("acc2", Some(&b.id)).unwrap();
        store.delete(&a.id).unwrap();
        let data = store.list().unwrap();
        assert_eq!(data.signatures, vec![b.clone()]);
        assert_eq!(data.defaults.len(), 1);
        assert_eq!(data.defaults.get("acc2"), Some(&b.id));
    }

    #[test]
    fn forgetting_an_account_clears_only_its_default() {
        let dir = TempDir::new();
        let store = SignatureStore::new(&dir.0);
        let a = store.save(sig("", "A", "<p>a</p>")).unwrap();
        store.set_default("acc1", Some(&a.id)).unwrap();
        store.set_default("acc2", Some(&a.id)).unwrap();
        store.forget_account("acc1").unwrap();
        let defaults = store.list().unwrap().defaults;
        assert_eq!(defaults.len(), 1);
        assert!(defaults.contains_key("acc2"));
    }

    #[test]
    fn rejected_input_leaves_the_file_unchanged() {
        let dir = TempDir::new();
        let store = SignatureStore::new(&dir.0);
        let a = store.save(sig("", "A", "<p>a</p>")).unwrap();
        store.set_default("acc1", Some(&a.id)).unwrap();
        let before = file(&dir);

        let too_big = "x".repeat(MAX_HTML_BYTES + 1);
        let cases: Vec<(AppResult<()>, &str)> = vec![
            (store.save(sig("", "  ", "<p>x</p>")).map(|_| ()), "Signature name is required"),
            (store.save(sig("", &"n".repeat(81), "<p>x</p>")).map(|_| ()), "Signature name is too long"),
            (store.save(sig("", "Big", &too_big)).map(|_| ()), "Signature is too large"),
            (store.save(sig("missing", "A", "<p>x</p>")).map(|_| ()), "Signature not found"),
            (store.delete("missing"), "Signature not found"),
            (store.set_default("acc1", Some("missing")), "Signature not found"),
        ];
        for (result, message) in cases {
            assert_eq!(result.unwrap_err().to_string(), message);
            assert_eq!(file(&dir), before, "{message}");
        }
    }

    #[test]
    fn old_file_default_applies_to_new_and_replies() {
        let dir = TempDir::new();
        std::fs::write(
            dir.0.join(FILE_NAME),
            br#"{"signatures":[{"id":"s1","name":"A","html":"<p>a</p>"}],"defaults":{"acc1":"s1"}}"#,
        )
        .unwrap();
        let data = SignatureStore::new(&dir.0).list().unwrap();
        assert_eq!(data.defaults.get("acc1").map(String::as_str), Some("s1"));
        assert_eq!(data.reply_defaults.get("acc1").map(String::as_str), Some("s1"));
    }

    #[test]
    fn new_and_reply_defaults_are_independent() {
        let dir = TempDir::new();
        let store = SignatureStore::new(&dir.0);
        let a = store.save(sig("", "A", "<p>a</p>")).unwrap();
        let b = store.save(sig("", "B", "<p>b</p>")).unwrap();
        store.set_default("acc1", Some(&a.id)).unwrap();
        store.set_default_for("acc1", Some(&b.id), DefaultScope::Reply).unwrap();
        let data = store.list().unwrap();
        assert_eq!(data.defaults.get("acc1"), Some(&a.id));
        assert_eq!(data.reply_defaults.get("acc1"), Some(&b.id));

        // Clearing replies keeps the new-message default (and survives a reload).
        store.set_default_for("acc1", None, DefaultScope::Reply).unwrap();
        let data = SignatureStore::new(&dir.0).list().unwrap();
        assert_eq!(data.defaults.get("acc1"), Some(&a.id));
        assert!(data.reply_defaults.is_empty());

        store.set_default_for("acc1", Some(&b.id), DefaultScope::New).unwrap();
        let data = store.list().unwrap();
        assert_eq!(data.defaults.get("acc1"), Some(&b.id));
        assert!(data.reply_defaults.is_empty());
    }

    #[test]
    fn delete_and_forget_clear_reply_defaults_and_bad_input_is_rejected() {
        let dir = TempDir::new();
        let store = SignatureStore::new(&dir.0);
        let a = store.save(sig("", "A", "<p>a</p>")).unwrap();
        store.set_default_for("acc1", Some(&a.id), DefaultScope::Reply).unwrap();
        store.set_default_for("acc2", Some(&a.id), DefaultScope::Reply).unwrap();
        store.forget_account("acc2").unwrap();
        assert_eq!(store.list().unwrap().reply_defaults.len(), 1);
        let before = file(&dir);
        assert_eq!(
            store.set_default_for("acc1", Some("missing"), DefaultScope::Reply).unwrap_err().to_string(),
            "Signature not found"
        );
        assert_eq!(file(&dir), before);
        assert!(DefaultScope::parse(Some("other")).is_err());
        assert_eq!(DefaultScope::parse(None).unwrap(), DefaultScope::Both);
        store.delete(&a.id).unwrap();
        assert!(store.list().unwrap().reply_defaults.is_empty());
    }

    #[test]
    fn corrupt_file_is_an_error_not_an_empty_list() {
        let dir = TempDir::new();
        std::fs::write(dir.0.join(FILE_NAME), b"{not json").unwrap();
        let store = SignatureStore::new(&dir.0);
        assert!(store.list().unwrap_err().to_string().contains("signatures.json is unreadable"));
        // Saving must not overwrite a file that could not be read.
        assert!(store.save(sig("", "A", "<p>a</p>")).is_err());
        assert_eq!(file(&dir), b"{not json");
    }
}
