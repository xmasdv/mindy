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
#[cfg_attr(test, derive(ts_rs::TS))]
pub struct FolderRef {
    pub account_id: String,
    pub folder: String,
    pub uid_validity: u32,
}

/// One message: a UID inside a folder generation.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(test, derive(ts_rs::TS))]
pub struct MessageRef {
    pub account_id: String,
    pub folder: String,
    pub uid_validity: u32,
    pub uid: u32,
}

impl MessageRef {
    /// The folder generation this message belongs to.
    pub fn folder_ref(&self) -> FolderRef {
        FolderRef {
            account_id: self.account_id.clone(),
            folder: self.folder.clone(),
            uid_validity: self.uid_validity,
        }
    }

    /// True when both refs point into the same folder generation.
    pub fn same_folder(&self, other: &MessageRef) -> bool {
        self.account_id == other.account_id
            && self.folder == other.folder
            && self.uid_validity == other.uid_validity
    }
}

impl FolderRef {
    /// The ref of message `uid` in this folder generation.
    pub fn message(&self, uid: u32) -> MessageRef {
        MessageRef {
            account_id: self.account_id.clone(),
            folder: self.folder.clone(),
            uid_validity: self.uid_validity,
            uid,
        }
    }
}

/// The UIDs of `refs` grouped by folder generation, in first-seen order.
/// One command acting on several messages runs once per group, each group
/// bound by its own `select_bound`.
pub fn group_by_folder(refs: &[MessageRef]) -> Vec<(FolderRef, Vec<u32>)> {
    let mut groups: Vec<(FolderRef, Vec<u32>)> = Vec::new();
    for message in refs {
        match groups
            .iter_mut()
            .find(|(folder, _)| *folder == message.folder_ref())
        {
            Some((_, uids)) => uids.push(message.uid),
            None => groups.push((message.folder_ref(), vec![message.uid])),
        }
    }
    groups
}

/// The one folder generation all of `refs` belong to and their UIDs; `None`
/// when `refs` is empty or spans several folders (the command refuses it).
pub fn single_folder(refs: &[MessageRef]) -> Option<(FolderRef, Vec<u32>)> {
    let mut groups = group_by_folder(refs);
    if groups.len() == 1 {
        groups.pop()
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn r(folder: &str, validity: u32, uid: u32) -> MessageRef {
        MessageRef {
            account_id: "a".into(),
            folder: folder.into(),
            uid_validity: validity,
            uid,
        }
    }

    #[test]
    fn serializes_camel_case_and_round_trips() {
        let m = r("INBOX", 7, 42);
        let json = serde_json::to_value(&m).unwrap();
        assert_eq!(
            json,
            serde_json::json!({ "accountId": "a", "folder": "INBOX", "uidValidity": 7, "uid": 42 })
        );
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
    fn refs_group_by_folder_generation_and_single_folder_refuses_a_mix() {
        let refs = [
            r("INBOX", 7, 3),
            r("Sent", 1, 9),
            r("INBOX", 7, 4),
            r("INBOX", 8, 5),
        ];
        let groups = group_by_folder(&refs);
        assert_eq!(groups.len(), 3, "another generation is another group");
        assert_eq!(groups[0].1, vec![3, 4]);
        assert_eq!(groups[1].1, vec![9]);
        assert_eq!(groups[2].1, vec![5]);
        assert_eq!(single_folder(&refs), None);
        assert_eq!(single_folder(&[]), None);
        assert_eq!(
            single_folder(&refs[..1]),
            Some((refs[0].folder_ref(), vec![3]))
        );
        let same = [r("INBOX", 7, 3), r("INBOX", 7, 4)];
        assert_eq!(single_folder(&same).map(|(_, uids)| uids), Some(vec![3, 4]));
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
