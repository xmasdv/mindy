//! Credentials in the operating system's credential store.
//!
//! Passwords and OAuth refresh tokens never touch Mindy's own files.

use std::collections::HashMap;
use std::sync::Mutex;

use crate::error::{AppError, AppResult};

const SERVICE: &str = "app.mindy.mail";

pub trait SecretStore: Send + Sync {
    fn get(&self, account_id: &str) -> AppResult<Option<String>>;
    fn set(&self, account_id: &str, secret: &str) -> AppResult<()>;
    fn delete(&self, account_id: &str) -> AppResult<()>;
}

/// The OS credential store (Windows Credential Manager, macOS Keychain,
/// Secret Service on Linux).
pub struct KeyringStore;

impl KeyringStore {
    fn entry(account_id: &str) -> AppResult<keyring::Entry> {
        keyring::Entry::new(SERVICE, account_id).map_err(|e| AppError::Secret(e.to_string()))
    }
}

impl SecretStore for KeyringStore {
    fn get(&self, account_id: &str) -> AppResult<Option<String>> {
        match Self::entry(account_id)?.get_password() {
            Ok(secret) => Ok(Some(secret)),
            Err(keyring::Error::NoEntry) => Ok(None),
            Err(e) => Err(AppError::Secret(e.to_string())),
        }
    }

    fn set(&self, account_id: &str, secret: &str) -> AppResult<()> {
        Self::entry(account_id)?
            .set_password(secret)
            .map_err(|e| AppError::Secret(e.to_string()))
    }

    fn delete(&self, account_id: &str) -> AppResult<()> {
        match Self::entry(account_id)?.delete_credential() {
            Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
            Err(e) => Err(AppError::Secret(e.to_string())),
        }
    }
}

/// In-memory store for tests.
#[derive(Default)]
pub struct MemoryStore(Mutex<HashMap<String, String>>);

impl SecretStore for MemoryStore {
    fn get(&self, account_id: &str) -> AppResult<Option<String>> {
        Ok(crate::state::lock(&self.0).get(account_id).cloned())
    }

    fn set(&self, account_id: &str, secret: &str) -> AppResult<()> {
        crate::state::lock(&self.0).insert(account_id.into(), secret.into());
        Ok(())
    }

    fn delete(&self, account_id: &str) -> AppResult<()> {
        crate::state::lock(&self.0).remove(account_id);
        Ok(())
    }
}
