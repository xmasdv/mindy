//! Validation and command planning for server folder mutations.
use crate::error::{AppError, AppResult, invalid};
use crate::imap::quote;

#[derive(Clone, Debug)]
pub struct Mailbox {
    pub path: String,
    pub delimiter: Option<String>,
    pub protected: bool,
}

pub enum Mutation<'a> {
    Create(&'a str),
    Rename(&'a str, &'a str),
    Delete(&'a str),
}

fn refused(code: &'static str, message: &str) -> AppError {
    AppError::rejected(code, message)
}

/// Validates a fresh server LIST before producing a single IMAP mutation.
pub fn prepare(mailboxes: &[Mailbox], mutation: Mutation<'_>) -> AppResult<String> {
    let first = mailboxes.first().ok_or_else(|| {
        refused(
            invalid::FOLDER_SERVER,
            "Server did not provide mailbox delimiter information",
        )
    })?;
    let delimiter = first.delimiter.as_deref();
    if delimiter.is_some_and(|d| d.chars().count() != 1)
        || mailboxes
            .iter()
            .any(|m| m.delimiter.as_deref() != delimiter)
    {
        return Err(refused(
            invalid::FOLDER_SERVER,
            "Ambiguous server mailbox delimiters",
        ));
    }
    let valid_path = |path: &str| {
        !path.trim().is_empty()
            && !path.chars().any(|c| c.is_control() || c == '*' || c == '%')
            && delimiter.is_none_or(|d| path.split(d).all(|part| !part.trim().is_empty()))
    };
    let inside = |path: &str, parent: &str| {
        path == parent
            || delimiter.is_some_and(|d| {
                path.strip_prefix(parent)
                    .is_some_and(|rest| rest.starts_with(d))
            })
    };
    let protected = |m: &Mailbox| m.protected || m.path.eq_ignore_ascii_case("INBOX");
    let check_source = |path: &str| -> AppResult<()> {
        if !valid_path(path) {
            return Err(refused(invalid::FOLDER_INVALID, "Invalid folder path"));
        }
        if path.eq_ignore_ascii_case("INBOX") || !mailboxes.iter().any(|m| m.path == path) {
            return Err(refused(
                invalid::FOLDER_PROTECTED,
                "Folder is protected or does not exist",
            ));
        }
        if mailboxes
            .iter()
            .any(|m| protected(m) && inside(&m.path, path))
        {
            return Err(refused(
                invalid::FOLDER_PROTECTED,
                "Folder contains a protected mailbox",
            ));
        }
        Ok(())
    };
    let check_target = |path: &str| -> AppResult<()> {
        if !valid_path(path) || path.eq_ignore_ascii_case("INBOX") {
            return Err(refused(
                invalid::FOLDER_INVALID,
                "Invalid or protected folder path",
            ));
        }
        if mailboxes.iter().any(|m| inside(&m.path, path)) {
            return Err(refused(
                invalid::FOLDER_EXISTS,
                "Folder already exists or contains existing mailboxes",
            ));
        }
        Ok(())
    };
    match mutation {
        Mutation::Create(path) => {
            check_target(path)?;
            Ok(format!("CREATE {}", quote(path)))
        }
        Mutation::Rename(path, target) => {
            check_source(path)?;
            check_target(target)?;
            Ok(format!("RENAME {} {}", quote(path), quote(target)))
        }
        Mutation::Delete(path) => {
            check_source(path)?;
            Ok(format!("DELETE {}", quote(path)))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mailbox(path: &str, protected: bool) -> Mailbox {
        Mailbox {
            path: path.into(),
            delimiter: Some("/".into()),
            protected,
        }
    }
    fn send(list: &[Mailbox], mutation: Mutation<'_>, sent: &mut Vec<String>) -> AppResult<()> {
        let command = prepare(list, mutation)?;
        sent.push(command);
        Ok(())
    }
    #[test]
    fn ordinary_mutations_dispatch_once() {
        let list = vec![mailbox("INBOX", true), mailbox("Work", false)];
        let mut sent = vec![];
        send(&list, Mutation::Create("New"), &mut sent).unwrap();
        send(&list, Mutation::Rename("Work", "Projects"), &mut sent).unwrap();
        send(&list, Mutation::Delete("Work"), &mut sent).unwrap();
        assert_eq!(
            sent,
            [
                "CREATE \"New\"",
                "RENAME \"Work\" \"Projects\"",
                "DELETE \"Work\""
            ]
        );
    }
    #[test]
    fn unsafe_and_invalid_requests_never_dispatch() {
        let list = vec![
            mailbox("INBOX", true),
            mailbox("Parent", false),
            mailbox("Parent/Sent", true),
        ];
        let mut sent = vec![];
        for mutation in [
            Mutation::Delete("inbox"),
            Mutation::Rename("Parent", "Other"),
            Mutation::Delete("Parent"),
            Mutation::Delete("Parent/Sent"),
            Mutation::Create(""),
            Mutation::Create("INBOX"),
            Mutation::Create("Bad//Name"),
            Mutation::Create("Bad\rName"),
        ] {
            assert!(send(&list, mutation, &mut sent).is_err());
        }
        assert!(sent.is_empty());
    }
    #[test]
    fn delimiter_must_be_unambiguous_and_flat_servers_are_supported() {
        let mut sent = vec![];
        let mixed = vec![
            mailbox("INBOX", true),
            Mailbox {
                path: "Other".into(),
                delimiter: Some(".".into()),
                protected: false,
            },
        ];
        assert!(send(&mixed, Mutation::Create("New"), &mut sent).is_err());
        assert!(send(&[], Mutation::Create("New"), &mut sent).is_err());
        let flat = vec![Mailbox {
            path: "INBOX".into(),
            delimiter: None,
            protected: true,
        }];
        send(&flat, Mutation::Create("New"), &mut sent).unwrap();
        assert_eq!(sent, ["CREATE \"New\""]);
    }
}
