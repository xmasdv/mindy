//! vCard 3.0 and 4.0: a lenient reader and a writer for the address book.
//!
//! Both are pure: no I/O and no persistence. [`parse`] returns the cards it
//! could keep as [`Candidate`]s, each already checked by the model, plus one
//! [`CardError`] per card or value it dropped. Caps refuse the whole input
//! with `AppError::TooLarge` before anything is kept. [`write`] emits CRLF
//! lines folded at 75 octets, with the escapes the model's text needs.

use base64::Engine;
use chrono::Utc;

use super::decode;
use super::model::{self, Contact, ContactSource, LabeledValue, PostalAddress, RelatedPerson};
use super::photo;
use crate::error::{AppError, AppResult};

/// Largest input accepted, in bytes.
pub const MAX_INPUT_BYTES: usize = 20 * 1024 * 1024;
/// Largest logical line after unfolding. Sized so a photo at the photo input
/// cap (2 MiB, about 2.8 MB as base64) still fits on one line.
pub const MAX_LINE_BYTES: usize = 3 * 1024 * 1024;
/// Most cards in one input.
pub const MAX_CARDS: usize = 20_000;
/// Most properties in one card.
pub const MAX_PROPERTIES: usize = 500;
/// Most parameters on one property, counted after comma lists are expanded.
pub const MAX_PARAMS: usize = 32;

const MAX_CATEGORIES: usize = 50;
const PHONE_CHARS: usize = 64;
const LABEL_CHARS: usize = 32;
const FOLD_OCTETS: usize = 75;
const PHOTO_PREFIX: &str = "data:image/jpeg;base64,";
/// TYPE values that describe the address rather than its label.
/// Quoted-printable and base64 are 2.1 encodings, not labels.
const IGNORED_TYPES: [&str; 5] = ["pref", "internet", "voice", "quoted-printable", "base64"];

/// The vCard version to write.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Version {
    V30,
    V40,
}

/// A card the reader kept. `photo` is a `data:image/jpeg` URI, already re-encoded.
#[derive(Debug, Clone, PartialEq)]
pub struct Candidate {
    pub contact: Contact,
    pub photo: Option<String>,
    /// CATEGORIES names. The importer maps them to groups.
    pub categories: Vec<String>,
    /// The 1-based position of the card in the input.
    pub card: usize,
}

/// Why a card, or one of its values, was not kept.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CardProblem {
    /// BEGIN without END: the card is dropped.
    MissingEnd,
    /// No name and no valid email: the card is dropped.
    NoName,
    /// The card failed the model's checks: the card is dropped.
    Invalid,
    /// An email or phone that is not usable: that value is dropped.
    InvalidValue,
    /// A PHOTO that is not a supported image: the card is kept without it.
    BadPhoto,
    /// A PHOTO over the photo size cap: the card is kept without it.
    PhotoTooLarge,
}

/// One problem. `card` is the 1-based position of the card in the input.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CardError {
    pub card: usize,
    pub problem: CardProblem,
}

/// The result of [`parse`]. Nothing here is persisted.
#[derive(Debug, Default, PartialEq)]
pub struct Parsed {
    pub candidates: Vec<Candidate>,
    pub errors: Vec<CardError>,
}

/// Reads every card in `text`. Lines are unfolded (CRLF or LF, then a space or
/// tab continues the line). Unknown properties are ignored. A remote PHOTO URL
/// is ignored, never fetched. Exceeding a cap returns `AppError::TooLarge`.
pub fn parse(text: &str) -> AppResult<Parsed> {
    if text.len() > MAX_INPUT_BYTES {
        return Err(too_large("the vCard file is over 20 MB"));
    }
    // Windows exports often start with a byte order mark.
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    let mut parsed = Parsed::default();
    let mut open: Option<Card> = None;
    let mut cards_seen = 0usize;
    for line in unfold(text)? {
        let Some(property) = Property::parse(&line)? else {
            continue;
        };
        if is_marker(&property, "BEGIN") {
            if let Some(card) = open.take() {
                parsed.errors.push(CardError {
                    card: card.index,
                    problem: CardProblem::MissingEnd,
                });
            }
            cards_seen += 1;
            if cards_seen > MAX_CARDS {
                return Err(too_large("the vCard file has more than 20,000 cards"));
            }
            open = Some(Card {
                index: cards_seen,
                ..Card::default()
            });
        } else if is_marker(&property, "END") {
            if let Some(card) = open.take() {
                finish(card, &mut parsed);
            }
        } else if let Some(card) = open.as_mut() {
            card.add(property)?;
        }
    }
    if let Some(card) = open.take() {
        parsed.errors.push(CardError {
            card: card.index,
            problem: CardProblem::MissingEnd,
        });
    }
    Ok(parsed)
}

/// One card to write: the contact, its photo as a `data:image/jpeg` URI, and
/// its category names.
pub struct WriteCard<'a> {
    pub contact: &'a Contact,
    pub photo: Option<&'a str>,
    pub categories: &'a [String],
}

/// The cards in order, as CRLF lines. Text values are escaped; lines are
/// folded at 75 octets without splitting a character.
pub fn write(cards: &[WriteCard<'_>], version: Version) -> String {
    let mut out = String::new();
    for card in cards {
        write_card(&mut out, card, version);
    }
    out
}

/// Parsed state of one card while its properties are read.
#[derive(Default)]
struct Card {
    index: usize,
    properties: usize,
    full_name: Option<String>,
    given: Option<String>,
    family: Option<String>,
    org: Option<String>,
    title: Option<String>,
    notes: Vec<String>,
    uid: Option<String>,
    emails: Vec<LabeledValue>,
    phones: Vec<LabeledValue>,
    categories: Vec<String>,
    photo: Option<Property>,
    invalid_value: bool,
    nickname: Option<String>,
    department: Option<String>,
    birthday: Option<String>,
    anniversary: Option<String>,
    addresses: Vec<PostalAddress>,
    websites: Vec<LabeledValue>,
    handles: Vec<LabeledValue>,
    related: Vec<RelatedPerson>,
    favorite: bool,
}

impl Card {
    fn add(&mut self, property: Property) -> AppResult<()> {
        self.properties += 1;
        if self.properties > MAX_PROPERTIES {
            return Err(too_large("a vCard has more than 500 properties"));
        }
        if property.name == "PHOTO" {
            if self.photo.is_none() && property.is_inline_photo() {
                self.photo = Some(property);
            }
            return Ok(());
        }
        let value = property.value.as_str();
        match property.name.as_str() {
            "FN" => keep(&mut self.full_name, line_value(value)),
            "N" => {
                keep(&mut self.family, component(value, ';', 0));
                keep(&mut self.given, component(value, ';', 1));
            }
            "ORG" => {
                keep(&mut self.org, component(value, ';', 0));
                keep(&mut self.department, component(value, ';', 1));
            }
            "NICKNAME" => keep(&mut self.nickname, line_value(value)),
            "BDAY" => keep(&mut self.birthday, date_of(value)),
            "ANNIVERSARY" => keep(&mut self.anniversary, date_of(value)),
            "ADR" => {
                if let Some(address) = postal_address(&property) {
                    push_capped(&mut self.addresses, address);
                }
            }
            "URL" => {
                let url = value.trim();
                if model::is_web_address(url) {
                    push_capped(
                        &mut self.websites,
                        LabeledValue {
                            label: label(&property),
                            value: url.to_string(),
                        },
                    );
                }
            }
            "IMPP" => {
                if let Some(handle) = handle_of(&property) {
                    push_capped(&mut self.handles, handle);
                }
            }
            "RELATED" => {
                // A URI relation (urn:uuid:…) names no one: only a text name is kept.
                let name =
                    text_value(value).filter(|name| !name.to_ascii_lowercase().starts_with("urn:"));
                if let Some(name) = name {
                    let name: String = name.chars().take(200).collect();
                    push_capped(
                        &mut self.related,
                        RelatedPerson {
                            label: label(&property),
                            name,
                        },
                    );
                }
            }
            "X-MINDY-FAVORITE" => self.favorite = value.trim() == "1",
            "TITLE" => keep(&mut self.title, line_value(value)),
            "NOTE" => self.notes.extend(text_value(value)),
            "UID" => keep(&mut self.uid, text_value(value)),
            "EMAIL" => match text_value(strip_ci(value.trim(), "mailto:")) {
                Some(address) if model::valid_email(&address) => self.emails.push(LabeledValue {
                    label: label(&property),
                    value: address,
                }),
                Some(_) => self.invalid_value = true,
                None => {}
            },
            "TEL" => match text_value(strip_ci(value.trim(), "tel:")) {
                Some(number) if plausible_phone(&number) => self.phones.push(LabeledValue {
                    label: label(&property),
                    value: number,
                }),
                Some(_) => self.invalid_value = true,
                None => {}
            },
            "CATEGORIES" => {
                let room = MAX_CATEGORIES.saturating_sub(self.categories.len());
                self.categories.extend(
                    split_escaped(value, ',')
                        .into_iter()
                        .filter_map(text_value)
                        .take(room),
                );
            }
            _ => {}
        }
        Ok(())
    }
}

/// Keeps the first value of a property that appears more than once.
fn keep(slot: &mut Option<String>, value: Option<String>) {
    if slot.is_none() {
        *slot = value;
    }
}

/// Turns a finished card into a candidate, or records why it was dropped.
fn finish(card: Card, parsed: &mut Parsed) {
    let index = card.index;
    if card.invalid_value {
        parsed.errors.push(CardError {
            card: index,
            problem: CardProblem::InvalidValue,
        });
    }
    let display = card
        .full_name
        .clone()
        .or_else(|| name_from_parts(card.given.as_deref(), card.family.as_deref()))
        .unwrap_or_default();
    if display.is_empty() && card.emails.is_empty() {
        parsed.errors.push(CardError {
            card: index,
            problem: CardProblem::NoName,
        });
        return;
    }
    let photo = match card.photo.as_ref().map(photo_of) {
        None | Some(Ok(None)) => None,
        Some(Ok(Some(uri))) => Some(uri),
        Some(Err(problem)) => {
            parsed.errors.push(CardError {
                card: index,
                problem,
            });
            None
        }
    };
    let contact = Contact {
        id: model::new_id(),
        uid: card.uid.unwrap_or_else(model::new_id),
        display_name: display,
        given: card.given,
        family: card.family,
        emails: card.emails,
        phones: card.phones,
        org: card.org,
        title: card.title,
        notes: (!card.notes.is_empty()).then(|| card.notes.join("\n")),
        has_photo: photo.is_some(),
        groups: Vec::new(),
        source: ContactSource::Imported {
            format: "vcard".into(),
        },
        etag: None,
        read_only: false,
        favorite: card.favorite,
        nickname: card.nickname,
        birthday: card.birthday,
        anniversary: card.anniversary,
        department: card.department,
        addresses: card.addresses,
        websites: card.websites,
        handles: card.handles,
        related: card.related,
        updated: Utc::now(),
    };
    match model::validate(contact) {
        Ok(contact) => parsed.candidates.push(Candidate {
            contact,
            photo,
            categories: card.categories,
            card: index,
        }),
        Err(_) => parsed.errors.push(CardError {
            card: index,
            problem: CardProblem::Invalid,
        }),
    }
}

/// Decodes a PHOTO value: an inline `data:` URI or base64 with `ENCODING=b`.
/// Anything else (a URL, for example) is ignored and never fetched.
fn photo_of(property: &Property) -> Result<Option<String>, CardProblem> {
    let value = property.value.trim();
    let encoded = if let Some(payload) = data_uri_payload(value) {
        payload
    } else if property.is_base64() {
        value
    } else {
        return Ok(None);
    };
    let bytes = decode_base64(encoded).ok_or(CardProblem::BadPhoto)?;
    match photo::prepare_contact_photo(&bytes) {
        Ok(uri) => Ok(Some(uri)),
        Err(AppError::TooLarge(_)) => Err(CardProblem::PhotoTooLarge),
        Err(_) => Err(CardProblem::BadPhoto),
    }
}

/// The base64 payload of a `data:...;base64,` URI, if the value is one.
fn data_uri_payload(value: &str) -> Option<&str> {
    if !value.get(..5)?.eq_ignore_ascii_case("data:") {
        return None;
    }
    let at = value.to_ascii_lowercase().find(";base64,")?;
    value.get(at + 8..)
}

fn decode_base64(encoded: &str) -> Option<Vec<u8>> {
    let compact: String = encoded.chars().filter(|c| !c.is_whitespace()).collect();
    base64::engine::general_purpose::STANDARD
        .decode(compact)
        .ok()
}

/// Joins the given and family names: "Ana Lopez". `None` when both are empty.
fn name_from_parts(given: Option<&str>, family: Option<&str>) -> Option<String> {
    let parts: Vec<&str> = [given, family].into_iter().flatten().collect();
    (!parts.is_empty()).then(|| parts.join(" "))
}

/// Adds to a list, up to the model's cap. Extra entries are skipped, not refused: the card is kept.
fn push_capped<T>(list: &mut Vec<T>, item: T) {
    if list.len() < model::LIST_MAX {
        list.push(item);
    }
}

/// A BDAY or ANNIVERSARY value as `YYYY-MM-DD` or `--MM-DD`. Accepts the basic form (`19900514`,
/// `--0514`) and drops a time part; anything that is not a real day is ignored, not refused.
fn date_of(value: &str) -> Option<String> {
    let text = value
        .trim()
        .split(['T', 't'])
        .next()
        .unwrap_or_default()
        .trim();
    let compact: String = text.chars().filter(|c| *c != '-').collect();
    let digits = compact.chars().all(|c| c.is_ascii_digit());
    let normal = if text.starts_with("--") && compact.len() == 4 && digits {
        format!("--{}-{}", &compact[..2], &compact[2..])
    } else if !text.starts_with("--") && compact.len() == 8 && digits {
        format!("{}-{}-{}", &compact[..4], &compact[4..6], &compact[6..])
    } else {
        return None;
    };
    model::is_date(&normal).then_some(normal)
}

/// An ADR value: PO box; extended address; street; locality; region; postal code; country.
/// The address is kept when one of the parts it names is not empty.
fn postal_address(property: &Property) -> Option<PostalAddress> {
    let value = property.value.as_str();
    let address = PostalAddress {
        label: label(property),
        street: component(value, ';', 2),
        city: component(value, ';', 3),
        region: component(value, ';', 4),
        postal_code: component(value, ';', 5),
        country: component(value, ';', 6),
    };
    let empty = address.street.is_none()
        && address.city.is_none()
        && address.region.is_none()
        && address.postal_code.is_none()
        && address.country.is_none();
    (!empty).then_some(address)
}

/// An IMPP value (`teams:name`, `xmpp:name@host`, or a bare name). The scheme is dropped; the
/// service is the X-SERVICE-TYPE parameter, `other` when there is none.
fn handle_of(property: &Property) -> Option<LabeledValue> {
    let raw = text_value(property.value.trim())?;
    let value = match raw.split_once(':') {
        Some((scheme, rest))
            if !scheme.is_empty()
                && scheme
                    .chars()
                    .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '+')
                && !rest.is_empty() =>
        {
            rest.to_string()
        }
        _ => raw.to_string(),
    };
    let service = property
        .params
        .iter()
        .find(|(key, _)| key.as_str() == "X-SERVICE-TYPE")
        .map(|(_, value)| value.trim().to_ascii_lowercase())
        .filter(|value| !value.is_empty())
        .map(|value| {
            value
                .chars()
                .filter(|c| !c.is_control())
                .take(LABEL_CHARS)
                .collect::<String>()
        })
        .filter(|value| !value.is_empty())
        .unwrap_or_else(|| "other".to_string());
    Some(LabeledValue {
        label: service,
        value,
    })
}

/// The TYPE used as a label: the first one that is not an address flag.
fn label(property: &Property) -> String {
    property
        .params
        .iter()
        .filter(|(key, _)| key.as_str() == "TYPE")
        .map(|(_, value)| value.trim().to_ascii_lowercase())
        .find(|value| !value.is_empty() && !IGNORED_TYPES.contains(&value.as_str()))
        .map(|value| {
            value
                .chars()
                .filter(|c| !c.is_control())
                .take(LABEL_CHARS)
                .collect::<String>()
        })
        .filter(|value| !value.is_empty())
        .unwrap_or_else(|| "other".to_string())
}

fn plausible_phone(number: &str) -> bool {
    number.chars().count() <= PHONE_CHARS && !number.chars().any(char::is_control)
}

fn is_marker(property: &Property, keyword: &str) -> bool {
    property.name == keyword && property.value.trim().eq_ignore_ascii_case("VCARD")
}

/// One content line: name, parameters and the raw value.
struct Property {
    /// Upper case, without any group prefix.
    name: String,
    /// Upper-case key and one value each. Comma lists are expanded.
    params: Vec<(String, String)>,
    /// Raw, still escaped.
    value: String,
}

impl Property {
    fn parse(line: &str) -> AppResult<Option<Self>> {
        let Some((head, value)) = split_at_value_colon(line) else {
            return Ok(None);
        };
        let mut segments = split_unquoted(head, ';').into_iter();
        let name_part = segments.next().unwrap_or_default();
        let name = name_part
            .rsplit('.')
            .next()
            .unwrap_or_default()
            .trim()
            .to_ascii_uppercase();
        if name.is_empty() {
            return Ok(None);
        }
        let mut params: Vec<(String, String)> = Vec::new();
        for segment in segments {
            if segment.is_empty() {
                continue;
            }
            let (key, values) = match segment.split_once('=') {
                Some((key, values)) => (key.trim().to_ascii_uppercase(), values),
                // A vCard 2.1 bare parameter (`TEL;WORK:`) is a type.
                None => ("TYPE".to_string(), segment),
            };
            for item in split_unquoted(values, ',') {
                if params.len() == MAX_PARAMS {
                    return Err(too_large("a vCard property has too many parameters"));
                }
                params.push((key.clone(), unquote(item).to_string()));
            }
        }
        let value = if is_quoted_printable(&params) {
            decode_quoted_printable(value, charset_of(&params))
        } else {
            value.to_string()
        };
        Ok(Some(Self {
            name,
            params,
            value,
        }))
    }

    /// `ENCODING=B` or `BASE64` (3.0 and 2.1), or a bare 2.1 `BASE64`.
    fn is_base64(&self) -> bool {
        self.params.iter().any(|(key, value)| match key.as_str() {
            "ENCODING" => value.eq_ignore_ascii_case("b") || value.eq_ignore_ascii_case("base64"),
            "TYPE" => value.eq_ignore_ascii_case("base64"),
            _ => false,
        })
    }

    fn is_inline_photo(&self) -> bool {
        self.is_base64() || data_uri_payload(self.value.trim()).is_some()
    }
}

/// Splits `NAME;PARAMS:VALUE` at the first colon outside double quotes.
fn split_at_value_colon(line: &str) -> Option<(&str, &str)> {
    let mut quoted = false;
    for (index, c) in line.char_indices() {
        match c {
            '"' => quoted = !quoted,
            ':' if !quoted => return Some((&line[..index], &line[index + 1..])),
            _ => {}
        }
    }
    None
}

/// Joins physical lines into logical ones, capping each logical line. A
/// space or tab continues a line. A quoted-printable line (2.1) that ends in
/// `=` is a soft break: the next physical line continues it with no fold
/// space, so it is taken as it is.
fn unfold(text: &str) -> AppResult<Vec<String>> {
    let mut lines: Vec<String> = Vec::new();
    let mut quoted = false;
    let mut soft_break = false;
    for raw in text.split('\n') {
        let raw = raw.strip_suffix('\r').unwrap_or(raw);
        let folded = if soft_break {
            Some(raw)
        } else {
            raw.strip_prefix(' ').or_else(|| raw.strip_prefix('\t'))
        };
        match folded {
            Some(rest) if !lines.is_empty() => {
                let last = lines.len() - 1;
                append_capped(&mut lines[last], rest)?;
                soft_break = quoted && rest.ends_with('=') && take_soft_break(&mut lines[last]);
            }
            _ if raw.is_empty() => {}
            _ => {
                let mut line = String::new();
                append_capped(&mut line, raw)?;
                quoted = is_quoted_printable_line(raw);
                soft_break = quoted && take_soft_break(&mut line);
                lines.push(line);
            }
        }
    }
    Ok(lines)
}

/// Removes the `=` that ends a quoted-printable physical line. True when it did.
fn take_soft_break(line: &mut String) -> bool {
    if line.ends_with('=') {
        line.pop();
        true
    } else {
        false
    }
}

fn is_quoted_printable_line(line: &str) -> bool {
    split_at_value_colon(line)
        .is_some_and(|(head, _)| head.to_ascii_uppercase().contains("QUOTED-PRINTABLE"))
}

fn is_quoted_printable(params: &[(String, String)]) -> bool {
    params.iter().any(|(key, value)| match key.as_str() {
        // 2.1 also writes the bare `QUOTED-PRINTABLE`, which is stored as a TYPE.
        "ENCODING" | "TYPE" => value.eq_ignore_ascii_case("QUOTED-PRINTABLE"),
        _ => false,
    })
}

fn charset_of(params: &[(String, String)]) -> Option<&str> {
    params
        .iter()
        .find(|(key, _)| key.as_str() == "CHARSET")
        .map(|(_, value)| value.as_str())
}

/// Decodes a quoted-printable value. Each `=XX` is one byte, and each run of
/// escapes is decoded with `charset` (UTF-8 first, Windows-1252 otherwise).
/// A `=` not followed by two hex digits, and a trailing `=`, stay as they are.
/// The output is never longer than the input: an escape is three bytes and
/// decodes to at most three, and other characters are copied unchanged.
fn decode_quoted_printable(value: &str, charset: Option<&str>) -> String {
    let bytes = value.as_bytes();
    let mut out = String::with_capacity(value.len());
    let mut run: Vec<u8> = Vec::new();
    let mut index = 0;
    while index < bytes.len() {
        if let Some(byte) = escape_at(bytes, index) {
            run.push(byte);
            index += 3;
            continue;
        }
        flush_run(&mut run, charset, &mut out);
        let Some(next) = value.get(index..).and_then(|rest| rest.chars().next()) else {
            break;
        };
        out.push(next);
        index += next.len_utf8();
    }
    flush_run(&mut run, charset, &mut out);
    out
}

/// The byte of an `=XX` escape that starts at `index`.
fn escape_at(bytes: &[u8], index: usize) -> Option<u8> {
    if bytes.get(index) != Some(&b'=') {
        return None;
    }
    let high = hex_digit(*bytes.get(index + 1)?)?;
    let low = hex_digit(*bytes.get(index + 2)?)?;
    Some((high << 4) | low)
}

fn hex_digit(digit: u8) -> Option<u8> {
    match digit {
        b'0'..=b'9' => Some(digit - b'0'),
        b'a'..=b'f' => Some(digit - b'a' + 10),
        b'A'..=b'F' => Some(digit - b'A' + 10),
        _ => None,
    }
}

fn flush_run(run: &mut Vec<u8>, charset: Option<&str>, out: &mut String) {
    if !run.is_empty() {
        out.push_str(&decode::decode_declared(run.as_slice(), charset));
        run.clear();
    }
}

fn append_capped(line: &mut String, part: &str) -> AppResult<()> {
    if line.len() + part.len() > MAX_LINE_BYTES {
        return Err(too_large("a vCard line is over 3 MB"));
    }
    line.push_str(part);
    Ok(())
}

/// Splits at `separator` outside double quotes (parameter values).
fn split_unquoted(text: &str, separator: char) -> Vec<&str> {
    let mut parts = Vec::new();
    let mut quoted = false;
    let mut start = 0;
    for (index, c) in text.char_indices() {
        if c == '"' {
            quoted = !quoted;
        } else if c == separator && !quoted {
            parts.push(&text[start..index]);
            start = index + c.len_utf8();
        }
    }
    parts.push(&text[start..]);
    parts
}

/// Splits at `separator` unless it is escaped with a backslash (text values).
fn split_escaped(text: &str, separator: char) -> Vec<&str> {
    let mut parts = Vec::new();
    let mut escaped = false;
    let mut start = 0;
    for (index, c) in text.char_indices() {
        if escaped {
            escaped = false;
        } else if c == '\\' {
            escaped = true;
        } else if c == separator {
            parts.push(&text[start..index]);
            start = index + c.len_utf8();
        }
    }
    parts.push(&text[start..]);
    parts
}

fn unquote(text: &str) -> &str {
    text.strip_prefix('"')
        .and_then(|inner| inner.strip_suffix('"'))
        .unwrap_or(text)
}

/// Removes a case-insensitive prefix such as `tel:`.
fn strip_ci<'a>(value: &'a str, prefix: &str) -> &'a str {
    match value.get(..prefix.len()) {
        Some(head) if head.eq_ignore_ascii_case(prefix) => &value[prefix.len()..],
        _ => value,
    }
}

/// Unescapes a text value: `\n` and `\N` are newlines; `\,` `\;` `\\` and any
/// other escaped character stand for themselves.
fn unescape(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars();
    while let Some(c) = chars.next() {
        if c != '\\' {
            out.push(c);
            continue;
        }
        match chars.next() {
            Some('n' | 'N') => out.push('\n'),
            Some(other) => out.push(other),
            None => {}
        }
    }
    out
}

/// A unescaped, trimmed text value; `None` when nothing is left.
fn text_value(value: &str) -> Option<String> {
    let unescaped = unescape(value);
    let trimmed = unescaped.trim();
    (!trimmed.is_empty()).then(|| trimmed.to_string())
}

/// The `index`-th component of a structured value (N, ORG).
fn component(value: &str, separator: char, index: usize) -> Option<String> {
    split_escaped(value, separator)
        .get(index)
        .and_then(|part| line_value(part))
}

/// [`text_value`] for a single-line field (FN, N, ORG, TITLE): escaped line
/// breaks and tabs become spaces instead of making the card invalid.
fn line_value(value: &str) -> Option<String> {
    text_value(value).map(|v| {
        v.split(['\n', '\r', '\t'])
            .filter(|part| !part.trim().is_empty())
            .map(str::trim)
            .collect::<Vec<_>>()
            .join(" ")
    })
}

fn too_large(message: &str) -> AppError {
    AppError::TooLarge(message.to_string())
}

fn write_card(out: &mut String, card: &WriteCard<'_>, version: Version) {
    let contact = card.contact;
    push_line(out, "BEGIN:VCARD");
    push_line(
        out,
        match version {
            Version::V30 => "VERSION:3.0",
            Version::V40 => "VERSION:4.0",
        },
    );
    push_line(out, &format!("FN:{}", escape(&contact.display_name)));
    if contact.given.is_some() || contact.family.is_some() {
        let family = escape(contact.family.as_deref().unwrap_or_default());
        let given = escape(contact.given.as_deref().unwrap_or_default());
        push_line(out, &format!("N:{family};{given};;;"));
    } else if version == Version::V30 {
        // vCard 3.0 requires N.
        push_line(out, "N:;;;;");
    }
    if let Some(nickname) = &contact.nickname {
        push_line(out, &format!("NICKNAME:{}", escape(nickname)));
    }
    if contact.org.is_some() || contact.department.is_some() {
        let org = escape(contact.org.as_deref().unwrap_or_default());
        match &contact.department {
            Some(department) => push_line(out, &format!("ORG:{org};{}", escape(department))),
            None => push_line(out, &format!("ORG:{org}")),
        }
    }
    if let Some(title) = &contact.title {
        push_line(out, &format!("TITLE:{}", escape(title)));
    }
    for email in &contact.emails {
        let label = type_param(&email.label);
        push_line(out, &format!("EMAIL;TYPE={label}:{}", escape(&email.value)));
    }
    for phone in &contact.phones {
        let label = type_param(&phone.label);
        push_line(out, &format!("TEL;TYPE={label}:{}", escape(&phone.value)));
    }
    for address in &contact.addresses {
        let part = |value: &Option<String>| escape(value.as_deref().unwrap_or_default());
        let line = format!(
            "ADR;TYPE={}:;;{};{};{};{};{}",
            type_param(&address.label),
            part(&address.street),
            part(&address.city),
            part(&address.region),
            part(&address.postal_code),
            part(&address.country),
        );
        push_line(out, &line);
    }
    if let Some(birthday) = &contact.birthday {
        push_line(out, &format!("BDAY:{birthday}"));
    }
    if let Some(anniversary) = &contact.anniversary {
        push_line(out, &format!("ANNIVERSARY:{anniversary}"));
    }
    for website in &contact.websites {
        // A URI is written as it is: escaping would change its commas and semicolons.
        push_line(
            out,
            &format!("URL;TYPE={}:{}", type_param(&website.label), website.value),
        );
    }
    for handle in &contact.handles {
        push_line(
            out,
            &format!(
                "IMPP;X-SERVICE-TYPE={}:{}",
                type_param(&handle.label),
                escape(&handle.value)
            ),
        );
    }
    for related in &contact.related {
        push_line(
            out,
            &format!(
                "RELATED;TYPE={}:{}",
                type_param(&related.label),
                escape(&related.name)
            ),
        );
    }
    if let Some(notes) = &contact.notes {
        push_line(out, &format!("NOTE:{}", escape(notes)));
    }
    push_line(out, &format!("UID:{}", escape(&contact.uid)));
    if contact.favorite {
        push_line(out, "X-MINDY-FAVORITE:1");
    }
    if !card.categories.is_empty() {
        let names: Vec<String> = card.categories.iter().map(|name| escape(name)).collect();
        push_line(out, &format!("CATEGORIES:{}", names.join(",")));
    }
    if let Some(uri) = card.photo {
        write_photo(out, uri, version);
    }
    push_line(out, "END:VCARD");
}

/// Writes a `data:image/jpeg` URI as PHOTO: an inline data URI in 4.0,
/// `ENCODING=b` base64 in 3.0. Anything else is skipped.
fn write_photo(out: &mut String, uri: &str, version: Version) {
    let Some(payload) = uri.strip_prefix(PHOTO_PREFIX) else {
        return;
    };
    let plain_base64 = payload
        .bytes()
        .all(|b| b.is_ascii_alphanumeric() || b == b'+' || b == b'/' || b == b'=');
    if !plain_base64 {
        return;
    }
    match version {
        Version::V40 => push_line(out, &format!("PHOTO:{uri}")),
        Version::V30 => push_line(out, &format!("PHOTO;ENCODING=b;TYPE=JPEG:{payload}")),
    }
}

/// Escapes a text value: backslash, comma, semicolon and newline. Carriage
/// returns become newlines; other control characters are dropped.
fn escape(text: &str) -> String {
    let text = text.replace("\r\n", "\n").replace('\r', "\n");
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        match c {
            '\\' => out.push_str(r"\\"),
            ',' => out.push_str(r"\,"),
            ';' => out.push_str(r"\;"),
            '\n' => out.push_str(r"\n"),
            c if c.is_control() && c != '\t' => {}
            c => out.push(c),
        }
    }
    out
}

/// A TYPE parameter value: letters, digits and hyphens only.
fn type_param(label: &str) -> String {
    let clean: String = label
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || *c == '-')
        .take(LABEL_CHARS)
        .collect();
    if clean.is_empty() {
        "other".to_string()
    } else {
        clean
    }
}

/// Appends one logical line, folded at 75 octets with CRLF and a leading space.
/// A character is never split.
fn push_line(out: &mut String, line: &str) {
    let mut octets = 0;
    for c in line.chars() {
        let width = c.len_utf8();
        if octets + width > FOLD_OCTETS {
            out.push_str("\r\n ");
            octets = 1;
        }
        out.push(c);
        octets += width;
    }
    out.push_str("\r\n");
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> Contact {
        Contact {
            id: model::new_id(),
            uid: "a1b2c3d4-0000-4000-8000-000000000001".into(),
            display_name: "Ana Lopez".into(),
            given: Some("Ana".into()),
            family: Some("Lopez".into()),
            emails: vec![
                LabeledValue {
                    label: "work".into(),
                    value: "ana@example.com".into(),
                },
                LabeledValue {
                    label: "home".into(),
                    value: "ana.home@example.org".into(),
                },
            ],
            phones: vec![
                LabeledValue {
                    label: "cell".into(),
                    value: "+34 600 111 222".into(),
                },
                LabeledValue {
                    label: "work".into(),
                    value: "+34 91 000 00 00".into(),
                },
            ],
            org: Some("Acme, Inc.".into()),
            title: Some("Head of Sales; EMEA".into()),
            notes: Some("First line\nSecond line, with \\ and ;\nThird".into()),
            has_photo: true,
            groups: Vec::new(),
            source: ContactSource::Local,
            etag: None,
            read_only: false,
            favorite: true,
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

    /// A small JPEG data URI made by the photo module itself.
    fn jpeg_uri() -> String {
        photo::prepare_contact_photo(&png_bytes()).unwrap()
    }

    /// A small PNG made in memory.
    fn png_bytes() -> Vec<u8> {
        let mut png = Vec::new();
        let image = image::RgbaImage::from_pixel(40, 30, image::Rgba([12, 120, 200, 255]));
        image::DynamicImage::ImageRgba8(image)
            .write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png)
            .unwrap();
        png
    }

    fn one(text: &str) -> Candidate {
        let mut parsed = parse(text).unwrap();
        assert!(parsed.errors.is_empty(), "{:?}", parsed.errors);
        assert_eq!(parsed.candidates.len(), 1);
        parsed.candidates.remove(0)
    }

    fn assert_same_fields(got: &Contact, want: &Contact) {
        assert_eq!(got.uid, want.uid);
        assert_eq!(got.display_name, want.display_name);
        assert_eq!(got.given, want.given);
        assert_eq!(got.family, want.family);
        assert_eq!(got.emails, want.emails);
        assert_eq!(got.phones, want.phones);
        assert_eq!(got.org, want.org);
        assert_eq!(got.title, want.title);
        assert_eq!(got.notes, want.notes);
        assert_eq!(got.has_photo, want.has_photo);
        assert_eq!(got.favorite, want.favorite);
    }

    fn round_trip(version: Version) {
        let contact = sample();
        let photo = jpeg_uri();
        let categories = ["Friends".to_string(), "Team, North".to_string()];
        let text = write(
            &[WriteCard {
                contact: &contact,
                photo: Some(&photo),
                categories: &categories,
            }],
            version,
        );
        assert!(text.starts_with("BEGIN:VCARD\r\n"));
        assert!(!text.replace("\r\n", "").contains('\n'), "CRLF only");
        match version {
            Version::V30 => assert!(text.contains("PHOTO;ENCODING=b;TYPE=JPEG:")),
            Version::V40 => assert!(text.contains("PHOTO:data:image/jpeg;base64,")),
        }
        let got = one(&text);
        assert_same_fields(&got.contact, &contact);
        assert_eq!(got.categories, categories);
        assert!(
            got.photo
                .as_deref()
                .is_some_and(|uri| uri.starts_with("data:image/jpeg;base64,"))
        );
    }

    #[test]
    fn favorite_is_written_only_when_starred_and_read_back() {
        let mut contact = sample();
        contact.favorite = false;
        let plain = write(
            &[WriteCard {
                contact: &contact,
                photo: None,
                categories: &[],
            }],
            Version::V40,
        );
        assert!(!plain.contains("X-MINDY-FAVORITE"));
        assert!(!one(&plain).contact.favorite);
        contact.favorite = true;
        let starred = write(
            &[WriteCard {
                contact: &contact,
                photo: None,
                categories: &[],
            }],
            Version::V30,
        );
        assert!(starred.contains("X-MINDY-FAVORITE:1\r\n"));
        assert!(one(&starred).contact.favorite);
    }

    #[test]
    fn round_trip_40_keeps_every_field() {
        round_trip(Version::V40);
    }

    #[test]
    fn round_trip_30_keeps_every_field_with_base64_photo() {
        round_trip(Version::V30);
    }

    #[test]
    fn writer_folds_at_75_octets_without_splitting_characters() {
        let mut contact = sample();
        contact.notes = Some("é😀".repeat(60));
        let text = write(
            &[WriteCard {
                contact: &contact,
                photo: None,
                categories: &[],
            }],
            Version::V40,
        );
        let rows: Vec<&str> = text.split("\r\n").collect();
        let start = rows
            .iter()
            .position(|row| row.starts_with("NOTE:"))
            .unwrap();
        let folded: Vec<&str> = rows[start..]
            .iter()
            .copied()
            .take_while(|row| row.starts_with("NOTE:") || row.starts_with(' '))
            .collect();
        assert!(folded.len() > 1, "the note is folded");
        for row in &folded {
            assert!(row.len() <= 75, "{} octets", row.len());
        }
        let rebuilt: String = std::iter::once(folded[0].to_string())
            .chain(folded[1..].iter().map(|row| row[1..].to_string()))
            .collect();
        assert_eq!(rebuilt, format!("NOTE:{}", "é😀".repeat(60)));
    }

    #[test]
    fn writer_escapes_multi_line_note_with_exact_bytes() {
        let mut contact = sample();
        contact.notes = Some("first line\nsecond, with; semi\\ slash".into());
        let text = write(
            &[WriteCard {
                contact: &contact,
                photo: None,
                categories: &[],
            }],
            Version::V40,
        );
        assert!(text.contains("\r\nNOTE:first line\\nsecond\\, with\\; semi\\\\ slash\r\n"));
    }

    #[test]
    fn parser_decodes_every_text_escape() {
        let text =
            "BEGIN:VCARD\nFN:Ana\nORG:Acme\\, Inc.;Sales\nNOTE:a\\nb\\Nc\\,d\\;e\\\\f\nEND:VCARD\n";
        let got = one(text);
        assert_eq!(got.contact.org.as_deref(), Some("Acme, Inc."));
        assert_eq!(got.contact.notes.as_deref(), Some("a\nb\nc,d;e\\f"));
    }

    #[test]
    fn quoted_parameters_keep_their_separators() {
        let text = "BEGIN:VCARD\r\nFN:Ana\r\nEMAIL;X-NOTE=\"a:b;c\";TYPE=\"work,mail\":ana@example.com\r\nEND:VCARD\r\n";
        let got = one(text);
        assert_eq!(got.contact.emails.len(), 1);
        assert_eq!(got.contact.emails[0].value, "ana@example.com");
        assert_eq!(got.contact.emails[0].label, "work,mail");
    }

    #[test]
    fn folded_lines_unfold_with_space_and_tab() {
        let text = "BEGIN:VCARD\nVERSION:4.0\nFN:Ana\n Lopez\nEMAIL;TYPE=work:ana\n\t@example.com\nEND:VCARD\n";
        let got = one(text);
        assert_eq!(got.contact.display_name, "AnaLopez");
        assert_eq!(got.contact.emails[0].value, "ana@example.com");
    }

    #[test]
    fn categories_split_on_unescaped_commas() {
        let text =
            "BEGIN:VCARD\r\nFN:Ana\r\nCATEGORIES:Friends,Team\\, North,Work\r\nEND:VCARD\r\n";
        assert_eq!(one(text).categories, ["Friends", "Team, North", "Work"]);
    }

    #[test]
    fn remote_photo_url_is_ignored_and_never_fetched() {
        let text = "BEGIN:VCARD\r\nVERSION:4.0\r\nFN:Ana\r\nPHOTO;VALUE=uri:https://example.com/ana.jpg\r\nPHOTO:http://example.com/a.png\r\nEND:VCARD\r\n";
        let parsed = parse(text).unwrap();
        assert!(parsed.errors.is_empty(), "{:?}", parsed.errors);
        assert_eq!(parsed.candidates[0].photo, None);
        assert!(!parsed.candidates[0].contact.has_photo);
    }

    #[test]
    fn bad_photo_keeps_the_contact_without_it() {
        // "not an image" in base64.
        let text =
            "BEGIN:VCARD\r\nFN:Ana\r\nPHOTO;ENCODING=b;TYPE=JPEG:bm90IGFuIGltYWdl\r\nEND:VCARD\r\n";
        let parsed = parse(text).unwrap();
        assert_eq!(parsed.candidates.len(), 1);
        assert_eq!(parsed.candidates[0].photo, None);
        assert_eq!(
            parsed.errors,
            [CardError {
                card: 1,
                problem: CardProblem::BadPhoto
            }]
        );
    }

    #[test]
    fn invalid_email_is_dropped_and_reported() {
        let text =
            "BEGIN:VCARD\r\nFN:Ana\r\nEMAIL:not-an-email\r\nEMAIL:ana@example.com\r\nEND:VCARD\r\n";
        let parsed = parse(text).unwrap();
        assert_eq!(parsed.candidates[0].contact.emails.len(), 1);
        assert_eq!(
            parsed.errors,
            [CardError {
                card: 1,
                problem: CardProblem::InvalidValue
            }]
        );
    }

    #[test]
    fn card_without_name_or_email_is_reported_and_dropped() {
        let parsed = parse("BEGIN:VCARD\r\nTEL:+34 600\r\nEND:VCARD\r\n").unwrap();
        assert!(parsed.candidates.is_empty());
        assert_eq!(
            parsed.errors,
            [CardError {
                card: 1,
                problem: CardProblem::NoName
            }]
        );
    }

    #[test]
    fn name_comes_from_n_when_fn_is_missing() {
        let got = one("BEGIN:VCARD\r\nN:Lopez;Ana;;;\r\nEND:VCARD\r\n");
        assert_eq!(got.contact.display_name, "Ana Lopez");
        assert_eq!(got.contact.family.as_deref(), Some("Lopez"));
        assert_eq!(got.contact.given.as_deref(), Some("Ana"));
    }

    #[test]
    fn multi_card_file_keeps_each_card_and_reports_a_missing_end() {
        let text = "BEGIN:VCARD\r\nFN:Ana\r\nEND:VCARD\r\nBEGIN:VCARD\r\nFN:Bo\r\nEMAIL:bo@example.com\r\n";
        let parsed = parse(text).unwrap();
        assert_eq!(parsed.candidates.len(), 1);
        assert_eq!(parsed.candidates[0].contact.display_name, "Ana");
        assert_eq!(
            parsed.errors,
            [CardError {
                card: 2,
                problem: CardProblem::MissingEnd
            }]
        );
    }

    #[test]
    fn unknown_properties_are_ignored() {
        let got =
            one("BEGIN:VCARD\r\nFN:Ana\r\nX-ANDROID-CUSTOM:whatever\r\nPRODID:x\r\nEND:VCARD\r\n");
        assert_eq!(got.contact.display_name, "Ana");
    }

    #[test]
    fn huge_line_is_refused() {
        let text = format!(
            "BEGIN:VCARD\r\nNOTE:{}\r\nEND:VCARD\r\n",
            "a".repeat(MAX_LINE_BYTES)
        );
        assert!(matches!(parse(&text), Err(AppError::TooLarge(_))));
    }

    #[test]
    fn folded_line_over_the_cap_is_refused() {
        let fold = format!("\r\n {}", "a".repeat(70));
        let text = format!(
            "BEGIN:VCARD\r\nNOTE:x{}\r\nEND:VCARD\r\n",
            fold.repeat(MAX_LINE_BYTES / 70 + 1)
        );
        assert!(matches!(parse(&text), Err(AppError::TooLarge(_))));
    }

    #[test]
    fn input_over_the_total_cap_is_refused() {
        let text = "x".repeat(MAX_INPUT_BYTES + 1);
        assert!(matches!(parse(&text), Err(AppError::TooLarge(_))));
    }

    #[test]
    fn too_many_cards_are_refused_and_the_cap_itself_is_kept() {
        let card = "BEGIN:VCARD\r\nFN:Ana\r\nEND:VCARD\r\n";
        assert!(matches!(
            parse(&card.repeat(MAX_CARDS + 1)),
            Err(AppError::TooLarge(_))
        ));
        let parsed = parse(&card.repeat(MAX_CARDS)).unwrap();
        assert_eq!(parsed.candidates.len(), MAX_CARDS);
    }

    #[test]
    fn too_many_properties_are_refused() {
        let text = format!(
            "BEGIN:VCARD\r\n{}END:VCARD\r\n",
            "NOTE:x\r\n".repeat(MAX_PROPERTIES + 1)
        );
        assert!(matches!(parse(&text), Err(AppError::TooLarge(_))));
    }

    #[test]
    fn deeply_repeated_parameters_are_refused() {
        let repeated = format!(
            "BEGIN:VCARD\r\nFN:Ana\r\nEMAIL{}:ana@example.com\r\nEND:VCARD\r\n",
            ";TYPE=work".repeat(MAX_PARAMS + 1)
        );
        assert!(matches!(parse(&repeated), Err(AppError::TooLarge(_))));
        let listed = format!(
            "BEGIN:VCARD\r\nFN:Ana\r\nEMAIL;TYPE={}work:ana@example.com\r\nEND:VCARD\r\n",
            "x,".repeat(MAX_PARAMS + 1)
        );
        assert!(matches!(parse(&listed), Err(AppError::TooLarge(_))));
    }

    #[test]
    fn malformed_input_never_panics() {
        let inputs = [
            "",
            ":::",
            "BEGIN:VCARD",
            "END:VCARD\n",
            "\"\"\"",
            "EMAIL;\"unclosed:x",
            "N:;;;;;\n",
            "BEGIN:VCARD\nPHOTO:data:image/jpeg;base64,!!!\nEND:VCARD",
            "BEGIN:VCARD\nNOTE:\\\nEND:VCARD\n",
            "\u{0}\u{1}\u{7f}",
        ];
        for text in inputs {
            assert!(parse(text).is_ok(), "{text:?}");
        }
    }

    #[test]
    fn utf8_bom_does_not_drop_the_first_card() {
        assert_eq!(
            one("\u{feff}BEGIN:VCARD\r\nFN:Ana\r\nEND:VCARD\r\n")
                .contact
                .display_name,
            "Ana"
        );
    }

    #[test]
    fn writer_30_always_has_n() {
        let mut c = sample();
        c.given = None;
        c.family = None;
        let t = write(
            &[WriteCard {
                contact: &c,
                photo: None,
                categories: &[],
            }],
            Version::V30,
        );
        assert!(t.contains("\r\nN:;;;;\r\n"));
    }

    #[test]
    fn escaped_line_breaks_in_single_line_fields_become_spaces() {
        let c = one("BEGIN:VCARD\r\nFN:Ana\\nRuiz\r\nTITLE:Lead\\n\\nDev\r\nEND:VCARD\r\n").contact;
        assert_eq!(c.display_name, "Ana Ruiz");
        assert_eq!(c.title.as_deref(), Some("Lead Dev"));
    }

    #[test]
    fn multibyte_garbage_never_panics() {
        for t in [
            "\u{e9};\u{e9}:\u{e9}",
            "BEGIN:VCARD\nTEL:tel:\u{e9}\nEND:VCARD",
            "BEGIN:VCARD\nPHOTO:data:\u{e9};base64,\nEND:VCARD",
            "BEGIN:VCARD\nFN:\\\u{e9}\nEND:VCARD",
        ] {
            assert!(parse(t).is_ok(), "{t:?}");
        }
    }

    #[test]
    fn quoted_printable_note_joins_soft_line_breaks() {
        // The first two breaks are soft (`=` at the end); the value continues
        // with no fold space, and the decoded `=C3=A9` is é.
        let got = one(
            "BEGIN:VCARD\r\nVERSION:2.1\r\nFN:Ana\r\nNOTE;ENCODING=QUOTED-PRINTABLE:Primera l=\r\ninea=\r\n y =C3=A9.\r\nEND:VCARD\r\n",
        );
        assert_eq!(got.contact.notes.as_deref(), Some("Primera linea y é."));
    }

    #[test]
    fn quoted_printable_utf8_is_the_default_charset() {
        let got = one(
            "BEGIN:VCARD\r\nVERSION:2.1\r\nFN;QUOTED-PRINTABLE:Ana Mar=C3=ADa\r\nEND:VCARD\r\n",
        );
        assert_eq!(got.contact.display_name, "Ana María");
    }

    #[test]
    fn quoted_printable_declared_charsets_use_windows_1252() {
        let got = one(
            "BEGIN:VCARD\r\nFN;CHARSET=ISO-8859-1;ENCODING=QUOTED-PRINTABLE:Jos=E9 Ni=F1o\r\nNOTE;CHARSET=windows-1252;ENCODING=QUOTED-PRINTABLE:Cuesta 5=80\r\nEND:VCARD\r\n",
        );
        assert_eq!(got.contact.display_name, "José Niño");
        assert_eq!(got.contact.notes.as_deref(), Some("Cuesta 5€"));
    }

    #[test]
    fn quoted_printable_without_charset_falls_back_to_windows_1252() {
        let got = one("BEGIN:VCARD\r\nFN;ENCODING=QUOTED-PRINTABLE:Jos=E9\r\nEND:VCARD\r\n");
        assert_eq!(got.contact.display_name, "José");
    }

    #[test]
    fn bare_quoted_printable_and_base64_parameters_are_read() {
        // 2.1 writes the encoding as a bare parameter: stored as TYPE.
        let got = one(
            "BEGIN:VCARD\r\nVERSION:2.1\r\nFN:Ana\r\nTEL;WORK;QUOTED-PRINTABLE:+34=20600\r\nEND:VCARD\r\n",
        );
        assert_eq!(got.contact.phones[0].value, "+34 600");
        assert_eq!(got.contact.phones[0].label, "work");
    }

    #[test]
    fn vcard21_base64_photo_with_bare_and_explicit_parameters() {
        let encoded = base64::engine::general_purpose::STANDARD.encode(png_bytes());
        // 2.1 folds base64 at a fixed width, each continuation starts with a space.
        let folded = encoded
            .as_bytes()
            .chunks(40)
            .map(|chunk| std::str::from_utf8(chunk).unwrap())
            .collect::<Vec<_>>()
            .join("\r\n ");
        let text = format!(
            "BEGIN:VCARD\r\nVERSION:2.1\r\nFN:Ana\r\nPHOTO;JPEG;BASE64:{folded}\r\nEND:VCARD\r\nBEGIN:VCARD\r\nVERSION:2.1\r\nFN:Bo\r\nPHOTO;ENCODING=BASE64;TYPE=PNG:{folded}\r\nEND:VCARD\r\n"
        );
        let parsed = parse(&text).unwrap();
        assert!(parsed.errors.is_empty(), "{:?}", parsed.errors);
        assert_eq!(parsed.candidates.len(), 2);
        for candidate in &parsed.candidates {
            assert!(candidate.contact.has_photo);
            assert!(
                candidate
                    .photo
                    .as_deref()
                    .is_some_and(|uri| uri.starts_with("data:image/jpeg;base64,"))
            );
        }
    }

    #[test]
    fn mailto_prefix_is_stripped_from_email_values() {
        let got = one(
            "BEGIN:VCARD\r\nFN:Ana\r\nEMAIL;TYPE=work:mailto:ana@example.com\r\nEMAIL:MAILTO:bo@example.com\r\nEND:VCARD\r\n",
        );
        let emails: Vec<&str> = got
            .contact
            .emails
            .iter()
            .map(|e| e.value.as_str())
            .collect();
        assert_eq!(emails, ["ana@example.com", "bo@example.com"]);
    }

    #[test]
    fn malformed_quoted_printable_never_panics() {
        for text in [
            "BEGIN:VCARD\r\nFN;ENCODING=QUOTED-PRINTABLE:=ZZ=\r\nEND:VCARD\r\n",
            "BEGIN:VCARD\r\nFN;ENCODING=QUOTED-PRINTABLE:trailing=\r\nEND:VCARD\r\n",
            "BEGIN:VCARD\r\nFN;ENCODING=QUOTED-PRINTABLE:=\r\nEND:VCARD\r\n",
            "BEGIN:VCARD\r\nFN;ENCODING=QUOTED-PRINTABLE:=4\r\nEND:VCARD\r\n",
            "BEGIN:VCARD\r\nFN;ENCODING=QUOTED-PRINTABLE:=é=\r\nEND:VCARD\r\n",
            "BEGIN:VCARD\r\nFN;ENCODING=QUOTED-PRINTABLE:=C3\r\nEND:VCARD\r\n",
            "BEGIN:VCARD\r\nFN;ENCODING=QUOTED-PRINTABLE:=\r\n",
        ] {
            assert!(parse(text).is_ok(), "{text:?}");
        }
        assert_eq!(decode_quoted_printable("=ZZ=", None), "=ZZ=");
        assert_eq!(decode_quoted_printable("=4", None), "=4");
        assert_eq!(decode_quoted_printable("=", None), "=");
        assert_eq!(decode_quoted_printable("=é", None), "=é");
        assert_eq!(decode_quoted_printable("=C3", None), "Ã");
    }

    #[test]
    fn quoted_printable_output_is_never_longer_than_its_input() {
        for value in [
            "=C3=A9",
            "=80=93=94",
            "=E9=E9=E9",
            "é=E9 =C3",
            "=FF=FE=00=80",
            "=C3=",
            "=",
        ] {
            let out = decode_quoted_printable(value, None);
            assert!(out.len() <= value.len(), "{value:?} -> {out:?}");
            let latin = decode_quoted_printable(value, Some("ISO-8859-1"));
            assert!(latin.len() <= value.len(), "{value:?} -> {latin:?}");
        }
    }

    #[test]
    fn non_qp_line_ending_in_equals_still_unfolds_with_the_fold_space() {
        let got = one("BEGIN:VCARD\r\nFN:Ana\r\nNOTE:ab==\r\n cd\r\nEND:VCARD\r\n");
        assert_eq!(got.contact.notes.as_deref(), Some("ab==cd"));
    }

    #[test]
    fn qp_empty_continuation_keeps_a_literal_equals_and_the_next_line() {
        let parsed =
            parse("BEGIN:VCARD\r\nFN;ENCODING=QUOTED-PRINTABLE:a==\r\n\r\nEND:VCARD\r\n").unwrap();
        assert_eq!(parsed.candidates.len(), 1);
        assert_eq!(parsed.candidates[0].contact.display_name, "a=");
    }

    #[test]
    fn huge_charset_with_many_escape_runs_is_not_quadratic() {
        let runs = "=41x".repeat(100_000);
        let text = format!(
            "BEGIN:VCARD\r\nFN;CHARSET={};ENCODING=QUOTED-PRINTABLE:{runs}\r\nEND:VCARD\r\n",
            "A".repeat(1_000_000)
        );
        let started = std::time::Instant::now();
        assert!(parse(&text).is_ok());
        assert!(started.elapsed() < std::time::Duration::from_secs(5));
    }

    fn rich_contact() -> Contact {
        let mut contact = sample();
        contact.nickname = Some("Charlie".into());
        contact.department = Some("Compras".into());
        contact.birthday = Some("1990-05-14".into());
        contact.anniversary = Some("--02-29".into());
        contact.addresses = vec![PostalAddress {
            label: "home".into(),
            street: Some("Av. Corrientes 123, 4º".into()),
            city: Some("Buenos Aires".into()),
            region: None,
            postal_code: Some("C1043".into()),
            country: Some("Argentina".into()),
        }];
        contact.websites = vec![LabeledValue {
            label: "work".into(),
            value: "https://acme.example/a,b;c".into(),
        }];
        contact.handles = vec![LabeledValue {
            label: "teams".into(),
            value: "ana@acme.example".into(),
        }];
        contact.related = vec![RelatedPerson {
            label: "spouse".into(),
            name: "Luis; Lopez, jr".into(),
        }];
        contact
    }

    fn round_trip_new_fields(version: Version) {
        let contact = rich_contact();
        let text = write(
            &[WriteCard {
                contact: &contact,
                photo: None,
                categories: &[],
            }],
            version,
        );
        let got = one(&text).contact;
        assert_eq!(got.nickname, contact.nickname);
        assert_eq!(got.department, contact.department);
        assert_eq!(got.birthday, contact.birthday);
        assert_eq!(got.anniversary, contact.anniversary);
        assert_eq!(got.addresses, contact.addresses);
        assert_eq!(got.websites, contact.websites);
        assert_eq!(got.handles, contact.handles);
        assert_eq!(got.related, contact.related);
        assert_eq!(got.org, contact.org);
    }

    #[test]
    fn round_trip_40_keeps_the_new_fields() {
        round_trip_new_fields(Version::V40);
    }

    #[test]
    fn round_trip_30_keeps_the_new_fields() {
        round_trip_new_fields(Version::V30);
    }

    #[test]
    fn org_department_address_and_web_are_read_from_their_parts() {
        let text = "BEGIN:VCARD\r\nVERSION:4.0\r\nFN:Ana\r\nORG:Acme;Ventas\r\n\
ADR;TYPE=WORK:;;Calle 1;Córdoba;;5000;Argentina\r\nURL:http://ana.example\r\n\
URL:ftp://no.example\r\nEND:VCARD\r\n";
        let got = one(text).contact;
        assert_eq!(got.org.as_deref(), Some("Acme"));
        assert_eq!(got.department.as_deref(), Some("Ventas"));
        assert_eq!(
            got.addresses,
            vec![PostalAddress {
                label: "work".into(),
                street: Some("Calle 1".into()),
                city: Some("Córdoba".into()),
                region: None,
                postal_code: Some("5000".into()),
                country: Some("Argentina".into()),
            }]
        );
        assert_eq!(
            got.websites,
            vec![LabeledValue {
                label: "other".into(),
                value: "http://ana.example".into(),
            }]
        );
    }

    #[test]
    fn impp_scheme_is_dropped_and_its_service_is_kept() {
        let text = "BEGIN:VCARD\r\nVERSION:4.0\r\nFN:Ana\r\n\
IMPP;X-SERVICE-TYPE=Skype:skype:ana.skype\r\nEND:VCARD\r\n";
        let got = one(text).contact;
        assert_eq!(
            got.handles,
            vec![LabeledValue {
                label: "skype".into(),
                value: "ana.skype".into(),
            }]
        );
    }

    #[test]
    fn a_urn_relation_names_no_one_and_is_ignored() {
        let text = "BEGIN:VCARD\r\nVERSION:4.0\r\nFN:Ana\r\n\
RELATED;TYPE=friend:urn:uuid:f81d4fae-7dec-11d0-a765-00a0c91e6bf6\r\nEND:VCARD\r\n";
        assert!(one(text).contact.related.is_empty());
    }

    #[test]
    fn an_impossible_birthday_is_ignored_and_the_card_is_kept() {
        let text = "BEGIN:VCARD\r\nVERSION:3.0\r\nFN:Ana\r\nEMAIL:ana@example.com\r\n\
BDAY:1990-02-30\r\nEND:VCARD\r\n";
        let got = one(text).contact;
        assert_eq!(got.birthday, None);
        assert_eq!(got.display_name, "Ana");
    }

    #[test]
    fn the_basic_birthday_form_is_normalised() {
        let text = "BEGIN:VCARD\r\nVERSION:4.0\r\nFN:Ana\r\nBDAY:19900514\r\n\
ANNIVERSARY:--0229\r\nEND:VCARD\r\n";
        let got = one(text).contact;
        assert_eq!(got.birthday.as_deref(), Some("1990-05-14"));
        assert_eq!(got.anniversary.as_deref(), Some("--02-29"));
    }
}
