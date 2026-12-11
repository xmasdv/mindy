//! Account settings on disk.
//!
//! `accounts.json` in the app config directory holds only account settings.
//! Passwords and tokens live in the OS credential store, and mail never
//! touches the disk.

use std::path::{Path, PathBuf};

use crate::error::{AppError, AppResult};
use crate::model::{Account, ServerConfig};

const FILE_NAME: &str = "accounts.json";

pub struct AccountStore {
    path: PathBuf,
}

impl AccountStore {
    pub fn new(dir: &Path) -> Self {
        Self { path: dir.join(FILE_NAME) }
    }

    /// Loads the saved accounts; a missing file means no accounts yet.
    pub fn load(&self) -> AppResult<Vec<Account>> {
        let raw = match std::fs::read(&self.path) {
            Ok(raw) => raw,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
            Err(e) => return Err(AppError::Storage(format!("{FILE_NAME} is unreadable: {e}"))),
        };
        serde_json::from_slice(&raw)
            .map_err(|e| AppError::Storage(format!("{FILE_NAME} is unreadable: {e}")))
    }

    /// Replaces the saved accounts atomically.
    pub fn save(&self, accounts: &[Account]) -> AppResult<()> {
        let json = serde_json::to_vec_pretty(accounts)
            .map_err(|e| AppError::Storage(e.to_string()))?;
        write_atomic(&self.path, &json)
    }
}

/// Writes a settings file atomically: a temporary sibling is renamed over the
/// target so a crash never leaves a half-written file.
pub fn write_atomic(path: &Path, bytes: &[u8]) -> AppResult<()> {
    let storage = |e: std::io::Error| AppError::Storage(e.to_string());
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).map_err(storage)?;
    }
    let temp = path.with_extension("json.tmp");
    let written = (|| {
        use std::io::Write;
        let mut file = std::fs::File::create(&temp)?;
        file.write_all(bytes)?;
        file.sync_all()?;
        drop(file);
        std::fs::rename(&temp, path)
    })();
    if written.is_err() {
        let _ = std::fs::remove_file(&temp);
    }
    written.map_err(storage)
}

/// Checks a new account against the rules and the existing accounts.
pub fn validate_new(existing: &[Account], account: &Account) -> AppResult<()> {
    let invalid = |m: &str| Err(AppError::Invalid(m.to_string()));
    if account.display_name.trim().is_empty() {
        return invalid("Display name is required");
    }
    let email = account.email.trim();
    match email.split_once('@') {
        Some((local, domain)) if !local.is_empty() && !domain.is_empty() => {}
        _ => return invalid("Enter a valid email address"),
    }
    if account.username.trim().is_empty() {
        return invalid("Username is required");
    }
    check_server("IMAP", &account.imap)?;
    check_server("SMTP", &account.smtp)?;
    if existing.iter().any(|a| a.email.trim().eq_ignore_ascii_case(email)) {
        return Err(AppError::Invalid(format!("{email} is already added")));
    }
    Ok(())
}

fn check_server(label: &str, server: &ServerConfig) -> AppResult<()> {
    if server.host.trim().is_empty() {
        return Err(AppError::Invalid(format!("{label} server host is required")));
    }
    if server.port == 0 {
        return Err(AppError::Invalid(format!("{label} server port is required")));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{AuthMethod, Security};

    /// A fresh directory under the system temp dir, removed on drop.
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

    fn account(id: &str, email: &str) -> Account {
        Account {
            id: id.into(),
            display_name: "Ana".into(),
            email: email.into(),
            username: email.into(),
            imap: ServerConfig { host: "imap.example.com".into(), port: 993, security: Security::Tls },
            smtp: ServerConfig { host: "smtp.example.com".into(), port: 587, security: Security::StartTls },
            auth: AuthMethod::Password,
            check_minutes: None, special_folders: Default::default(),
        }
    }

    #[test]
    fn missing_file_loads_as_empty_list() {
        let dir = TempDir::new();
        let store = AccountStore::new(&dir.0);
        assert_eq!(store.load().unwrap(), Vec::<Account>::new());
    }

    #[test]
    fn saved_accounts_round_trip() {
        let dir = TempDir::new();
        let store = AccountStore::new(&dir.0.join("nested"));
        let accounts = vec![account("a1", "ana@example.com"), account("a2", "bob@example.com")];
        store.save(&accounts).unwrap();
        assert_eq!(store.load().unwrap(), accounts);
        // No temporary file is left behind.
        let names: Vec<_> = std::fs::read_dir(dir.0.join("nested"))
            .unwrap()
            .map(|e| e.unwrap().file_name().into_string().unwrap())
            .collect();
        assert_eq!(names, vec![FILE_NAME.to_string()]);
    }

    #[test]
    fn saved_file_holds_settings_only() {
        let dir = TempDir::new();
        let store = AccountStore::new(&dir.0);
        store.save(&[account("a1", "ana@example.com")]).unwrap();
        let raw = std::fs::read_to_string(dir.0.join(FILE_NAME)).unwrap();
        assert!(raw.contains("\"displayName\": \"Ana\""));
        assert!(raw.contains("\"security\": \"starttls\""));
        assert!(!raw.to_lowercase().contains("password\":"));
    }

    #[test]
    fn valid_new_account_passes() {
        let existing = vec![account("a1", "ana@example.com")];
        validate_new(&existing, &account("a2", "bob@example.com")).unwrap();
    }

    #[test]
    fn invalid_new_accounts_are_rejected() {
        let mut no_name = account("x", "c@example.com");
        no_name.display_name = "  ".into();
        let no_at = account("x", "c.example.com");
        let mut no_host = account("x", "c@example.com");
        no_host.imap.host = " ".into();
        let mut no_port = account("x", "c@example.com");
        no_port.smtp.port = 0;
        let mut no_user = account("x", "c@example.com");
        no_user.username = "".into();
        let cases = [
            (no_name, "Display name is required"),
            (no_at, "Enter a valid email address"),
            (no_host, "IMAP server host is required"),
            (no_port, "SMTP server port is required"),
            (no_user, "Username is required"),
        ];
        for (acc, message) in cases {
            let err = validate_new(&[], &acc).unwrap_err();
            assert_eq!(err.to_string(), message);
        }
    }

    #[test]
    fn duplicate_email_is_rejected_case_insensitively() {
        let existing = vec![account("a1", "ana@example.com")];
        let err = validate_new(&existing, &account("a2", "ANA@example.com")).unwrap_err();
        assert_eq!(err.to_string(), "ANA@example.com is already added");
    }

    #[test]
    fn rejected_input_leaves_stored_file_unchanged() {
        let dir = TempDir::new();
        let store = AccountStore::new(&dir.0);
        let accounts = vec![account("a1", "ana@example.com")];
        store.save(&accounts).unwrap();
        let before = std::fs::read(dir.0.join(FILE_NAME)).unwrap();

        let candidate = account("a2", "ana@example.com");
        let result = validate_new(&accounts, &candidate).and_then(|()| {
            let mut next = accounts.clone();
            next.push(candidate.clone());
            store.save(&next)
        });
        assert!(result.is_err());
        assert_eq!(std::fs::read(dir.0.join(FILE_NAME)).unwrap(), before);
        assert_eq!(store.load().unwrap(), accounts);
    }

    #[test]
    fn check_interval_round_trips_and_old_files_load_as_automatic() {
        let dir = TempDir::new();
        let store = AccountStore::new(&dir.0);
        let mut chosen = account("a1", "ana@example.com");
        chosen.check_minutes = Some(5);
        store.save(&[chosen.clone()]).unwrap();
        assert_eq!(store.load().unwrap(), vec![chosen]);
        store.save(&[account("a2", "bob@example.com")]).unwrap();
        let raw = std::fs::read_to_string(dir.0.join(FILE_NAME)).unwrap();
        assert!(!raw.contains("checkMinutes"));
        assert_eq!(store.load().unwrap()[0].check_minutes, None);
    }

    #[test]
    fn special_folders_round_trip_and_old_files_load_as_automatic() {
        let dir = TempDir::new();
        let store = AccountStore::new(&dir.0);
        let mut chosen = account("a1", "ana@example.com");
        assert!(chosen.special_folders.set("trash", Some("Basura".into())));
        assert!(chosen.special_folders.set("archive", Some("Archivo/2024".into())));
        store.save(&[chosen.clone()]).unwrap();
        let raw = std::fs::read_to_string(dir.0.join(FILE_NAME)).unwrap();
        assert!(raw.contains("\"specialFolders\"") && raw.contains("\"trash\": \"Basura\"") && !raw.contains("junk"));
        assert_eq!(store.load().unwrap(), vec![chosen]);
        // A file written before the field existed, and one with the field absent after saving none.
        let old = r#"[{"id":"a1","displayName":"Ana","email":"ana@example.com","username":"ana@example.com","imap":{"host":"i","port":993,"security":"tls"},"smtp":{"host":"s","port":587,"security":"starttls"},"auth":"password"}]"#;
        std::fs::write(dir.0.join(FILE_NAME), old).unwrap();
        assert!(store.load().unwrap()[0].special_folders.is_empty());
        store.save(&[account("a2", "bob@example.com")]).unwrap();
        assert!(!std::fs::read_to_string(dir.0.join(FILE_NAME)).unwrap().contains("specialFolders"));
    }

    #[test]
    fn corrupt_file_is_an_error_not_an_empty_list() {
        let dir = TempDir::new();
        std::fs::write(dir.0.join(FILE_NAME), b"{not json").unwrap();
        let err = AccountStore::new(&dir.0).load().unwrap_err();
        assert!(err.to_string().contains("accounts.json is unreadable"));
    }
}
