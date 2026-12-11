//! Trusted senders: addresses whose remote images load without asking.
//!
//! `trusted_senders.json` in the app config directory is a settings file, not
//! mail. It holds a sorted list of lowercase email addresses.

use std::path::{Path, PathBuf};
use std::sync::Mutex;

use crate::error::{AppError, AppResult};
use crate::store::write_atomic;

const FILE_NAME: &str = "trusted_senders.json";

/// Lowercases and validates a sender address.
pub fn normalize_email(email: &str) -> AppResult<String> {
    let email = email.trim().to_lowercase();
    match email.split_once('@') {
        Some((local, domain))
            if !local.is_empty()
                && !domain.is_empty()
                && !domain.contains('@')
                && !email.chars().any(|c| c.is_whitespace() || c.is_control()) =>
        {
            Ok(email)
        }
        _ => Err(AppError::Invalid("Enter a valid email address".into())),
    }
}

pub struct TrustedSenders {
    path: PathBuf,
    /// Serializes read-modify-write cycles.
    lock: Mutex<()>,
}

impl TrustedSenders {
    pub fn new(dir: &Path) -> Self {
        Self {
            path: dir.join(FILE_NAME),
            lock: Mutex::new(()),
        }
    }

    fn read(&self) -> AppResult<Vec<String>> {
        let raw = match std::fs::read(&self.path) {
            Ok(raw) => raw,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
            Err(e) => return Err(AppError::Storage(format!("{FILE_NAME} is unreadable: {e}"))),
        };
        serde_json::from_slice(&raw)
            .map_err(|e| AppError::Storage(format!("{FILE_NAME} is unreadable: {e}")))
    }

    fn write(&self, list: &[String]) -> AppResult<()> {
        let json = serde_json::to_vec_pretty(list).map_err(|e| AppError::Storage(e.to_string()))?;
        write_atomic(&self.path, &json)
    }

    /// The trusted addresses, sorted; a missing file means none yet.
    pub fn list(&self) -> AppResult<Vec<String>> {
        let _guard = self.lock.lock().unwrap_or_else(|e| e.into_inner());
        self.read()
    }

    /// Adds an address; adding one already trusted changes nothing.
    pub fn add(&self, email: &str) -> AppResult<()> {
        let email = normalize_email(email)?;
        let _guard = self.lock.lock().unwrap_or_else(|e| e.into_inner());
        let mut list = self.read()?;
        if list.contains(&email) {
            return Ok(());
        }
        list.push(email);
        list.sort();
        self.write(&list)
    }

    /// Removes an address; removing one that is not trusted changes nothing.
    pub fn remove(&self, email: &str) -> AppResult<()> {
        let email = normalize_email(email)?;
        let _guard = self.lock.lock().unwrap_or_else(|e| e.into_inner());
        let mut list = self.read()?;
        let before = list.len();
        list.retain(|e| *e != email);
        if list.len() == before {
            return Ok(());
        }
        self.write(&list)
    }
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

    #[test]
    fn missing_file_lists_nothing() {
        let dir = TempDir::new();
        assert_eq!(
            TrustedSenders::new(&dir.0).list().unwrap(),
            Vec::<String>::new()
        );
    }

    #[test]
    fn trusted_senders_round_trip_through_the_file() {
        let dir = TempDir::new();
        let store = TrustedSenders::new(&dir.0.join("nested"));
        store.add("bob@example.com").unwrap();
        store.add("ana@example.com").unwrap();
        let reopened = TrustedSenders::new(&dir.0.join("nested"));
        assert_eq!(
            reopened.list().unwrap(),
            vec!["ana@example.com", "bob@example.com"]
        );
        reopened.remove("ana@example.com").unwrap();
        assert_eq!(store.list().unwrap(), vec!["bob@example.com"]);
        // No temporary file is left behind.
        let names: Vec<_> = std::fs::read_dir(dir.0.join("nested"))
            .unwrap()
            .map(|e| e.unwrap().file_name().into_string().unwrap())
            .collect();
        assert_eq!(names, vec![FILE_NAME.to_string()]);
    }

    #[test]
    fn emails_are_case_insensitive_and_deduplicated() {
        let dir = TempDir::new();
        let store = TrustedSenders::new(&dir.0);
        store.add("Ana@Example.com").unwrap();
        store.add(" ana@example.COM ").unwrap();
        assert_eq!(store.list().unwrap(), vec!["ana@example.com"]);
        store.remove("ANA@example.com").unwrap();
        assert!(store.list().unwrap().is_empty());
    }

    #[test]
    fn rejected_email_leaves_the_file_unchanged() {
        let dir = TempDir::new();
        let store = TrustedSenders::new(&dir.0);
        store.add("ana@example.com").unwrap();
        let before = std::fs::read(dir.0.join(FILE_NAME)).unwrap();
        for bad in [
            "",
            "no-at",
            "@example.com",
            "a@",
            "a b@example.com",
            "a@b@c",
        ] {
            let err = store.add(bad).unwrap_err();
            assert_eq!(err.to_string(), "Enter a valid email address", "{bad}");
            assert!(store.remove(bad).is_err());
        }
        assert_eq!(std::fs::read(dir.0.join(FILE_NAME)).unwrap(), before);
    }

    #[test]
    fn corrupt_file_is_an_error_and_is_not_overwritten() {
        let dir = TempDir::new();
        std::fs::write(dir.0.join(FILE_NAME), b"{not json").unwrap();
        let store = TrustedSenders::new(&dir.0);
        assert!(
            store
                .list()
                .unwrap_err()
                .to_string()
                .contains("trusted_senders.json is unreadable")
        );
        assert!(store.add("ana@example.com").is_err());
        assert_eq!(std::fs::read(dir.0.join(FILE_NAME)).unwrap(), b"{not json");
    }
}
