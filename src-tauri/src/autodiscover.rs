//! Mail server autodiscovery for the Add account dialog.
//!
//! Order, stopping at the first success, inside one overall budget:
//! 1. a built-in table of big providers,
//! 2. the provider's own Thunderbird-style autoconfig XML (HTTPS only),
//! 3. guessing common host names and checking that a TLS handshake succeeds
//!    with a certificate valid for that exact host name.
//!
//! No credentials are ever sent, and no third-party database is consulted.
//! The user's address is not sent either: the autoconfig requests carry only
//! the domain (as the host name), never the address in the query string.
//!
//! Unlike every other outbound connection, autodiscovery may reach private
//! addresses (a company's mail domain can live on its intranet): both the
//! autoconfig fetch and the guessed-host probes use
//! [`crate::safe_http::AnyNetwork`]. Both resolve through
//! [`crate::safe_http`] and connect to the address it vetted and pinned (the
//! probes through [`crate::safe_http::vet`] directly, because they speak
//! IMAP/SMTP, not HTTP); the fetch also follows no redirects and caps the
//! answer. See `docs/SECURITY.md`.

use std::sync::Arc;
use std::time::Duration;

use serde::Serialize;
use tokio::net::TcpStream;
use tokio::time::timeout;

use crate::error::{AppError, AppResult, invalid};
use crate::model::{Security, ServerConfig};
use crate::safe_http;

const TOTAL_BUDGET: Duration = Duration::from_secs(8);
const XML_TIMEOUT: Duration = Duration::from_secs(3);
const GUESS_TIMEOUT: Duration = Duration::from_secs(2);
const XML_MAX_BYTES: usize = 256 * 1024;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
#[cfg_attr(test, derive(ts_rs::TS))]
#[cfg_attr(test, ts(rename = "DiscoverSource"))]
pub enum Source {
    Builtin,
    Autoconfig,
    Guess,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(test, derive(ts_rs::TS))]
#[cfg_attr(test, ts(rename = "DiscoveredSettings"))]
pub struct Discovered {
    pub source: Source,
    pub imap: ServerConfig,
    pub smtp: ServerConfig,
    pub username: String,
}

fn server(host: &str, port: u16, security: Security) -> ServerConfig {
    ServerConfig {
        host: host.to_string(),
        port,
        security,
    }
}

/// Splits and validates an address. The domain ends up in URLs and host names,
/// so only plain letters, digits, dots and hyphens are accepted.
pub fn split_email(email: &str) -> Option<(String, String)> {
    let email = email.trim();
    let (local, domain) = email.rsplit_once('@')?;
    let domain = domain.to_ascii_lowercase();
    let local_ok = !local.is_empty()
        && local.len() <= 64
        && !local
            .chars()
            .any(|c| c.is_whitespace() || c.is_control() || c == '@');
    let labels_ok = domain.split('.').all(|l| {
        !l.is_empty()
            && l.len() <= 63
            && !l.starts_with('-')
            && !l.ends_with('-')
            && l.chars().all(|c| c.is_ascii_alphanumeric() || c == '-')
    });
    if !local_ok || !labels_ok || !domain.contains('.') || domain.len() > 253 {
        return None;
    }
    Some((local.to_string(), domain))
}

// ---------- 1. Built-in table ----------

/// Settings of well-known providers, keyed by the address domain.
pub fn builtin(domain: &str) -> Option<(ServerConfig, ServerConfig)> {
    use Security::{StartTls, Tls};
    let is = |names: &[&str]| names.contains(&domain);
    let pair = if is(&["gmail.com", "googlemail.com"]) {
        (
            server("imap.gmail.com", 993, Tls),
            server("smtp.gmail.com", 465, Tls),
        )
    } else if is(&["outlook.com", "hotmail.com", "live.com", "msn.com"]) {
        (
            server("outlook.office365.com", 993, Tls),
            server("smtp.office365.com", 587, StartTls),
        )
    } else if domain.starts_with("yahoo.") || is(&["ymail.com", "rocketmail.com"]) {
        (
            server("imap.mail.yahoo.com", 993, Tls),
            server("smtp.mail.yahoo.com", 465, Tls),
        )
    } else if is(&["icloud.com", "me.com", "mac.com"]) {
        (
            server("imap.mail.me.com", 993, Tls),
            server("smtp.mail.me.com", 587, StartTls),
        )
    } else if is(&["zoho.com", "zohomail.com"]) {
        (
            server("imap.zoho.com", 993, Tls),
            server("smtp.zoho.com", 465, Tls),
        )
    } else if domain.starts_with("gmx.") {
        (
            server("imap.gmx.net", 993, Tls),
            server("mail.gmx.net", 465, Tls),
        )
    } else if is(&["aol.com"]) {
        (
            server("imap.aol.com", 993, Tls),
            server("smtp.aol.com", 465, Tls),
        )
    } else if is(&["yandex.com", "yandex.ru", "ya.ru"]) {
        (
            server("imap.yandex.com", 993, Tls),
            server("smtp.yandex.com", 465, Tls),
        )
    } else {
        return None;
    };
    Some(pair)
}

// ---------- 2. Autoconfig XML ----------

/// Replaces the autoconfig placeholders.
pub fn substitute(text: &str, email: &str) -> String {
    let (local, domain) = email.rsplit_once('@').unwrap_or((email, ""));
    text.replace("%EMAILADDRESS%", email)
        .replace("%EMAILLOCALPART%", local)
        .replace("%EMAILDOMAIN%", domain)
}

/// Elements named `tag` as (opening-tag attributes, inner text). An element
/// that is never closed makes the document malformed.
fn elements<'a>(xml: &'a str, tag: &str) -> Result<Vec<(&'a str, &'a str)>, String> {
    let open = format!("<{tag}");
    let close = format!("</{tag}>");
    let mut found = Vec::new();
    let mut rest = xml;
    while let Some(at) = rest.find(&open) {
        let after = &rest[at + open.len()..];
        let boundary = after.chars().next();
        if !matches!(boundary, Some(c) if c.is_whitespace() || c == '>') {
            rest = after;
            continue;
        }
        let gt = after.find('>').ok_or("malformed XML")?;
        let attrs = &after[..gt];
        let body = &after[gt + 1..];
        let end = body.find(&close).ok_or("malformed XML")?;
        found.push((attrs, &body[..end]));
        rest = &body[end + close.len()..];
    }
    Ok(found)
}

fn attribute(attrs: &str, name: &str) -> Option<String> {
    let at = attrs.find(&format!("{name}="))?;
    let value = &attrs[at + name.len() + 1..];
    let quote = value.chars().next().filter(|c| *c == '"' || *c == '\'')?;
    let value = &value[1..];
    Some(value[..value.find(quote)?].to_string())
}

fn text_of(inner: &str, tag: &str) -> Option<String> {
    let (_, text) = elements(inner, tag).ok()?.into_iter().next()?;
    let text = text
        .trim()
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&apos;", "'")
        .replace("&amp;", "&");
    Some(text)
}

fn security_of(socket_type: &str) -> Option<Security> {
    match socket_type.trim().to_ascii_uppercase().as_str() {
        "SSL" | "TLS" => Some(Security::Tls),
        "STARTTLS" => Some(Security::StartTls),
        // Unencrypted servers are never offered.
        _ => None,
    }
}

fn host_ok(host: &str) -> bool {
    !host.is_empty()
        && host.len() <= 253
        && host
            .split('.')
            .all(|l| !l.is_empty() && l.chars().all(|c| c.is_ascii_alphanumeric() || c == '-'))
}

fn parse_server(inner: &str, email: &str) -> Option<(ServerConfig, Option<String>)> {
    let host = substitute(&text_of(inner, "hostname")?, email).to_ascii_lowercase();
    let port: u16 = text_of(inner, "port")?.parse().ok().filter(|p| *p > 0)?;
    let security = security_of(&text_of(inner, "socketType")?)?;
    if !host_ok(&host) {
        return None;
    }
    let username = text_of(inner, "username")
        .map(|u| substitute(&u, email))
        .filter(|u| !u.is_empty());
    Some((
        ServerConfig {
            host,
            port,
            security,
        },
        username,
    ))
}

/// Parses a Thunderbird autoconfig document (config-v1.1). Malformed,
/// oversized or incomplete documents are rejected.
pub fn parse_autoconfig(xml: &[u8], email: &str) -> Result<Discovered, String> {
    if xml.len() > XML_MAX_BYTES {
        return Err("document too large".into());
    }
    let xml = std::str::from_utf8(xml).map_err(|_| "not UTF-8")?;
    // No DTDs: entity expansion tricks are not worth supporting.
    if xml.contains("<!DOCTYPE") || xml.contains("<!ENTITY") {
        return Err("unsupported XML".into());
    }
    let incoming = elements(xml, "incomingServer")?;
    let outgoing = elements(xml, "outgoingServer")?;
    let imap = incoming
        .iter()
        .filter(|(attrs, _)| attribute(attrs, "type").as_deref() == Some("imap"))
        .find_map(|(_, inner)| parse_server(inner, email))
        .ok_or("no usable IMAP server")?;
    let smtp = outgoing
        .iter()
        .filter(|(attrs, _)| attribute(attrs, "type").as_deref() == Some("smtp"))
        .find_map(|(_, inner)| parse_server(inner, email))
        .ok_or("no usable SMTP server")?;
    Ok(Discovered {
        source: Source::Autoconfig,
        username: imap.1.unwrap_or_else(|| email.to_string()),
        imap: imap.0,
        smtp: smtp.0,
    })
}

/// HTTPS addresses to try, in order. The address is **not** put in the query
/// string: the autoconfig format makes `emailaddress` optional (the `%EMAIL...%`
/// placeholders in the answer are filled in locally by [`substitute`]), so the
/// provider only learns the domain, which the request's host already reveals.
pub fn autoconfig_urls(domain: &str) -> Vec<String> {
    vec![
        format!("https://autoconfig.{domain}/mail/config-v1.1.xml"),
        format!("https://{domain}/.well-known/autoconfig/mail/config-v1.1.xml"),
    ]
}

/// One bounded https GET through [`crate::safe_http`]: no redirects, only the
/// host of the address, 256 KB, 3 s. Unlike every other fetch, private
/// destinations are allowed: a company's mail domain may legitimately resolve to
/// an intranet address (see `docs/SECURITY.md`). The connection is still pinned
/// to the address Mindy resolved, and nothing here sends credentials.
async fn fetch_xml(url: &str) -> Option<Vec<u8>> {
    let host = url::Url::parse(url).ok()?.host_str()?.to_string();
    let mut policy = safe_http::Policy::new(XML_MAX_BYTES, XML_TIMEOUT)
        .with_destinations(Arc::new(safe_http::AnyNetwork));
    policy.scope = safe_http::Scope::ExactHost(host);
    policy.max_redirects = 0;
    policy.accept = "application/xml,text/xml,*/*;q=0.1";
    safe_http::get(url, &policy)
        .await
        .ok()
        .map(|response| response.bytes)
}

async fn from_autoconfig(email: &str, domain: &str) -> Option<Discovered> {
    for url in autoconfig_urls(domain) {
        if let Some(body) = fetch_xml(&url).await
            && let Ok(found) = parse_autoconfig(&body, email)
        {
            return Some(found);
        }
    }
    None
}

// ---------- 3. Guessing ----------

/// IMAP candidates in preference order.
pub fn imap_candidates(domain: &str) -> Vec<ServerConfig> {
    vec![
        server(&format!("imap.{domain}"), 993, Security::Tls),
        server(&format!("mail.{domain}"), 993, Security::Tls),
    ]
}

/// SMTP candidates in preference order: per host, 465 TLS then 587 STARTTLS.
pub fn smtp_candidates(domain: &str) -> Vec<ServerConfig> {
    let mut list = Vec::new();
    for host in [format!("smtp.{domain}"), format!("mail.{domain}")] {
        list.push(server(&host, 465, Security::Tls));
        list.push(server(&host, 587, Security::StartTls));
    }
    list
}

async fn read_reply(stream: &mut TcpStream) -> std::io::Result<String> {
    use tokio::io::AsyncReadExt;
    let mut text = String::new();
    let mut buf = [0u8; 512];
    loop {
        let n = stream.read(&mut buf).await?;
        if n == 0 {
            return Err(std::io::ErrorKind::UnexpectedEof.into());
        }
        text.push_str(&String::from_utf8_lossy(&buf[..n]));
        // A reply is complete at a line whose code is not followed by '-'.
        if text.ends_with('\n')
            && text
                .lines()
                .last()
                .is_some_and(|l| l.len() >= 4 && l.as_bytes()[3] == b' ')
        {
            return Ok(text);
        }
        if text.len() > 8192 {
            return Err(std::io::ErrorKind::InvalidData.into());
        }
    }
}

async fn probe_inner(candidate: &ServerConfig) -> Option<()> {
    use tokio::io::AsyncWriteExt;
    let name = rustls::pki_types::ServerName::try_from(candidate.host.clone()).ok()?;
    // The same resolution rule as the autoconfig fetch: every answer is
    // judged by the destination policy and the connection goes to the vetted
    // address (a candidate is always a host name, never an IP literal).
    let policy =
        safe_http::Policy::new(0, GUESS_TIMEOUT).with_destinations(Arc::new(safe_http::AnyNetwork));
    let url = url::Url::parse(&format!("https://{}:{}/", candidate.host, candidate.port)).ok()?;
    let (_, addr) = safe_http::vet(&url, &policy).await.ok()??;
    let mut tcp = TcpStream::connect(addr).await.ok()?;
    if candidate.security == Security::StartTls {
        // Only the greeting, EHLO and STARTTLS; nothing sensitive is sent.
        if !read_reply(&mut tcp).await.ok()?.starts_with("220") {
            return None;
        }
        tcp.write_all(b"EHLO mindy.invalid\r\n").await.ok()?;
        if !read_reply(&mut tcp).await.ok()?.contains("STARTTLS") {
            return None;
        }
        tcp.write_all(b"STARTTLS\r\n").await.ok()?;
        if !read_reply(&mut tcp).await.ok()?.starts_with("220") {
            return None;
        }
    }
    // Certificate validation against `name` is on: a mismatch fails here.
    let mut tls = crate::tls::connector().connect(name, tcp).await.ok()?;
    let _ = tls.shutdown().await;
    Some(())
}

async fn probe(candidate: ServerConfig) -> Option<ServerConfig> {
    crate::install_tls_provider();
    timeout(GUESS_TIMEOUT, probe_inner(&candidate))
        .await
        .ok()
        .flatten()
        .map(|()| candidate)
}

/// Probes all candidates at once and keeps the most preferred that worked.
async fn first_valid(candidates: Vec<ServerConfig>) -> Option<ServerConfig> {
    futures::future::join_all(candidates.into_iter().map(probe))
        .await
        .into_iter()
        .flatten()
        .next()
}

async fn from_guess(email: &str, domain: &str) -> Option<Discovered> {
    let (imap, smtp) = tokio::join!(
        first_valid(imap_candidates(domain)),
        first_valid(smtp_candidates(domain))
    );
    Some(Discovered {
        source: Source::Guess,
        imap: imap?,
        smtp: smtp?,
        username: email.to_string(),
    })
}

// ---------- Entry point ----------

pub async fn discover(email: &str) -> AppResult<Option<Discovered>> {
    let email = email.trim();
    let (_, domain) = split_email(email).ok_or_else(|| {
        AppError::rejected(invalid::EMAIL_INVALID, "Enter a valid email address.")
    })?;
    let email = format!(
        "{}@{domain}",
        split_email(email).map(|(l, _)| l).unwrap_or_default()
    );
    let run = async {
        if let Some((imap, smtp)) = builtin(&domain) {
            return Some(Discovered {
                source: Source::Builtin,
                imap,
                smtp,
                username: email.clone(),
            });
        }
        if let Some(found) = from_autoconfig(&email, &domain).await {
            return Some(found);
        }
        from_guess(&email, &domain).await
    };
    Ok(timeout(TOTAL_BUDGET, run).await.unwrap_or(None))
}

#[cfg(test)]
mod tests {
    use super::*;

    const XML: &str = r#"<?xml version="1.0"?>
<clientConfig version="1.1"><emailProvider id="example.org">
<incomingServer type="pop3"><hostname>pop.example.org</hostname><port>995</port><socketType>SSL</socketType></incomingServer>
<incomingServer type="imap"><hostname>imap.%EMAILDOMAIN%</hostname><port>993</port><socketType>SSL</socketType><username>%EMAILLOCALPART%</username></incomingServer>
<outgoingServer type="smtp"><hostname>smtp.%EMAILDOMAIN%</hostname><port>587</port><socketType>STARTTLS</socketType><username>%EMAILADDRESS%</username></outgoingServer>
</emailProvider></clientConfig>"#;

    #[test]
    fn builtin_table_lookups() {
        assert_eq!(builtin("gmail.com").unwrap().0.host, "imap.gmail.com");
        assert_eq!(builtin("googlemail.com").unwrap().1.port, 465);
        assert_eq!(
            builtin("hotmail.com").unwrap().1,
            server("smtp.office365.com", 587, Security::StartTls)
        );
        assert_eq!(
            builtin("yahoo.co.uk").unwrap().0.host,
            "imap.mail.yahoo.com"
        );
        assert_eq!(builtin("me.com").unwrap().0.host, "imap.mail.me.com");
        assert_eq!(builtin("gmx.de").unwrap().0.host, "imap.gmx.net");
        assert!(builtin("protonmail.com").is_none());
        assert!(builtin("example.org").is_none());
    }

    #[test]
    fn email_splitting_rejects_hostile_domains() {
        assert_eq!(
            split_email(" Ada@Example.ORG "),
            Some(("Ada".into(), "example.org".into()))
        );
        for bad in [
            "ada",
            "ada@",
            "@example.org",
            "ada@localhost",
            "ada@exa mple.org",
            "ada@example.org/evil",
            "ada@-x.org",
            "ada@a..org",
        ] {
            assert!(split_email(bad).is_none(), "{bad}");
        }
    }

    #[test]
    fn parses_imap_and_smtp_with_placeholders() {
        let found = parse_autoconfig(XML.as_bytes(), "ada@example.org").unwrap();
        assert_eq!(found.source, Source::Autoconfig);
        assert_eq!(found.imap, server("imap.example.org", 993, Security::Tls));
        assert_eq!(
            found.smtp,
            server("smtp.example.org", 587, Security::StartTls)
        );
        assert_eq!(found.username, "ada");
    }

    #[test]
    fn rejects_malformed_oversized_and_unsafe_xml() {
        assert!(
            parse_autoconfig(
                b"<clientConfig><incomingServer type=\"imap\"><hostname>x",
                "a@b.org"
            )
            .is_err()
        );
        assert!(parse_autoconfig(b"not xml", "a@b.org").is_err());
        let mut big = XML.as_bytes().to_vec();
        big.extend(std::iter::repeat_n(b' ', XML_MAX_BYTES));
        assert!(parse_autoconfig(&big, "ada@example.org").is_err());
        let doctype = format!("<!DOCTYPE x [<!ENTITY a \"b\">]>{XML}");
        assert!(parse_autoconfig(doctype.as_bytes(), "ada@example.org").is_err());
        let plain = XML.replace("SSL", "plain");
        assert!(parse_autoconfig(plain.as_bytes(), "ada@example.org").is_err());
        let hostile = XML.replace("imap.%EMAILDOMAIN%", "evil.com/x");
        assert!(parse_autoconfig(hostile.as_bytes(), "ada@example.org").is_err());
    }

    #[test]
    fn autoconfig_urls_are_https_and_encoded() {
        let urls = autoconfig_urls("example.org");
        assert_eq!(
            urls[0],
            "https://autoconfig.example.org/mail/config-v1.1.xml"
        );
        assert_eq!(
            urls[1],
            "https://example.org/.well-known/autoconfig/mail/config-v1.1.xml"
        );
        for url in &urls {
            assert!(url.starts_with("https://"));
            assert!(
                !url.contains('?') && !url.contains('@') && !url.contains("ada"),
                "{url}: no address in the request"
            );
        }
    }

    #[test]
    fn candidates_are_ordered() {
        let imap: Vec<_> = imap_candidates("example.org")
            .into_iter()
            .map(|s| (s.host, s.port))
            .collect();
        assert_eq!(
            imap,
            vec![
                ("imap.example.org".to_string(), 993),
                ("mail.example.org".to_string(), 993)
            ]
        );
        let smtp: Vec<_> = smtp_candidates("example.org")
            .into_iter()
            .map(|s| (s.host, s.port, s.security))
            .collect();
        assert_eq!(
            smtp,
            vec![
                ("smtp.example.org".to_string(), 465, Security::Tls),
                ("smtp.example.org".to_string(), 587, Security::StartTls),
                ("mail.example.org".to_string(), 465, Security::Tls),
                ("mail.example.org".to_string(), 587, Security::StartTls),
            ]
        );
    }
}
