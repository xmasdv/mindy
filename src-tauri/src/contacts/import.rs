//! Imports vCard and CSV files (Google Contacts, Outlook) into the address book
//! (2.0 #230).
//!
//! Reading is pure: [`parse_text`] turns decoded text into one [`Row`] per card
//! or record, each with its candidate contact or the reason it was dropped.
//! [`apply`] matches the rows against the book and edits it in place. The commit
//! runs it inside `ContactStore::apply_import`, so one refused row leaves the
//! book unchanged. The preview runs the same [`apply`] on a copy, so the counts
//! it shows are the counts a commit with the default choice writes.
//!
//! Merging never overwrites a value the contact already has; it only adds what
//! is missing.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::Path;

use chrono::Utc;
use serde::{Deserialize, Serialize};

use super::csv::{self, Record};
use super::decode;
use super::model::{
    self, BookFile, Contact, ContactSource, GROUP_MEMBERS, Group, LIST_MAX, LabeledValue,
    MAX_CONTACTS, MAX_GROUPS, NOTES_CHARS, PostalAddress, RelatedPerson,
};
use super::vcard::{self, Candidate, CardProblem};
use crate::error::{AppError, AppResult, invalid};

/// Most preview rows sent to the webview; the counts stay exact.
pub const PREVIEW_ROWS: usize = 2_000;
/// Most failed rows listed in a summary; the count stays exact.
pub const PROBLEM_LIST: usize = 500;

const LABEL_CHARS: usize = 32;
const GROUP_NAME_CHARS: usize = 80;
/// Longest name, part of an address, or relation name kept from a file.
const NAME_CHARS: usize = 200;
/// Longest web address kept from a file.
const WEB_CHARS: usize = 254;
/// Groups one contact may be in. The model refuses more, so the import stops here.
const MAX_GROUPS_PER_CONTACT: usize = 50;

/// The kind of file an import read.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[cfg_attr(test, derive(ts_rs::TS))]
pub enum ImportFormat {
    Vcard,
    Google,
    Outlook,
}

/// Why a row was dropped, or what to check on a row that was kept.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[cfg_attr(test, derive(ts_rs::TS))]
pub enum ProblemCode {
    /// A card or row without END: it is dropped.
    MissingEnd,
    /// No name and no email address: the row is dropped.
    NoName,
    /// An email address that is not valid: that address is left out, the contact is kept.
    InvalidValue,
    /// The contact fails the address book's checks: the row is dropped.
    Invalid,
    /// A photo that is not a supported image: the contact is kept without it.
    BadPhoto,
    /// A photo over the size limit: the contact is kept without it.
    PhotoTooLarge,
    /// A birthday that is not a date in the file's form: the contact is kept without it.
    BadBirthday,
}

/// What to do with a row that matches an existing contact.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[cfg_attr(test, derive(ts_rs::TS))]
pub enum DuplicateAction {
    /// Adds what the contact is missing; never overwrites a value.
    #[default]
    Merge,
    /// Leaves the row out.
    Skip,
    /// Adds the row as a new contact.
    KeepBoth,
}

/// Whether a preview row would be a new contact, a duplicate, or dropped.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[cfg_attr(test, derive(ts_rs::TS))]
pub enum RowStatus {
    New,
    Duplicate,
    Dropped,
}

/// One row of the preview. Display values only: the rows are not sent again after the preview.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(test, derive(ts_rs::TS))]
pub struct PreviewRow {
    /// Position in the import: the key of a per-row decision.
    pub index: u32,
    /// The card number (vCard) or the line (CSV) in the file.
    pub line: u32,
    pub status: RowStatus,
    pub problem: Option<ProblemCode>,
    pub name: String,
    pub email: Option<String>,
    /// The existing contact a duplicate matches.
    pub matches: Option<String>,
}

/// What the wizard's preview step shows.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(test, derive(ts_rs::TS))]
pub struct ImportPreview {
    /// Opaque: names the session that holds the rows until commit or cancel.
    pub import_id: String,
    pub format: ImportFormat,
    /// Every card or row read, kept or dropped.
    pub total: u32,
    /// Rows that would be new contacts with the default choice.
    pub new_count: u32,
    /// Rows that match an existing contact (or an earlier row of the file).
    pub duplicate_count: u32,
    /// Rows with a problem, kept or dropped.
    pub problem_count: u32,
    pub rows: Vec<PreviewRow>,
    /// True when `rows` stops at [`PREVIEW_ROWS`].
    pub rows_truncated: bool,
}

/// A row that was not imported, and why.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(test, derive(ts_rs::TS))]
pub struct RowProblem {
    pub line: u32,
    pub problem: ProblemCode,
}

/// A per-row choice that overrides the default for duplicates.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(test, derive(ts_rs::TS))]
pub struct RowDecision {
    pub index: u32,
    pub action: DuplicateAction,
}

/// What the commit wrote.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(test, derive(ts_rs::TS))]
pub struct ImportSummary {
    pub imported: u32,
    pub merged: u32,
    pub skipped: u32,
    /// The rows that were not imported, up to [`PROBLEM_LIST`].
    pub failed: Vec<RowProblem>,
    pub failed_count: u32,
    /// Photos that could not be stored. Their contacts were still written, without a photo.
    pub photos_failed: u32,
}

/// One card or record of the file.
#[derive(Debug)]
pub struct Row {
    /// Card number (vCard) or physical line (CSV).
    pub line: u32,
    /// The contact to write; `None` when the row was dropped.
    pub candidate: Option<Candidate>,
    pub problem: Option<ProblemCode>,
}

/// The rows of one file and the format they were read as.
#[derive(Debug)]
pub struct Parsed {
    pub format: ImportFormat,
    pub rows: Vec<Row>,
}

/// What [`apply`] did to one row.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Outcome {
    Imported,
    /// Merged into the contact with this name.
    Merged(String),
    /// Left out, because it matches the contact with this name.
    Skipped(String),
}

/// The result of [`apply`]. `outcomes` has one entry per row.
#[derive(Debug, Default)]
pub struct Applied {
    pub outcomes: Vec<Option<Outcome>>,
    pub imported: u32,
    pub merged: u32,
    pub skipped: u32,
    /// Photos to store once the book is written: contact id and `data:image/jpeg` URI.
    pub photos: Vec<(String, String)>,
}

/// Reads and decodes an import file. The size is checked before it is read.
pub fn read_text(path: &Path) -> AppResult<String> {
    // The OS error text is not sent to the webview: it can name the user's paths.
    let bytes = decode::read_bounded(path).map_err(|error| match error {
        AppError::TooLarge(_) => error,
        _ => AppError::rejected(invalid::IMPORT_UNREADABLE, "the file could not be read"),
    })?;
    Ok(decode::decode_text(&bytes).text)
}

/// Reads decoded text as a vCard, or else as a CSV with a known preset.
pub fn parse_text(text: &str) -> AppResult<Parsed> {
    if is_vcard(text) {
        let parsed = vcard::parse(text)?;
        return non_empty(ImportFormat::Vcard, vcard_rows(parsed));
    }
    let table = csv::parse(text, csv::sniff_delimiter(text))?;
    let names = normalized(&table.header);
    let format = detect_preset(&names).ok_or_else(|| {
        AppError::rejected(
            invalid::IMPORT_FORMAT,
            "the file is not a vCard or a known CSV export",
        )
    })?;
    let columns = Columns::for_format(format, &names);
    let rows = table
        .rows
        .iter()
        .map(|record| csv_row(format, &columns, record))
        .collect();
    non_empty(format, rows)
}

fn non_empty(format: ImportFormat, rows: Vec<Row>) -> AppResult<Parsed> {
    if rows.is_empty() {
        return Err(AppError::rejected(
            invalid::IMPORT_EMPTY,
            "the file has no contacts",
        ));
    }
    Ok(Parsed { format, rows })
}

fn is_vcard(text: &str) -> bool {
    text.lines()
        .map(str::trim)
        .find(|line| !line.is_empty())
        .is_some_and(|line| line.eq_ignore_ascii_case("BEGIN:VCARD"))
}

/// Google headers name every email column `E-mail N - Value`; Outlook names its first one `E-mail Address`.
fn detect_preset(names: &[String]) -> Option<ImportFormat> {
    if position(names, "e-mail 1 - value").is_some() {
        Some(ImportFormat::Google)
    } else if position(names, "e-mail address").is_some() {
        Some(ImportFormat::Outlook)
    } else {
        None
    }
}

fn vcard_rows(parsed: vcard::Parsed) -> Vec<Row> {
    let mut problems: BTreeMap<usize, ProblemCode> = BTreeMap::new();
    for error in &parsed.errors {
        problems
            .entry(error.card)
            .or_insert_with(|| problem_of(error.problem));
    }
    let mut rows: Vec<Row> = parsed
        .candidates
        .into_iter()
        .map(|candidate| {
            let problem = problems.remove(&candidate.card);
            Row {
                line: to_u32(candidate.card),
                candidate: Some(candidate),
                problem,
            }
        })
        .collect();
    rows.extend(problems.into_iter().map(|(card, problem)| Row {
        line: to_u32(card),
        candidate: None,
        problem: Some(problem),
    }));
    rows.sort_by_key(|row| row.line);
    rows
}

fn problem_of(problem: CardProblem) -> ProblemCode {
    match problem {
        CardProblem::MissingEnd => ProblemCode::MissingEnd,
        CardProblem::NoName => ProblemCode::NoName,
        CardProblem::Invalid => ProblemCode::Invalid,
        CardProblem::InvalidValue => ProblemCode::InvalidValue,
        CardProblem::BadPhoto => ProblemCode::BadPhoto,
        CardProblem::PhotoTooLarge => ProblemCode::PhotoTooLarge,
    }
}

/// The header names, trimmed and lowercased, so presets match whatever the export's casing.
fn normalized(header: &[String]) -> Vec<String> {
    header
        .iter()
        .map(|name| name.trim().to_lowercase())
        .collect()
}

fn position(names: &[String], wanted: &str) -> Option<usize> {
    names.iter().position(|name| name == wanted)
}

fn first_of(names: &[String], wanted: &[&str]) -> Option<usize> {
    wanted.iter().find_map(|name| position(names, name))
}

/// One email or phone column, with its label column when the export has one.
#[derive(Debug, Clone)]
struct Slot {
    value: usize,
    label: Option<usize>,
    fixed_label: &'static str,
}

/// The columns of one postal address. `fixed_label` names it when the row has no label column.
#[derive(Debug, Default)]
struct AddressCols {
    label: Option<usize>,
    fixed_label: &'static str,
    formatted: Option<usize>,
    street: Option<usize>,
    city: Option<usize>,
    region: Option<usize>,
    postal: Option<usize>,
    country: Option<usize>,
}

#[derive(Debug, Default)]
struct Columns {
    given: Option<usize>,
    family: Option<usize>,
    full: Option<usize>,
    org: Option<usize>,
    department: Option<usize>,
    title: Option<usize>,
    notes: Option<usize>,
    nickname: Option<usize>,
    birthday: Option<usize>,
    groups: Option<usize>,
    emails: Vec<Slot>,
    phones: Vec<Slot>,
    addresses: Vec<AddressCols>,
    websites: Vec<Slot>,
    relations: Vec<Slot>,
}

impl Columns {
    fn for_format(format: ImportFormat, names: &[String]) -> Self {
        match format {
            ImportFormat::Google => Self {
                given: first_of(names, &["first name", "given name"]),
                family: first_of(names, &["last name", "family name"]),
                full: position(names, "name"),
                org: first_of(names, &["organization name", "organization 1 - name"]),
                department: first_of(
                    names,
                    &["organization department", "organization 1 - department"],
                ),
                title: first_of(names, &["organization title", "organization 1 - title"]),
                notes: position(names, "notes"),
                nickname: position(names, "nickname"),
                birthday: position(names, "birthday"),
                groups: position(names, "labels"),
                emails: numbered(names, "e-mail "),
                phones: numbered(names, "phone "),
                addresses: numbered_addresses(names),
                websites: numbered(names, "website "),
                relations: numbered(names, "relation "),
            },
            _ => Self {
                given: position(names, "first name"),
                family: position(names, "last name"),
                full: position(names, "full name"),
                org: position(names, "company"),
                department: position(names, "department"),
                title: position(names, "job title"),
                notes: position(names, "notes"),
                nickname: None,
                birthday: position(names, "birthday"),
                groups: position(names, "categories"),
                emails: fixed_slots(
                    names,
                    &[
                        ("e-mail address", "other"),
                        ("e-mail 2 address", "other"),
                        ("e-mail 3 address", "other"),
                    ],
                ),
                phones: fixed_slots(
                    names,
                    &[
                        ("mobile phone", "mobile"),
                        ("business phone", "work"),
                        ("business phone 2", "work"),
                        ("home phone", "home"),
                        ("home phone 2", "home"),
                        ("other phone", "other"),
                    ],
                ),
                addresses: vec![
                    AddressCols {
                        fixed_label: "work",
                        street: position(names, "business street"),
                        city: position(names, "business city"),
                        region: position(names, "business state"),
                        postal: position(names, "business postal code"),
                        country: first_of(names, &["business country/region", "business country"]),
                        ..AddressCols::default()
                    },
                    AddressCols {
                        fixed_label: "home",
                        street: position(names, "home street"),
                        city: position(names, "home city"),
                        region: position(names, "home state"),
                        postal: position(names, "home postal code"),
                        country: first_of(names, &["home country/region", "home country"]),
                        ..AddressCols::default()
                    },
                ],
                websites: fixed_slots(names, &[("web page", "other")]),
                relations: Vec::new(),
            },
        }
    }
}

/// Google's numbered columns: `<prefix><n> - value`, labelled by `<prefix><n> - label` (or `- type`).
fn numbered(names: &[String], prefix: &str) -> Vec<Slot> {
    let mut slots = Vec::new();
    for (value, name) in names.iter().enumerate() {
        let Some(number) = name
            .strip_prefix(prefix)
            .and_then(|rest| rest.strip_suffix(" - value"))
        else {
            continue;
        };
        if number.is_empty() || !number.bytes().all(|b| b.is_ascii_digit()) {
            continue;
        }
        let label = position(names, &format!("{prefix}{number} - label"))
            .or_else(|| position(names, &format!("{prefix}{number} - type")));
        slots.push(Slot {
            value,
            label,
            fixed_label: "other",
        });
    }
    slots
}

/// Outlook's fixed columns, each with the label it means.
fn fixed_slots(names: &[String], columns: &[(&str, &'static str)]) -> Vec<Slot> {
    columns
        .iter()
        .filter_map(|&(name, label)| {
            position(names, name).map(|value| Slot {
                value,
                label: None,
                fixed_label: label,
            })
        })
        .collect()
}

fn csv_row(format: ImportFormat, columns: &Columns, record: &Record) -> Row {
    let line = record.line;
    let given = text(record, columns.given);
    let family = text(record, columns.family);
    let full = text(record, columns.full);
    let display = if full.is_empty() {
        [given.as_str(), family.as_str()]
            .into_iter()
            .filter(|part| !part.is_empty())
            .collect::<Vec<_>>()
            .join(" ")
    } else {
        full
    };

    let mut invalid_email = false;
    let mut emails: Vec<LabeledValue> = Vec::new();
    'slots: for slot in &columns.emails {
        for address in split_values(record.cell(Some(slot.value))) {
            // Past the list cap the row fails validation anyway: stop here, so the dedupe below never runs over a huge cell.
            if emails.len() > LIST_MAX {
                break 'slots;
            }
            if !model::valid_email(&address) {
                invalid_email = true;
                continue;
            }
            if emails
                .iter()
                .any(|e| e.value.eq_ignore_ascii_case(&address))
            {
                continue;
            }
            emails.push(LabeledValue {
                label: slot_label(record, slot),
                value: address,
            });
        }
    }
    if display.is_empty() && emails.is_empty() {
        return Row {
            line,
            candidate: None,
            problem: Some(ProblemCode::NoName),
        };
    }

    let mut phones: Vec<LabeledValue> = Vec::new();
    for slot in &columns.phones {
        for number in split_values(record.cell(Some(slot.value))) {
            phones.push(LabeledValue {
                label: slot_label(record, slot),
                value: number,
            });
        }
    }

    let (categories, starred) = group_names(format, &text(record, columns.groups));
    let mut invalid_value = invalid_email;
    let websites = websites_of(record, &columns.websites, &mut invalid_value);
    let addresses = columns
        .addresses
        .iter()
        .filter_map(|cols| address_of(record, cols))
        .take(LIST_MAX)
        .collect();
    let related = related_of(record, &columns.relations);
    let (birthday, birthday_unreadable) = birthday_of(format, &text(record, columns.birthday));
    let contact = Contact {
        id: model::new_id(),
        uid: model::new_id(),
        display_name: display,
        given: opt(given),
        family: opt(family),
        emails,
        phones,
        org: opt(text(record, columns.org)),
        title: opt(text(record, columns.title)),
        notes: opt(text(record, columns.notes)),
        has_photo: false,
        groups: Vec::new(),
        source: ContactSource::Imported {
            format: source_name(format).into(),
        },
        etag: None,
        read_only: false,
        favorite: starred,
        nickname: opt(text(record, columns.nickname)),
        birthday,
        anniversary: None,
        department: opt(text(record, columns.department)),
        addresses,
        websites,
        handles: Vec::new(),
        related,
        updated: Utc::now(),
    };
    let problem = if invalid_value {
        Some(ProblemCode::InvalidValue)
    } else if birthday_unreadable {
        Some(ProblemCode::BadBirthday)
    } else {
        None
    };
    match model::validate(contact) {
        Ok(contact) => Row {
            line,
            candidate: Some(Candidate {
                contact,
                photo: None,
                categories,
                card: usize::try_from(line).unwrap_or(usize::MAX),
            }),
            problem,
        },
        Err(_) => Row {
            line,
            candidate: None,
            problem: Some(ProblemCode::Invalid),
        },
    }
}

/// The columns of Google's numbered `Address N - …` headers, in header order.
fn numbered_addresses(names: &[String]) -> Vec<AddressCols> {
    numbers(names, "address ")
        .into_iter()
        .map(|number| {
            let column = |part: &str| position(names, &format!("address {number} - {part}"));
            AddressCols {
                label: column("label").or_else(|| column("type")),
                fixed_label: "other",
                formatted: column("formatted"),
                street: column("street"),
                city: column("city"),
                region: column("region"),
                postal: column("postal code"),
                country: column("country"),
            }
        })
        .collect()
}

/// The distinct numbers `N` of the headers `<prefix>N - …`, in header order.
fn numbers(names: &[String], prefix: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for name in names {
        let Some(rest) = name.strip_prefix(prefix) else {
            continue;
        };
        let Some((number, _)) = rest.split_once(" - ") else {
            continue;
        };
        let digits = !number.is_empty() && number.bytes().all(|b| b.is_ascii_digit());
        if digits && !out.iter().any(|known| known == number) {
            out.push(number.to_string());
        }
    }
    out
}

/// The postal address of one row, or `None` when none of its parts is filled in. A row with no
/// parts takes its formatted address as the street.
fn address_of(record: &Record, cols: &AddressCols) -> Option<PostalAddress> {
    let slot = Slot {
        value: 0,
        label: cols.label,
        fixed_label: cols.fixed_label,
    };
    let mut address = PostalAddress {
        label: slot_label(record, &slot),
        street: part(record, cols.street, NAME_CHARS),
        city: part(record, cols.city, NAME_CHARS),
        region: part(record, cols.region, NAME_CHARS),
        postal_code: part(record, cols.postal, LABEL_CHARS),
        country: part(record, cols.country, NAME_CHARS),
    };
    if !has_part(&address) {
        address.street = part(record, cols.formatted, NAME_CHARS);
    }
    let usable = has_part(&address);
    usable.then_some(address)
}

fn has_part(address: &PostalAddress) -> bool {
    [
        &address.street,
        &address.city,
        &address.region,
        &address.postal_code,
        &address.country,
    ]
    .into_iter()
    .any(Option::is_some)
}

/// One cell as a single line of at most `max` characters: line breaks become ", " and control
/// characters are dropped.
fn one_line(raw: &str, max: usize) -> String {
    raw.split(['\r', '\n'])
        .map(|line| {
            line.chars()
                .filter(|c| !c.is_control())
                .collect::<String>()
                .trim()
                .to_string()
        })
        .filter(|line| !line.is_empty())
        .collect::<Vec<_>>()
        .join(", ")
        .chars()
        .take(max)
        .collect()
}

fn part(record: &Record, column: Option<usize>, max: usize) -> Option<String> {
    let value = one_line(record.cell(column), max);
    (!value.is_empty()).then_some(value)
}

/// The web addresses of a row. One that is not http or https, or is too long, is left out and marks the row.
fn websites_of(record: &Record, slots: &[Slot], invalid: &mut bool) -> Vec<LabeledValue> {
    let mut out: Vec<LabeledValue> = Vec::new();
    'slots: for slot in slots {
        for value in split_values(record.cell(Some(slot.value))) {
            if out.len() > LIST_MAX {
                break 'slots;
            }
            if !model::is_web_address(&value) || value.chars().count() > WEB_CHARS {
                *invalid = true;
                continue;
            }
            if out.iter().any(|known| known.value == value) {
                continue;
            }
            out.push(LabeledValue {
                label: slot_label(record, slot),
                value,
            });
        }
    }
    out.truncate(LIST_MAX);
    out
}

/// The related people of a row: a relation label and a name, cut to 200 characters.
fn related_of(record: &Record, slots: &[Slot]) -> Vec<RelatedPerson> {
    let mut out: Vec<RelatedPerson> = Vec::new();
    for slot in slots {
        for name in split_values(record.cell(Some(slot.value))) {
            out.push(RelatedPerson {
                label: slot_label(record, slot),
                name: one_line(&name, NAME_CHARS),
            });
        }
    }
    out.truncate(LIST_MAX);
    out
}

/// The birthday of a row as `YYYY-MM-DD` or `--MM-DD`, and whether a non-empty value could not be
/// read. Outlook's English exports write `M/D/YYYY` (month first); any other form is unreadable.
fn birthday_of(format: ImportFormat, raw: &str) -> (Option<String>, bool) {
    if raw.is_empty() {
        return (None, false);
    }
    let read = match format {
        ImportFormat::Outlook => us_date(raw),
        _ => model::is_date(raw).then(|| raw.to_string()),
    };
    let unreadable = read.is_none();
    (read, unreadable)
}

/// `M/D/YYYY` as `YYYY-MM-DD`, when it is a real calendar date in that order.
fn us_date(raw: &str) -> Option<String> {
    let parts: Vec<&str> = raw.split('/').collect();
    let (month, day, year) = match parts.as_slice() {
        [month, day, year] => (*month, *day, *year),
        _ => return None,
    };
    let digits = |p: &str| !p.is_empty() && p.bytes().all(|b| b.is_ascii_digit());
    if year.len() != 4 || ![month, day, year].into_iter().all(digits) {
        return None;
    }
    let iso = format!("{year}-{month:0>2}-{day:0>2}");
    model::is_date(&iso).then_some(iso)
}

fn text(record: &Record, column: Option<usize>) -> String {
    record.cell(column).trim().to_string()
}

fn opt(value: String) -> Option<String> {
    (!value.is_empty()).then_some(value)
}

/// Google puts several values in one cell separated by " ::: ".
fn split_values(raw: &str) -> Vec<String> {
    raw.split(" ::: ")
        .map(str::trim)
        .filter(|part| !part.is_empty())
        .map(str::to_string)
        .collect()
}

fn slot_label(record: &Record, slot: &Slot) -> String {
    let custom = slot
        .label
        .map(|column| record.cell(Some(column)).trim())
        .unwrap_or_default()
        .trim_start_matches("* ")
        .trim();
    if custom.is_empty() {
        return slot.fixed_label.to_string();
    }
    let label: String = custom
        .to_lowercase()
        .chars()
        .filter(|c| !c.is_control())
        .take(LABEL_CHARS)
        .collect();
    if label.is_empty() {
        slot.fixed_label.to_string()
    } else {
        label
    }
}

/// The group names of a row, and whether it is starred. Google's own system
/// labels ("* myContacts") are not groups; "* starred" makes a favourite.
fn group_names(format: ImportFormat, raw: &str) -> (Vec<String>, bool) {
    match format {
        ImportFormat::Google => {
            let mut starred = false;
            let mut names = Vec::new();
            for label in split_values(raw) {
                if label.eq_ignore_ascii_case("* starred") {
                    starred = true;
                } else if !label.starts_with("* ") {
                    names.push(label);
                }
            }
            (names, starred)
        }
        ImportFormat::Outlook => (
            raw.split(';')
                .map(str::trim)
                .filter(|part| !part.is_empty())
                .map(str::to_string)
                .collect(),
            false,
        ),
        ImportFormat::Vcard => (Vec::new(), false),
    }
}

fn source_name(format: ImportFormat) -> &'static str {
    match format {
        ImportFormat::Vcard => "vcard",
        ImportFormat::Google => "google-csv",
        ImportFormat::Outlook => "outlook-csv",
    }
}

fn to_u32(value: usize) -> u32 {
    u32::try_from(value).unwrap_or(u32::MAX)
}

/// Lowercased email, the key of the email index.
fn email_key(value: &str) -> String {
    value.trim().to_lowercase()
}

/// The name with its spaces collapsed and lowercased: "Ana  Lopez" and "ana lopez" are one key.
fn name_key(name: &str) -> String {
    name.split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_lowercase()
}

/// Finds the contact a row matches. A row with an email matches by any of its
/// emails; a row without one matches by its normalised name.
#[derive(Default)]
struct MatchIndex {
    by_email: HashMap<String, usize>,
    by_name: HashMap<String, usize>,
    uids: HashSet<String>,
}

impl MatchIndex {
    fn new(contacts: &[Contact]) -> Self {
        let mut index = Self::default();
        for (position, contact) in contacts.iter().enumerate() {
            index.add(contact, position);
        }
        index
    }

    /// Records a contact at `position`. The first contact with a key keeps it.
    fn add(&mut self, contact: &Contact, position: usize) {
        for email in &contact.emails {
            self.by_email
                .entry(email_key(&email.value))
                .or_insert(position);
        }
        let name = name_key(&contact.display_name);
        if !name.is_empty() {
            self.by_name.entry(name).or_insert(position);
        }
        self.uids.insert(contact.uid.clone());
    }

    fn find(&self, contact: &Contact) -> Option<usize> {
        if contact.emails.is_empty() {
            let name = name_key(&contact.display_name);
            if name.is_empty() {
                return None;
            }
            return self.by_name.get(&name).copied();
        }
        contact
            .emails
            .iter()
            .find_map(|email| self.by_email.get(&email_key(&email.value)).copied())
    }
}

/// Refuses row choices that cannot apply: an index past the file, the same row chosen twice, or a row
/// that is not a duplicate in this run (it is imported as new, so a choice for it would do nothing).
/// Called on the result of [`apply`], so the caller drops the book copy when this fails.
pub fn check_overrides(
    rows: &[Row],
    applied: &Applied,
    overrides: &[RowDecision],
) -> AppResult<()> {
    let mut seen = HashSet::new();
    for decision in overrides {
        let index = decision.index as usize;
        let duplicate = matches!(
            applied.outcomes.get(index),
            Some(Some(Outcome::Merged(_) | Outcome::Skipped(_)))
        );
        if index >= rows.len() || !duplicate || !seen.insert(index) {
            return Err(AppError::rejected(
                invalid::IMPORT_OVERRIDE,
                "a row choice does not match a duplicate in this import",
            ));
        }
    }
    Ok(())
}

/// Writes the rows into `book`. Each row matches an existing contact (or a
/// contact written earlier in this run) or is a new contact. `action_for` gives
/// the choice for a row that matches. An error leaves the caller to discard `book`.
pub fn apply(
    book: &mut BookFile,
    rows: &[Row],
    action_for: impl Fn(usize) -> DuplicateAction,
) -> AppResult<Applied> {
    let mut index = MatchIndex::new(&book.contacts);
    let mut applied = Applied {
        outcomes: vec![None; rows.len()],
        ..Applied::default()
    };
    for (position, row) in rows.iter().enumerate() {
        let Some(candidate) = &row.candidate else {
            continue;
        };
        let outcome = match (index.find(&candidate.contact), action_for(position)) {
            (Some(existing), DuplicateAction::Skip) => {
                applied.skipped += 1;
                Outcome::Skipped(book.contacts[existing].display_name.clone())
            }
            (Some(existing), DuplicateAction::Merge) => {
                merge_into(book, &mut index, existing, candidate, &mut applied)?;
                Outcome::Merged(book.contacts[existing].display_name.clone())
            }
            _ => {
                insert(book, &mut index, candidate, &mut applied)?;
                Outcome::Imported
            }
        };
        applied.outcomes[position] = Some(outcome);
    }
    Ok(applied)
}

fn insert(
    book: &mut BookFile,
    index: &mut MatchIndex,
    candidate: &Candidate,
    applied: &mut Applied,
) -> AppResult<()> {
    if book.contacts.len() >= MAX_CONTACTS {
        return Err(AppError::TooLarge(
            "the address book would have more than 10,000 contacts".into(),
        ));
    }
    let mut contact = candidate.contact.clone();
    contact.id = model::new_id();
    // A uid already in the book (the same card imported twice) gets a fresh one.
    if contact.uid.is_empty() || index.uids.contains(&contact.uid) {
        contact.uid = model::new_id();
    }
    contact.groups = attach_groups(book, &contact.id, &[], &candidate.categories)?;
    contact.has_photo = candidate.photo.is_some();
    if let Some(uri) = &candidate.photo {
        applied.photos.push((contact.id.clone(), uri.clone()));
    }
    contact.updated = Utc::now();
    index.add(&contact, book.contacts.len());
    book.contacts.push(contact);
    applied.imported += 1;
    Ok(())
}

fn merge_into(
    book: &mut BookFile,
    index: &mut MatchIndex,
    existing: usize,
    candidate: &Candidate,
    applied: &mut Applied,
) -> AppResult<()> {
    let mut contact = book.contacts[existing].clone();
    merge_fields(&mut contact, &candidate.contact);
    let added = attach_groups(book, &contact.id, &contact.groups, &candidate.categories)?;
    contact.groups.extend(added);
    if let (false, Some(uri)) = (contact.has_photo, &candidate.photo) {
        contact.has_photo = true;
        applied.photos.push((contact.id.clone(), uri.clone()));
    }
    contact.updated = Utc::now();
    let contact = model::validate(contact)?;
    index.add(&contact, existing);
    book.contacts[existing] = contact;
    applied.merged += 1;
    Ok(())
}

/// Adds what `existing` lacks from `incoming`. Values the contact has are kept.
fn merge_fields(existing: &mut Contact, incoming: &Contact) {
    fill(&mut existing.given, &incoming.given);
    fill(&mut existing.family, &incoming.family);
    fill(&mut existing.org, &incoming.org);
    fill(&mut existing.title, &incoming.title);
    fill(&mut existing.nickname, &incoming.nickname);
    fill(&mut existing.department, &incoming.department);
    fill(&mut existing.birthday, &incoming.birthday);
    fill(&mut existing.anniversary, &incoming.anniversary);
    merge_notes(existing, incoming.notes.as_deref());
    add_missing(&mut existing.emails, &incoming.emails, |a, b| {
        a.value.eq_ignore_ascii_case(&b.value)
    });
    add_missing(&mut existing.phones, &incoming.phones, |a, b| {
        a.value == b.value
    });
    add_missing(&mut existing.addresses, &incoming.addresses, |a, b| a == b);
    add_missing(&mut existing.websites, &incoming.websites, |a, b| {
        a.value.eq_ignore_ascii_case(&b.value)
    });
    add_missing(&mut existing.handles, &incoming.handles, |a, b| {
        a.value == b.value
    });
    add_missing(&mut existing.related, &incoming.related, |a, b| a == b);
    existing.favorite |= incoming.favorite;
}

fn fill(slot: &mut Option<String>, value: &Option<String>) {
    let empty = slot.as_deref().is_none_or(str::is_empty);
    if let (true, Some(value)) = (empty, value) {
        *slot = Some(value.clone());
    }
}

/// Appends the incoming notes after a blank line, unless they are already there
/// or the joined text would be too long.
fn merge_notes(existing: &mut Contact, incoming: Option<&str>) {
    let Some(extra) = incoming else {
        return;
    };
    let next = match existing.notes.as_deref() {
        None => Some(extra.to_string()),
        Some(current) if current.contains(extra) => None,
        Some(current) => {
            let joined = format!("{current}\n\n{extra}");
            (joined.chars().count() <= NOTES_CHARS).then_some(joined)
        }
    };
    if next.is_some() {
        existing.notes = next;
    }
}

fn add_missing<T: Clone>(list: &mut Vec<T>, extra: &[T], same: impl Fn(&T, &T) -> bool) {
    for item in extra {
        if list.len() >= LIST_MAX {
            break;
        }
        if !list.iter().any(|known| same(known, item)) {
            list.push(item.clone());
        }
    }
}

/// Puts a contact into the groups named by `names`, creating a group when no
/// group has that name. Returns the ids of the groups it was newly added to.
fn attach_groups(
    book: &mut BookFile,
    contact_id: &str,
    current: &[String],
    names: &[String],
) -> AppResult<Vec<String>> {
    let mut added: Vec<String> = Vec::new();
    for raw in names {
        let Some(name) = group_name(raw) else {
            continue;
        };
        if current.len() + added.len() >= MAX_GROUPS_PER_CONTACT {
            break;
        }
        let position = match book
            .groups
            .iter()
            .position(|group| name_key(&group.name) == name_key(&name))
        {
            Some(position) => position,
            None => {
                if book.groups.len() >= MAX_GROUPS {
                    return Err(AppError::TooLarge("there are too many groups".into()));
                }
                book.groups.push(Group {
                    id: model::new_id(),
                    name,
                    members: Vec::new(),
                });
                book.groups.len() - 1
            }
        };
        let group = &mut book.groups[position];
        if current.contains(&group.id) || added.contains(&group.id) {
            continue;
        }
        if group.members.len() >= GROUP_MEMBERS {
            return Err(AppError::TooLarge("a group is full".into()));
        }
        if !group.members.iter().any(|m| m == contact_id) {
            group.members.push(contact_id.to_string());
        }
        added.push(group.id.clone());
    }
    Ok(added)
}

/// A group name: no control characters, single spaces, at most 80 characters, never empty.
/// The model refuses control characters in a name, so a stray one must not fail the whole commit.
fn group_name(raw: &str) -> Option<String> {
    let name: String = raw
        .chars()
        .filter(|c| !c.is_control())
        .collect::<String>()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .chars()
        .take(GROUP_NAME_CHARS)
        .collect();
    (!name.is_empty()).then_some(name)
}

/// The preview of rows whose outcomes [`apply`] produced.
pub fn preview(
    import_id: String,
    format: ImportFormat,
    rows: &[Row],
    applied: &Applied,
) -> ImportPreview {
    let mut out = ImportPreview {
        import_id,
        format,
        total: to_u32(rows.len()),
        new_count: 0,
        duplicate_count: 0,
        problem_count: 0,
        rows: Vec::new(),
        rows_truncated: false,
    };
    for (index, row) in rows.iter().enumerate() {
        if row.problem.is_some() {
            out.problem_count += 1;
        }
        let (status, matches) = match &applied.outcomes[index] {
            Some(Outcome::Imported) => (RowStatus::New, None),
            Some(Outcome::Merged(name) | Outcome::Skipped(name)) => {
                (RowStatus::Duplicate, Some(name.clone()))
            }
            None => (RowStatus::Dropped, None),
        };
        match status {
            RowStatus::New => out.new_count += 1,
            RowStatus::Duplicate => out.duplicate_count += 1,
            RowStatus::Dropped => {}
        }
        if out.rows.len() >= PREVIEW_ROWS {
            out.rows_truncated = true;
            continue;
        }
        let candidate = row.candidate.as_ref().map(|c| &c.contact);
        out.rows.push(PreviewRow {
            index: to_u32(index),
            line: row.line,
            status,
            problem: row.problem,
            name: candidate
                .map(|c| c.display_name.clone())
                .unwrap_or_default(),
            email: candidate
                .and_then(|c| c.emails.first())
                .map(|e| e.value.clone()),
            matches,
        });
    }
    out
}

/// The summary of a commit: what was written, and which rows were not imported.
pub fn summary(rows: &[Row], applied: &Applied, photos_failed: u32) -> ImportSummary {
    let failed: Vec<RowProblem> = rows
        .iter()
        .filter(|row| row.candidate.is_none())
        .filter_map(|row| {
            row.problem.map(|problem| RowProblem {
                line: row.line,
                problem,
            })
        })
        .collect();
    let failed_count = to_u32(failed.len());
    ImportSummary {
        imported: applied.imported,
        merged: applied.merged,
        skipped: applied.skipped,
        failed: failed.into_iter().take(PROBLEM_LIST).collect(),
        failed_count,
        photos_failed,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn contact(name: &str, email: Option<&str>) -> Contact {
        Contact {
            id: model::new_id(),
            uid: model::new_id(),
            display_name: name.into(),
            given: None,
            family: None,
            emails: email
                .map(|value| {
                    vec![LabeledValue {
                        label: "work".into(),
                        value: value.into(),
                    }]
                })
                .unwrap_or_default(),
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

    fn book_with(contacts: Vec<Contact>) -> BookFile {
        BookFile {
            contacts,
            ..BookFile::default()
        }
    }

    const GOOGLE_HEADER: &str = "First Name,Last Name,Name,E-mail 1 - Label,E-mail 1 - Value,Phone 1 - Label,Phone 1 - Value,Organization Name,Organization Title,Labels,Notes";

    fn google(rows: &str) -> String {
        format!("{GOOGLE_HEADER}\n{rows}")
    }

    fn run(book: &mut BookFile, text: &str, action: DuplicateAction) -> (Parsed, Applied) {
        let parsed = parse_text(text).expect("parses");
        let applied = apply(book, &parsed.rows, |_| action).expect("applies");
        (parsed, applied)
    }

    fn code_of(error: &AppError) -> Option<&'static str> {
        match error {
            AppError::Rejected { code, .. } => Some(*code),
            _ => None,
        }
    }

    #[test]
    fn google_values_split_on_the_separator_and_labels_become_groups() {
        let text = google(
            "Ana,Lopez,,Work,ana@x.example ::: ana2@x.example,Mobile,+54 11 1234,ACME,Gerente,\"* myContacts ::: Trabajo ::: * starred\",Nota",
        );
        let parsed = parse_text(&text).expect("parses");
        assert_eq!(parsed.format, ImportFormat::Google);
        let candidate = parsed.rows[0].candidate.as_ref().expect("kept");
        let emails: Vec<&str> = candidate
            .contact
            .emails
            .iter()
            .map(|e| e.value.as_str())
            .collect();
        assert_eq!(emails, vec!["ana@x.example", "ana2@x.example"]);
        assert_eq!(candidate.contact.emails[0].label, "work");
        assert_eq!(candidate.contact.phones[0].label, "mobile");
        assert_eq!(candidate.categories, vec!["Trabajo"]);
        assert!(candidate.contact.favorite, "* starred is the favourite");
        assert_eq!(candidate.contact.display_name, "Ana Lopez");
        assert_eq!(candidate.contact.org.as_deref(), Some("ACME"));
    }

    #[test]
    fn outlook_columns_map_company_job_title_and_categories() {
        let text = "First Name,Last Name,E-mail Address,Mobile Phone,Company,Job Title,Categories\n\
                    Ana,Lopez,ana@x.example,+54 9 11,ACME,Gerente,\"Amigos; Compras\"\n";
        let parsed = parse_text(text).expect("parses");
        assert_eq!(parsed.format, ImportFormat::Outlook);
        let candidate = parsed.rows[0].candidate.as_ref().expect("kept");
        assert_eq!(candidate.contact.phones[0].label, "mobile");
        assert_eq!(candidate.contact.title.as_deref(), Some("Gerente"));
        assert_eq!(candidate.categories, vec!["Amigos", "Compras"]);
    }

    #[test]
    fn a_semicolon_export_is_sniffed_from_its_header() {
        let text = "First Name;Last Name;E-mail Address\nAna;Lopez;ana@x.example\n";
        let parsed = parse_text(text).expect("parses");
        let candidate = parsed.rows[0].candidate.as_ref().expect("kept");
        assert_eq!(candidate.contact.emails[0].value, "ana@x.example");
    }

    #[test]
    fn an_unknown_header_is_refused_as_an_unknown_format() {
        let error = parse_text("Foo,Bar\n1,2\n").expect_err("refused");
        assert_eq!(code_of(&error), Some(invalid::IMPORT_FORMAT));
    }

    #[test]
    fn a_recognised_file_without_rows_is_refused_as_empty() {
        let error = parse_text(&google("")).expect_err("refused");
        assert_eq!(code_of(&error), Some(invalid::IMPORT_EMPTY));
    }

    #[test]
    fn a_row_with_no_name_and_no_email_is_dropped_with_its_line() {
        let text = google(",,,,,,,ACME,,,\nAna,,,,ana@x.example,,,,,,\n");
        let parsed = parse_text(&text).expect("parses");
        assert!(parsed.rows[0].candidate.is_none());
        assert_eq!(parsed.rows[0].problem, Some(ProblemCode::NoName));
        assert_eq!(parsed.rows[0].line, 2);
        assert!(parsed.rows[1].candidate.is_some());
    }

    #[test]
    fn an_invalid_email_is_left_out_and_the_contact_is_kept() {
        let text = google("Ana,Lopez,,,not-an-address,,,,,,\n");
        let parsed = parse_text(&text).expect("parses");
        let candidate = parsed.rows[0].candidate.as_ref().expect("kept");
        assert!(candidate.contact.emails.is_empty());
        assert_eq!(parsed.rows[0].problem, Some(ProblemCode::InvalidValue));
    }

    #[test]
    fn a_vcard_card_without_a_name_is_reported_by_its_card_number() {
        let text = "BEGIN:VCARD\nVERSION:3.0\nFN:Ana\nEND:VCARD\nBEGIN:VCARD\nVERSION:3.0\nORG:ACME\nEND:VCARD\n";
        let parsed = parse_text(text).expect("parses");
        assert_eq!(parsed.format, ImportFormat::Vcard);
        assert_eq!(parsed.rows[0].line, 1);
        assert_eq!(parsed.rows[1].line, 2);
        assert_eq!(parsed.rows[1].problem, Some(ProblemCode::NoName));
    }

    #[test]
    fn merge_fills_blanks_and_never_overwrites() {
        let mut existing = contact("Ana Lopez", Some("ana@x.example"));
        existing.org = Some("ACME".into());
        let mut book = book_with(vec![existing]);
        let text = google("Ana,Lopez,,,ana@x.example,Mobile,+54 2,Other,Gerente,,\n");
        let (_, applied) = run(&mut book, &text, DuplicateAction::Merge);
        assert_eq!(applied.merged, 1);
        assert_eq!(applied.imported, 0);
        let merged = &book.contacts[0];
        assert_eq!(
            merged.org.as_deref(),
            Some("ACME"),
            "an existing value is kept"
        );
        assert_eq!(
            merged.title.as_deref(),
            Some("Gerente"),
            "a missing value is added"
        );
        assert_eq!(merged.phones.len(), 1);
    }

    #[test]
    fn merge_adds_emails_and_groups_without_duplicates() {
        let mut existing = contact("Ana Lopez", Some("ana@x.example"));
        existing.groups = Vec::new();
        let mut book = book_with(vec![existing]);
        let text = google("Ana,Lopez,,,ANA@x.example ::: ana2@x.example,,,,,Trabajo,\n");
        let (_, _) = run(&mut book, &text, DuplicateAction::Merge);
        assert_eq!(book.contacts[0].emails.len(), 2);
        assert_eq!(book.groups.len(), 1);
        assert_eq!(book.groups[0].members, vec![book.contacts[0].id.clone()]);
    }

    #[test]
    fn skip_leaves_the_book_exactly_as_it_was() {
        let mut book = book_with(vec![contact("Ana Lopez", Some("ana@x.example"))]);
        let before = book.clone();
        let text = google("Ana,Lopez,,,ana@x.example,,,,,,\n");
        let (_, applied) = run(&mut book, &text, DuplicateAction::Skip);
        assert_eq!(applied.skipped, 1);
        assert_eq!(book, before);
    }

    #[test]
    fn keep_both_adds_a_contact_with_a_new_uid() {
        let existing = contact("Ana Lopez", Some("ana@x.example"));
        let uid = existing.uid.clone();
        let mut book = book_with(vec![existing]);
        let text = google("Ana,Lopez,,,ana@x.example,,,,,,\n");
        let (_, applied) = run(&mut book, &text, DuplicateAction::KeepBoth);
        assert_eq!(applied.imported, 1);
        assert_eq!(book.contacts.len(), 2);
        assert_ne!(book.contacts[1].uid, uid);
    }

    #[test]
    fn a_row_without_an_email_matches_by_normalised_name() {
        let mut book = book_with(vec![contact("Ana  Lopez", None)]);
        let text = google("ana lopez,,,,,,,,,,\n");
        let (_, applied) = run(&mut book, &text, DuplicateAction::Merge);
        assert_eq!(applied.merged, 1);
        assert_eq!(book.contacts.len(), 1);
    }

    #[test]
    fn the_same_email_twice_in_one_file_merges_into_the_first_row() {
        let mut book = BookFile::default();
        let text = google("Ana,Lopez,,,ana@x.example,,,,,,\nAna,Lopez,,,ana@x.example,,,ACME,,,\n");
        let (_, applied) = run(&mut book, &text, DuplicateAction::Merge);
        assert_eq!(applied.imported, 1);
        assert_eq!(applied.merged, 1);
        assert_eq!(book.contacts.len(), 1);
        assert_eq!(book.contacts[0].org.as_deref(), Some("ACME"));
    }

    #[test]
    fn groups_are_reused_by_name_regardless_of_case() {
        let existing_group = Group {
            id: model::new_id(),
            name: "trabajo".into(),
            members: Vec::new(),
        };
        let mut book = BookFile {
            groups: vec![existing_group],
            ..BookFile::default()
        };
        let text = google("Ana,Lopez,,,ana@x.example,,,,,Trabajo,\n");
        let (_, _) = run(&mut book, &text, DuplicateAction::Merge);
        assert_eq!(book.groups.len(), 1, "no second group for the same name");
        assert_eq!(book.groups[0].members.len(), 1);
    }

    #[test]
    fn an_override_that_is_not_a_duplicate_or_is_out_of_range_is_refused() {
        let mut book = book_with(vec![contact("Ana", Some("ana@x.example"))]);
        let text = google("Ana,Lopez,,,ana@x.example,,,,,,\nBo,Ruiz,,,bo@x.example,,,,,,\n");
        let (parsed, applied) = run(&mut book, &text, DuplicateAction::Merge);
        let new_row = [RowDecision {
            index: 1,
            action: DuplicateAction::Skip,
        }];
        let past_the_file = [RowDecision {
            index: 7,
            action: DuplicateAction::Skip,
        }];
        let twice = [
            RowDecision {
                index: 0,
                action: DuplicateAction::Skip,
            },
            RowDecision {
                index: 0,
                action: DuplicateAction::Merge,
            },
        ];
        for overrides in [&new_row[..], &past_the_file[..], &twice[..]] {
            let error = check_overrides(&parsed.rows, &applied, overrides).unwrap_err();
            assert_eq!(code_of(&error), Some(invalid::IMPORT_OVERRIDE));
        }
        let duplicate = [RowDecision {
            index: 0,
            action: DuplicateAction::Skip,
        }];
        assert!(check_overrides(&parsed.rows, &applied, &duplicate).is_ok());
    }

    #[test]
    fn a_cell_with_many_emails_never_yields_more_than_the_cap() {
        let many = (0..25)
            .map(|i| format!("p{i}@x.example"))
            .collect::<Vec<_>>()
            .join(" ::: ");
        let parsed = parse_text(&google(&format!("Ana,Lopez,,,{many},,,,,,\n"))).expect("parses");
        assert!(parsed.rows.iter().all(|row| {
            row.candidate
                .as_ref()
                .is_none_or(|c| c.contact.emails.len() <= LIST_MAX)
        }));
    }

    #[test]
    fn a_book_at_the_contact_cap_refuses_the_import() {
        let contacts = (0..MAX_CONTACTS)
            .map(|i| contact(&format!("c{i}"), None))
            .collect();
        let mut book = book_with(contacts);
        let parsed = parse_text(&google("Ana,Lopez,,,ana@x.example,,,,,,\n")).expect("parses");
        let result = apply(&mut book, &parsed.rows, |_| DuplicateAction::Merge);
        assert!(matches!(result, Err(AppError::TooLarge(_))));
    }

    #[test]
    fn the_preview_counts_are_the_counts_of_the_default_commit() {
        let book = book_with(vec![contact("Ana Lopez", Some("ana@x.example"))]);
        let text =
            google(",,,,,,,,,,\nAna,Lopez,,,ana@x.example,,,,,,\nBea,Ruiz,,,bea@x.example,,,,,,\n");
        let parsed = parse_text(&text).expect("parses");
        let mut scratch = book.clone();
        let applied =
            apply(&mut scratch, &parsed.rows, |_| DuplicateAction::Merge).expect("applies");
        let view = preview("id".into(), parsed.format, &parsed.rows, &applied);
        assert_eq!(view.total, 3);
        assert_eq!(view.new_count, 1);
        assert_eq!(view.duplicate_count, 1);
        assert_eq!(view.problem_count, 1);
        assert_eq!(view.rows[1].matches.as_deref(), Some("Ana Lopez"));
        // The copy is what the preview measured; the real book is untouched until commit.
        assert_eq!(book.contacts.len(), 1);
    }

    #[test]
    fn the_summary_counts_every_row_that_was_not_imported() {
        let mut book = BookFile::default();
        let text = google(",,,,,,,,,,\nAna,Lopez,,,ana@x.example,,,,,,\n");
        let (parsed, applied) = run(&mut book, &text, DuplicateAction::Merge);
        let done = summary(&parsed.rows, &applied, 0);
        assert_eq!(done.imported, 1);
        assert_eq!(done.failed_count, 1);
        assert_eq!(done.failed[0].problem, ProblemCode::NoName);
    }

    fn csv_with(header: &str, row: &str) -> String {
        format!("{header}\n{row}\n")
    }

    #[test]
    fn google_addresses_map_their_parts_and_a_formatted_only_address_becomes_the_street() {
        let text = csv_with(
            "First Name,E-mail 1 - Value,Address 1 - Type,Address 1 - Street,Address 1 - City,Address 1 - Region,Address 1 - Postal Code,Address 1 - Country,Address 2 - Formatted",
            "Ana,ana@x.example,Home,Av. Corrientes 123,Buenos Aires,CABA,C1043,Argentina,\"Calle 9\nLa Plata\"",
        );
        let parsed = parse_text(&text).expect("parses");
        let contact = &parsed.rows[0].candidate.as_ref().expect("kept").contact;
        assert_eq!(contact.addresses.len(), 2);
        assert_eq!(
            contact.addresses[0],
            PostalAddress {
                label: "home".into(),
                street: Some("Av. Corrientes 123".into()),
                city: Some("Buenos Aires".into()),
                region: Some("CABA".into()),
                postal_code: Some("C1043".into()),
                country: Some("Argentina".into()),
            }
        );
        assert_eq!(contact.addresses[1].label, "other");
        assert_eq!(
            contact.addresses[1].street.as_deref(),
            Some("Calle 9, La Plata")
        );
        assert_eq!(contact.addresses[1].city, None);
    }

    #[test]
    fn google_nickname_birthday_website_and_relation_map_to_their_fields() {
        let text = csv_with(
            "First Name,E-mail 1 - Value,Nickname,Birthday,Website 1 - Label,Website 1 - Value,Relation 1 - Type,Relation 1 - Value",
            "Ana,ana@x.example,Anita,1980-05-14,Blog,https://ana.example,spouse,Juan Pérez",
        );
        let parsed = parse_text(&text).expect("parses");
        let row = &parsed.rows[0];
        let contact = &row.candidate.as_ref().expect("kept").contact;
        assert_eq!(contact.nickname.as_deref(), Some("Anita"));
        assert_eq!(contact.birthday.as_deref(), Some("1980-05-14"));
        assert_eq!(
            contact.websites,
            vec![LabeledValue {
                label: "blog".into(),
                value: "https://ana.example".into(),
            }]
        );
        assert_eq!(
            contact.related,
            vec![RelatedPerson {
                label: "spouse".into(),
                name: "Juan Pérez".into(),
            }]
        );
        assert_eq!(row.problem, None);
    }

    #[test]
    fn a_google_birthday_without_a_year_is_kept_and_another_form_is_a_row_problem() {
        let header = "First Name,E-mail 1 - Value,Birthday";
        let kept = parse_text(&csv_with(header, "Ana,ana@x.example,--05-14")).expect("parses");
        let kept_contact = &kept.rows[0].candidate.as_ref().expect("kept").contact;
        assert_eq!(kept_contact.birthday.as_deref(), Some("--05-14"));

        let wrong = parse_text(&csv_with(header, "Ana,ana@x.example,14/05/1980")).expect("parses");
        let row = &wrong.rows[0];
        assert!(
            row.candidate
                .as_ref()
                .expect("kept")
                .contact
                .birthday
                .is_none()
        );
        assert_eq!(row.problem, Some(ProblemCode::BadBirthday));
    }

    #[test]
    fn a_website_without_http_is_left_out_and_marks_the_row() {
        let text = csv_with(
            "First Name,E-mail 1 - Value,Website 1 - Value",
            "Ana,ana@x.example,www.ana.example",
        );
        let parsed = parse_text(&text).expect("parses");
        let row = &parsed.rows[0];
        let contact = &row.candidate.as_ref().expect("kept").contact;
        assert!(contact.websites.is_empty());
        assert_eq!(row.problem, Some(ProblemCode::InvalidValue));
    }

    #[test]
    fn outlook_business_and_home_addresses_web_page_and_birthday_map() {
        let text = csv_with(
            "First Name,E-mail Address,Business Street,Business City,Business State,Business Postal Code,Business Country/Region,Home Street,Home City,Web Page,Birthday",
            "Ana,ana@x.example,Av. 1,La Plata,BA,1900,Argentina,Calle 2,Quilmes,https://ana.example,3/4/1980",
        );
        let parsed = parse_text(&text).expect("parses");
        let row = &parsed.rows[0];
        let contact = &row.candidate.as_ref().expect("kept").contact;
        assert_eq!(contact.addresses.len(), 2);
        assert_eq!(contact.addresses[0].label, "work");
        assert_eq!(contact.addresses[0].postal_code.as_deref(), Some("1900"));
        assert_eq!(contact.addresses[0].country.as_deref(), Some("Argentina"));
        assert_eq!(contact.addresses[1].label, "home");
        assert_eq!(contact.addresses[1].city.as_deref(), Some("Quilmes"));
        assert_eq!(contact.websites[0].value, "https://ana.example");
        assert_eq!(contact.birthday.as_deref(), Some("1980-03-04"));
        assert_eq!(row.problem, None);
    }

    #[test]
    fn an_outlook_birthday_is_month_first_and_one_that_is_not_a_date_in_that_order_is_a_row_problem()
     {
        let text = "First Name,E-mail Address,Birthday\n\
                    Ana,ana@x.example,12/25/1975\n\
                    Bea,bea@x.example,25/12/1975\n\
                    Cora,cora@x.example,2/30/1980\n";
        let parsed = parse_text(text).expect("parses");
        let birthdays: Vec<Option<String>> = parsed
            .rows
            .iter()
            .map(|row| {
                row.candidate
                    .as_ref()
                    .and_then(|c| c.contact.birthday.clone())
            })
            .collect();
        assert_eq!(birthdays, vec![Some("1975-12-25".into()), None, None]);
        assert_eq!(parsed.rows[0].problem, None);
        assert_eq!(parsed.rows[1].problem, Some(ProblemCode::BadBirthday));
        assert_eq!(parsed.rows[2].problem, Some(ProblemCode::BadBirthday));
    }
}
