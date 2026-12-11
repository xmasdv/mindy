//! Account settings on disk.
//!
//! `accounts.json` in the app config directory holds only account settings.
//! Passwords and tokens live in the OS credential store, and mail never
//! touches the disk.

use std::path::{Path, PathBuf};

use crate::error::invalid as invalid_code;
use crate::error::{AppError, AppResult};
use crate::model::{Account, ServerConfig};

const FILE_NAME: &str = "accounts.json";

pub struct AccountStore {
    path: PathBuf,
}

impl AccountStore {
    pub fn new(dir: &Path) -> Self {
        Self {
            path: dir.join(FILE_NAME),
        }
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
        let json =
            serde_json::to_vec_pretty(accounts).map_err(|e| AppError::Storage(e.to_string()))?;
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
    let invalid = |code: &'static str, m: &str| Err(AppError::rejected(code, m));
    if account.display_name.trim().is_empty() {
        return invalid(
            invalid_code::DISPLAY_NAME_REQUIRED,
            "Display name is required",
        );
    }
    let email = account.email.trim();
    match email.split_once('@') {
        Some((local, domain)) if !local.is_empty() && !domain.is_empty() => {}
        _ => return invalid(invalid_code::EMAIL_INVALID, "Enter a valid email address"),
    }
    if account.username.trim().is_empty() {
        return invalid(invalid_code::USERNAME_REQUIRED, "Username is required");
    }
    check_server("IMAP", &account.imap)?;
    check_server("SMTP", &account.smtp)?;
    if existing
        .iter()
        .any(|a| a.email.trim().eq_ignore_ascii_case(email))
    {
        return Err(AppError::rejected(
            invalid_code::ACCOUNT_EXISTS,
            format!("{email} is already added"),
        ));
    }
    Ok(())
}

/// Checks an edited account: the same rules as a new one, where the account's
/// own e-mail address does not count as a duplicate.
pub fn validate_update(existing: &[Account], account: &Account) -> AppResult<()> {
    let others: Vec<Account> = existing
        .iter()
        .filter(|a| a.id != account.id)
        .cloned()
        .collect();
    validate_new(&others, account)
}

/// Whether saving `new` over `old` changes anything a server login depends
/// on, so the connection must be tested first. Name-only edits need no test.
pub fn needs_connection_test(old: &Account, new: &Account, password_given: bool) -> bool {
    password_given || old.username != new.username || old.imap != new.imap || old.smtp != new.smtp
}

/// Whether the settings a login depends on (servers, username) or the
/// credential version differ between two snapshots of an account.
pub fn login_settings_changed(a: &Account, b: &Account) -> bool {
    a.username != b.username
        || a.imap != b.imap
        || a.smtp != b.smtp
        || a.credential_version != b.credential_version
}

/// Whether the IMAP or SMTP host differs (ignoring case).
pub fn server_host_changed(old: &Account, new: &Account) -> bool {
    !old.imap
        .host
        .trim()
        .eq_ignore_ascii_case(new.imap.host.trim())
        || !old
            .smtp
            .host
            .trim()
            .eq_ignore_ascii_case(new.smtp.host.trim())
}

/// Whether the SMTP server must be probed too: its host, port, security, the
/// username or the password changed.
pub fn needs_smtp_test(old: &Account, new: &Account, password_given: bool) -> bool {
    password_given || old.username != new.username || old.smtp != new.smtp
}

/// Checks that `ids` lists every account exactly once and returns the
/// accounts in that order.
pub fn reordered(accounts: &[Account], ids: &[String]) -> AppResult<Vec<Account>> {
    let invalid = |m: &str| Err(AppError::rejected(invalid_code::ACCOUNT_ORDER, m));
    let mut seen = std::collections::HashSet::new();
    let mut next = Vec::with_capacity(ids.len());
    for id in ids {
        if !seen.insert(id.as_str()) {
            return invalid("Duplicate account in the new order");
        }
        match accounts.iter().find(|a| &a.id == id) {
            Some(account) => next.push(account.clone()),
            None => return invalid("Unknown account in the new order"),
        }
    }
    if next.len() != accounts.len() {
        return invalid("The new order must list every account");
    }
    Ok(next)
}

fn check_server(label: &str, server: &ServerConfig) -> AppResult<()> {
    if server.host.trim().is_empty() {
        return Err(AppError::rejected(
            invalid_code::SERVER_HOST_REQUIRED,
            format!("{label} server host is required"),
        ));
    }
    if server.port == 0 {
        return Err(AppError::rejected(
            invalid_code::SERVER_PORT_REQUIRED,
            format!("{label} server port is required"),
        ));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{AuthMethod, Security};
    use crate::test_support::TempDir;

    fn account(id: &str, email: &str) -> Account {
        Account {
            id: id.into(),
            display_name: "Ana".into(),
            email: email.into(),
            username: email.into(),
            imap: ServerConfig {
                host: "imap.example.com".into(),
                port: 993,
                security: Security::Tls,
            },
            smtp: ServerConfig {
                host: "smtp.example.com".into(),
                port: 587,
                security: Security::StartTls,
            },
            auth: AuthMethod::Password,
            check_minutes: None,
            special_folders: Default::default(),
            credential_version: 0,
            authserv_id: None,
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
        let accounts = vec![
            account("a1", "ana@example.com"),
            account("a2", "bob@example.com"),
        ];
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
        store.save(std::slice::from_ref(&chosen)).unwrap();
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
        assert!(
            chosen
                .special_folders
                .set(crate::model::SpecialRole::Trash, Some("Basura".into()))
        );
        assert!(chosen.special_folders.set(
            crate::model::SpecialRole::Archive,
            Some("Archivo/2024".into())
        ));
        store.save(std::slice::from_ref(&chosen)).unwrap();
        let raw = std::fs::read_to_string(dir.0.join(FILE_NAME)).unwrap();
        assert!(
            raw.contains("\"specialFolders\"")
                && raw.contains("\"trash\": \"Basura\"")
                && !raw.contains("junk")
        );
        assert_eq!(store.load().unwrap(), vec![chosen]);
        // A file written before the field existed, and one with the field absent after saving none.
        let old = r#"[{"id":"a1","displayName":"Ana","email":"ana@example.com","username":"ana@example.com","imap":{"host":"i","port":993,"security":"tls"},"smtp":{"host":"s","port":587,"security":"starttls"},"auth":"password"}]"#;
        std::fs::write(dir.0.join(FILE_NAME), old).unwrap();
        assert!(store.load().unwrap()[0].special_folders.is_empty());
        store.save(&[account("a2", "bob@example.com")]).unwrap();
        assert!(
            !std::fs::read_to_string(dir.0.join(FILE_NAME))
                .unwrap()
                .contains("specialFolders")
        );
    }

    #[test]
    fn old_files_without_an_order_load_in_their_stored_order() {
        let dir = TempDir::new();
        let raw = r#"[
          {"id":"b","displayName":"B","email":"b@example.com","username":"b@example.com",
           "imap":{"host":"i","port":993,"security":"tls"},"smtp":{"host":"s","port":465,"security":"tls"},"auth":"password"},
          {"id":"a","displayName":"A","email":"a@example.com","username":"a@example.com",
           "imap":{"host":"i","port":993,"security":"tls"},"smtp":{"host":"s","port":465,"security":"tls"},"auth":"password"}
        ]"#;
        std::fs::write(dir.0.join(FILE_NAME), raw).unwrap();
        let ids: Vec<_> = AccountStore::new(&dir.0)
            .load()
            .unwrap()
            .into_iter()
            .map(|a| a.id)
            .collect();
        assert_eq!(ids, vec!["b", "a"]);
    }

    #[test]
    fn saved_array_order_is_the_account_order() {
        let dir = TempDir::new();
        let store = AccountStore::new(&dir.0);
        store
            .save(&[account("b", "b@example.com"), account("a", "a@example.com")])
            .unwrap();
        let ids: Vec<_> = store.load().unwrap().into_iter().map(|a| a.id).collect();
        assert_eq!(ids, vec!["b", "a"]);
    }

    #[test]
    fn updating_keeps_the_own_email_but_not_another_accounts() {
        let existing = vec![
            account("a1", "ana@example.com"),
            account("a2", "bob@example.com"),
        ];
        validate_update(&existing, &account("a1", "ana@example.com")).unwrap();
        let err = validate_update(&existing, &account("a1", "bob@example.com")).unwrap_err();
        assert_eq!(err.to_string(), "bob@example.com is already added");
        let mut blank = account("a1", "ana@example.com");
        blank.imap.host = " ".into();
        assert_eq!(
            validate_update(&existing, &blank).unwrap_err().to_string(),
            "IMAP server host is required"
        );
    }

    #[test]
    fn only_login_relevant_changes_need_a_connection_test() {
        let old = account("a1", "ana@example.com");
        let mut renamed = old.clone();
        renamed.display_name = "Other".into();
        assert!(!needs_connection_test(&old, &renamed, false));
        assert!(needs_connection_test(&old, &renamed, true));
        let mut moved = old.clone();
        moved.imap.host = "imap2.example.com".into();
        assert!(needs_connection_test(&old, &moved, false));
        let mut user = old.clone();
        user.username = "ana".into();
        assert!(needs_connection_test(&old, &user, false));
    }

    #[test]
    fn host_changes_and_smtp_probe_rules() {
        let old = account("a1", "ana@example.com");
        let mut same = old.clone();
        same.imap.host = "IMAP.example.com".into();
        assert!(!server_host_changed(&old, &same));
        let mut imap = old.clone();
        imap.imap.host = "imap2.example.com".into();
        assert!(server_host_changed(&old, &imap));
        let mut smtp = old.clone();
        smtp.smtp.host = "smtp2.example.com".into();
        assert!(server_host_changed(&old, &smtp));
        assert!(needs_smtp_test(&old, &smtp, false));
        assert!(!needs_smtp_test(&old, &imap, false));
        assert!(needs_smtp_test(&old, &imap, true));
        let mut port = old.clone();
        port.smtp.port = 2525;
        assert!(needs_smtp_test(&old, &port, false));
        let mut user = old.clone();
        user.username = "ana".into();
        assert!(needs_smtp_test(&old, &user, false));
    }

    #[test]
    fn credential_version_defaults_to_zero_is_omitted_and_names_the_key() {
        let dir = TempDir::new();
        let store = AccountStore::new(&dir.0);
        store.save(&[account("a1", "ana@example.com")]).unwrap();
        assert!(
            !std::fs::read_to_string(dir.0.join(FILE_NAME))
                .unwrap()
                .contains("credentialVersion")
        );
        let mut a = store.load().unwrap().remove(0);
        assert_eq!(a.credential_version, 0);
        assert_eq!(a.secret_key(), "a1");
        a.credential_version = 2;
        assert_eq!(a.secret_key(), "a1#v2");
        store.save(std::slice::from_ref(&a)).unwrap();
        assert_eq!(store.load().unwrap()[0].credential_version, 2);
    }

    #[test]
    fn reorder_requires_every_known_account_exactly_once() {
        let accounts = vec![account("a", "a@example.com"), account("b", "b@example.com")];
        let ids = |v: &[&str]| v.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        let next = reordered(&accounts, &ids(&["b", "a"])).unwrap();
        assert_eq!(
            next.iter().map(|a| a.id.as_str()).collect::<Vec<_>>(),
            vec!["b", "a"]
        );
        assert_eq!(
            reordered(&accounts, &ids(&["a", "a"]))
                .unwrap_err()
                .to_string(),
            "Duplicate account in the new order"
        );
        assert_eq!(
            reordered(&accounts, &ids(&["a", "zz"]))
                .unwrap_err()
                .to_string(),
            "Unknown account in the new order"
        );
        assert_eq!(
            reordered(&accounts, &ids(&["a"])).unwrap_err().to_string(),
            "The new order must list every account"
        );
    }

    #[test]
    fn corrupt_file_is_an_error_not_an_empty_list() {
        let dir = TempDir::new();
        std::fs::write(dir.0.join(FILE_NAME), b"{not json").unwrap();
        let err = AccountStore::new(&dir.0).load().unwrap_err();
        assert!(err.to_string().contains("accounts.json is unreadable"));
    }
}
