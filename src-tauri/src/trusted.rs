//! Trusted senders: addresses whose remote images load without asking.
//!
//! `trusted_senders.json` in the app config directory is a settings file, not
//! mail. It holds a sorted list of lowercase email addresses.
//!
//! The `From` address is forgeable, so trust is only honored for a message the
//! receiving server authenticated: its `Authentication-Results` header must say
//! `dmarc=pass` for the `From` domain ([`SenderCheck`]), and never in Junk. A
//! trusted address on a message that does not pass is treated as untrusted
//! (images stay blocked, the list itself is unchanged). The same check gates
//! sender brand logos (`brand_logos.rs`).
//!
//! Which header counts: `Authentication-Results` is prepended by each server
//! that handles the message, so the topmost one was added by the receiving
//! (last) server; any other one lower in the block may have been written by the
//! sender and is ignored. When the account's authserv-id is known it can be
//! passed to ignore topmost headers that a different system wrote. If the
//! server adds no such header at all, a sender-written one could be topmost:
//! that case cannot be told apart from a real one without the authserv-id, and
//! is a documented limit (see `docs/SECURITY.md`).

use std::path::{Path, PathBuf};
use std::sync::Mutex;

use crate::error::{AppError, AppResult};
use crate::safe_http::registrable_domain;
use crate::store::write_atomic;

// ---------------------------------------------------------------------------
// Authentication-Results
// ---------------------------------------------------------------------------

/// Every header of a raw header block as (name, unfolded value), in file order
/// (topmost first). Stops at the first empty line, so a whole raw message works.
fn headers(raw: &[u8]) -> Vec<(String, String)> {
    let text = String::from_utf8_lossy(raw);
    let mut out: Vec<(String, String)> = Vec::new();
    for line in text.split('\n') {
        let line = line.trim_end_matches('\r');
        if line.is_empty() {
            break;
        }
        if line.starts_with([' ', '\t']) {
            if let Some((_, value)) = out.last_mut() {
                value.push(' ');
                value.push_str(line.trim());
            }
            continue;
        }
        if let Some((name, value)) = line.split_once(':') {
            out.push((name.trim().to_ascii_lowercase(), value.trim().to_string()));
        }
    }
    out
}

/// Values of the header `name` (any case), topmost first.
pub fn header_values(raw: &[u8], name: &str) -> Vec<String> {
    let name = name.to_ascii_lowercase();
    headers(raw)
        .into_iter()
        .filter(|(n, _)| *n == name)
        .map(|(_, v)| v)
        .collect()
}

/// The domain of the one `From` address of a message; `None` when there is not
/// exactly one `From` header or its address has no usable domain.
pub fn from_domain(raw: &[u8]) -> Option<String> {
    let mut from = header_values(raw, "from");
    if from.len() != 1 {
        return None;
    }
    let value = from.remove(0);
    let address = match (value.rfind('<'), value.rfind('>')) {
        (Some(open), Some(close)) if open < close => &value[open + 1..close],
        _ => value
            .split_whitespace()
            .find(|t| t.contains('@'))
            .unwrap_or(""),
    };
    let (_, host) = address.trim().rsplit_once('@')?;
    let host = host.trim().trim_end_matches('.').to_ascii_lowercase();
    registrable_domain(&host).map(|_| host)
}

/// Removes RFC 5322 comments (`(like this)`, nested) outside quoted strings.
fn strip_comments(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let (mut depth, mut quoted, mut escaped) = (0usize, false, false);
    for c in text.chars() {
        if escaped {
            escaped = false;
            if depth == 0 {
                out.push(c);
            }
            continue;
        }
        match c {
            '\\' if quoted || depth > 0 => {
                escaped = true;
                if depth == 0 {
                    out.push(c);
                }
            }
            '"' if depth == 0 => {
                quoted = !quoted;
                out.push(c);
            }
            '(' if !quoted => depth += 1,
            ')' if !quoted && depth > 0 => depth -= 1,
            _ if depth == 0 => out.push(c),
            _ => {}
        }
    }
    out
}

/// Splits on `;` outside quoted strings.
fn split_semicolons(text: &str) -> Vec<String> {
    let mut parts = vec![String::new()];
    let mut quoted = false;
    for c in text.chars() {
        if c == ';' && !quoted {
            parts.push(String::new());
            continue;
        }
        if c == '"' {
            quoted = !quoted;
        }
        if let Some(part) = parts.last_mut() {
            part.push(c);
        }
    }
    parts
}

/// The authserv-id of an `Authentication-Results` value (lowercase).
fn authserv_id(header: &str) -> String {
    let cleaned = strip_comments(header);
    let first = split_semicolons(&cleaned)
        .into_iter()
        .next()
        .unwrap_or_default();
    first
        .split_whitespace()
        .next()
        .unwrap_or_default()
        .trim_matches('"')
        .to_ascii_lowercase()
}

/// One `dmarc=<result>` entry: the result and the `header.from` it names.
struct DmarcResult {
    result: String,
    header_from: Option<String>,
}

fn dmarc_results(header: &str) -> Vec<DmarcResult> {
    let cleaned = strip_comments(header);
    let mut found = Vec::new();
    for part in split_semicolons(&cleaned).into_iter().skip(1) {
        let mut tokens = part.split_whitespace();
        let Some((method, result)) = tokens.next().and_then(|t| t.split_once('=')) else {
            continue;
        };
        if method
            .split('/')
            .next()
            .unwrap_or_default()
            .trim()
            .to_ascii_lowercase()
            != "dmarc"
        {
            continue;
        }
        let header_from = tokens
            .filter_map(|t| t.split_once('='))
            .find(|(k, _)| k.eq_ignore_ascii_case("header.from"))
            .map(|(_, v)| {
                v.trim_matches('"')
                    .trim_end_matches('.')
                    .to_ascii_lowercase()
            });
        found.push(DmarcResult {
            result: result.trim().trim_matches('"').to_ascii_lowercase(),
            header_from,
        });
    }
    found
}

/// Whether the receiving server's `Authentication-Results` says `dmarc=pass`
/// for `from_domain` (organizational alignment: `header.from` and the `From`
/// domain share their registrable domain).
///
/// `auth_results` are the header values topmost first. Only the topmost
/// applicable one is read: the receiving server prepends its own, so anything
/// below it may be the sender's. With `authserv`, headers written under another
/// authserv-id (same registrable domain counts as the same) are skipped first.
/// Every `dmarc` entry in that header must pass; no entry, `none`, `fail`,
/// `temperror`, `bestguesspass` and the rest are not a pass.
pub fn dmarc_pass(auth_results: &[String], from_domain: &str, authserv: Option<&str>) -> bool {
    let Some(from_org) = registrable_domain(from_domain) else {
        return false;
    };
    let same_server = |header: &str| match authserv {
        None => true,
        Some(expected) => {
            let id = authserv_id(header);
            let expected = expected.trim().to_ascii_lowercase();
            id == expected
                || registrable_domain(&id)
                    .is_some_and(|a| registrable_domain(&expected).is_some_and(|b| a == b))
        }
    };
    let Some(top) = auth_results.iter().find(|h| same_server(h)) else {
        return false;
    };
    let results = dmarc_results(top);
    !results.is_empty()
        && results.iter().all(|r| {
            r.result == "pass"
                && r.header_from
                    .as_deref()
                    .and_then(registrable_domain)
                    .is_some_and(|d| d == from_org)
        })
}

/// What the receiving server vouched for about one message's sender, and where
/// the message lives. Both trust and brand logos need a pass **and** a folder
/// that is not Junk.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SenderCheck {
    from_domain: Option<String>,
    dmarc_pass: bool,
    in_junk: bool,
}

impl SenderCheck {
    /// From the raw header block (or whole raw message): the `From` domain and
    /// the `Authentication-Results` verdict. `in_junk` is whether the message
    /// is in the account's resolved Junk folder.
    pub fn from_headers(raw: &[u8], in_junk: bool, authserv: Option<&str>) -> Self {
        let from_domain = from_domain(raw);
        let dmarc_pass = from_domain.as_deref().is_some_and(|d| {
            dmarc_pass(&header_values(raw, "authentication-results"), d, authserv)
        });
        Self {
            from_domain,
            dmarc_pass,
            in_junk,
        }
    }

    /// Nothing is known (the header could not be fetched): never verified.
    pub fn unverified(in_junk: bool) -> Self {
        Self {
            from_domain: None,
            dmarc_pass: false,
            in_junk,
        }
    }

    /// The authenticated `From` domain, when the message passed.
    pub fn authenticated_domain(&self) -> Option<&str> {
        if self.verified() {
            self.from_domain.as_deref()
        } else {
            None
        }
    }

    /// `dmarc=pass` for the `From` domain and not in Junk.
    pub fn verified(&self) -> bool {
        self.dmarc_pass && !self.in_junk && self.from_domain.is_some()
    }
}

const FILE_NAME: &str = "trusted_senders.json";

/// Lowercases and validates a sender address.
pub fn normalize_email(email: &str) -> AppResult<String> {
    let email = email.trim().to_lowercase();
    match email.split_once('@') {
        Some((local, domain))
            if !local.is_empty()
                && !domain.is_empty()
                && !domain.contains('@')
                && !email.chars().any(|c| c.is_whitespace() || c.is_control()) =>
        {
            Ok(email)
        }
        _ => Err(AppError::Invalid("Enter a valid email address".into())),
    }
}

pub struct TrustedSenders {
    path: PathBuf,
    /// Serializes read-modify-write cycles.
    lock: Mutex<()>,
}

impl TrustedSenders {
    pub fn new(dir: &Path) -> Self {
        Self {
            path: dir.join(FILE_NAME),
            lock: Mutex::new(()),
        }
    }

    fn read(&self) -> AppResult<Vec<String>> {
        let raw = match std::fs::read(&self.path) {
            Ok(raw) => raw,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
            Err(e) => return Err(AppError::Storage(format!("{FILE_NAME} is unreadable: {e}"))),
        };
        serde_json::from_slice(&raw)
            .map_err(|e| AppError::Storage(format!("{FILE_NAME} is unreadable: {e}")))
    }

    fn write(&self, list: &[String]) -> AppResult<()> {
        let json = serde_json::to_vec_pretty(list).map_err(|e| AppError::Storage(e.to_string()))?;
        write_atomic(&self.path, &json)
    }

    /// The trusted addresses, sorted; a missing file means none yet.
    pub fn list(&self) -> AppResult<Vec<String>> {
        let _guard = self.lock.lock().unwrap_or_else(|e| e.into_inner());
        self.read()
    }

    /// Adds an address; adding one already trusted changes nothing.
    pub fn add(&self, email: &str) -> AppResult<()> {
        let email = normalize_email(email)?;
        let _guard = self.lock.lock().unwrap_or_else(|e| e.into_inner());
        let mut list = self.read()?;
        if list.contains(&email) {
            return Ok(());
        }
        list.push(email);
        list.sort();
        self.write(&list)
    }

    /// The trusted addresses that this message may use: the whole list's
    /// entries on the message's `From` domain when the message is verified
    /// (`dmarc=pass`, not Junk), none otherwise. Callers hand this list to the
    /// renderer instead of [`list`](Self::list).
    pub fn honored(&self, check: &SenderCheck) -> AppResult<Vec<String>> {
        let Some(domain) = check.authenticated_domain() else {
            return Ok(Vec::new());
        };
        let suffix = format!("@{domain}");
        Ok(self
            .list()?
            .into_iter()
            .filter(|e| e.ends_with(&suffix))
            .collect())
    }

    /// Removes an address; removing one that is not trusted changes nothing.
    pub fn remove(&self, email: &str) -> AppResult<()> {
        let email = normalize_email(email)?;
        let _guard = self.lock.lock().unwrap_or_else(|e| e.into_inner());
        let mut list = self.read()?;
        let before = list.len();
        list.retain(|e| *e != email);
        if list.len() == before {
            return Ok(());
        }
        self.write(&list)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct TempDir(PathBuf);

    impl TempDir {
        fn new() -> Self {
            let dir = std::env::temp_dir().join(format!("mindy-test-{}", uuid::Uuid::new_v4()));
            std::fs::create_dir_all(&dir).unwrap();
            Self(dir)
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn missing_file_lists_nothing() {
        let dir = TempDir::new();
        assert_eq!(
            TrustedSenders::new(&dir.0).list().unwrap(),
            Vec::<String>::new()
        );
    }

    #[test]
    fn trusted_senders_round_trip_through_the_file() {
        let dir = TempDir::new();
        let store = TrustedSenders::new(&dir.0.join("nested"));
        store.add("bob@example.com").unwrap();
        store.add("ana@example.com").unwrap();
        let reopened = TrustedSenders::new(&dir.0.join("nested"));
        assert_eq!(
            reopened.list().unwrap(),
            vec!["ana@example.com", "bob@example.com"]
        );
        reopened.remove("ana@example.com").unwrap();
        assert_eq!(store.list().unwrap(), vec!["bob@example.com"]);
        // No temporary file is left behind.
        let names: Vec<_> = std::fs::read_dir(dir.0.join("nested"))
            .unwrap()
            .map(|e| e.unwrap().file_name().into_string().unwrap())
            .collect();
        assert_eq!(names, vec![FILE_NAME.to_string()]);
    }

    #[test]
    fn emails_are_case_insensitive_and_deduplicated() {
        let dir = TempDir::new();
        let store = TrustedSenders::new(&dir.0);
        store.add("Ana@Example.com").unwrap();
        store.add(" ana@example.COM ").unwrap();
        assert_eq!(store.list().unwrap(), vec!["ana@example.com"]);
        store.remove("ANA@example.com").unwrap();
        assert!(store.list().unwrap().is_empty());
    }

    #[test]
    fn rejected_email_leaves_the_file_unchanged() {
        let dir = TempDir::new();
        let store = TrustedSenders::new(&dir.0);
        store.add("ana@example.com").unwrap();
        let before = std::fs::read(dir.0.join(FILE_NAME)).unwrap();
        for bad in [
            "",
            "no-at",
            "@example.com",
            "a@",
            "a b@example.com",
            "a@b@c",
        ] {
            let err = store.add(bad).unwrap_err();
            assert_eq!(err.to_string(), "Enter a valid email address", "{bad}");
            assert!(store.remove(bad).is_err());
        }
        assert_eq!(std::fs::read(dir.0.join(FILE_NAME)).unwrap(), before);
    }

    fn msg(auth: &[&str], from: &str) -> Vec<u8> {
        // Headers are listed topmost first, like a received message.
        let mut raw = String::new();
        for a in auth {
            raw.push_str(&format!("Authentication-Results: {a}\r\n"));
        }
        raw.push_str(&format!("From: {from}\r\nSubject: hi\r\n\r\nAuthentication-Results: x; dmarc=pass header.from=example.com\r\n"));
        raw.into_bytes()
    }

    const PASS: &str = "mx.google.com; dkim=pass header.i=@example.com; dmarc=pass (p=REJECT sp=REJECT dis=NONE) header.from=example.com";

    #[test]
    fn dmarc_pass_fail_and_none_are_told_apart() {
        let check = |auth: &[&str]| {
            SenderCheck::from_headers(&msg(auth, "Ana <ana@example.com>"), false, None)
        };
        assert!(check(&[PASS]).verified());
        assert_eq!(check(&[PASS]).authenticated_domain(), Some("example.com"));
        for (label, header) in [
            (
                "fail",
                "mx.google.com; dmarc=fail (p=REJECT) header.from=example.com",
            ),
            ("none", "mx.google.com; dmarc=none header.from=example.com"),
            (
                "temperror",
                "mx.google.com; dmarc=temperror header.from=example.com",
            ),
            (
                "bestguesspass",
                "mx.google.com; dmarc=bestguesspass header.from=example.com",
            ),
            (
                "no dmarc method",
                "mx.google.com; spf=pass smtp.mailfrom=example.com; dkim=pass header.d=example.com",
            ),
            ("no header.from", "mx.google.com; dmarc=pass"),
            (
                "other domain",
                "mx.google.com; dmarc=pass header.from=evil.test",
            ),
            (
                "suffix lookalike",
                "mx.google.com; dmarc=pass header.from=notexample.com",
            ),
            (
                "one of two fails",
                "mx.google.com; dmarc=pass header.from=example.com; dmarc=fail header.from=example.com",
            ),
        ] {
            let c = check(&[header]);
            assert!(!c.verified(), "{label}");
            assert_eq!(c.authenticated_domain(), None, "{label}");
        }
        assert!(!check(&[]).verified(), "no Authentication-Results at all");
    }

    #[test]
    fn parsing_handles_case_comments_folding_and_quotes() {
        let raw = b"Authentication-Results: MX.Example.NET (a;b) 1;\r\n\tdkim=pass;\r\n\tDMARC=PASS (p=none; dis=none) header.from=\"Example.COM\"\r\nFrom: =?utf-8?q?Ana?= <ana@Example.com>\r\n\r\nbody";
        let c = SenderCheck::from_headers(raw, false, None);
        assert!(c.verified());
        assert_eq!(c.authenticated_domain(), Some("example.com"));
        // Organizational alignment: a subdomain on either side still aligns.
        let sub = msg(
            &["mx.example.net; dmarc=pass header.from=mail.example.com"],
            "ana@example.com",
        );
        assert!(SenderCheck::from_headers(&sub, false, None).verified());
        let sub = msg(
            &["mx.example.net; dmarc=pass header.from=example.com"],
            "ana@news.example.com",
        );
        assert!(SenderCheck::from_headers(&sub, false, None).verified());
        // Similar header names are not Authentication-Results.
        let arc = b"ARC-Authentication-Results: i=1; mx; dmarc=pass header.from=example.com\r\nFrom: a@example.com\r\n\r\n";
        assert!(!SenderCheck::from_headers(arc, false, None).verified());
    }

    #[test]
    fn only_the_topmost_header_from_the_receiving_server_counts() {
        // The server's own header (topmost) says fail; the sender wrote a pass underneath.
        let spoofed = msg(
            &[
                "mx.google.com; dmarc=fail header.from=example.com",
                "mx.google.com; dmarc=pass header.from=example.com",
            ],
            "ana@example.com",
        );
        assert!(!SenderCheck::from_headers(&spoofed, false, None).verified());
        // The server vouched for spf only; a pass underneath is the sender's.
        let missing = msg(
            &[
                "mx.google.com; spf=pass smtp.mailfrom=example.com",
                "mx.google.com; dmarc=pass header.from=example.com",
            ],
            "ana@example.com",
        );
        assert!(!SenderCheck::from_headers(&missing, false, None).verified());
        // A real pass on top, junk underneath: still a pass.
        let real = msg(
            &[PASS, "mx.google.com; dmarc=fail header.from=example.com"],
            "ana@example.com",
        );
        assert!(SenderCheck::from_headers(&real, false, None).verified());
        // The body's lookalike header (after the blank line) is never read.
        let body_only = b"From: ana@example.com\r\n\r\nAuthentication-Results: x; dmarc=pass header.from=example.com\r\n";
        assert!(!SenderCheck::from_headers(body_only, false, None).verified());
    }

    #[test]
    fn a_known_authserv_id_skips_headers_written_by_other_systems() {
        let raw = msg(
            &[
                "evil.example.net; dmarc=pass header.from=example.com",
                "mx.google.com; dmarc=fail header.from=example.com",
            ],
            "ana@example.com",
        );
        // Without the id the topmost (foreign) header wins; with it, only Google's is read.
        assert!(SenderCheck::from_headers(&raw, false, None).verified());
        assert!(!SenderCheck::from_headers(&raw, false, Some("mx.google.com")).verified());
        let good = msg(
            &["evil.example.net; dmarc=pass header.from=example.com", PASS],
            "ana@example.com",
        );
        assert!(SenderCheck::from_headers(&good, false, Some("MX.GOOGLE.COM")).verified());
        assert!(
            SenderCheck::from_headers(&good, false, Some("smtp.google.com")).verified(),
            "same registrable domain"
        );
        assert!(!SenderCheck::from_headers(&good, false, Some("other.example.org")).verified());
    }

    #[test]
    fn the_from_header_must_be_one_address_with_a_real_domain() {
        for from in ["ana@localhost", "nobody", ""] {
            assert!(
                !SenderCheck::from_headers(&msg(&[PASS], from), false, None).verified(),
                "{from:?}"
            );
        }
        let two = b"Authentication-Results: mx; dmarc=pass header.from=example.com\r\nFrom: a@example.com\r\nFrom: b@other.test\r\n\r\n";
        assert!(!SenderCheck::from_headers(two, false, None).verified());
        assert_eq!(
            from_domain(&msg(&[], "\"x@evil.test\" <real@Example.com>")).as_deref(),
            Some("example.com")
        );
        assert!(!SenderCheck::unverified(false).verified());
    }

    #[test]
    fn junk_is_never_verified_even_with_a_pass() {
        let raw = msg(&[PASS], "ana@example.com");
        assert!(SenderCheck::from_headers(&raw, false, None).verified());
        let junk = SenderCheck::from_headers(&raw, true, None);
        assert!(!junk.verified());
        assert_eq!(junk.authenticated_domain(), None);
    }

    #[test]
    fn trust_is_honored_only_for_a_verified_message_on_the_senders_domain() {
        let dir = TempDir::new();
        let store = TrustedSenders::new(&dir.0);
        store.add("ana@example.com").unwrap();
        store.add("bob@other.test").unwrap();
        let before = std::fs::read(dir.0.join(FILE_NAME)).unwrap();
        let pass = msg(&[PASS], "ana@example.com");
        assert_eq!(
            store
                .honored(&SenderCheck::from_headers(&pass, false, None))
                .unwrap(),
            vec!["ana@example.com"]
        );
        // Spoofed or unauthenticated: treated as untrusted.
        let fail = msg(
            &["mx.google.com; dmarc=fail header.from=example.com"],
            "ana@example.com",
        );
        assert!(
            store
                .honored(&SenderCheck::from_headers(&fail, false, None))
                .unwrap()
                .is_empty()
        );
        assert!(
            store
                .honored(&SenderCheck::from_headers(
                    &msg(&[], "ana@example.com"),
                    false,
                    None
                ))
                .unwrap()
                .is_empty()
        );
        assert!(
            store
                .honored(&SenderCheck::unverified(false))
                .unwrap()
                .is_empty()
        );
        // Never in Junk.
        assert!(
            store
                .honored(&SenderCheck::from_headers(&pass, true, None))
                .unwrap()
                .is_empty()
        );
        // The list itself is untouched by any of this.
        assert_eq!(
            store.list().unwrap(),
            vec!["ana@example.com", "bob@other.test"]
        );
        assert_eq!(std::fs::read(dir.0.join(FILE_NAME)).unwrap(), before);
    }

    #[test]
    fn corrupt_file_is_an_error_and_is_not_overwritten() {
        let dir = TempDir::new();
        std::fs::write(dir.0.join(FILE_NAME), b"{not json").unwrap();
        let store = TrustedSenders::new(&dir.0);
        assert!(
            store
                .list()
                .unwrap_err()
                .to_string()
                .contains("trusted_senders.json is unreadable")
        );
        assert!(store.add("ana@example.com").is_err());
        assert_eq!(std::fs::read(dir.0.join(FILE_NAME)).unwrap(), b"{not json");
    }
}
