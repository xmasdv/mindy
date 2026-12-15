//! Shared test data builders (`Account`, `Folder`, `FolderRef`, `MessageRef`, `MessageSummary`).

use crate::message_ref::{FolderRef, MessageRef};
use crate::model::{
    Account, AuthMethod, Folder, MessageSummary, Security, ServerConfig, SpecialFolders,
    SpecialRole,
};

pub fn fref(folder: &str, validity: u32) -> FolderRef {
    FolderRef {
        account_id: "a".into(),
        folder: folder.into(),
        uid_validity: validity,
    }
}

pub fn mref(folder: &str, validity: u32, uid: u32) -> MessageRef {
    fref(folder, validity).message(uid)
}

pub fn at_in(folder: &str, uid: u32) -> MessageRef {
    mref(folder, 1, uid)
}

pub fn folder(path: &str, role: Option<SpecialRole>) -> Folder {
    Folder {
        path: path.into(),
        name: path.rsplit('/').next().unwrap().into(),
        delimiter: Some("/".into()),
        role,
        selectable: true,
    }
}

pub fn account(id: &str, email: &str) -> Account {
    Account {
        id: id.into(),
        display_name: "Ada Lovelace".into(),
        email: email.into(),
        username: email.into(),
        imap: ServerConfig {
            host: "imap.example.com".into(),
            port: 993,
            security: Security::Tls,
        },
        smtp: ServerConfig {
            host: "smtp.example.com".into(),
            port: 465,
            security: Security::Tls,
        },
        auth: AuthMethod::Password,
        check_minutes: None,
        special_folders: SpecialFolders::default(),
        credential_version: 0,
        authserv_id: None,
    }
}

pub fn summary(uid: u32, subject: &str) -> MessageSummary {
    MessageSummary {
        uid,
        subject: subject.into(),
        from: Vec::new(),
        to: Vec::new(),
        date: None,
        seen: false,
        flagged: false,
        answered: false,
        size: 0,
        preview: None,
        sender_verified: false,
        ..Default::default()
    }
}
