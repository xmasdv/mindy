//! The single identity of a message across the IPC boundary.
//!
//! INVARIANT: every IPC read or mutation of a message takes a [`MessageRef`]
//! whose `uid_validity` is REQUIRED (never optional, never defaulted). The
//! backend checks it with one `select_bound` (SELECT the folder, compare the
//! server's UIDVALIDITY with `uid_validity`) before running any command; a
//! mismatch is `ErrorKind::StaleFolder` and nothing is changed. A bare UID
//! must never cross the boundary. The interface mirrors this in
//! `src/lib/types.ts` (`MessageRef`, `refKey`).

use serde::{Deserialize, Serialize};

/// A folder at one UIDVALIDITY generation.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FolderRef {
    pub account_id: String,
    pub folder: String,
    pub uid_validity: u32,
}

/// One message: a UID inside a folder generation.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MessageRef {
    pub account_id: String,
    pub folder: String,
    pub uid_validity: u32,
    pub uid: u32,
}

impl MessageRef {
    /// The folder generation this message belongs to.
    pub fn folder_ref(&self) -> FolderRef {
        FolderRef { account_id: self.account_id.clone(), folder: self.folder.clone(), uid_validity: self.uid_validity }
    }

    /// True when both refs point into the same folder generation.
    pub fn same_folder(&self, other: &MessageRef) -> bool {
        self.account_id == other.account_id && self.folder == other.folder && self.uid_validity == other.uid_validity
    }
}

impl FolderRef {
    /// The ref of message `uid` in this folder generation.
    pub fn message(&self, uid: u32) -> MessageRef {
        MessageRef { account_id: self.account_id.clone(), folder: self.folder.clone(), uid_validity: self.uid_validity, uid }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn r(folder: &str, validity: u32, uid: u32) -> MessageRef {
        MessageRef { account_id: "a".into(), folder: folder.into(), uid_validity: validity, uid }
    }

    #[test]
    fn serializes_camel_case_and_round_trips() {
        let m = r("INBOX", 7, 42);
        let json = serde_json::to_value(&m).unwrap();
        assert_eq!(json, serde_json::json!({ "accountId": "a", "folder": "INBOX", "uidValidity": 7, "uid": 42 }));
        assert_eq!(serde_json::from_value::<MessageRef>(json).unwrap(), m);
    }

    #[test]
    fn uid_validity_is_required() {
        let missing = serde_json::json!({ "accountId": "a", "folder": "INBOX", "uid": 1 });
        assert!(serde_json::from_value::<MessageRef>(missing).is_err());
        let folder = serde_json::json!({ "accountId": "a", "folder": "INBOX" });
        assert!(serde_json::from_value::<FolderRef>(folder).is_err());
    }

    #[test]
    fn folder_helpers() {
        let m = r("INBOX", 7, 42);
        assert!(m.same_folder(&r("INBOX", 7, 43)));
        assert!(!m.same_folder(&r("INBOX", 8, 42)));
        assert!(!m.same_folder(&r("Sent", 7, 42)));
        assert_eq!(m.folder_ref().message(42), m);
    }
}
