//! Contacts settings (2.0 #229). They hold no personal data, so they are plain
//! JSON through [`JsonStore`] and survive "Delete all contacts".

use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::json_store::JsonStore;

/// The settings file, in the app config directory.
pub const SETTINGS_FILE: &str = "contacts-settings.json";
/// The layout this build reads and writes.
pub const SETTINGS_VERSION: u32 = 1;

/// The store the app manages.
pub type SettingsStore = JsonStore<ContactSettings>;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
#[cfg_attr(test, derive(ts_rs::TS))]
pub struct ContactSettings {
    /// Offer to add the recipients of a reply to the address book.
    pub add_on_reply: bool,
    /// Count the addresses of each sent message for suggestions. Switching it off clears the counts.
    pub count_recipients: bool,
}

impl Default for ContactSettings {
    fn default() -> Self {
        Self {
            add_on_reply: false,
            count_recipients: true,
        }
    }
}

/// The settings file in `dir` (the app config directory).
pub fn store(dir: &Path) -> SettingsStore {
    JsonStore::new(dir, SETTINGS_FILE, SETTINGS_VERSION)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::TempDir;

    #[test]
    fn a_missing_file_reads_the_defaults() {
        let dir = TempDir::new();
        let settings = store(&dir.0).read().unwrap();
        assert_eq!(settings, ContactSettings::default());
        assert!(!settings.add_on_reply);
        assert!(settings.count_recipients);
    }

    #[test]
    fn a_saved_value_is_read_back_and_the_file_is_versioned() {
        let dir = TempDir::new();
        let settings = store(&dir.0);
        settings
            .update(|current| {
                current.add_on_reply = true;
                current.count_recipients = false;
                Ok(())
            })
            .unwrap();
        let raw = std::fs::read_to_string(dir.0.join(SETTINGS_FILE)).unwrap();
        assert!(raw.contains("\"version\": 1"), "{raw}");
        assert!(raw.contains("\"addOnReply\": true"), "{raw}");
        let back = store(&dir.0).read().unwrap();
        assert!(back.add_on_reply);
        assert!(!back.count_recipients);
    }

    #[test]
    fn a_file_from_a_newer_version_is_refused_and_left_as_it_is() {
        let dir = TempDir::new();
        let path = dir.0.join(SETTINGS_FILE);
        std::fs::write(&path, br#"{"version": 2, "addOnReply": true}"#).unwrap();
        assert!(store(&dir.0).read().is_err());
        assert_eq!(
            std::fs::read(&path).unwrap(),
            br#"{"version": 2, "addOnReply": true}"#
        );
    }
}
