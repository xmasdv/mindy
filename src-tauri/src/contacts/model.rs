//! The address book's data: contacts, groups and recipient frequency, with the
//! limits and the validation every save applies. No I/O.

use std::collections::{BTreeMap, BTreeSet};

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

use crate::error::{AppError, AppResult};

/// The layout of the book file this build reads and writes.
pub const BOOK_VERSION: u32 = 1;
pub const MAX_CONTACTS: usize = 10_000;
pub const MAX_GROUPS: usize = 200;
pub const GROUP_MEMBERS: usize = 500;
pub const FREQUENCY_CAP: usize = 5_000;
pub const NOTES_CHARS: usize = 4_096;

const NAME_CHARS: usize = 200;
const LABEL_CHARS: usize = 32;
const PHONE_CHARS: usize = 64;
const EMAIL_CHARS: usize = 254;
const GROUP_NAME_CHARS: usize = 80;
const LIST_MAX: usize = 20;
const GROUPS_PER_CONTACT: usize = 50;
/// Longest uid, etag, import format, source id and address kept.
const FIELD_CHARS: usize = 254;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(test, derive(ts_rs::TS))]
pub struct Contact {
    /// Mindy id (a UUID). Photos and groups refer to it.
    pub id: String,
    /// vCard UID: stable across export and re-import.
    pub uid: String,
    /// Required, or the first email when empty.
    pub display_name: String,
    pub given: Option<String>,
    pub family: Option<String>,
    #[serde(default)]
    pub emails: Vec<LabeledValue>,
    #[serde(default)]
    pub phones: Vec<LabeledValue>,
    pub org: Option<String>,
    pub title: Option<String>,
    pub notes: Option<String>,
    /// The photo bytes live in their own sealed file.
    pub has_photo: bool,
    /// Group ids. Derived from the groups' members on every save.
    #[serde(default)]
    pub groups: Vec<String>,
    pub source: ContactSource,
    /// Only for online sources (#231).
    pub etag: Option<String>,
    /// True for online sources until write-back (#231).
    pub read_only: bool,
    #[cfg_attr(test, ts(type = "string"))]
    pub updated: DateTime<Utc>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
#[cfg_attr(test, derive(ts_rs::TS))]
pub enum ContactSource {
    Local,
    // `format` is "vcard" or a later importer's name (#230).
    Imported {
        format: String,
    },
    // The source record lives in its own file (#231).
    Online {
        #[serde(rename = "sourceId")]
        source_id: String,
    },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
pub struct LabeledValue {
    /// For example "work"; at most 32 characters.
    pub label: String,
    pub value: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
pub struct Group {
    pub id: String,
    pub name: String,
    /// Contact ids; at most `GROUP_MEMBERS`.
    #[serde(default)]
    pub members: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
pub struct Frequency {
    pub sent: u32,
    #[cfg_attr(test, ts(type = "string"))]
    pub last: DateTime<Utc>,
}

/// The decrypted book file. Photos are not inside it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BookFile {
    #[serde(default = "book_version")]
    pub version: u32,
    #[serde(default)]
    pub contacts: Vec<Contact>,
    #[serde(default)]
    pub groups: Vec<Group>,
    /// Key: the lowercase address.
    #[serde(default)]
    pub frequency: BTreeMap<String, Frequency>,
}

fn book_version() -> u32 {
    BOOK_VERSION
}

impl Default for BookFile {
    fn default() -> Self {
        Self {
            version: BOOK_VERSION,
            contacts: Vec::new(),
            groups: Vec::new(),
            frequency: BTreeMap::new(),
        }
    }
}

/// A refusal of the input. Its wording is not yet in the interface.
fn refused(message: impl Into<String>) -> AppError {
    AppError::Invalid(message.into())
}

/// A fresh id.
pub fn new_id() -> String {
    uuid::Uuid::new_v4().to_string()
}

/// Ids are canonical lowercase hyphenated UUIDs. That form is safe as a file name.
pub fn valid_id(id: &str) -> bool {
    id.len() == 36 && id == id.to_ascii_lowercase() && uuid::Uuid::parse_str(id).is_ok()
}

/// Trims a single-line field and refuses control characters (CR and LF included).
fn line(field: &str, text: &str, max: usize) -> AppResult<String> {
    let text = text.trim();
    if text.chars().count() > max {
        return Err(refused(format!("{field} is longer than {max} characters")));
    }
    if text.chars().any(char::is_control) {
        return Err(refused(format!("{field} contains a control character")));
    }
    Ok(text.to_string())
}

/// Notes are plain text: CRLF and CR become LF, and line breaks and tabs are
/// kept. Any other control character (NUL included) is refused.
fn opt_notes(value: Option<String>) -> AppResult<Option<String>> {
    let Some(text) = value else {
        return Ok(None);
    };
    let text = text.replace("\r\n", "\n").replace('\r', "\n");
    let text = text.trim();
    if text.chars().count() > NOTES_CHARS {
        return Err(refused(format!(
            "notes are longer than {NOTES_CHARS} characters"
        )));
    }
    if text
        .chars()
        .any(|c| c.is_control() && c != '\n' && c != '\t')
    {
        return Err(refused("notes contain a control character"));
    }
    Ok(Some(text.to_string()).filter(|t| !t.is_empty()))
}

fn opt_line(field: &str, value: Option<String>, max: usize) -> AppResult<Option<String>> {
    match value {
        Some(text) => Ok(Some(line(field, &text, max)?).filter(|t| !t.is_empty())),
        None => Ok(None),
    }
}

/// Plain email syntax check: one `@`, a local part, a dotted domain, no spaces
/// and no control characters.
pub fn valid_email(address: &str) -> bool {
    let Some((local, domain)) = address.split_once('@') else {
        return false;
    };
    address.len() <= EMAIL_CHARS
        && !local.is_empty()
        && local.len() <= 64
        && domain.contains('.')
        && !domain.starts_with('.')
        && !domain.ends_with('.')
        && !domain.contains('@')
        && !address.chars().any(|c| c.is_whitespace() || c.is_control())
}

fn labeled(
    field: &str,
    values: Vec<LabeledValue>,
    max_chars: usize,
    email: bool,
) -> AppResult<Vec<LabeledValue>> {
    let mut out = Vec::new();
    for item in values {
        let value = line(field, &item.value, max_chars)?;
        if value.is_empty() {
            continue;
        }
        if email && !valid_email(&value) {
            return Err(refused(format!("{field} is not a valid address")));
        }
        let label = line("label", &item.label, LABEL_CHARS)?;
        let label = if label.is_empty() {
            "other".to_string()
        } else {
            label
        };
        out.push(LabeledValue { label, value });
    }
    if out.len() > LIST_MAX {
        return Err(refused(format!(
            "a contact has at most {LIST_MAX} {field}s"
        )));
    }
    Ok(out)
}

/// Trims and checks a contact; the result is what gets stored. Ids, uid and
/// `updated` are the store's business.
pub fn validate(mut contact: Contact) -> AppResult<Contact> {
    contact.emails = labeled("email", contact.emails, EMAIL_CHARS, true)?;
    contact.phones = labeled("phone", contact.phones, PHONE_CHARS, false)?;
    contact.display_name = line("name", &contact.display_name, NAME_CHARS)?;
    if contact.display_name.is_empty() {
        contact.display_name = contact
            .emails
            .first()
            .map(|e| e.value.clone())
            .ok_or_else(|| refused("a contact needs a name or an email address"))?;
    }
    contact.given = opt_line("given name", contact.given, NAME_CHARS)?;
    contact.family = opt_line("family name", contact.family, NAME_CHARS)?;
    contact.org = opt_line("organisation", contact.org, NAME_CHARS)?;
    contact.title = opt_line("title", contact.title, NAME_CHARS)?;
    contact.notes = opt_notes(contact.notes)?;
    contact.uid = line("uid", &contact.uid, FIELD_CHARS)?;
    contact.etag = opt_line("etag", contact.etag, FIELD_CHARS)?;
    contact.source = match contact.source {
        ContactSource::Imported { format } => ContactSource::Imported {
            format: line("import format", &format, FIELD_CHARS)?,
        },
        ContactSource::Online { source_id } => ContactSource::Online {
            source_id: line("source id", &source_id, FIELD_CHARS)?,
        },
        ContactSource::Local => ContactSource::Local,
    };
    if contact.groups.len() > GROUPS_PER_CONTACT {
        return Err(refused("a contact is in at most 50 groups"));
    }
    Ok(contact)
}

/// Trims and checks a group: a name, and members that are distinct valid ids.
pub fn validate_group(mut group: Group) -> AppResult<Group> {
    group.name = line("group name", &group.name, GROUP_NAME_CHARS)?;
    if group.name.is_empty() {
        return Err(refused("a group needs a name"));
    }
    let mut seen = BTreeSet::new();
    group.members.retain(|member| seen.insert(member.clone()));
    if group.members.len() > GROUP_MEMBERS {
        return Err(refused(format!(
            "a group has at most {GROUP_MEMBERS} members"
        )));
    }
    if group.members.iter().any(|m| !valid_id(m)) {
        return Err(refused("a group member id is not valid"));
    }
    Ok(group)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn email_syntax_accepts_plain_addresses_only() {
        assert!(valid_email("ana@example.com"));
        assert!(!valid_email("ana@"));
        assert!(!valid_email("@example.com"));
        assert!(!valid_email("ana@example"));
        assert!(!valid_email("ana smith@example.com"));
        assert!(!valid_email("a@b@example.com"));
    }

    #[test]
    fn email_rejects_control_characters() {
        assert!(!valid_email("ana\u{7}@example.com"));
        assert!(!valid_email("ana@example.com\n"));
        assert!(!valid_email("ana@exa\rmple.com"));
        assert!(!valid_email("ana\u{0}@example.com"));
        assert!(!valid_email("ana\t@example.com"));
        assert!(valid_email("ana@example.com"));
    }

    #[test]
    fn ids_must_be_canonical_lowercase_uuids() {
        assert!(valid_id(&new_id()));
        assert!(!valid_id(&new_id().to_uppercase()));
        assert!(!valid_id(&format!("{{{}}}", new_id())));
        assert!(!valid_id("a1"));
        assert!(!valid_id("../book"));
        assert!(!valid_id(""));
    }

    #[test]
    fn group_members_are_deduplicated_and_checked() {
        let (a, b) = (new_id(), new_id());
        let group = Group {
            id: String::new(),
            name: " Team ".into(),
            members: vec![a.clone(), a.clone(), b.clone()],
        };
        let ok = validate_group(group).unwrap();
        assert_eq!(ok.name, "Team");
        assert_eq!(ok.members, vec![a, b]);
        let bad = Group {
            id: String::new(),
            name: "Team".into(),
            members: vec!["x/y".into()],
        };
        assert!(validate_group(bad).is_err());
    }
}
