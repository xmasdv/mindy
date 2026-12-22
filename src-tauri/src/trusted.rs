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
//! Which header counts: only one that carries the account's authserv-id (the
//! name the receiving server puts first in its own `Authentication-Results`).
//! Of those, the topmost is read; lower ones may have been written by the
//! sender. A header without an id (first token `spf=pass`) never counts. The
//! id is learned per account ([`AuthservLearner`]) only from new INBOX mail the
//! watcher sees; while it is unknown nothing is verified. A `From` with more
//! than one address is never verified. Residual limit, documented in
//! `docs/SECURITY.md`: a server that adds no header of its own while a sender
//! forges one carrying the learned id cannot be told apart.

use std::path::{Path, PathBuf};
use std::sync::Mutex;

use serde::{Deserialize, Serialize};

use crate::error::{AppError, AppResult, invalid};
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
/// exactly one `From` header, when that header holds more than one address (or
/// a group), or when its address has no usable domain. A message that names
/// several senders is never verified: the interface shows only the first.
pub fn from_domain(raw: &[u8]) -> Option<String> {
    let address = from_address(raw)?;
    address.rsplit_once('@').map(|(_, host)| host.to_owned())
}

/// The one `From` address of a message (lowercase), under the rules of
/// [`from_domain`]; `None` when there is not exactly one usable address.
pub fn from_address(raw: &[u8]) -> Option<String> {
    let mut from = header_values(raw, "from");
    if from.len() != 1 {
        return None;
    }
    let value = from.remove(0);
    // Comments and quoted display names cannot hold the address; without them
    // a single address has exactly one `@` and no list or group separators.
    let bare = strip_quoted(&strip_comments(&value));
    if bare.matches('@').count() != 1 || bare.contains([',', ';', ':']) {
        return None;
    }
    let address = match (bare.find('<'), bare.rfind('>')) {
        (Some(open), Some(close)) if open < close => &bare[open + 1..close],
        _ => bare.split_whitespace().find(|t| t.contains('@'))?,
    };
    let (local, host) = address.trim().rsplit_once('@')?;
    let host = host.trim().trim_end_matches('.').to_ascii_lowercase();
    registrable_domain(&host)?;
    Some(format!("{}@{host}", local.trim().to_ascii_lowercase()))
}

/// Removes every quoted string (`"like this"`, with escapes).
fn strip_quoted(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let (mut quoted, mut escaped) = (false, false);
    for c in text.chars() {
        match c {
            _ if escaped => escaped = false,
            '\\' if quoted => escaped = true,
            '"' => quoted = !quoted,
            _ if !quoted => out.push(c),
            _ => {}
        }
    }
    out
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

/// The authserv-id of an `Authentication-Results` value (lowercase). `None`
/// when the header has none: a first token containing `=` is a result
/// (`spf=pass`), the id-less form some servers write, and anyone can forge it.
fn authserv_id(header: &str) -> Option<String> {
    let cleaned = strip_comments(header);
    let first = split_semicolons(&cleaned)
        .into_iter()
        .next()
        .unwrap_or_default();
    let token = first.split_whitespace().next().unwrap_or_default();
    if token.contains('=') {
        return None;
    }
    let id = token.trim_matches('"').to_ascii_lowercase();
    (!id.is_empty()).then_some(id)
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
        if !method
            .split('/')
            .next()
            .unwrap_or_default()
            .trim()
            .eq_ignore_ascii_case("dmarc")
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
/// counts, and only when its authserv-id is `authserv` (the account's,
/// case-insensitive): an id-less or foreign topmost header, or none at all,
/// is never a pass, and lower headers are never searched. `None` (id not
/// learned yet) is never a pass. Every `dmarc` entry in that header must pass; no entry, `none`,
/// `fail`, `temperror`, `bestguesspass` and the rest are not a pass.
pub fn dmarc_pass(auth_results: &[String], from_domain: &str, authserv: Option<&str>) -> bool {
    let (Some(from_org), Some(expected)) = (registrable_domain(from_domain), authserv) else {
        return false;
    };
    let expected = expected.trim().to_ascii_lowercase();
    let Some(top) = auth_results
        .first()
        .filter(|h| !expected.is_empty() && authserv_id(h).as_deref() == Some(expected.as_str()))
    else {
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

/// Locates the first `<` outside quoted strings and RFC 5322 comments.
fn find_angle_open(text: &str) -> Option<usize> {
    let mut depth = 0usize;
    let mut quoted = false;
    let mut escaped = false;
    for (idx, c) in text.char_indices() {
        if escaped {
            escaped = false;
            continue;
        }
        match c {
            '\\' if quoted || depth > 0 => escaped = true,
            '"' if depth == 0 => quoted = !quoted,
            '(' if !quoted => depth += 1,
            ')' if !quoted && depth > 0 => depth -= 1,
            '<' if !quoted && depth == 0 => return Some(idx),
            _ => {}
        }
    }
    None
}

/// Strips unescaped double quotes and unescapes backslash-escaped characters in
/// a display name.
fn unquote_display_name(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut escaped = false;
    for c in text.chars() {
        if escaped {
            out.push(c);
            escaped = false;
            continue;
        }
        match c {
            '\\' => escaped = true,
            '"' => {}
            _ => out.push(c),
        }
    }
    out
}

/// Extracts the angle-bracketed sender address of a single `From:` header even
/// when the display name before `<addr>` contains an unquoted `@`. Multi-address
/// or group `From:` headers return `None`.
fn parse_single_angle_address(value: &str) -> Option<String> {
    let bare = strip_quoted(&strip_comments(value));
    if bare.contains([',', ';', ':']) {
        return None;
    }
    let open = find_angle_open(value)?;
    let rest = &value[open + 1..];
    let close = rest.find('>')?;
    let address = rest[..close].trim();
    let (local, host) = address.rsplit_once('@')?;
    let local = local.trim();
    if local.is_empty()
        || local.contains('@')
        || local.chars().any(|c| c.is_whitespace() || c.is_control())
    {
        return None;
    }
    let host = host.trim().trim_end_matches('.').to_ascii_lowercase();
    registrable_domain(&host)?;
    Some(format!("{}@{host}", local.to_ascii_lowercase()))
}

/// Detects a display-name spoof on the single `From:` header: when the display
/// name before `<addr>` contains an email address different from the actual
/// sender address, returns `Some((shown, actual))` (both lowercase).
pub fn display_name_spoof(raw: &[u8]) -> Option<(String, String)> {
    let mut from = header_values(raw, "from");
    if from.len() != 1 {
        return None;
    }
    let value = from.remove(0);
    let actual = from_address(raw).or_else(|| parse_single_angle_address(&value))?;
    let open = find_angle_open(&value)?;
    let display_raw = value[..open].trim();
    if display_raw.is_empty() {
        return None;
    }
    let unquoted = unquote_display_name(display_raw);
    let decoded = if unquoted.contains("=?") {
        crate::imap::decode_header_value(unquoted.as_bytes())
    } else {
        unquoted
    };
    for token in decoded.split(|c: char| {
        c.is_whitespace()
            || matches!(
                c,
                '"' | '\'' | '(' | ')' | '<' | '>' | '[' | ']' | ',' | ';' | ':'
            )
    }) {
        let Some((local, host)) = token.split_once('@') else {
            continue;
        };
        if local.is_empty() || host.contains('@') || local.chars().any(char::is_control) {
            continue;
        }
        let host = host.trim_end_matches('.').to_ascii_lowercase();
        if registrable_domain(&host).is_none() {
            continue;
        }
        let shown = format!("{}@{host}", local.to_ascii_lowercase());
        if shown != actual {
            return Some((shown, actual));
        }
    }
    None
}

/// Whether the topmost `Authentication-Results` header carries at least one
/// `method=result` entry (empty, malformed, or `none`-only headers yield
/// `false`, which maps to `SenderState::Unknown`).
fn has_auth_results(results: &[String]) -> bool {
    let Some(top) = results.first() else {
        return false;
    };
    let cleaned = strip_comments(top);
    let parts = split_semicolons(&cleaned);
    let start = usize::from(authserv_id(top).is_some());
    parts.iter().skip(start).any(|part| {
        part.split_whitespace()
            .next()
            .and_then(|t| t.split_once('='))
            .is_some_and(|(method, result)| {
                !method.trim().is_empty() && !result.trim().trim_matches('"').is_empty()
            })
    })
}

fn clean_domain_value(value: &str) -> String {
    value
        .trim_matches(['"', '<', '>'])
        .trim_end_matches('.')
        .to_ascii_lowercase()
}

fn clean_domain_from_identity(value: &str) -> Option<String> {
    let trimmed = value.trim_matches(['"', '<', '>']);
    let domain = match trimmed.rsplit_once('@') {
        Some((_, host)) => host,
        None => trimmed,
    };
    let domain = domain.trim_end_matches('.').to_ascii_lowercase();
    (!domain.is_empty()).then_some(domain)
}

/// Returns the authenticated domain from a passing DKIM or SPF result in the
/// topmost `Authentication-Results` header (when its authserv-id matches
/// `authserv`) if its registrable domain differs from `from_domain`.
/// Prefers DKIM over SPF; returns `None` when no passing method vouches for a
/// different registrable domain.
fn via_authenticated_domain(
    auth_results: &[String],
    from_domain: &str,
    authserv: Option<&str>,
) -> Option<String> {
    let (from_org, expected) = (registrable_domain(from_domain)?, authserv?);
    let expected = expected.trim().to_ascii_lowercase();
    let top = auth_results
        .first()
        .filter(|h| !expected.is_empty() && authserv_id(h).as_deref() == Some(expected.as_str()))?;
    let cleaned = strip_comments(top);
    let mut spf_via: Option<String> = None;
    for part in split_semicolons(&cleaned).into_iter().skip(1) {
        let mut tokens = part.split_whitespace();
        let Some((method, result)) = tokens.next().and_then(|t| t.split_once('=')) else {
            continue;
        };
        if !result.trim().trim_matches('"').eq_ignore_ascii_case("pass") {
            continue;
        }
        let method_name = method.split('/').next().unwrap_or_default().trim();
        let props: Vec<(&str, &str)> = tokens.filter_map(|t| t.split_once('=')).collect();
        if method_name.eq_ignore_ascii_case("dkim") {
            let domain = props
                .iter()
                .find(|(k, _)| k.eq_ignore_ascii_case("header.d"))
                .map(|(_, v)| clean_domain_value(v))
                .or_else(|| {
                    props
                        .iter()
                        .find(|(k, _)| k.eq_ignore_ascii_case("header.i"))
                        .and_then(|(_, v)| clean_domain_from_identity(v))
                });
            if let Some(d) = domain
                && registrable_domain(&d).is_some_and(|org| org != from_org)
            {
                return Some(d);
            }
        } else if method_name.eq_ignore_ascii_case("spf") && spf_via.is_none() {
            let domain = props
                .iter()
                .find(|(k, _)| k.eq_ignore_ascii_case("smtp.mailfrom"))
                .and_then(|(_, v)| clean_domain_from_identity(v))
                .or_else(|| {
                    props
                        .iter()
                        .find(|(k, _)| k.eq_ignore_ascii_case("smtp.helo"))
                        .map(|(_, v)| clean_domain_value(v))
                });
            if let Some(d) = domain
                && registrable_domain(&d).is_some_and(|org| org != from_org)
            {
                spf_via = Some(d);
            }
        }
    }
    spf_via
}

/// The sender state shown in the list and the reader. It is settled from the
/// same inputs as the sender verdict.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
#[cfg_attr(test, derive(ts_rs::TS))]
pub enum SenderState {
    Verified {
        domain: String,
    },
    Unverified {
        #[serde(rename = "fromDomain")]
        from_domain: Option<String>,
    },
    Via {
        #[serde(rename = "fromDomain")]
        from_domain: String,
        #[serde(rename = "viaDomain")]
        via_domain: String,
    },
    Spoofed {
        shown: String,
        actual: String,
    },
    #[default]
    Unknown,
}

/// What the receiving server vouched for about one message's sender, and where
/// the message lives. Both trust and brand logos need a pass **and** a folder
/// that is not Junk.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SenderCheck {
    from_domain: Option<String>,
    /// The one `From` address the verdict was computed for (lowercase).
    address: Option<String>,
    dmarc_pass: bool,
    /// Authenticated domain from passing DKIM/SPF when different from `from_domain`.
    via_domain: Option<String>,
    /// Display-name spoof `(shown, actual)` when the `From:` display name shows another address.
    spoof: Option<(String, String)>,
    in_junk: bool,
    /// The raw message carries a non-empty `Authentication-Results` header with at least one result.
    has_results: bool,
    /// The account's authserv-id is known, so results can be read at all.
    learned: bool,
    /// What the message says about the receiving server's authserv-id, for the
    /// watcher's learning (see `authserv_sample`).
    sample: Option<(String, String)>,
}

impl SenderCheck {
    /// From the raw header block (or whole raw message): the `From` domain and
    /// the `Authentication-Results` verdict. `in_junk` is whether the message
    /// is in the account's resolved Junk folder. `authserv` is the account's
    /// learned authserv-id; `None` means unverified.
    pub fn from_headers(raw: &[u8], in_junk: bool, authserv: Option<&str>) -> Self {
        let address = from_address(raw);
        let from_domain = from_domain(raw);
        let results = header_values(raw, "authentication-results");
        let dmarc_pass = from_domain
            .as_deref()
            .is_some_and(|d| dmarc_pass(&results, d, authserv));
        let via_domain = (!dmarc_pass)
            .then(|| {
                from_domain
                    .as_deref()
                    .and_then(|d| via_authenticated_domain(&results, d, authserv))
            })
            .flatten();
        Self {
            from_domain,
            address,
            dmarc_pass,
            via_domain,
            spoof: display_name_spoof(raw),
            in_junk,
            has_results: has_auth_results(&results),
            learned: authserv.is_some_and(|id| !id.trim().is_empty()),
            sample: authserv_sample(raw),
        }
    }

    /// Nothing is known (the header could not be fetched): never verified.
    pub fn unverified(in_junk: bool) -> Self {
        Self {
            from_domain: None,
            address: None,
            dmarc_pass: false,
            via_domain: None,
            spoof: None,
            in_junk,
            has_results: false,
            learned: false,
            sample: None,
        }
    }

    /// The `From` address this verdict was computed for (lowercase).
    pub fn address(&self) -> Option<&str> {
        self.address.as_deref()
    }

    /// The verdict for the address the interface shows (`displayed`, the
    /// first `From` address of the envelope): kept only when it is exactly
    /// the address the headers were judged for (case-insensitive), otherwise
    /// the message is unverified.
    #[must_use]
    pub fn for_displayed(mut self, displayed: Option<&str>) -> Self {
        let same = matches!(
            (self.address.as_deref(), displayed),
            (Some(a), Some(d)) if a.eq_ignore_ascii_case(d.trim())
        );
        if !same {
            self.dmarc_pass = false;
            self.via_domain = None;
        }
        self
    }

    /// The sample this message gives the watcher's authserv-id learning.
    pub fn authserv_sample(&self) -> Option<&(String, String)> {
        self.sample.as_ref()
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

    /// The state for the list and reader.
    ///
    /// Order of precedence:
    /// 1. Junk is always `Unknown` (never shown in Junk).
    /// 2. Display-name spoof wins over every auth state (even `Verified`).
    /// 3. Missing/malformed `Authentication-Results`, or an unlearned
    ///    authserv-id, is `Unknown`.
    /// 4. `Verified` holds if and only if [`verified`](Self::verified) holds
    ///    (when not spoofed).
    /// 5. Passing DKIM/SPF for another registrable domain is `Via`.
    /// 6. Any other results are `Unverified`.
    pub fn state(&self) -> SenderState {
        if self.in_junk {
            return SenderState::Unknown;
        }
        if let Some((shown, actual)) = &self.spoof {
            return SenderState::Spoofed {
                shown: shown.clone(),
                actual: actual.clone(),
            };
        }
        if !self.has_results || !self.learned {
            return SenderState::Unknown;
        }
        if let Some(domain) = self.authenticated_domain() {
            return SenderState::Verified {
                domain: domain.to_owned(),
            };
        }
        if let (Some(from_domain), Some(via_domain)) = (&self.from_domain, &self.via_domain) {
            return SenderState::Via {
                from_domain: from_domain.clone(),
                via_domain: via_domain.clone(),
            };
        }
        SenderState::Unverified {
            from_domain: self.from_domain.clone(),
        }
    }
}

/// Messages the watcher must have seen before an authserv-id is adopted.
const LEARN_MIN_MESSAGES: usize = 5;
/// Distinct sender organisational domains those messages must come from.
const LEARN_MIN_DOMAINS: usize = 3;

/// One new-mail sample for [`learn_authserv`]: the `From` organisational domain
/// and the authserv-id of the topmost `Authentication-Results` header. `None`
/// when the message has no usable `From` or no such header.
pub(crate) fn authserv_sample(raw: &[u8]) -> Option<(String, String)> {
    let org = registrable_domain(&from_domain(raw)?)?;
    let top = header_values(raw, "authentication-results")
        .into_iter()
        .next()?;
    authserv_id(&top).map(|id| (org, id))
}

/// The account's authserv-id, learned from new mail: at least
/// [`LEARN_MIN_MESSAGES`] samples from at least [`LEARN_MIN_DOMAINS`] distinct
/// sender organisational domains, all with the same authserv-id (compared
/// case-insensitively). Different domains agreeing on one id means the id
/// belongs to the receiving server and not to any one sender; anything less
/// (or any disagreement) learns nothing.
pub(crate) fn learn_authserv(samples: &[(String, String)]) -> Option<String> {
    if samples.len() < LEARN_MIN_MESSAGES {
        return None;
    }
    let id = samples[0].1.trim().to_ascii_lowercase();
    if id.is_empty()
        || samples
            .iter()
            .any(|(_, s)| s.trim().to_ascii_lowercase() != id)
    {
        return None;
    }
    let domains: std::collections::HashSet<String> = samples
        .iter()
        .map(|(d, _)| d.trim().to_ascii_lowercase())
        .filter(|d| !d.is_empty())
        .collect();
    (domains.len() >= LEARN_MIN_DOMAINS).then_some(id)
}

/// Most samples the watcher keeps while it waits for the rule to be met.
const LEARN_KEEP: usize = 50;

/// The watcher's per-account accumulation of new-mail samples. It lives as long
/// as the watcher, so the rule (see [`learn_authserv`]) can be met over several
/// checks. Listings never feed it: only mail newly delivered to the INBOX after
/// the watcher started does.
#[derive(Debug, Default)]
pub struct AuthservLearner {
    samples: Vec<(String, String)>,
    /// The folder generation and highest UID already counted: a batch the
    /// watcher fetches again (it stays pending) is not counted twice.
    counted: Option<(Option<u32>, u32)>,
}

impl AuthservLearner {
    /// Counts the newly delivered messages of one watcher check, each as
    /// `(uid_validity, uid, sample)`, oldest first. Messages at or below the
    /// UID already counted are skipped; another UIDVALIDITY starts over.
    /// Returns the id once the rule is met.
    pub fn observe_mail<'a>(
        &mut self,
        mail: impl IntoIterator<Item = (Option<u32>, u32, Option<&'a (String, String)>)>,
    ) -> Option<String> {
        let mut samples = Vec::new();
        for (validity, uid, sample) in mail {
            match self.counted {
                Some((v, top)) if v == validity && uid <= top => continue,
                Some((v, _)) if v != validity => {
                    self.samples.clear();
                    samples.clear();
                }
                _ => {}
            }
            self.counted = Some((validity, uid));
            samples.extend(sample.cloned());
        }
        self.observe(&samples)
    }

    /// Adds `samples`. A sample whose id differs from the accumulated one
    /// resets the accumulation (it restarts from that sample). Returns the id
    /// once the rule is met, and forgets the samples.
    pub fn observe(&mut self, samples: &[(String, String)]) -> Option<String> {
        for sample in samples {
            let id = sample.1.trim().to_ascii_lowercase();
            if self
                .samples
                .first()
                .is_some_and(|(_, first)| first.trim().to_ascii_lowercase() != id)
            {
                self.samples.clear();
            }
            self.samples.push(sample.clone());
        }
        if self.samples.len() > LEARN_KEEP {
            let extra = self.samples.len() - LEARN_KEEP;
            self.samples.drain(..extra);
        }
        let learned = learn_authserv(&self.samples);
        if learned.is_some() {
            self.samples.clear();
        }
        learned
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
        _ => Err(AppError::rejected(
            invalid::EMAIL_INVALID,
            "Enter a valid email address",
        )),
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
        let _guard = crate::state::lock(&self.lock);
        self.read()
    }

    /// Adds an address; adding one already trusted changes nothing.
    pub fn add(&self, email: &str) -> AppResult<()> {
        let email = normalize_email(email)?;
        let _guard = crate::state::lock(&self.lock);
        let mut list = self.read()?;
        if list.contains(&email) {
            return Ok(());
        }
        list.push(email);
        list.sort();
        self.write(&list)
    }

    /// The trusted addresses that this message may use: the entry equal to
    /// the very address the verdict was computed for, when the message is
    /// verified (`dmarc=pass`, not Junk), none otherwise. Callers hand this list to the
    /// renderer instead of [`list`](Self::list).
    pub fn honored(&self, check: &SenderCheck) -> AppResult<Vec<String>> {
        let (Some(_), Some(address)) = (check.authenticated_domain(), check.address()) else {
            return Ok(Vec::new());
        };
        Ok(self.list()?.into_iter().filter(|e| e == address).collect())
    }

    /// Removes an address; removing one that is not trusted changes nothing.
    pub fn remove(&self, email: &str) -> AppResult<()> {
        self.remove_many(std::slice::from_ref(&email.to_string()))
    }

    /// Removes several addresses in one write. Every address is validated
    /// first: one invalid address rejects the whole batch and nothing changes.
    /// Addresses that are not trusted are ignored.
    pub fn remove_many(&self, emails: &[String]) -> AppResult<()> {
        let emails = emails
            .iter()
            .map(|e| normalize_email(e))
            .collect::<AppResult<std::collections::HashSet<String>>>()?;
        let _guard = crate::state::lock(&self.lock);
        let mut list = self.read()?;
        let before = list.len();
        list.retain(|e| !emails.contains(e));
        if list.len() == before {
            return Ok(());
        }
        self.write(&list)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::TempDir;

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

    const AUTH: &str = "mx.google.com";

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
            SenderCheck::from_headers(&msg(auth, "Ana <ana@example.com>"), false, Some(AUTH))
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
        // The header's authserv-id differs from the account's only in case.
        let c = SenderCheck::from_headers(raw, false, Some("mx.example.net"));
        assert!(c.verified());
        assert_eq!(c.authenticated_domain(), Some("example.com"));
        // A different authserv-id is not the account's, whatever else the header says.
        assert!(!SenderCheck::from_headers(raw, false, Some(AUTH)).verified());
        // Organizational alignment: a subdomain on either side still aligns.
        let sub = msg(
            &["mx.example.net; dmarc=pass header.from=mail.example.com"],
            "ana@example.com",
        );
        assert!(SenderCheck::from_headers(&sub, false, Some("mx.example.net")).verified());
        let sub = msg(
            &["mx.google.com; dmarc=pass header.from=example.com"],
            "ana@news.example.com",
        );
        assert!(SenderCheck::from_headers(&sub, false, Some(AUTH)).verified());
        // Similar header names are not Authentication-Results.
        let arc = b"ARC-Authentication-Results: i=1; mx; dmarc=pass header.from=example.com\r\nFrom: a@example.com\r\n\r\n";
        assert!(!SenderCheck::from_headers(arc, false, Some(AUTH)).verified());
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
        assert!(!SenderCheck::from_headers(&spoofed, false, Some(AUTH)).verified());
        // The server vouched for spf only; a pass underneath is the sender's.
        let missing = msg(
            &[
                "mx.google.com; spf=pass smtp.mailfrom=example.com",
                "mx.google.com; dmarc=pass header.from=example.com",
            ],
            "ana@example.com",
        );
        assert!(!SenderCheck::from_headers(&missing, false, Some(AUTH)).verified());
        // A real pass on top, junk underneath: still a pass.
        let real = msg(
            &[PASS, "mx.google.com; dmarc=fail header.from=example.com"],
            "ana@example.com",
        );
        assert!(SenderCheck::from_headers(&real, false, Some(AUTH)).verified());
        // The body's lookalike header (after the blank line) is never read.
        let body_only = b"From: ana@example.com\r\n\r\nAuthentication-Results: x; dmarc=pass header.from=example.com\r\n";
        assert!(!SenderCheck::from_headers(body_only, false, Some(AUTH)).verified());
    }

    #[test]
    fn only_headers_carrying_the_accounts_authserv_id_count() {
        let raw = msg(
            &[
                "evil.example.net; dmarc=pass header.from=example.com",
                "mx.google.com; dmarc=fail header.from=example.com",
            ],
            "ana@example.com",
        );
        // The foreign (sender-written) pass on top is skipped; Google's own fail decides.
        assert!(!SenderCheck::from_headers(&raw, false, Some(AUTH)).verified());
        // A foreign topmost header is never skipped for a matching one below.
        let below = msg(
            &["evil.example.net; dmarc=pass header.from=example.com", PASS],
            "ana@example.com",
        );
        assert!(!SenderCheck::from_headers(&below, false, Some(AUTH)).verified());
        let good = msg(&[PASS], "ana@example.com");
        assert!(SenderCheck::from_headers(&good, false, Some(AUTH)).verified());
        assert!(SenderCheck::from_headers(&good, false, Some("MX.GOOGLE.COM")).verified());
        assert!(
            !SenderCheck::from_headers(&good, false, Some("smtp.google.com")).verified(),
            "a sibling host of the same domain is another id"
        );
        assert!(!SenderCheck::from_headers(&good, false, Some("other.example.org")).verified());
        assert!(!SenderCheck::from_headers(&good, false, Some("")).verified());
    }

    #[test]
    fn only_the_topmost_header_decides_never_a_lower_one() {
        let idless = "dmarc=pass header.from=example.com";
        let top_idless = msg(&[idless, PASS], "ana@example.com");
        assert!(!SenderCheck::from_headers(&top_idless, false, Some(AUTH)).verified());
        let foreign = "other.test; dmarc=pass header.from=example.com";
        let top_foreign = msg(&[foreign, PASS], "ana@example.com");
        assert!(!SenderCheck::from_headers(&top_foreign, false, Some(AUTH)).verified());
        let lower_fail = "other.test; dmarc=fail header.from=example.com";
        let genuine = msg(&[PASS, lower_fail], "ana@example.com");
        assert!(SenderCheck::from_headers(&genuine, false, Some(AUTH)).verified());
        assert!(!dmarc_pass(&[], "example.com", Some(AUTH)));
    }

    #[test]
    fn a_verdict_holds_only_for_the_address_it_was_computed_for() {
        let raw = msg(&[PASS], "Ana <Ana@Example.com>");
        let check = SenderCheck::from_headers(&raw, false, Some(AUTH));
        assert_eq!(check.address(), Some("ana@example.com"));
        assert!(
            check
                .clone()
                .for_displayed(Some("ANA@example.com"))
                .verified()
        );
        for shown in [Some("b@other.com"), Some("bob@example.com"), None] {
            let c = check.clone().for_displayed(shown);
            assert!(!c.verified(), "{shown:?}");
            assert_eq!(c.authenticated_domain(), None);
        }
        let dir = TempDir::new();
        let store = TrustedSenders::new(&dir.0);
        store.add("ana@example.com").unwrap();
        store.add("bob@example.com").unwrap();
        assert_eq!(store.honored(&check).unwrap(), vec!["ana@example.com"]);
    }

    #[test]
    fn an_unknown_authserv_id_verifies_nothing() {
        let raw = msg(&[PASS], "ana@example.com");
        let check = SenderCheck::from_headers(&raw, false, None);
        assert!(!check.verified());
        assert_eq!(check.authenticated_domain(), None);
        assert!(!dmarc_pass(&[PASS.to_string()], "example.com", None));
        assert!(dmarc_pass(&[PASS.to_string()], "example.com", Some(AUTH)));
    }

    fn sample(domain: &str, id: &str) -> (String, String) {
        (domain.to_string(), id.to_string())
    }

    #[test]
    fn an_authserv_id_is_learned_from_enough_messages_of_enough_domains() {
        let five = [
            sample("a.com", "mx.google.com"),
            sample("b.com", "MX.google.com"),
            sample("c.com", "mx.google.com"),
            sample("a.com", "mx.google.com"),
            sample("b.com", "mx.google.com"),
        ];
        assert_eq!(learn_authserv(&five).as_deref(), Some("mx.google.com"));
        // Fewer than five messages.
        assert_eq!(learn_authserv(&five[..4]), None);
        // Five messages but only two sender domains.
        let two_domains = [
            sample("a.com", "mx"),
            sample("b.com", "mx"),
            sample("a.com", "mx"),
            sample("b.com", "mx"),
            sample("a.com", "mx"),
        ];
        assert_eq!(learn_authserv(&two_domains), None);
        // One dissenting id spoils the listing.
        let mut mixed = five.to_vec();
        mixed[2] = sample("c.com", "evil.example.net");
        assert_eq!(learn_authserv(&mixed), None);
        assert_eq!(learn_authserv(&[]), None);
        let empty_id: Vec<_> = (0..5).map(|i| sample(&format!("d{i}.com"), "")).collect();
        assert_eq!(learn_authserv(&empty_id), None);
    }

    #[test]
    fn a_listing_sample_is_the_org_domain_and_the_topmost_authserv_id() {
        let raw = msg(
            &[PASS, "evil.example.net; dmarc=pass header.from=example.com"],
            "Ana <ana@mail.example.com>",
        );
        assert_eq!(
            authserv_sample(&raw),
            Some(("example.com".to_string(), "mx.google.com".to_string()))
        );
        assert_eq!(authserv_sample(&msg(&[], "ana@example.com")), None);
        assert_eq!(authserv_sample(&msg(&[PASS], "nobody")), None);
    }

    #[test]
    fn the_from_header_must_be_one_address_with_a_real_domain() {
        for from in ["ana@localhost", "nobody", ""] {
            assert!(
                !SenderCheck::from_headers(&msg(&[PASS], from), false, Some(AUTH)).verified(),
                "{from:?}"
            );
        }
        let two = b"Authentication-Results: mx.google.com; dmarc=pass header.from=example.com\r\nFrom: a@example.com\r\nFrom: b@other.test\r\n\r\n";
        assert!(!SenderCheck::from_headers(two, false, Some(AUTH)).verified());
        assert_eq!(
            from_domain(&msg(&[], "\"x@evil.test\" <real@Example.com>")).as_deref(),
            Some("example.com")
        );
        assert!(!SenderCheck::unverified(false).verified());
    }

    #[test]
    fn a_from_with_several_addresses_is_never_verified() {
        for from in [
            "a@example.com, b@other.test",
            "B <b@other.test>, A <a@example.com>",
            "A <a@example.com>, B <b@other.test>",
            "team: a@example.com, b@example.com;",
        ] {
            assert_eq!(from_domain(&msg(&[], from)), None, "{from:?}");
            let check = SenderCheck::from_headers(&msg(&[PASS], from), false, Some(AUTH));
            assert!(!check.verified(), "{from:?}");
            assert_eq!(check.authenticated_domain(), None);
        }
        // A comma inside a quoted display name is still one address.
        assert_eq!(
            from_domain(&msg(&[], "\"Doe, Ana\" <ana@example.com>")).as_deref(),
            Some("example.com")
        );
    }

    #[test]
    fn an_id_less_header_gives_no_sample_and_never_verifies() {
        let idless = "spf=pass smtp.mailfrom=example.com; dmarc=pass header.from=example.com";
        let raw = msg(&[idless], "ana@example.com");
        assert_eq!(authserv_sample(&raw), None);
        assert_eq!(
            SenderCheck::from_headers(&raw, false, None).authserv_sample(),
            None
        );
        // Not even for an id spelled like its first result.
        for id in ["spf=pass", ""] {
            assert!(!SenderCheck::from_headers(&raw, false, Some(id)).verified());
        }
        // A forged pass underneath an id-less header does not help either.
        let forged = msg(
            &["spf=pass; dmarc=pass header.from=example.com", PASS],
            "ana@example.com",
        );
        assert_eq!(authserv_sample(&forged), None);
        assert!(!SenderCheck::from_headers(&forged, false, Some("spf=pass")).verified());
        let forged_below = msg(
            &[
                "spf=pass; dmarc=pass",
                "spf=pass; dmarc=pass header.from=example.com",
            ],
            "ana@example.com",
        );
        assert!(!SenderCheck::from_headers(&forged_below, false, Some(AUTH)).verified());
    }

    #[test]
    fn the_learner_accumulates_across_checks_and_a_conflicting_id_resets_it() {
        let mut learner = AuthservLearner::default();
        assert_eq!(learner.observe(&[sample("a.com", "mx")]), None);
        assert_eq!(
            learner.observe(&[sample("b.com", "mx"), sample("a.com", "mx")]),
            None
        );
        // A different id throws the earlier samples away.
        assert_eq!(learner.observe(&[sample("c.com", "evil")]), None);
        assert_eq!(
            learner.observe(&[sample("a.com", "mx"), sample("b.com", "mx")]),
            None
        );
        assert_eq!(
            learner.observe(&[sample("c.com", "mx"), sample("d.com", "mx")]),
            None
        );
        assert_eq!(
            learner
                .observe(&[sample("e.com", "MX"), sample("a.com", "mx")])
                .as_deref(),
            Some("mx")
        );
        // Learned: the samples are forgotten.
        assert_eq!(learner.observe(&[sample("a.com", "mx")]), None);
    }

    #[test]
    fn new_mail_is_counted_once_across_checks_and_only_when_it_has_a_sample() {
        let (a, b, c, d) = (
            sample("a.com", "mx"),
            sample("b.com", "mx"),
            sample("c.com", "mx"),
            sample("d.com", "mx"),
        );
        let mut learner = AuthservLearner::default();
        // Check 1: two messages; one without an id-less sample counts for nothing.
        assert_eq!(
            learner.observe_mail([(Some(1), 10, Some(&a)), (Some(1), 11, None)]),
            None
        );
        // Check 2 fetches UID 10 and 11 again (pending batch): not counted twice.
        assert_eq!(
            learner.observe_mail([
                (Some(1), 10, Some(&a)),
                (Some(1), 11, None),
                (Some(1), 12, Some(&b)),
            ]),
            None
        );
        assert_eq!(
            learner.observe_mail([(Some(1), 13, Some(&c)), (Some(1), 14, Some(&d))]),
            None
        );
        // Five counted messages from four domains: learned on the fifth.
        assert_eq!(
            learner.observe_mail([(Some(1), 15, Some(&a))]).as_deref(),
            Some("mx")
        );
    }

    #[test]
    fn a_new_uid_validity_starts_the_count_over() {
        let (a, b) = (sample("a.com", "mx"), sample("b.com", "mx"));
        let mut learner = AuthservLearner::default();
        learner.observe_mail([(Some(1), 5, Some(&a)), (Some(1), 6, Some(&b))]);
        let c = sample("c.com", "mx");
        learner.observe_mail([(Some(2), 1, Some(&c))]);
        // Only the message of the new generation is left; three more do not
        // reach five messages.
        assert_eq!(
            learner.observe_mail([
                (Some(2), 2, Some(&a)),
                (Some(2), 3, Some(&b)),
                (Some(2), 4, Some(&c)),
            ]),
            None
        );
    }

    #[test]
    fn the_learner_needs_three_domains_however_many_messages() {
        let mut learner = AuthservLearner::default();
        for _ in 0..20 {
            assert_eq!(
                learner.observe(&[sample("a.com", "mx"), sample("b.com", "mx")]),
                None
            );
        }
        assert_eq!(
            learner.observe(&[sample("c.com", "mx")]).as_deref(),
            Some("mx")
        );
    }

    #[test]
    fn junk_is_never_verified_even_with_a_pass() {
        let raw = msg(&[PASS], "ana@example.com");
        assert!(SenderCheck::from_headers(&raw, false, Some(AUTH)).verified());
        let junk = SenderCheck::from_headers(&raw, true, Some(AUTH));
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
                .honored(&SenderCheck::from_headers(&pass, false, Some(AUTH)))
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
                .honored(&SenderCheck::from_headers(&fail, false, Some(AUTH)))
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
                .honored(&SenderCheck::from_headers(&pass, true, Some(AUTH)))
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
    fn removing_several_senders_is_one_atomic_write() {
        let dir = TempDir::new();
        let store = TrustedSenders::new(&dir.0);
        for e in ["a@x.com", "b@x.com", "c@x.com"] {
            store.add(e).unwrap();
        }
        // One invalid address rejects the whole batch.
        let before = std::fs::read(dir.0.join(FILE_NAME)).unwrap();
        let err = store
            .remove_many(&["a@x.com".to_string(), "nope".to_string()])
            .unwrap_err();
        assert_eq!(err.to_string(), "Enter a valid email address");
        assert_eq!(std::fs::read(dir.0.join(FILE_NAME)).unwrap(), before);
        // Valid batch: listed ones go (any case), unknown ones are ignored.
        store
            .remove_many(&[
                "A@x.com".to_string(),
                "c@x.com".to_string(),
                "ghost@x.com".to_string(),
            ])
            .unwrap();
        assert_eq!(store.list().unwrap(), vec!["b@x.com"]);
        store.remove_many(&[]).unwrap();
        assert_eq!(store.list().unwrap(), vec!["b@x.com"]);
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

    /// The stored state is `Verified` exactly when the verdict is, and never
    /// speaks about Junk, missing results, or an unlearned authserv-id.
    #[test]
    fn sender_state_is_verified_exactly_when_the_verdict_is() {
        let pass = b"Authentication-Results: mx.mailhost.test; dmarc=pass header.from=example.com\r\nFrom: Ana <ana@example.com>\r\n\r\n";
        let fail = b"Authentication-Results: mx.mailhost.test; dmarc=fail header.from=example.com\r\nFrom: Ana <ana@example.com>\r\n\r\n";
        let check = SenderCheck::from_headers(pass, false, Some("mx.mailhost.test"));
        assert!(check.verified());
        assert_eq!(
            check.state(),
            SenderState::Verified {
                domain: "example.com".into()
            }
        );
        let failed = SenderCheck::from_headers(fail, false, Some("mx.mailhost.test"));
        assert!(!failed.verified());
        assert_eq!(
            failed.state(),
            SenderState::Unverified {
                from_domain: Some("example.com".into())
            }
        );
        assert_eq!(
            SenderCheck::from_headers(pass, true, Some("mx.mailhost.test")).state(),
            SenderState::Unknown
        );
        assert_eq!(
            SenderCheck::from_headers(pass, false, None).state(),
            SenderState::Unknown
        );
        assert_eq!(SenderCheck::unverified(false).state(), SenderState::Unknown);
    }

    #[test]
    fn pass_for_from_domain_is_verified() {
        let raw = msg(&[PASS], "Ana <ana@example.com>");
        let check = SenderCheck::from_headers(&raw, false, Some(AUTH));
        assert_eq!(
            check.state(),
            SenderState::Verified {
                domain: "example.com".into()
            }
        );
    }

    #[test]
    fn fail_is_unverified() {
        let raw = msg(
            &["mx.google.com; dmarc=fail header.from=example.com"],
            "Ana <ana@example.com>",
        );
        let check = SenderCheck::from_headers(&raw, false, Some(AUTH));
        assert_eq!(
            check.state(),
            SenderState::Unverified {
                from_domain: Some("example.com".into())
            }
        );
    }

    #[test]
    fn missing_or_malformed_header_is_unknown() {
        for raw in [
            msg(&[], "Ana <ana@example.com>"),
            msg(&[""], "Ana <ana@example.com>"),
            msg(&["garbage"], "Ana <ana@example.com>"),
            msg(&["mx.google.com; none"], "Ana <ana@example.com>"),
        ] {
            let check = SenderCheck::from_headers(&raw, false, Some(AUTH));
            assert_eq!(check.state(), SenderState::Unknown);
        }
    }

    #[test]
    fn foreign_authserv_topmost_is_unverified_when_learned_and_unknown_when_unlearned() {
        let raw = msg(
            &["evil.example.net; dmarc=pass header.from=example.com"],
            "Ana <ana@example.com>",
        );
        assert_eq!(
            SenderCheck::from_headers(&raw, false, Some(AUTH)).state(),
            SenderState::Unverified {
                from_domain: Some("example.com".into())
            }
        );
        assert_eq!(
            SenderCheck::from_headers(&raw, false, None).state(),
            SenderState::Unknown
        );
    }

    #[test]
    fn unlearned_authserv_is_unknown_not_unverified() {
        let raw = msg(
            &["mx.google.com; dmarc=fail header.from=example.com"],
            "Ana <ana@example.com>",
        );
        assert_eq!(
            SenderCheck::from_headers(&raw, false, None).state(),
            SenderState::Unknown
        );
        assert_eq!(
            SenderCheck::from_headers(&raw, false, Some("")).state(),
            SenderState::Unknown
        );
    }

    #[test]
    fn dkim_or_spf_for_other_domain_is_via() {
        let dkim_d = msg(
            &["mx.google.com; dkim=pass header.d=sendgrid.net; dmarc=none header.from=example.com"],
            "Ana <ana@example.com>",
        );
        assert_eq!(
            SenderCheck::from_headers(&dkim_d, false, Some(AUTH)).state(),
            SenderState::Via {
                from_domain: "example.com".into(),
                via_domain: "sendgrid.net".into(),
            }
        );
        // DKIM header.i=@other.org also resolves as Via.
        let dkim_i = msg(
            &["mx.google.com; dkim=pass header.i=@mailchimp.com"],
            "Ana <ana@example.com>",
        );
        assert_eq!(
            SenderCheck::from_headers(&dkim_i, false, Some(AUTH)).state(),
            SenderState::Via {
                from_domain: "example.com".into(),
                via_domain: "mailchimp.com".into(),
            }
        );
        // SPF fallback when no passing DKIM vouches for another domain.
        let spf = msg(
            &["mx.google.com; spf=pass smtp.mailfrom=bounce@mailgun.org"],
            "Ana <ana@example.com>",
        );
        assert_eq!(
            SenderCheck::from_headers(&spf, false, Some(AUTH)).state(),
            SenderState::Via {
                from_domain: "example.com".into(),
                via_domain: "mailgun.org".into(),
            }
        );
        // DKIM passing for the same registrable domain without dmarc=pass is Unverified, not Via or Verified.
        let same_org = msg(
            &["mx.google.com; dkim=pass header.d=mail.example.com"],
            "Ana <ana@example.com>",
        );
        assert_eq!(
            SenderCheck::from_headers(&same_org, false, Some(AUTH)).state(),
            SenderState::Unverified {
                from_domain: Some("example.com".into())
            }
        );
        // Foreign authserv never yields Via.
        let foreign = msg(
            &["evil.example.net; dkim=pass header.d=sendgrid.net"],
            "Ana <ana@example.com>",
        );
        assert_eq!(
            SenderCheck::from_headers(&foreign, false, Some(AUTH)).state(),
            SenderState::Unverified {
                from_domain: Some("example.com".into())
            }
        );
        // Mismatched displayed address drops Via too.
        let mismatched = SenderCheck::from_headers(&dkim_d, false, Some(AUTH))
            .for_displayed(Some("other@x.com"));
        assert_eq!(
            mismatched.state(),
            SenderState::Unverified {
                from_domain: Some("example.com".into())
            }
        );
    }

    #[test]
    fn display_name_spoof_is_spoofed_even_when_verified() {
        let spoofed_verified = msg(
            &["mx.google.com; dmarc=pass header.from=evil.test"],
            "\"bank@bank.com\" <attacker@evil.test>",
        );
        let check = SenderCheck::from_headers(&spoofed_verified, false, Some(AUTH));
        assert!(check.verified());
        assert_eq!(
            check.state(),
            SenderState::Spoofed {
                shown: "bank@bank.com".into(),
                actual: "attacker@evil.test".into(),
            }
        );
        // Unquoted and RFC 2047 encoded display names are caught too.
        let unquoted = msg(&[], "bank@bank.com <attacker@evil.test>");
        assert_eq!(
            display_name_spoof(&unquoted),
            Some(("bank@bank.com".into(), "attacker@evil.test".into()))
        );
        let encoded = msg(&[], "=?utf-8?q?bank=40bank.com?= <attacker@evil.test>");
        assert_eq!(
            display_name_spoof(&encoded),
            Some(("bank@bank.com".into(), "attacker@evil.test".into()))
        );
        // Matching address (any case) or non-email display name is not a spoof.
        assert_eq!(
            display_name_spoof(&msg(&[], "\"ANA@EXAMPLE.COM\" <ana@example.com>")),
            None
        );
        assert_eq!(
            display_name_spoof(&msg(&[], "\"Ana @ Work\" <ana@example.com>")),
            None
        );
        assert_eq!(
            display_name_spoof(&msg(&[], "\"@handle\" <ana@example.com>")),
            None
        );
        // Spoof is still suppressed in Junk.
        assert_eq!(
            SenderCheck::from_headers(&spoofed_verified, true, Some(AUTH)).state(),
            SenderState::Unknown
        );
    }

    #[test]
    fn multi_address_from_is_never_verified() {
        let raw = msg(&[PASS], "a@example.com, b@other.test");
        let check = SenderCheck::from_headers(&raw, false, Some(AUTH));
        assert!(!check.verified());
        assert_eq!(check.state(), SenderState::Unverified { from_domain: None });
    }

    #[test]
    fn sender_state_agrees_with_verified_for_all_fixtures() {
        let fixtures: Vec<(Vec<u8>, bool, Option<&str>)> = vec![
            (msg(&[PASS], "Ana <ana@example.com>"), false, Some(AUTH)),
            (msg(&[PASS], "Ana <ana@example.com>"), true, Some(AUTH)),
            (msg(&[PASS], "Ana <ana@example.com>"), false, None),
            (
                msg(
                    &["mx.google.com; dmarc=fail header.from=example.com"],
                    "Ana <ana@example.com>",
                ),
                false,
                Some(AUTH),
            ),
            (
                msg(
                    &["mx.google.com; dkim=pass header.d=sendgrid.net"],
                    "Ana <ana@example.com>",
                ),
                false,
                Some(AUTH),
            ),
            (msg(&[], "Ana <ana@example.com>"), false, Some(AUTH)),
            (
                msg(&[PASS], "a@example.com, b@other.test"),
                false,
                Some(AUTH),
            ),
            (
                msg(
                    &["evil.example.net; dmarc=pass header.from=example.com"],
                    "Ana <ana@example.com>",
                ),
                false,
                Some(AUTH),
            ),
            (
                msg(
                    &["mx.google.com; dmarc=pass header.from=evil.test"],
                    "\"bank@bank.com\" <attacker@evil.test>",
                ),
                false,
                Some(AUTH),
            ),
        ];
        for (raw, in_junk, authserv) in fixtures {
            let check = SenderCheck::from_headers(&raw, in_junk, authserv);
            let state = check.state();
            if matches!(state, SenderState::Spoofed { .. }) {
                assert!(!in_junk);
            } else {
                assert_eq!(
                    matches!(state, SenderState::Verified { .. }),
                    check.verified(),
                    "state {state:?} must agree with verified()={}",
                    check.verified()
                );
            }
        }
    }

    #[test]
    fn sender_state_serialises_camel_case() {
        assert_eq!(
            serde_json::to_value(SenderState::Verified {
                domain: "example.com".into()
            })
            .unwrap(),
            serde_json::json!({ "kind": "verified", "domain": "example.com" })
        );
        assert_eq!(
            serde_json::to_value(SenderState::Unverified {
                from_domain: Some("example.com".into())
            })
            .unwrap(),
            serde_json::json!({ "kind": "unverified", "fromDomain": "example.com" })
        );
        assert_eq!(
            serde_json::to_value(SenderState::Via {
                from_domain: "example.com".into(),
                via_domain: "sendgrid.net".into()
            })
            .unwrap(),
            serde_json::json!({ "kind": "via", "fromDomain": "example.com", "viaDomain": "sendgrid.net" })
        );
        assert_eq!(
            serde_json::to_value(SenderState::Spoofed {
                shown: "bank@bank.com".into(),
                actual: "evil@x.com".into()
            })
            .unwrap(),
            serde_json::json!({ "kind": "spoofed", "shown": "bank@bank.com", "actual": "evil@x.com" })
        );
        assert_eq!(
            serde_json::to_value(SenderState::Unknown).unwrap(),
            serde_json::json!({ "kind": "unknown" })
        );
    }
}
