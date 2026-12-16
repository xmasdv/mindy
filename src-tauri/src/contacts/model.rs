//! The address book's data: contacts, groups and recipient frequency, with the
//! limits and the validation every save applies. No I/O.

use std::collections::{BTreeMap, BTreeSet};

use chrono::{DateTime, NaiveDate, Utc};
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
/// Most entries in any list field (emails, phones, addresses, handles, related people…).
pub const LIST_MAX: usize = 20;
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
    /// Starred by the user (Favorites). Local to the book until sync (#231).
    #[serde(default)]
    pub favorite: bool,
    /// NICKNAME, at most 200 characters.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(test, ts(optional))]
    pub nickname: Option<String>,
    /// `YYYY-MM-DD`, or `--MM-DD` when the year is not known.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(test, ts(optional))]
    pub birthday: Option<String>,
    /// Same form as `birthday`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(test, ts(optional))]
    pub anniversary: Option<String>,
    /// The second component of ORG.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(test, ts(optional))]
    pub department: Option<String>,
    /// ADR, at most 20.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    #[cfg_attr(test, ts(as = "Option<Vec<PostalAddress>>", optional))]
    pub addresses: Vec<PostalAddress>,
    /// URL, at most 20; http or https only.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    #[cfg_attr(test, ts(as = "Option<Vec<LabeledValue>>", optional))]
    pub websites: Vec<LabeledValue>,
    /// IMPP (Teams, Skype and the like), at most 20. `label` is the service.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    #[cfg_attr(test, ts(as = "Option<Vec<LabeledValue>>", optional))]
    pub handles: Vec<LabeledValue>,
    /// RELATED, at most 20.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    #[cfg_attr(test, ts(as = "Option<Vec<RelatedPerson>>", optional))]
    pub related: Vec<RelatedPerson>,
    #[cfg_attr(test, ts(type = "string"))]
    pub updated: DateTime<Utc>,
}

/// A postal address (ADR). Every part is optional; a `label` such as "home" names it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(test, derive(ts_rs::TS))]
pub struct PostalAddress {
    /// For example "home" or "work"; at most 32 characters.
    pub label: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(test, ts(optional))]
    pub street: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(test, ts(optional))]
    pub city: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(test, ts(optional))]
    pub region: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(test, ts(optional))]
    pub postal_code: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(test, ts(optional))]
    pub country: Option<String>,
}

/// A related person (RELATED): a relation such as "spouse" and a name.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(test, derive(ts_rs::TS))]
pub struct RelatedPerson {
    /// For example "spouse" or "manager"; at most 32 characters.
    pub label: String,
    /// At most 200 characters.
    pub name: String,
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

/// Whether `text` is a birthday-style date: `YYYY-MM-DD`, or `--MM-DD` when the year is not known,
/// and a real calendar day (the year 2000 is a leap year, so `--02-29` is kept).
pub fn is_date(text: &str) -> bool {
    let full = text.len() == 10 && NaiveDate::parse_from_str(text, "%Y-%m-%d").is_ok();
    let yearless = text.len() == 7
        && text.starts_with("--")
        && NaiveDate::parse_from_str(&format!("2000-{}", &text[2..]), "%Y-%m-%d").is_ok();
    full || yearless
}

/// A birthday or anniversary, trimmed and checked by [`is_date`].
fn opt_date(field: &str, value: Option<String>) -> AppResult<Option<String>> {
    let Some(text) = value
        .map(|v| v.trim().to_string())
        .filter(|t| !t.is_empty())
    else {
        return Ok(None);
    };
    if is_date(&text) {
        return Ok(Some(text));
    }
    Err(refused(format!(
        "{field} is not a date (YYYY-MM-DD or --MM-DD)"
    )))
}

/// Postal addresses: each part trimmed and checked; an address with no part is dropped.
fn postal_addresses(values: Vec<PostalAddress>) -> AppResult<Vec<PostalAddress>> {
    let mut out = Vec::new();
    for item in values {
        let label = line("address label", &item.label, LABEL_CHARS)?;
        let address = PostalAddress {
            label: if label.is_empty() {
                "other".to_string()
            } else {
                label
            },
            street: opt_line("street", item.street, NAME_CHARS)?,
            city: opt_line("city", item.city, NAME_CHARS)?,
            region: opt_line("region", item.region, NAME_CHARS)?,
            postal_code: opt_line("postal code", item.postal_code, LABEL_CHARS)?,
            country: opt_line("country", item.country, NAME_CHARS)?,
        };
        let empty = address.street.is_none()
            && address.city.is_none()
            && address.region.is_none()
            && address.postal_code.is_none()
            && address.country.is_none();
        if !empty {
            out.push(address);
        }
    }
    if out.len() > LIST_MAX {
        return Err(refused(format!(
            "a contact has at most {LIST_MAX} addresses"
        )));
    }
    Ok(out)
}

/// Web addresses: an http or https address with a host, no spaces.
fn websites(values: Vec<LabeledValue>) -> AppResult<Vec<LabeledValue>> {
    let kept = labeled("website", values, FIELD_CHARS, false)?;
    if kept.iter().any(|w| !is_web_address(&w.value)) {
        return Err(refused("a website must start with http:// or https://"));
    }
    Ok(kept)
}

/// Whether `value` is an http or https address with a host and no spaces.
pub fn is_web_address(value: &str) -> bool {
    let lower = value.to_ascii_lowercase();
    (lower.starts_with("https://") || lower.starts_with("http://"))
        && value.len() > "https://".len()
        && !value.chars().any(char::is_whitespace)
}

/// Related people: a name is required; an entry without one is dropped.
fn related_people(values: Vec<RelatedPerson>) -> AppResult<Vec<RelatedPerson>> {
    let mut out = Vec::new();
    for item in values {
        let name = line("related name", &item.name, NAME_CHARS)?;
        if name.is_empty() {
            continue;
        }
        let label = line("related label", &item.label, LABEL_CHARS)?;
        out.push(RelatedPerson {
            label: if label.is_empty() {
                "other".to_string()
            } else {
                label
            },
            name,
        });
    }
    if out.len() > LIST_MAX {
        return Err(refused(format!(
            "a contact has at most {LIST_MAX} related people"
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
    contact.nickname = opt_line("nickname", contact.nickname, NAME_CHARS)?;
    contact.department = opt_line("department", contact.department, NAME_CHARS)?;
    contact.birthday = opt_date("birthday", contact.birthday)?;
    contact.anniversary = opt_date("anniversary", contact.anniversary)?;
    contact.addresses = postal_addresses(contact.addresses)?;
    contact.websites = websites(contact.websites)?;
    contact.handles = labeled("handle", contact.handles, FIELD_CHARS, false)?;
    contact.related = related_people(contact.related)?;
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
    fn sample() -> Contact {
        Contact {
            id: String::new(),
            uid: String::new(),
            display_name: "Ana".into(),
            given: None,
            family: None,
            emails: vec![LabeledValue {
                label: "work".into(),
                value: "ana@example.com".into(),
            }],
            phones: Vec::new(),
            org: None,
            title: None,
            notes: None,
            has_photo: false,
            groups: Vec::new(),
            source: ContactSource::Local,
            etag: None,
            read_only: false,
            favorite: false,
            nickname: None,
            birthday: None,
            anniversary: None,
            department: None,
            addresses: Vec::new(),
            websites: Vec::new(),
            handles: Vec::new(),
            related: Vec::new(),
            updated: Utc::now(),
        }
    }

    #[test]
    fn the_new_text_fields_are_trimmed_and_kept() {
        let mut c = sample();
        c.nickname = Some("  Charlie ".into());
        c.department = Some("Compras".into());
        c.birthday = Some(" 1990-05-14 ".into());
        c.anniversary = Some("--02-29".into());
        let ok = validate(c).unwrap();
        assert_eq!(ok.nickname.as_deref(), Some("Charlie"));
        assert_eq!(ok.department.as_deref(), Some("Compras"));
        assert_eq!(ok.birthday.as_deref(), Some("1990-05-14"));
        assert_eq!(ok.anniversary.as_deref(), Some("--02-29"));
    }

    #[test]
    fn a_birthday_must_be_a_real_calendar_day() {
        for bad in [
            "1990-02-30",
            "1990-5-4",
            "--13-01",
            "1990/05/14",
            "--02-30",
            "today",
        ] {
            let mut c = sample();
            c.birthday = Some(bad.into());
            assert!(validate(c).is_err(), "{bad} should be refused");
        }
        let mut c = sample();
        c.anniversary = Some("--02-29".into());
        assert!(validate(c).is_ok(), "the year is unknown: Feb 29 is a day");
    }

    #[test]
    fn an_address_with_no_part_is_dropped_and_the_rest_is_kept() {
        let mut c = sample();
        c.addresses = vec![
            PostalAddress {
                label: "home".into(),
                street: None,
                city: None,
                region: None,
                postal_code: None,
                country: None,
            },
            PostalAddress {
                label: "work".into(),
                street: Some("Av. Corrientes 123".into()),
                city: Some("Buenos Aires".into()),
                region: None,
                postal_code: Some("C1043".into()),
                country: Some("Argentina".into()),
            },
        ];
        let ok = validate(c).unwrap();
        assert_eq!(ok.addresses.len(), 1);
        assert_eq!(ok.addresses[0].label, "work");
        assert_eq!(ok.addresses[0].city.as_deref(), Some("Buenos Aires"));
    }

    #[test]
    fn a_website_must_be_an_http_or_https_address() {
        let mut c = sample();
        c.websites = vec![LabeledValue {
            label: "work".into(),
            value: "https://acme.example".into(),
        }];
        assert!(validate(c.clone()).is_ok());
        c.websites = vec![LabeledValue {
            label: "work".into(),
            value: "javascript:alert(1)".into(),
        }];
        assert!(validate(c.clone()).is_err());
        c.websites = vec![LabeledValue {
            label: "work".into(),
            value: "ftp://acme.example".into(),
        }];
        assert!(validate(c).is_err());
    }

    #[test]
    fn a_control_character_in_a_new_field_is_refused() {
        let mut c = sample();
        c.nickname = Some("Char\nlie".into());
        assert!(validate(c).is_err());
        let mut c = sample();
        c.related = vec![RelatedPerson {
            label: "spouse".into(),
            name: "Lu\u{7}".into(),
        }];
        assert!(validate(c).is_err());
    }

    #[test]
    fn a_related_person_without_a_name_is_dropped_and_a_list_is_capped() {
        let mut c = sample();
        c.related = vec![RelatedPerson {
            label: "spouse".into(),
            name: "  ".into(),
        }];
        assert!(validate(c.clone()).unwrap().related.is_empty());
        c.related = (0..21)
            .map(|i| RelatedPerson {
                label: "friend".into(),
                name: format!("Person {i}"),
            })
            .collect();
        assert!(validate(c).is_err());
        let mut c = sample();
        c.handles = (0..21)
            .map(|i| LabeledValue {
                label: "teams".into(),
                value: format!("user{i}@acme.example"),
            })
            .collect();
        assert!(validate(c).is_err());
    }
}
