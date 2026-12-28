//! In-memory `.ics` (RFC 5545) calendar invitation parser and RFC 6047 iMIP
//! `METHOD:REPLY` builder. Nothing is ever persisted to disk.

use chrono::{DateTime, Duration, NaiveDate, NaiveDateTime, Utc};
use lettre::Message;
use lettre::message::header::ContentType;
use lettre::message::{Mailbox, MultiPart, SinglePart};
use mail_parser::MimeHeaders;
use serde::{Deserialize, Serialize};
use url::Url;

use crate::error::{AppError, AppResult, invalid};
use crate::message_ref::MessageRef;
use crate::model::Account;

/// Maximum `.ics` payload size accepted in memory (256 KiB).
pub const MAX_ICS_BYTES: usize = 256 * 1024;
const MAX_ICS_LINES: usize = 4000;
const MAX_ATTENDEES: usize = 200;
const MAX_DESCRIPTION_CHARS: usize = 4000;
const MAX_FIELD_CHARS: usize = 512;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
#[cfg_attr(test, derive(ts_rs::TS))]
pub enum CalendarMethod {
    Request,
    Cancel,
    Reply,
    Publish,
    Other,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(test, derive(ts_rs::TS))]
pub enum CalendarRsvpStatus {
    Accepted,
    Tentative,
    Declined,
    NeedsAction,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(test, derive(ts_rs::TS))]
pub struct CalendarPerson {
    pub name: Option<String>,
    pub email: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(test, ts(optional))]
    pub status: Option<CalendarRsvpStatus>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(test, derive(ts_rs::TS))]
pub struct CalendarInvitation {
    pub uid: String,
    pub sequence: u32,
    pub method: CalendarMethod,
    pub summary: String,
    pub start: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(test, ts(optional))]
    pub end: Option<String>,
    pub all_day: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(test, ts(optional))]
    pub timezone: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(test, ts(optional))]
    pub organizer: Option<CalendarPerson>,
    pub attendees: Vec<CalendarPerson>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(test, ts(optional))]
    pub location: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(test, ts(optional))]
    pub description: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(test, ts(optional))]
    pub meeting_url: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
#[cfg_attr(test, derive(ts_rs::TS))]
pub enum ImipResponse {
    Accepted,
    Tentative,
    Declined,
}

impl ImipResponse {
    pub fn partstat(self) -> &'static str {
        match self {
            Self::Accepted => "ACCEPTED",
            Self::Tentative => "TENTATIVE",
            Self::Declined => "DECLINED",
        }
    }

    pub fn subject_prefix(self) -> &'static str {
        match self {
            Self::Accepted => "Accepted",
            Self::Tentative => "Tentative",
            Self::Declined => "Declined",
        }
    }

    fn body_verb(self) -> &'static str {
        match self {
            Self::Accepted => "accepted",
            Self::Tentative => "tentatively accepted",
            Self::Declined => "declined",
        }
    }
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(test, derive(ts_rs::TS))]
pub struct ImipReplyInput {
    pub account_id: String,
    pub uid: String,
    pub sequence: u32,
    pub summary: String,
    pub start: String,
    #[serde(default)]
    #[cfg_attr(test, ts(optional))]
    pub end: Option<String>,
    pub all_day: bool,
    pub organizer_email: String,
    #[serde(default)]
    #[cfg_attr(test, ts(optional))]
    pub organizer_name: Option<String>,
    pub response: ImipResponse,
    #[serde(default)]
    #[cfg_attr(test, ts(optional))]
    pub in_reply_to: Option<String>,
    #[serde(default)]
    #[cfg_attr(test, ts(optional = nullable))]
    pub source: Option<MessageRef>,
}

/// Finds and parses the first valid calendar invitation in a parsed RFC 5322
/// message, preferring inline `text/calendar` MIME parts over `.ics`
/// attachments. Returns `None` if no valid invitation exists or if it exceeds
/// [`MAX_ICS_BYTES`].
pub fn extract_from_message(message: &mail_parser::Message<'_>) -> Option<CalendarInvitation> {
    // Pass 1: explicit `text/calendar` parts (including multipart/alternative).
    for part in &message.parts {
        if is_calendar_mime(part) {
            let fallback_method = part
                .content_type()
                .and_then(|ct| ct.attribute("method"))
                .map(parse_method);
            if let Some(inv) = parse_ics_bytes(part.contents(), fallback_method) {
                return Some(inv);
            }
        }
    }
    // Pass 2: `.ics` attachments (e.g. `application/ics` or `application/octet-stream`).
    for part in &message.parts {
        if !is_calendar_mime(part) && is_ics_attachment(part) {
            if let Some(inv) = parse_ics_bytes(part.contents(), None) {
                return Some(inv);
            }
        }
    }
    None
}

fn is_calendar_mime(part: &mail_parser::MessagePart<'_>) -> bool {
    part.content_type().is_some_and(|ct| {
        ct.ctype().eq_ignore_ascii_case("text")
            && ct
                .subtype()
                .is_some_and(|s| s.eq_ignore_ascii_case("calendar"))
    })
}

fn is_ics_attachment(part: &mail_parser::MessagePart<'_>) -> bool {
    let by_type = part.content_type().is_some_and(|ct| {
        ct.ctype().eq_ignore_ascii_case("application")
            && ct.subtype().is_some_and(|s| s.eq_ignore_ascii_case("ics"))
    });
    let by_name = part
        .attachment_name()
        .is_some_and(|name| name.trim().to_ascii_lowercase().ends_with(".ics"));
    by_type || by_name
}

/// Parses raw `.ics` bytes in memory with a strict [`MAX_ICS_BYTES`] cap.
pub fn parse_ics_bytes(
    bytes: &[u8],
    fallback_method: Option<CalendarMethod>,
) -> Option<CalendarInvitation> {
    if bytes.is_empty() || bytes.len() > MAX_ICS_BYTES {
        return None;
    }
    let text = std::str::from_utf8(bytes).ok()?;
    parse_ics_str(text, fallback_method)
}

#[derive(Debug, Clone)]
enum ParsedTime {
    AllDay(NaiveDate),
    Utc(NaiveDateTime),
    Local {
        dt: NaiveDateTime,
        tz: Option<String>,
    },
}

impl ParsedTime {
    fn to_iso(&self) -> String {
        match self {
            Self::AllDay(d) => d.format("%Y-%m-%d").to_string(),
            Self::Utc(dt) => dt.format("%Y-%m-%dT%H:%M:%SZ").to_string(),
            Self::Local { dt, .. } => dt.format("%Y-%m-%dT%H:%M:%S").to_string(),
        }
    }

    fn is_all_day(&self) -> bool {
        matches!(self, Self::AllDay(_))
    }

    fn timezone(&self) -> Option<String> {
        match self {
            Self::Local { tz, .. } => tz.clone(),
            _ => None,
        }
    }

    fn add_duration(&self, dur: Duration) -> Option<Self> {
        match self {
            Self::AllDay(d) => {
                let days = dur.num_days();
                d.checked_add_signed(Duration::days(days)).map(Self::AllDay)
            }
            Self::Utc(dt) => dt.checked_add_signed(dur).map(Self::Utc),
            Self::Local { dt, tz } => dt.checked_add_signed(dur).map(|next| Self::Local {
                dt: next,
                tz: tz.clone(),
            }),
        }
    }
}

fn parse_ics_str(
    input: &str,
    fallback_method: Option<CalendarMethod>,
) -> Option<CalendarInvitation> {
    let lines = unfold_lines(input);
    let mut stack: Vec<String> = Vec::new();
    let mut method: Option<CalendarMethod> = None;

    let mut uid: Option<String> = None;
    let mut sequence: u32 = 0;
    let mut summary: Option<String> = None;
    let mut start: Option<ParsedTime> = None;
    let mut end: Option<ParsedTime> = None;
    let mut duration: Option<Duration> = None;
    let mut organizer: Option<CalendarPerson> = None;
    let mut attendees: Vec<CalendarPerson> = Vec::new();
    let mut seen_attendees: Vec<String> = Vec::new();
    let mut location: Option<String> = None;
    let mut description: Option<String> = None;
    let mut conference_url: Option<String> = None;
    let mut google_conf_url: Option<String> = None;
    let mut teams_url: Option<String> = None;
    let mut event_url: Option<String> = None;
    let mut in_vevent_done = false;

    for raw_line in lines {
        let Some((name, params, value)) = parse_content_line(&raw_line) else {
            continue;
        };
        if name == "BEGIN" {
            stack.push(value.trim().to_ascii_uppercase());
            continue;
        }
        if name == "END" {
            let ended = value.trim().to_ascii_uppercase();
            if stack.last().is_some_and(|top| top == &ended) {
                stack.pop();
            }
            if ended == "VEVENT" && uid.is_some() && start.is_some() {
                in_vevent_done = true;
                break;
            }
            continue;
        }

        let current = stack.last().map(String::as_str);
        if current == Some("VCALENDAR") && name == "METHOD" {
            method = Some(parse_method(&value));
            continue;
        }

        if current != Some("VEVENT") {
            continue;
        }

        match name.as_str() {
            "UID" => {
                let v = value.trim();
                if !v.is_empty() {
                    uid = Some(truncate_chars(v, MAX_FIELD_CHARS));
                }
            }
            "SEQUENCE" => {
                if let Ok(n) = value.trim().parse::<u32>() {
                    sequence = n;
                }
            }
            "SUMMARY" => {
                let v = unescape_ics_text(&value);
                let trimmed = v.trim();
                if !trimmed.is_empty() {
                    summary = Some(truncate_chars(trimmed, MAX_FIELD_CHARS));
                }
            }
            "DTSTART" => {
                start = parse_ics_datetime(&value, &params);
            }
            "DTEND" => {
                end = parse_ics_datetime(&value, &params);
            }
            "DURATION" => {
                duration = parse_ics_duration(&value);
            }
            "ORGANIZER" => {
                if let Some(person) = parse_person(&value, &params, false) {
                    organizer = Some(person);
                }
            }
            "ATTENDEE" => {
                if attendees.len() < MAX_ATTENDEES {
                    if let Some(person) = parse_person(&value, &params, true) {
                        let key = person.email.to_ascii_lowercase();
                        if !seen_attendees.contains(&key) {
                            seen_attendees.push(key);
                            attendees.push(person);
                        }
                    }
                }
            }
            "LOCATION" => {
                let v = unescape_ics_text(&value);
                let trimmed = v.trim();
                if !trimmed.is_empty() {
                    location = Some(truncate_chars(trimmed, MAX_FIELD_CHARS));
                }
            }
            "DESCRIPTION" => {
                let v = unescape_ics_text(&value);
                let trimmed = v.trim();
                if !trimmed.is_empty() {
                    description = Some(truncate_chars(trimmed, MAX_DESCRIPTION_CHARS));
                }
            }
            "CONFERENCE" => {
                if conference_url.is_none() {
                    conference_url = validate_safe_meeting_url(&value);
                }
            }
            "X-GOOGLE-CONFERENCE" => {
                if google_conf_url.is_none() {
                    google_conf_url = validate_safe_meeting_url(&value);
                }
            }
            "X-MICROSOFT-SKYPETEAMSMEETINGURL" => {
                if teams_url.is_none() {
                    teams_url = validate_safe_meeting_url(&value);
                }
            }
            "URL" => {
                if event_url.is_none() {
                    event_url = validate_safe_meeting_url(&value);
                }
            }
            _ => {}
        }
    }

    if !in_vevent_done && (uid.is_none() || start.is_none()) {
        return None;
    }
    let uid = uid?;
    let start_time = start?;
    let resolved_end = end.or_else(|| duration.and_then(|d| start_time.add_duration(d)));

    let meeting_url = conference_url
        .or(google_conf_url)
        .or(teams_url)
        .or(event_url)
        .or_else(|| location.as_deref().and_then(extract_https_url_from_text))
        .or_else(|| description.as_deref().and_then(extract_https_url_from_text));

    Some(CalendarInvitation {
        uid,
        sequence,
        method: method
            .or(fallback_method)
            .unwrap_or(CalendarMethod::Request),
        summary: summary.unwrap_or_default(),
        start: start_time.to_iso(),
        end: resolved_end.map(|t| t.to_iso()),
        all_day: start_time.is_all_day(),
        timezone: start_time.timezone(),
        organizer,
        attendees,
        location,
        description,
        meeting_url,
    })
}

fn unfold_lines(input: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for raw in input.lines() {
        let line = raw.strip_suffix('\r').unwrap_or(raw);
        if let Some(rest) = line.strip_prefix(' ').or_else(|| line.strip_prefix('\t')) {
            if let Some(last) = out.last_mut() {
                last.push_str(rest);
                continue;
            }
        }
        if out.len() >= MAX_ICS_LINES {
            break;
        }
        if !line.is_empty() {
            out.push(line.to_string());
        }
    }
    out
}

fn parse_content_line(line: &str) -> Option<(String, Vec<(String, String)>, String)> {
    let mut in_quotes = false;
    let mut colon_idx = None;
    for (i, ch) in line.char_indices() {
        match ch {
            '"' => in_quotes = !in_quotes,
            ':' if !in_quotes => {
                colon_idx = Some(i);
                break;
            }
            _ => {}
        }
    }
    let idx = colon_idx?;
    let left = &line[..idx];
    let value = line[idx + 1..].to_string();

    let mut parts: Vec<String> = Vec::new();
    let mut current = String::new();
    let mut quoted = false;
    for ch in left.chars() {
        match ch {
            '"' => {
                quoted = !quoted;
                current.push(ch);
            }
            ';' if !quoted => {
                parts.push(std::mem::take(&mut current));
            }
            _ => current.push(ch),
        }
    }
    parts.push(current);

    let name = parts.first()?.trim().to_ascii_uppercase();
    if name.is_empty() {
        return None;
    }

    let mut params = Vec::new();
    for param in parts.iter().skip(1) {
        if let Some((k, v)) = param.split_once('=') {
            let key = k.trim().to_ascii_uppercase();
            let val = v.trim().trim_matches('"').to_string();
            params.push((key, val));
        }
    }
    Some((name, params, value))
}

fn param_value<'a>(params: &'a [(String, String)], key: &str) -> Option<&'a str> {
    params
        .iter()
        .find(|(k, _)| k == key)
        .map(|(_, v)| v.as_str())
}

fn parse_method(raw: &str) -> CalendarMethod {
    match raw.trim().to_ascii_uppercase().as_str() {
        "REQUEST" => CalendarMethod::Request,
        "CANCEL" => CalendarMethod::Cancel,
        "REPLY" => CalendarMethod::Reply,
        "PUBLISH" => CalendarMethod::Publish,
        _ => CalendarMethod::Other,
    }
}

fn parse_partstat(raw: &str) -> Option<CalendarRsvpStatus> {
    match raw.trim().to_ascii_uppercase().as_str() {
        "ACCEPTED" => Some(CalendarRsvpStatus::Accepted),
        "TENTATIVE" => Some(CalendarRsvpStatus::Tentative),
        "DECLINED" => Some(CalendarRsvpStatus::Declined),
        "NEEDS-ACTION" => Some(CalendarRsvpStatus::NeedsAction),
        _ => None,
    }
}

fn parse_person(
    value: &str,
    params: &[(String, String)],
    include_status: bool,
) -> Option<CalendarPerson> {
    let trimmed = value.trim();
    let email = if trimmed.len() >= 7 && trimmed[..7].eq_ignore_ascii_case("mailto:") {
        trimmed[7..].trim()
    } else {
        trimmed
    };
    if email.is_empty() || !email.contains('@') || email.chars().any(|c| c.is_whitespace()) {
        return None;
    }
    let name = param_value(params, "CN")
        .map(|s| unescape_ics_text(s).trim().to_string())
        .filter(|s| !s.is_empty())
        .map(|s| truncate_chars(&s, MAX_FIELD_CHARS));
    let status = if include_status {
        param_value(params, "PARTSTAT").and_then(parse_partstat)
    } else {
        None
    };
    Some(CalendarPerson {
        name,
        email: truncate_chars(email, MAX_FIELD_CHARS),
        status,
    })
}

fn parse_ics_datetime(raw: &str, params: &[(String, String)]) -> Option<ParsedTime> {
    let v = raw.trim();
    let is_date_param =
        param_value(params, "VALUE").is_some_and(|val| val.eq_ignore_ascii_case("DATE"));

    if is_date_param || (v.len() == 8 && v.bytes().all(|b| b.is_ascii_digit())) {
        let date = NaiveDate::parse_from_str(v, "%Y%m%d").ok()?;
        return Some(ParsedTime::AllDay(date));
    }

    if let Some(stripped) = v.strip_suffix('Z').or_else(|| v.strip_suffix('z')) {
        let dt = NaiveDateTime::parse_from_str(stripped, "%Y%m%dT%H%M%S").ok()?;
        return Some(ParsedTime::Utc(dt));
    }

    let dt = NaiveDateTime::parse_from_str(v, "%Y%m%dT%H%M%S").ok()?;
    if let Some(tz_raw) = param_value(params, "TZID") {
        let normalized = normalize_tzid(tz_raw);
        if normalized.eq_ignore_ascii_case("UTC")
            || normalized.eq_ignore_ascii_case("Etc/UTC")
            || normalized.eq_ignore_ascii_case("GMT")
        {
            return Some(ParsedTime::Utc(dt));
        }
        return Some(ParsedTime::Local {
            dt,
            tz: Some(normalized),
        });
    }
    Some(ParsedTime::Local { dt, tz: None })
}

/// Maps common Windows TZIDs emitted by Exchange/Outlook to IANA timezone names
/// so the frontend can resolve them with `Intl.DateTimeFormat`.
fn normalize_tzid(raw: &str) -> String {
    let trimmed = raw.trim().trim_matches('"');
    let mapped = match trimmed {
        "UTC" | "Coordinated Universal Time" => "UTC",
        "Eastern Standard Time" | "US Eastern Standard Time" => "America/New_York",
        "Central Standard Time" => "America/Chicago",
        "Mountain Standard Time" => "America/Denver",
        "US Mountain Standard Time" => "America/Phoenix",
        "Pacific Standard Time" => "America/Los_Angeles",
        "Alaskan Standard Time" => "America/Anchorage",
        "Hawaiian Standard Time" => "Pacific/Honolulu",
        "Atlantic Standard Time" => "America/Halifax",
        "Argentina Standard Time" | "SA Eastern Standard Time" => "America/Argentina/Buenos_Aires",
        "E. South America Standard Time" => "America/Sao_Paulo",
        "SA Pacific Standard Time" => "America/Bogota",
        "Central Standard Time (Mexico)" => "America/Mexico_City",
        "GMT Standard Time" => "Europe/London",
        "W. Europe Standard Time" => "Europe/Berlin",
        "Romance Standard Time" => "Europe/Paris",
        "Central European Standard Time" => "Europe/Warsaw",
        "GTB Standard Time" => "Europe/Bucharest",
        "FLE Standard Time" => "Europe/Kiev",
        "Russian Standard Time" => "Europe/Moscow",
        "India Standard Time" => "Asia/Kolkata",
        "China Standard Time" => "Asia/Shanghai",
        "Singapore Standard Time" => "Asia/Singapore",
        "Tokyo Standard Time" => "Asia/Tokyo",
        "Korea Standard Time" => "Asia/Seoul",
        "AUS Eastern Standard Time" => "Australia/Sydney",
        "New Zealand Standard Time" => "Pacific/Auckland",
        other => other,
    };
    truncate_chars(mapped, 128)
}

/// Parses an RFC 5545 positive duration such as `PT1H30M`, `PT45M`, `P1D`,
/// `P1DT2H`, or `P1W`.
fn parse_ics_duration(raw: &str) -> Option<Duration> {
    let s = raw.trim();
    if s.starts_with('-') {
        return None;
    }
    let s = s.strip_prefix('+').unwrap_or(s);
    let rest = s.strip_prefix('P').or_else(|| s.strip_prefix('p'))?;
    if rest.is_empty() {
        return None;
    }
    let mut total_secs: i64 = 0;
    let mut in_time = false;
    let mut num = String::new();
    for ch in rest.chars() {
        if ch.is_ascii_digit() {
            num.push(ch);
            continue;
        }
        if ch == 'T' || ch == 't' {
            if !num.is_empty() {
                return None;
            }
            in_time = true;
            continue;
        }
        let val: i64 = num.parse().ok()?;
        num.clear();
        let mult = match (in_time, ch.to_ascii_uppercase()) {
            (false, 'W') => 7 * 86_400,
            (false, 'D') => 86_400,
            (true, 'H') => 3_600,
            (true, 'M') => 60,
            (true, 'S') => 1,
            _ => return None,
        };
        total_secs = total_secs.checked_add(val.checked_mul(mult)?)?;
    }
    if !num.is_empty() || total_secs <= 0 {
        return None;
    }
    Some(Duration::seconds(total_secs))
}

fn unescape_ics_text(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    let mut chars = raw.chars();
    while let Some(ch) = chars.next() {
        if ch == '\\' {
            match chars.next() {
                Some('n') | Some('N') => out.push('\n'),
                Some(',') => out.push(','),
                Some(';') => out.push(';'),
                Some('\\') => out.push('\\'),
                Some(other) => {
                    out.push('\\');
                    out.push(other);
                }
                None => out.push('\\'),
            }
        } else {
            out.push(ch);
        }
    }
    out
}

fn truncate_chars(s: &str, max_chars: usize) -> String {
    if s.chars().count() <= max_chars {
        s.to_string()
    } else {
        s.chars().take(max_chars).collect()
    }
}

/// Validates a meeting URL, strictly requiring `https://` with a host and no
/// embedded userinfo (`user:pass@host`). Rejects `http:`, `javascript:`,
/// `file:`, `data:`, and all other schemes.
pub fn validate_safe_meeting_url(raw: &str) -> Option<String> {
    let trimmed = raw
        .trim()
        .trim_start_matches('<')
        .trim_end_matches(|c: char| matches!(c, '>' | ')' | ']' | ',' | '.' | ';'));
    let parsed = Url::parse(trimmed).ok()?;
    if parsed.scheme() != "https" {
        return None;
    }
    if parsed.host_str().is_none() || !parsed.username().is_empty() || parsed.password().is_some() {
        return None;
    }
    Some(parsed.to_string())
}

fn extract_https_url_from_text(text: &str) -> Option<String> {
    let mut search = text;
    while let Some(pos) = find_case_insensitive(search, "https://") {
        let candidate_slice = &search[pos..];
        let end = candidate_slice
            .find(|c: char| c.is_whitespace() || matches!(c, '<' | '>' | '"' | '\''))
            .unwrap_or(candidate_slice.len());
        let candidate = &candidate_slice[..end];
        if let Some(valid) = validate_safe_meeting_url(candidate) {
            return Some(valid);
        }
        search = &candidate_slice[end.max(8)..];
    }
    None
}

fn find_case_insensitive(haystack: &str, needle: &str) -> Option<usize> {
    let lower = haystack.to_ascii_lowercase();
    lower.find(needle)
}

fn escape_ics_text(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    for ch in raw.chars() {
        match ch {
            '\\' => out.push_str("\\\\"),
            ';' => out.push_str("\\;"),
            ',' => out.push_str("\\,"),
            '\r' => {}
            '\n' => out.push_str("\\n"),
            c => out.push(c),
        }
    }
    out
}

fn sanitize_ics_param(raw: &str) -> String {
    raw.chars()
        .filter(|&c| !matches!(c, '"' | '\r' | '\n' | ';' | ':'))
        .collect::<String>()
        .trim()
        .to_string()
}

fn fold_ics_line(line: &str) -> String {
    const LIMIT: usize = 75;
    if line.len() <= LIMIT {
        return line.to_string();
    }
    let mut out = String::with_capacity(line.len() + 16);
    let mut current_len = 0;
    for ch in line.chars() {
        let ch_len = ch.len_utf8();
        if current_len + ch_len > LIMIT && current_len > 0 {
            out.push_str("\r\n ");
            current_len = 1;
        }
        out.push(ch);
        current_len += ch_len;
    }
    out
}

fn format_iso_for_ics(iso: &str, all_day: bool) -> Option<(String, String)> {
    let trimmed = iso.trim();
    if all_day {
        let date = NaiveDate::parse_from_str(trimmed, "%Y-%m-%d").ok()?;
        return Some((";VALUE=DATE".into(), date.format("%Y%m%d").to_string()));
    }
    if let Ok(dt) = DateTime::parse_from_rfc3339(trimmed) {
        let utc = dt.with_timezone(&Utc);
        return Some((String::new(), utc.format("%Y%m%dT%H%M%SZ").to_string()));
    }
    if let Ok(dt) = NaiveDateTime::parse_from_str(trimmed, "%Y-%m-%dT%H:%M:%S") {
        return Some((String::new(), dt.format("%Y%m%dT%H%M%S").to_string()));
    }
    None
}

/// Builds a standards-compliant RFC 5545 / RFC 6047 `METHOD:REPLY` iCalendar
/// payload for an RSVP response.
pub fn build_imip_reply_ics(
    account_email: &str,
    account_name: &str,
    input: &ImipReplyInput,
    dtstamp: DateTime<Utc>,
) -> AppResult<String> {
    let uid = input.uid.trim();
    if uid.is_empty() || uid.contains('\r') || uid.contains('\n') {
        return Err(AppError::Invalid("Invalid calendar event UID".into()));
    }
    let organizer_email = input.organizer_email.trim();
    if organizer_email.is_empty()
        || !organizer_email.contains('@')
        || organizer_email.chars().any(|c| c.is_whitespace())
    {
        return Err(AppError::rejected(
            invalid::RECIPIENT_INVALID,
            format!("Invalid organizer address: {organizer_email}"),
        ));
    }
    let (start_param, start_val) = format_iso_for_ics(&input.start, input.all_day)
        .ok_or_else(|| AppError::Invalid("Invalid calendar start date".into()))?;

    let mut lines = vec![
        "BEGIN:VCALENDAR".to_string(),
        "PRODID:-//Mindy//Mindy Mail//EN".to_string(),
        "VERSION:2.0".to_string(),
        "CALSCALE:GREGORIAN".to_string(),
        "METHOD:REPLY".to_string(),
        "BEGIN:VEVENT".to_string(),
        format!("UID:{uid}"),
        format!("DTSTAMP:{}", dtstamp.format("%Y%m%dT%H%M%SZ")),
        format!("SEQUENCE:{}", input.sequence),
        format!("DTSTART{start_param}:{start_val}"),
    ];

    if let Some(end_iso) = input.end.as_deref() {
        if let Some((end_param, end_val)) = format_iso_for_ics(end_iso, input.all_day) {
            lines.push(format!("DTEND{end_param}:{end_val}"));
        }
    }

    let summary = input.summary.trim();
    if !summary.is_empty() {
        lines.push(format!("SUMMARY:{}", escape_ics_text(summary)));
    }

    let org_cn = input
        .organizer_name
        .as_deref()
        .map(sanitize_ics_param)
        .filter(|s| !s.is_empty());
    let organizer_line = match org_cn {
        Some(cn) => format!("ORGANIZER;CN=\"{cn}\":mailto:{organizer_email}"),
        None => format!("ORGANIZER:mailto:{organizer_email}"),
    };
    lines.push(organizer_line);

    let att_cn = sanitize_ics_param(account_name);
    let partstat = input.response.partstat();
    let attendee_line = if !att_cn.is_empty() {
        format!("ATTENDEE;CN=\"{att_cn}\";PARTSTAT={partstat}:mailto:{account_email}")
    } else {
        format!("ATTENDEE;PARTSTAT={partstat}:mailto:{account_email}")
    };
    lines.push(attendee_line);

    lines.push("END:VEVENT".to_string());
    lines.push("END:VCALENDAR".to_string());

    let folded: Vec<String> = lines.iter().map(|l| fold_ics_line(l)).collect();
    Ok(format!("{}\r\n", folded.join("\r\n")))
}

/// Builds an RFC 6047 iMIP `METHOD:REPLY` email message containing a
/// `text/plain` summary and a `text/calendar; method=REPLY; charset=UTF-8`
/// alternative part, ready to be sent through the account's SMTP transport.
pub fn build_imip_reply_message(account: &Account, input: &ImipReplyInput) -> AppResult<Message> {
    build_imip_reply_message_at(account, input, Utc::now())
}

fn build_imip_reply_message_at(
    account: &Account,
    input: &ImipReplyInput,
    dtstamp: DateTime<Utc>,
) -> AppResult<Message> {
    let from_address: lettre::Address = account.email.trim().parse().map_err(|_| {
        AppError::rejected(
            invalid::SENDER_INVALID,
            format!("Invalid sender address: {}", account.email),
        )
    })?;
    let from_name = account.display_name.trim();
    let from = Mailbox::new(
        (!from_name.is_empty()).then(|| from_name.to_string()),
        from_address.clone(),
    );

    let to_address: lettre::Address = input.organizer_email.trim().parse().map_err(|_| {
        AppError::rejected(
            invalid::RECIPIENT_INVALID,
            format!("Invalid organizer address: {}", input.organizer_email),
        )
    })?;
    let to_name = input
        .organizer_name
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string);
    let to = Mailbox::new(to_name, to_address);

    let ics = build_imip_reply_ics(account.email.trim(), from_name, input, dtstamp)?;
    let summary_text = input.summary.trim();
    let subject = if summary_text.is_empty() {
        input.response.subject_prefix().to_string()
    } else {
        format!("{}: {summary_text}", input.response.subject_prefix())
    };

    let responder = if !from_name.is_empty() {
        from_name
    } else {
        account.email.trim()
    };
    let plain_body = if summary_text.is_empty() {
        format!(
            "{responder} has {} the calendar invitation.\r\nWhen: {}",
            input.response.body_verb(),
            input.start
        )
    } else {
        format!(
            "{responder} has {} the invitation: {summary_text}\r\nWhen: {}",
            input.response.body_verb(),
            input.start
        )
    };

    let cal_ct = ContentType::parse("text/calendar; method=REPLY; charset=UTF-8")
        .expect("valid text/calendar content type");
    let cal_part = SinglePart::builder().header(cal_ct).body(ics);
    let multipart = MultiPart::alternative()
        .singlepart(SinglePart::plain(plain_body))
        .singlepart(cal_part);

    let mut builder = Message::builder()
        .from(from)
        .to(to)
        .subject(subject)
        .message_id(Some(format!(
            "<{}@{}>",
            uuid::Uuid::new_v4().simple(),
            from_address.domain()
        )));

    if let Some(id) = input
        .in_reply_to
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        let bracketed = format!("<{}>", id.trim_matches(|c| c == '<' || c == '>'));
        builder = builder.in_reply_to(bracketed);
    }

    builder
        .multipart(multipart)
        .map_err(|e| AppError::Invalid(e.to_string()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::fixtures;

    #[test]
    fn parses_standard_request_with_utc_times_organizer_attendees_and_https_meeting_link() {
        let ics = "\
BEGIN:VCALENDAR\r\n\
VERSION:2.0\r\n\
PRODID:-//Example//Calendar//EN\r\n\
METHOD:REQUEST\r\n\
BEGIN:VEVENT\r\n\
UID:evt-123@example.com\r\n\
SEQUENCE:2\r\n\
DTSTART:20260515T140000Z\r\n\
DTEND:20260515T150000Z\r\n\
SUMMARY:Weekly Engineering Sync\r\n\
ORGANIZER;CN=\"Alice Smith\":mailto:alice@example.com\r\n\
ATTENDEE;CN=Bob;PARTSTAT=ACCEPTED:mailto:bob@example.com\r\n\
ATTENDEE;CN=Carol;PARTSTAT=NEEDS-ACTION:mailto:carol@example.com\r\n\
LOCATION:Room 4B\r\n\
DESCRIPTION:Agenda:\\n1. Roadmap\\nJoin: https://meet.example.com/eng-sync\r\n\
BEGIN:VALARM\r\n\
ACTION:DISPLAY\r\n\
SUMMARY:Alarm summary must not overwrite event summary\r\n\
DESCRIPTION:Alarm description must not overwrite event description\r\n\
END:VALARM\r\n\
END:VEVENT\r\n\
END:VCALENDAR\r\n";

        let inv = parse_ics_bytes(ics.as_bytes(), None).expect("should parse invitation");
        assert_eq!(inv.uid, "evt-123@example.com");
        assert_eq!(inv.sequence, 2);
        assert_eq!(inv.method, CalendarMethod::Request);
        assert_eq!(inv.summary, "Weekly Engineering Sync");
        assert_eq!(inv.start, "2026-05-15T14:00:00Z");
        assert_eq!(inv.end.as_deref(), Some("2026-05-15T15:00:00Z"));
        assert!(!inv.all_day);
        assert_eq!(inv.timezone, None);
        assert_eq!(
            inv.organizer,
            Some(CalendarPerson {
                name: Some("Alice Smith".into()),
                email: "alice@example.com".into(),
                status: None,
            })
        );
        assert_eq!(inv.attendees.len(), 2);
        assert_eq!(inv.attendees[0].status, Some(CalendarRsvpStatus::Accepted));
        assert_eq!(
            inv.attendees[1].status,
            Some(CalendarRsvpStatus::NeedsAction)
        );
        assert_eq!(inv.location.as_deref(), Some("Room 4B"));
        assert_eq!(
            inv.meeting_url.as_deref(),
            Some("https://meet.example.com/eng-sync")
        );
    }

    #[test]
    fn parses_cancel_method_and_sequence_update() {
        let ics = "\
BEGIN:VCALENDAR\r\n\
VERSION:2.0\r\n\
METHOD:CANCEL\r\n\
BEGIN:VEVENT\r\n\
UID:evt-cancel@example.com\r\n\
SEQUENCE:4\r\n\
DTSTART:20260601T100000Z\r\n\
SUMMARY:Cancelled Planning\r\n\
END:VEVENT\r\n\
END:VCALENDAR\r\n";

        let inv = parse_ics_bytes(ics.as_bytes(), None).expect("should parse cancel");
        assert_eq!(inv.method, CalendarMethod::Cancel);
        assert_eq!(inv.sequence, 4);
        assert_eq!(inv.summary, "Cancelled Planning");
    }

    #[test]
    fn parses_tzid_windows_name_all_day_and_duration() {
        let tz_ics = "\
BEGIN:VCALENDAR\r\n\
VERSION:2.0\r\n\
METHOD:REQUEST\r\n\
BEGIN:VEVENT\r\n\
UID:evt-tz@example.com\r\n\
DTSTART;TZID=\"Eastern Standard Time\":20260710T093000\r\n\
DURATION:PT1H15M\r\n\
SUMMARY:Client Call\r\n\
END:VEVENT\r\n\
END:VCALENDAR\r\n";

        let inv = parse_ics_bytes(tz_ics.as_bytes(), None).expect("should parse tzid");
        assert_eq!(inv.start, "2026-07-10T09:30:00");
        assert_eq!(inv.end.as_deref(), Some("2026-07-10T10:45:00"));
        assert_eq!(inv.timezone.as_deref(), Some("America/New_York"));
        assert!(!inv.all_day);

        let all_day_ics = "\
BEGIN:VCALENDAR\r\n\
VERSION:2.0\r\n\
BEGIN:VEVENT\r\n\
UID:evt-day@example.com\r\n\
DTSTART;VALUE=DATE:20260820\r\n\
DTEND;VALUE=DATE:20260821\r\n\
SUMMARY:Company Offsite\r\n\
END:VEVENT\r\n\
END:VCALENDAR\r\n";

        let day = parse_ics_bytes(all_day_ics.as_bytes(), None).expect("should parse all-day");
        assert!(day.all_day);
        assert_eq!(day.start, "2026-08-20");
        assert_eq!(day.end.as_deref(), Some("2026-08-21"));
    }

    #[test]
    fn rejects_unsafe_meeting_urls_and_allows_https_only() {
        assert_eq!(
            validate_safe_meeting_url("https://meet.google.com/abc-defg-hij"),
            Some("https://meet.google.com/abc-defg-hij".into())
        );
        assert_eq!(
            validate_safe_meeting_url("http://insecure.example.com"),
            None
        );
        assert_eq!(validate_safe_meeting_url("javascript:alert(1)"), None);
        assert_eq!(validate_safe_meeting_url("file:///etc/passwd"), None);
        assert_eq!(validate_safe_meeting_url("data:text/html,<h1>x</h1>"), None);
        assert_eq!(
            validate_safe_meeting_url("https://user:pass@evil.example.com/meet"),
            None
        );

        let ics = "\
BEGIN:VCALENDAR\r\n\
VERSION:2.0\r\n\
BEGIN:VEVENT\r\n\
UID:evt-unsafe@example.com\r\n\
DTSTART:20260515T140000Z\r\n\
URL:javascript:alert(1)\r\n\
LOCATION:http://insecure.example.com/room\r\n\
DESCRIPTION:Do not click file:///C:/Windows/System32 or http://bad.test\r\n\
END:VEVENT\r\n\
END:VCALENDAR\r\n";

        let inv = parse_ics_bytes(ics.as_bytes(), None).expect("should parse event");
        assert_eq!(inv.meeting_url, None);
    }

    #[test]
    fn rejects_malformed_and_oversized_ics() {
        assert!(parse_ics_bytes(b"", None).is_none());
        assert!(parse_ics_bytes(b"not a calendar", None).is_none());
        assert!(parse_ics_bytes(&vec![b'A'; MAX_ICS_BYTES + 1], None).is_none());
        // Missing DTSTART
        let missing_start =
            "BEGIN:VCALENDAR\r\nBEGIN:VEVENT\r\nUID:x\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n";
        assert!(parse_ics_bytes(missing_start.as_bytes(), None).is_none());
    }

    #[test]
    fn extracts_calendar_from_text_calendar_and_ics_attachment_messages() {
        let raw_inline = concat!(
            "From: Alice <alice@example.com>\r\n",
            "To: Bob <bob@example.com>\r\n",
            "Subject: Invitation: Demo\r\n",
            "MIME-Version: 1.0\r\n",
            "Content-Type: multipart/alternative; boundary=\"b1\"\r\n",
            "\r\n",
            "--b1\r\n",
            "Content-Type: text/plain; charset=utf-8\r\n",
            "\r\n",
            "You are invited.\r\n",
            "--b1\r\n",
            "Content-Type: text/calendar; method=REQUEST; charset=utf-8\r\n",
            "\r\n",
            "BEGIN:VCALENDAR\r\n",
            "VERSION:2.0\r\n",
            "BEGIN:VEVENT\r\n",
            "UID:inline-1@example.com\r\n",
            "DTSTART:20260901T120000Z\r\n",
            "SUMMARY:Demo\r\n",
            "END:VEVENT\r\n",
            "END:VCALENDAR\r\n",
            "--b1--\r\n",
        );
        let parsed = mail_parser::MessageParser::default()
            .parse(raw_inline.as_bytes())
            .unwrap();
        let inv = extract_from_message(&parsed).expect("extracts inline text/calendar");
        assert_eq!(inv.uid, "inline-1@example.com");
        assert_eq!(inv.method, CalendarMethod::Request);

        let raw_attachment = concat!(
            "From: Alice <alice@example.com>\r\n",
            "To: Bob <bob@example.com>\r\n",
            "Subject: Invite attached\r\n",
            "MIME-Version: 1.0\r\n",
            "Content-Type: multipart/mixed; boundary=\"b2\"\r\n",
            "\r\n",
            "--b2\r\n",
            "Content-Type: text/plain; charset=utf-8\r\n",
            "\r\n",
            "See attached.\r\n",
            "--b2\r\n",
            "Content-Type: application/octet-stream; name=\"meeting.ics\"\r\n",
            "Content-Disposition: attachment; filename=\"meeting.ics\"\r\n",
            "\r\n",
            "BEGIN:VCALENDAR\r\n",
            "VERSION:2.0\r\n",
            "METHOD:REQUEST\r\n",
            "BEGIN:VEVENT\r\n",
            "UID:att-1@example.com\r\n",
            "DTSTART:20260902T150000Z\r\n",
            "SUMMARY:Attached Meeting\r\n",
            "END:VEVENT\r\n",
            "END:VCALENDAR\r\n",
            "--b2--\r\n",
        );
        let parsed_att = mail_parser::MessageParser::default()
            .parse(raw_attachment.as_bytes())
            .unwrap();
        let inv_att = extract_from_message(&parsed_att).expect("extracts .ics attachment");
        assert_eq!(inv_att.uid, "att-1@example.com");
        assert_eq!(inv_att.summary, "Attached Meeting");
    }

    #[test]
    fn builds_rfc6047_imip_reply_mime_message() {
        let mut account = fixtures::account("a1", "bob@example.com");
        account.display_name = "Bob Jones".into();
        let input = ImipReplyInput {
            account_id: "a1".into(),
            uid: "evt-123@example.com".into(),
            sequence: 2,
            summary: "Weekly Engineering Sync".into(),
            start: "2026-05-15T14:00:00Z".into(),
            end: Some("2026-05-15T15:00:00Z".into()),
            all_day: false,
            organizer_email: "alice@example.com".into(),
            organizer_name: Some("Alice Smith".into()),
            response: ImipResponse::Accepted,
            in_reply_to: Some("orig-msg-id@example.com".into()),
            source: None,
        };
        let stamp = DateTime::parse_from_rfc3339("2026-05-14T12:00:00Z")
            .unwrap()
            .with_timezone(&Utc);
        let msg = build_imip_reply_message_at(&account, &input, stamp).expect("builds reply");
        let raw = msg.formatted();
        let parsed = mail_parser::MessageParser::default()
            .parse(&raw)
            .expect("parses generated MIME");

        assert_eq!(parsed.subject(), Some("Accepted: Weekly Engineering Sync"));
        let cal_part = parsed
            .parts
            .iter()
            .find(|p| is_calendar_mime(p))
            .expect("contains text/calendar part");
        assert_eq!(
            cal_part
                .content_type()
                .and_then(|ct| ct.attribute("method")),
            Some("REPLY")
        );
        let ics_text = std::str::from_utf8(cal_part.contents()).unwrap();
        assert!(ics_text.contains("METHOD:REPLY"));
        assert!(ics_text.contains("UID:evt-123@example.com"));
        assert!(ics_text.contains("SEQUENCE:2"));
        assert!(ics_text.contains("DTSTAMP:20260514T120000Z"));
        assert!(ics_text.contains("ORGANIZER;CN=\"Alice Smith\":mailto:alice@example.com"));
        assert!(
            ics_text.contains("ATTENDEE;CN=\"Bob Jones\";PARTSTAT=ACCEPTED:mailto:bob@example.com")
        );

        let plain = parsed.body_text(0).expect("contains text/plain summary");
        assert!(plain.contains("Bob Jones has accepted"));
        assert!(plain.contains("Weekly Engineering Sync"));
    }
}
