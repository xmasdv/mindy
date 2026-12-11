//! User-configured sender identities, scoped to the account that owns them.
//! No message or contact data is stored here.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use serde::{Deserialize, Serialize};

use crate::error::{AppError, AppResult};
use crate::store::write_atomic;

const FILE_NAME: &str = "identities.json";

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Identity {
    #[serde(default)]
    pub id: String,
    pub display_name: String,
    pub email: String,
    pub reply_to: Option<String>,
}

/// Validates settings both when saved and when used to construct a message.
pub fn validate(identity: &Identity) -> AppResult<()> {
    if identity.display_name.chars().any(char::is_control) || identity.display_name.len() > 320 {
        return Err(AppError::Invalid("Invalid identity display name".into()));
    }
    address(&identity.email, "Invalid identity sender address")?;
    if let Some(reply) = &identity.reply_to {
        address(reply, "Invalid identity reply-to address")?;
    }
    Ok(())
}

fn address(value: &str, error: &str) -> AppResult<()> {
    if value.is_empty()
        || value != value.trim()
        || value.chars().any(char::is_control)
        || value.parse::<lettre::Address>().is_err()
    {
        return Err(AppError::Invalid(error.into()));
    }
    Ok(())
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
struct Data {
    #[serde(default)]
    accounts: BTreeMap<String, Vec<Identity>>,
}

pub struct IdentityStore {
    path: PathBuf,
    lock: Mutex<()>,
}

impl IdentityStore {
    pub fn new(dir: &Path) -> Self {
        Self {
            path: dir.join(FILE_NAME),
            lock: Mutex::new(()),
        }
    }

    fn read(&self) -> AppResult<Data> {
        let raw = match std::fs::read(&self.path) {
            Ok(raw) => raw,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Data::default()),
            Err(e) => return Err(AppError::Storage(format!("{FILE_NAME} is unreadable: {e}"))),
        };
        serde_json::from_slice(&raw)
            .map_err(|e| AppError::Storage(format!("{FILE_NAME} is unreadable: {e}")))
    }

    fn write(&self, data: &Data) -> AppResult<()> {
        let json = serde_json::to_vec_pretty(data).map_err(|e| AppError::Storage(e.to_string()))?;
        write_atomic(&self.path, &json)
    }

    pub fn list(&self, account_id: &str) -> AppResult<Vec<Identity>> {
        let _guard = self.lock.lock().unwrap_or_else(|e| e.into_inner());
        Ok(self.read()?.accounts.remove(account_id).unwrap_or_default())
    }

    /// Resolve only within the sending account and revalidate persisted values.
    pub fn resolve(&self, account_id: &str, id: Option<&str>) -> AppResult<Option<Identity>> {
        let Some(id) = id else { return Ok(None) };
        let identity = self
            .list(account_id)?
            .into_iter()
            .find(|identity| identity.id == id)
            .ok_or_else(|| AppError::Invalid("Identity not found".into()))?;
        validate(&identity)?;
        Ok(Some(identity))
    }

    pub fn save(&self, account_id: &str, mut identity: Identity) -> AppResult<Identity> {
        identity.display_name = identity.display_name.trim().to_string();
        identity.email = identity.email.trim().to_string();
        identity.reply_to = identity
            .reply_to
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty());
        validate(&identity)?;
        let _guard = self.lock.lock().unwrap_or_else(|e| e.into_inner());
        let mut data = self.read()?;
        let identities = data.accounts.entry(account_id.to_string()).or_default();
        if identity.id.is_empty() {
            identity.id = uuid::Uuid::new_v4().to_string();
            identities.push(identity.clone());
        } else {
            let existing = identities
                .iter_mut()
                .find(|i| i.id == identity.id)
                .ok_or_else(|| AppError::Invalid("Identity not found".into()))?;
            *existing = identity.clone();
        }
        self.write(&data)?;
        Ok(identity)
    }

    pub fn delete(&self, account_id: &str, id: &str) -> AppResult<()> {
        let _guard = self.lock.lock().unwrap_or_else(|e| e.into_inner());
        let mut data = self.read()?;
        let identities = data
            .accounts
            .get_mut(account_id)
            .ok_or_else(|| AppError::Invalid("Identity not found".into()))?;
        let index = identities
            .iter()
            .position(|i| i.id == id)
            .ok_or_else(|| AppError::Invalid("Identity not found".into()))?;
        identities.remove(index);
        if identities.is_empty() {
            data.accounts.remove(account_id);
        }
        self.write(&data)
    }

    pub fn forget_account(&self, account_id: &str) -> AppResult<()> {
        let _guard = self.lock.lock().unwrap_or_else(|e| e.into_inner());
        let mut data = self.read()?;
        if data.accounts.remove(account_id).is_some() {
            self.write(&data)?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct TempDir(PathBuf);
    impl TempDir {
        fn new() -> Self {
            let path =
                std::env::temp_dir().join(format!("mindy-identities-{}", uuid::Uuid::new_v4()));
            std::fs::create_dir_all(&path).unwrap();
            Self(path)
        }
    }
    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }
    fn identity() -> Identity {
        Identity {
            id: String::new(),
            display_name: "Work".into(),
            email: "alias@example.test".into(),
            reply_to: Some("reply@example.test".into()),
        }
    }

    #[test]
    fn settings_round_trip_are_account_scoped_and_can_be_removed() {
        let dir = TempDir::new();
        let store = IdentityStore::new(&dir.0);
        let saved = store.save("a", identity()).unwrap();
        assert_eq!(
            IdentityStore::new(&dir.0).list("a").unwrap(),
            vec![saved.clone()]
        );
        assert!(store.list("b").unwrap().is_empty());
        assert_eq!(
            store.resolve("a", Some(&saved.id)).unwrap(),
            Some(saved.clone())
        );
        assert_eq!(store.resolve("a", None).unwrap(), None);
        assert_eq!(
            store.resolve("b", Some(&saved.id)).unwrap_err().to_string(),
            "Identity not found"
        );
        assert_eq!(
            store.resolve("a", Some("missing")).unwrap_err().to_string(),
            "Identity not found"
        );
        assert!(store.delete("b", &saved.id).is_err());
        store.delete("a", &saved.id).unwrap();
        assert!(store.list("a").unwrap().is_empty());
    }

    #[test]
    fn forgetting_account_removes_only_its_identities() {
        let dir = TempDir::new();
        let store = IdentityStore::new(&dir.0);
        let a = store.save("a", identity()).unwrap();
        let b = store.save("b", identity()).unwrap();
        store.forget_account("a").unwrap();
        assert!(store.resolve("a", Some(&a.id)).is_err());
        assert_eq!(store.resolve("b", Some(&b.id)).unwrap(), Some(b));
    }

    #[test]
    fn invalid_headers_and_cross_account_edits_leave_file_unchanged() {
        let dir = TempDir::new();
        let store = IdentityStore::new(&dir.0);
        let saved = store.save("a", identity()).unwrap();
        let before = std::fs::read(dir.0.join(FILE_NAME)).unwrap();
        let mut bad = identity();
        bad.display_name = "Name\r\nBcc: victim@example.test".into();
        assert!(store.save("a", bad).is_err());
        let mut bad = identity();
        bad.email = "x@example.test\r\nBcc: y@example.test".into();
        assert!(store.save("a", bad).is_err());
        let mut bad = identity();
        bad.reply_to = Some("not an address".into());
        assert!(store.save("a", bad).is_err());
        assert!(store.save("b", saved).is_err());
        assert_eq!(std::fs::read(dir.0.join(FILE_NAME)).unwrap(), before);
    }
}
