//! Sender brand logos. The message list, the reader and the desktop toast show
//! a sender's logo instead of their initials when one is known.
//!
//! Where a logo comes from, in order (one lookup per registrable domain):
//! 1. BIMI: the DNS TXT record `default._bimi.<domain>` (`v=BIMI1; l=<https URL>`)
//!    points at an SVG, which is downloaded (64 KB, 3 s) and strictly sanitized.
//! 2. The site icon: `<link rel="icon">` / `apple-touch-icon` from
//!    `https://<domain>/` (HTML 256 KB), else `/favicon.ico`; each icon at most
//!    128 KB and 3 s; PNG, ICO, JPEG, WebP or sanitized SVG; icons of 64 px or
//!    more are preferred.
//!
//! There is no SVG rasterizer in the build, so an SVG logo is shown in the
//! interface only (as a sanitized `data:` URI); desktop toasts use raster logos.
//!
//! Safety: every request goes through the same public-destination checks as
//! signature images (`signature_images::vet`: resolved by Mindy, every address
//! public, pinned, redirects re-checked, no user info, no proxy), is https only,
//! and carries no cookies or credentials. Lookups run at most four at a time and
//! concurrent requests for one domain share a single lookup.
//!
//! Cache: `%LOCALAPPDATA%\<identifier>\logos\` with an `index.json`. A found logo
//! is kept 30 days, "no logo" 7 days; at most 500 domains (least recently used
//! are dropped). When the setting is off nothing is looked up and cached logos
//! are not shown. The setting lives in `brand_logos.json` in the config folder.

use std::collections::{BTreeMap, HashMap};
use std::future::Future;
use std::io::Cursor;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use base64::Engine;
use image::{DynamicImage, ImageFormat, Rgba, RgbaImage};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::error::{AppError, AppResult};
use crate::store::write_atomic;

const SETTINGS_FILE: &str = "brand_logos.json";
const INDEX_FILE: &str = "index.json";
const MAX_DOMAINS: usize = 500;
const HIT_TTL: u64 = 30 * 24 * 3600;
const MISS_TTL: u64 = 7 * 24 * 3600;
const MAX_CONCURRENT: usize = 4;

const FETCH_TIMEOUT: Duration = Duration::from_secs(3);
const MAX_BIMI_SVG: usize = 64 * 1024;
const MAX_HTML: usize = 256 * 1024;
const MAX_ICON: usize = 128 * 1024;
const MAX_CANDIDATES: usize = 4;
const PREFERRED_PX: u32 = 64;
/// Longest side kept for a raster logo.
const LOGO_PX: u32 = 128;
const MAX_SOURCE_PX: u32 = 2048;

// ---------------------------------------------------------------------------
// Domains
// ---------------------------------------------------------------------------

/// The registrable ("organizational") domain of a host by the public suffix
/// list, private suffixes included (`tenant.github.io` stays `tenant.github.io`,
/// `mail.example.com.ar` is `example.com.ar`). `None` for anything that is not a
/// plain ASCII host name, an IP address or a bare public suffix.
pub fn registrable_domain(host: &str) -> Option<String> {
    let host = host.trim().trim_end_matches('.').to_ascii_lowercase();
    if host.is_empty() || host.len() > 253 {
        return None;
    }
    if !host
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '.')
    {
        return None;
    }
    let labels: Vec<&str> = host.split('.').collect();
    if labels.len() < 2
        || labels
            .iter()
            .any(|l| l.is_empty() || l.len() > 63 || l.starts_with('-') || l.ends_with('-'))
    {
        return None;
    }
    let tld = labels[labels.len() - 1];
    if tld.chars().all(|c| c.is_ascii_digit()) {
        return None; // an IPv4 literal
    }
    psl::domain_str(&host).map(str::to_string)
}

/// Whether `host` is `domain` itself or one of its subdomains.
fn within_domain(host: &str, domain: &str) -> bool {
    host == domain
        || host
            .strip_suffix(domain)
            .is_some_and(|rest| rest.ends_with('.'))
}

/// Which hosts a fetch may contact, checked before any DNS resolution.
#[derive(Clone, Copy)]
enum Scope<'a> {
    /// The registrable domain or its subdomains (site icons).
    Within(&'a str),
    /// Exactly this host (a BIMI logo URL published by the domain owner).
    Host(&'a str),
}

impl Scope<'_> {
    fn allows(self, url: &url::Url) -> bool {
        let Some(host) = url.host_str() else {
            return false;
        };
        let host = host.trim_end_matches('.');
        match self {
            // Same registrable domain, not just a textual suffix: a private
            // suffix nested under the sender (tenant.s3.amazonaws.com under
            // amazonaws.com) belongs to someone else.
            Scope::Within(domain) => {
                within_domain(host, domain)
                    && registrable_domain(host).is_some_and(|d| d.eq_ignore_ascii_case(domain))
            }
            Scope::Host(only) => host == only,
        }
    }
}

/// The destination of a redirect, if it may be followed: https, inside the scope
/// and within the redirect budget.
fn next_hop(
    current: &url::Url,
    location: &str,
    redirects: usize,
    scope: Scope<'_>,
) -> Result<url::Url, String> {
    let next = current
        .join(location)
        .map_err(|_| "a redirect to an invalid address".to_string())?;
    if redirects >= crate::signature_images::MAX_REDIRECTS {
        return Err("too many redirects".into());
    }
    if next.scheme() != "https" {
        return Err("a redirect to http is not allowed".into());
    }
    if !scope.allows(&next) {
        return Err("a redirect to another site is not allowed".into());
    }
    Ok(next)
}

/// The sender's full domain and its registrable domain.
pub fn email_domains(email: &str) -> Option<(String, String)> {
    let email = email.trim().trim_matches(|c| c == '<' || c == '>');
    let (_, host) = email.rsplit_once('@')?;
    let host = host.trim().trim_end_matches('.').to_ascii_lowercase();
    let org = registrable_domain(&host)?;
    Some((host, org))
}

// ---------------------------------------------------------------------------
// BIMI
// ---------------------------------------------------------------------------

/// The logo URL of a BIMI record (`v=BIMI1; l=https://...`). `None` when the
/// record is not BIMI, the location is empty (the domain declined) or it is not
/// a plain https URL.
pub fn parse_bimi(record: &str) -> Option<String> {
    let mut tags = record.split(';').map(str::trim).filter(|t| !t.is_empty());
    let version = tags.next()?;
    let (key, value) = version.split_once('=')?;
    if !key.trim().eq_ignore_ascii_case("v") || !value.trim().eq_ignore_ascii_case("BIMI1") {
        return None;
    }
    for tag in tags {
        let Some((key, value)) = tag.split_once('=') else {
            continue;
        };
        if key.trim().eq_ignore_ascii_case("l") {
            let value = value.trim();
            let url = url::Url::parse(value).ok()?;
            if url.scheme() != "https"
                || url.host_str().is_none()
                || !url.username().is_empty()
                || url.password().is_some()
            {
                return None;
            }
            return Some(url.to_string());
        }
    }
    None
}

// ---------------------------------------------------------------------------
// SVG sanitizer
// ---------------------------------------------------------------------------

/// Allowed elements: lowercase name -> canonical name.
const SVG_ELEMENTS: &[(&str, &str)] = &[
    ("svg", "svg"),
    ("g", "g"),
    ("path", "path"),
    ("rect", "rect"),
    ("circle", "circle"),
    ("ellipse", "ellipse"),
    ("polygon", "polygon"),
    ("polyline", "polyline"),
    ("line", "line"),
    ("lineargradient", "linearGradient"),
    ("radialgradient", "radialGradient"),
    ("stop", "stop"),
    ("defs", "defs"),
    ("title", "title"),
    ("desc", "desc"),
];

/// Allowed (presentational and geometric) attributes: lowercase -> canonical.
const SVG_ATTRIBUTES: &[(&str, &str)] = &[
    ("id", "id"),
    ("viewbox", "viewBox"),
    ("width", "width"),
    ("height", "height"),
    ("x", "x"),
    ("y", "y"),
    ("x1", "x1"),
    ("y1", "y1"),
    ("x2", "x2"),
    ("y2", "y2"),
    ("cx", "cx"),
    ("cy", "cy"),
    ("r", "r"),
    ("rx", "rx"),
    ("ry", "ry"),
    ("fx", "fx"),
    ("fy", "fy"),
    ("d", "d"),
    ("points", "points"),
    ("fill", "fill"),
    ("fill-opacity", "fill-opacity"),
    ("fill-rule", "fill-rule"),
    ("clip-rule", "clip-rule"),
    ("stroke", "stroke"),
    ("stroke-width", "stroke-width"),
    ("stroke-linecap", "stroke-linecap"),
    ("stroke-linejoin", "stroke-linejoin"),
    ("stroke-miterlimit", "stroke-miterlimit"),
    ("stroke-opacity", "stroke-opacity"),
    ("stroke-dasharray", "stroke-dasharray"),
    ("stroke-dashoffset", "stroke-dashoffset"),
    ("opacity", "opacity"),
    ("transform", "transform"),
    ("offset", "offset"),
    ("stop-color", "stop-color"),
    ("stop-opacity", "stop-opacity"),
    ("gradientunits", "gradientUnits"),
    ("gradienttransform", "gradientTransform"),
    ("spreadmethod", "spreadMethod"),
    ("preserveaspectratio", "preserveAspectRatio"),
    ("version", "version"),
    ("baseprofile", "baseProfile"),
    ("href", "href"),
];

const MAX_ATTR_VALUE: usize = 4096;
const MAX_SVG_TEXT: usize = 256;

struct Tag {
    name: String,
    closing: bool,
    self_closing: bool,
    attrs: Vec<(String, String)>,
}

fn skip_ws(b: &[u8], mut i: usize) -> usize {
    while i < b.len() && b[i].is_ascii_whitespace() {
        i += 1;
    }
    i
}

/// Parses a tag whose `<` is just before `i`; returns it and the index after `>`.
fn parse_tag(input: &str, mut i: usize) -> Option<(Tag, usize)> {
    let b = input.as_bytes();
    let closing = b.get(i) == Some(&b'/');
    if closing {
        i += 1;
    }
    let start = i;
    while i < b.len() && (b[i].is_ascii_alphanumeric() || matches!(b[i], b':' | b'-' | b'_' | b'.'))
    {
        i += 1;
    }
    if i == start {
        return None;
    }
    let name = input[start..i].to_ascii_lowercase();
    let mut attrs = Vec::new();
    loop {
        i = skip_ws(b, i);
        match b.get(i)? {
            b'>' => {
                return Some((
                    Tag {
                        name,
                        closing,
                        self_closing: false,
                        attrs,
                    },
                    i + 1,
                ));
            }
            b'/' if !closing && b.get(i + 1) == Some(&b'>') => {
                return Some((
                    Tag {
                        name,
                        closing,
                        self_closing: true,
                        attrs,
                    },
                    i + 2,
                ));
            }
            _ if closing => return None,
            _ => {}
        }
        let name_start = i;
        while i < b.len()
            && !b[i].is_ascii_whitespace()
            && !matches!(b[i], b'=' | b'>' | b'/' | b'"' | b'\'' | b'<')
        {
            i += 1;
        }
        if i == name_start {
            return None;
        }
        let attr = input[name_start..i].to_ascii_lowercase();
        i = skip_ws(b, i);
        let mut value = String::new();
        if b.get(i) == Some(&b'=') {
            i = skip_ws(b, i + 1);
            match b.get(i)? {
                &q @ (b'"' | b'\'') => {
                    let from = i + 1;
                    let len = input[from..].find(q as char)?;
                    value = input[from..from + len].to_string();
                    i = from + len + 1;
                }
                _ => {
                    let from = i;
                    while i < b.len() && !b[i].is_ascii_whitespace() && b[i] != b'>' {
                        i += 1;
                    }
                    value = input[from..i].to_string();
                }
            }
        }
        attrs.push((attr, value));
    }
}

fn is_ident(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= 128
        && value
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '.' | ':'))
}

/// Whether an attribute value may be kept. `url(...)` survives only as a bare
/// reference to a local id in `fill`/`stroke`; nothing external ever does.
fn safe_value(attr: &str, value: &str) -> bool {
    if value.len() > MAX_ATTR_VALUE
        || value
            .chars()
            .any(|c| matches!(c, '<' | '>' | '&' | '\\') || c.is_control())
    {
        return false;
    }
    let lower = value.to_ascii_lowercase();
    if [
        "javascript:",
        "vbscript:",
        "data:",
        "expression(",
        "@import",
        "http:",
        "https:",
        "//",
    ]
    .iter()
    .any(|bad| lower.contains(bad))
    {
        return false;
    }
    if lower.contains("url(") {
        if !matches!(attr, "fill" | "stroke") {
            return false;
        }
        let v = value.trim();
        return v
            .strip_prefix("url(#")
            .and_then(|r| r.strip_suffix(')'))
            .is_some_and(is_ident);
    }
    match attr {
        "id" => is_ident(value),
        "href" => value.strip_prefix('#').is_some_and(is_ident),
        _ => true,
    }
}

fn escape(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

/// Rebuilds an SVG keeping only the allowed shapes, gradients and attributes.
/// Scripts, `foreignObject`, `style`, images, animation, `use`, external
/// references, event handlers and CSS `url()` never survive: anything not on the
/// allow list is dropped together with its content. `None` when the document is
/// not a well-formed SVG (mismatched tags, DTD entities, no `<svg>` root) or is
/// larger than a BIMI logo may be.
pub fn sanitize_svg(input: &str) -> Option<String> {
    if input.len() > MAX_BIMI_SVG.max(MAX_ICON) || input.to_ascii_lowercase().contains("<!entity") {
        return None;
    }
    let mut out = String::new();
    let mut stack: Vec<&'static str> = Vec::new();
    let mut skipping = 0usize;
    let mut root_seen = false;
    let mut i = 0;
    while i < input.len() {
        if input.as_bytes()[i] != b'<' {
            let end = input[i..].find('<').map_or(input.len(), |n| i + n);
            if skipping == 0 && matches!(stack.last(), Some(&"title") | Some(&"desc")) {
                let text: String = input[i..end].trim().chars().take(MAX_SVG_TEXT).collect();
                out.push_str(&escape(&text));
            }
            i = end;
            continue;
        }
        let rest = &input[i..];
        let at = i;
        let skip_to = |marker: &str, len: usize| rest.find(marker).map(|n| at + n + len);
        if rest.starts_with("<!--") {
            i = skip_to("-->", 3)?;
            continue;
        }
        if rest.starts_with("<![CDATA[") {
            i = skip_to("]]>", 3)?;
            continue;
        }
        if rest.starts_with("<?") {
            i = skip_to("?>", 2)?;
            continue;
        }
        if rest.starts_with("<!") {
            i = skip_to(">", 1)?;
            continue;
        }
        let (tag, next) = parse_tag(input, i + 1)?;
        i = next;
        if skipping > 0 {
            if tag.closing {
                skipping -= 1;
            } else if !tag.self_closing {
                skipping += 1;
            }
            continue;
        }
        let canonical = SVG_ELEMENTS
            .iter()
            .find(|(l, _)| *l == tag.name)
            .map(|(_, c)| *c);
        if tag.closing {
            let canonical = canonical?;
            if stack.pop() != Some(canonical) {
                return None;
            }
            out.push_str("</");
            out.push_str(canonical);
            out.push('>');
            continue;
        }
        let keep = canonical.filter(|c| {
            if *c == "svg" {
                !root_seen
            } else {
                root_seen && !stack.is_empty()
            }
        });
        let Some(canonical) = keep else {
            if !root_seen && canonical != Some("svg") {
                return None; // the root must be <svg>
            }
            if !tag.self_closing {
                skipping = 1;
            }
            continue;
        };
        out.push('<');
        out.push_str(canonical);
        if canonical == "svg" {
            root_seen = true;
            out.push_str(" xmlns=\"http://www.w3.org/2000/svg\"");
        }
        let mut seen: Vec<&str> = Vec::new();
        for (name, value) in &tag.attrs {
            let name = name.strip_prefix("xlink:").unwrap_or(name);
            let Some((lower, canon)) = SVG_ATTRIBUTES.iter().find(|(l, _)| *l == name) else {
                continue;
            };
            if seen.contains(lower) || !safe_value(lower, value.trim()) {
                continue;
            }
            if *lower == "href" && !matches!(canonical, "linearGradient" | "radialGradient") {
                continue;
            }
            seen.push(lower);
            out.push(' ');
            out.push_str(canon);
            out.push_str("=\"");
            out.push_str(&escape(value.trim()));
            out.push('"');
        }
        if tag.self_closing {
            out.push_str("/>");
        } else {
            out.push('>');
            stack.push(canonical);
        }
    }
    (root_seen && stack.is_empty() && skipping == 0).then_some(out)
}

// ---------------------------------------------------------------------------
// Site icons
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IconLink {
    pub url: String,
    /// Largest declared side in pixels; 0 when undeclared, 512 for `any`.
    pub size: u32,
}

fn declared_size(sizes: &str) -> u32 {
    sizes
        .split_whitespace()
        .map(|s| {
            if s.eq_ignore_ascii_case("any") {
                return 512;
            }
            let (w, h) = s
                .to_ascii_lowercase()
                .split_once('x')
                .map(|(w, h)| (w.to_string(), h.to_string()))
                .unwrap_or_default();
            w.parse::<u32>()
                .unwrap_or(0)
                .max(h.parse::<u32>().unwrap_or(0))
        })
        .max()
        .unwrap_or(0)
}

/// The icon links of a page, resolved against `base`, https only, best first:
/// declared 64 px or more, then undeclared, then smaller; Apple touch icons win ties.
pub fn icon_links(html: &str, base: &url::Url) -> Vec<IconLink> {
    let document = dom_query::Document::from(html);
    let mut found: Vec<(u8, bool, IconLink)> = Vec::new();
    for node in document.select("link").nodes() {
        let (Some(rel), Some(href)) = (node.attr("rel"), node.attr("href")) else {
            continue;
        };
        let rel = rel.to_ascii_lowercase();
        let tokens: Vec<&str> = rel.split_whitespace().collect();
        let apple = tokens.iter().any(|t| t.starts_with("apple-touch-icon"));
        if !apple && !tokens.contains(&"icon") {
            continue;
        }
        let Ok(url) = base.join(href.trim()) else {
            continue;
        };
        if url.scheme() != "https" || !url.username().is_empty() || url.password().is_some() {
            continue;
        }
        let size = node.attr("sizes").map(|s| declared_size(&s)).unwrap_or(0);
        let bucket = if size >= PREFERRED_PX {
            0
        } else if size == 0 {
            1
        } else {
            2
        };
        let url = url.to_string();
        if found.iter().any(|(_, _, l)| l.url == url) {
            continue;
        }
        found.push((bucket, !apple, IconLink { url, size }));
    }
    found.sort_by_key(|(bucket, not_apple, _)| (*bucket, *not_apple));
    found.into_iter().map(|(_, _, l)| l).collect()
}

// ---------------------------------------------------------------------------
// Raster processing
// ---------------------------------------------------------------------------

fn sniff_raster(bytes: &[u8]) -> Option<ImageFormat> {
    if bytes.starts_with(&[0x89, b'P', b'N', b'G']) {
        Some(ImageFormat::Png)
    } else if bytes.starts_with(&[0xff, 0xd8, 0xff]) {
        Some(ImageFormat::Jpeg)
    } else if bytes.len() > 12 && &bytes[..4] == b"RIFF" && &bytes[8..12] == b"WEBP" {
        Some(ImageFormat::WebP)
    } else if bytes.starts_with(&[0, 0, 1, 0]) {
        Some(ImageFormat::Ico)
    } else {
        None
    }
}

fn encode_png(image: &DynamicImage) -> Option<Vec<u8>> {
    let mut out = Vec::new();
    image
        .write_to(&mut Cursor::new(&mut out), ImageFormat::Png)
        .ok()?;
    Some(out)
}

/// Decodes a PNG/ICO/JPEG/WebP icon and returns it as a PNG no larger than
/// 128 px, with its original longest side. `None` when it is not a sane image.
fn normalize_raster(bytes: &[u8]) -> Option<(u32, Vec<u8>)> {
    let format = sniff_raster(bytes)?;
    let (w, h) = image::ImageReader::with_format(Cursor::new(bytes), format)
        .into_dimensions()
        .ok()?;
    if w.max(h) > MAX_SOURCE_PX || w.max(h) < 8 {
        return None;
    }
    let mut image = image::load_from_memory_with_format(bytes, format).ok()?;
    let side = image.width().max(image.height());
    if side > LOGO_PX {
        image = image.resize(LOGO_PX, LOGO_PX, image::imageops::FilterType::Lanczos3);
    }
    Some((
        side,
        encode_png(&DynamicImage::ImageRgba8(image.to_rgba8()))?,
    ))
}

/// The logo contained on a white square, for the toast's circular crop.
fn toast_png(png: &[u8]) -> Option<Vec<u8>> {
    let image = image::load_from_memory_with_format(png, ImageFormat::Png).ok()?;
    let inner = LOGO_PX * 3 / 4;
    let fitted = image
        .resize(inner, inner, image::imageops::FilterType::Lanczos3)
        .to_rgba8();
    let mut canvas = RgbaImage::from_pixel(LOGO_PX, LOGO_PX, Rgba([255, 255, 255, 255]));
    let x = (LOGO_PX - fitted.width()) / 2;
    let y = (LOGO_PX - fitted.height()) / 2;
    image::imageops::overlay(&mut canvas, &fitted, i64::from(x), i64::from(y));
    encode_png(&DynamicImage::ImageRgba8(canvas))
}

/// A downloaded icon as a logo, with its pixel size (SVG counts as large).
fn process_icon(bytes: &[u8], content_type: &str) -> Option<(u32, Found)> {
    if let Some((side, png)) = normalize_raster(bytes) {
        return Some((side, Found::Raster(png)));
    }
    let looks_svg = content_type.contains("svg") || {
        let head = String::from_utf8_lossy(&bytes[..bytes.len().min(512)]).to_ascii_lowercase();
        head.trim_start().starts_with('<') && head.contains("<svg")
    };
    if !looks_svg {
        return None;
    }
    let svg = sanitize_svg(std::str::from_utf8(bytes).ok()?)?;
    Some((PREFERRED_PX, Found::Svg(svg)))
}

// ---------------------------------------------------------------------------
// Network
// ---------------------------------------------------------------------------

struct Fetched {
    bytes: Vec<u8>,
    content_type: String,
    url: url::Url,
}

/// One bounded https GET. Redirects are followed by hand so that each hop is
/// vetted and pinned (`signature_images::vet`); no cookies, no credentials.
async fn fetch(
    url: &str,
    max_bytes: usize,
    accept: &str,
    scope: Scope<'_>,
) -> Result<Fetched, String> {
    tokio::time::timeout(FETCH_TIMEOUT, fetch_inner(url, max_bytes, accept, scope))
        .await
        .unwrap_or_else(|_| Err("timed out after 3 seconds".into()))
}

async fn fetch_inner(
    url: &str,
    max_bytes: usize,
    accept: &str,
    scope: Scope<'_>,
) -> Result<Fetched, String> {
    crate::install_tls_provider();
    let mut current = url::Url::parse(url).map_err(|_| "invalid address".to_string())?;
    if current.scheme() != "https" {
        return Err("only https addresses are supported".into());
    }
    let mut redirects = 0;
    let mut response = loop {
        // Before any DNS resolution: the first request and every hop stay in scope.
        if !scope.allows(&current) {
            return Err("the address is outside the sender's domain".into());
        }
        let pinned = crate::signature_images::vet(&current).await?;
        let mut builder = reqwest::Client::builder()
            .timeout(FETCH_TIMEOUT)
            .redirect(reqwest::redirect::Policy::none())
            .no_proxy()
            .user_agent("Mindy");
        if let Some((host, addr)) = pinned {
            builder = builder.resolve(&host, addr);
        }
        let client = builder.build().map_err(|e| e.to_string())?;
        let response = client
            .get(current.clone())
            .header("Accept", accept)
            .send()
            .await
            .map_err(|e| e.without_url().to_string())?;
        if !response.status().is_redirection() {
            break response;
        }
        let location = response
            .headers()
            .get(reqwest::header::LOCATION)
            .and_then(|v| v.to_str().ok())
            .map(str::to_string)
            .ok_or("a redirect without a destination")?;
        let next = next_hop(&current, &location, redirects, scope)?;
        redirects += 1;
        current = next;
    };
    if !response.status().is_success() {
        return Err(format!(
            "the server answered HTTP {}",
            response.status().as_u16()
        ));
    }
    let content_type = response
        .headers()
        .get(reqwest::header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .map(|v| {
            v.split(';')
                .next()
                .unwrap_or_default()
                .trim()
                .to_ascii_lowercase()
        })
        .unwrap_or_default();
    if response
        .content_length()
        .is_some_and(|n| n > max_bytes as u64)
    {
        return Err("too large".into());
    }
    let mut bytes = Vec::new();
    while let Some(chunk) = response
        .chunk()
        .await
        .map_err(|e| e.without_url().to_string())?
    {
        if bytes.len() + chunk.len() > max_bytes {
            return Err("too large".into());
        }
        bytes.extend_from_slice(&chunk);
    }
    Ok(Fetched {
        bytes,
        content_type,
        url: current,
    })
}

/// TXT records (each record's strings joined) of a name; empty on any failure.
async fn dns_txt(name: &str) -> Vec<String> {
    let name = name.to_string();
    let task = tokio::task::spawn_blocking(move || dns::txt(&name));
    tokio::time::timeout(FETCH_TIMEOUT, task)
        .await
        .ok()
        .and_then(Result::ok)
        .unwrap_or_default()
}

#[cfg(windows)]
mod dns {
    //! `DnsQuery_W` from dnsapi.dll, declared here (layouts of DNS_RECORDW and
    //! its TXT data) so no extra crate or feature is needed.
    use std::ffi::c_void;

    const DNS_TYPE_TEXT: u16 = 16;
    const DNS_FREE_RECORD_LIST: i32 = 1;
    const MAX_STRINGS: u32 = 16;
    const MAX_RECORDS: usize = 64;
    const MAX_CHARS: usize = 1024;

    #[repr(C)]
    #[allow(dead_code)]
    struct DnsRecordW {
        next: *mut DnsRecordW,
        name: *mut u16,
        kind: u16,
        data_length: u16,
        flags: u32,
        ttl: u32,
        reserved: u32,
        string_count: u32,
        strings: [*mut u16; 1],
    }

    #[link(name = "dnsapi")]
    unsafe extern "system" {
        fn DnsQuery_W(
            name: *const u16,
            kind: u16,
            options: u32,
            extra: *mut c_void,
            results: *mut *mut DnsRecordW,
            reserved: *mut *mut c_void,
        ) -> i32;
        fn DnsFree(data: *mut c_void, free_type: i32);
    }

    pub fn txt(name: &str) -> Vec<String> {
        let wide: Vec<u16> = name.encode_utf16().chain(std::iter::once(0)).collect();
        let mut list: *mut DnsRecordW = std::ptr::null_mut();
        let mut records = Vec::new();
        // SAFETY: `wide` is NUL-terminated; on success `list` is a record list
        // owned by dnsapi that is only read while linked and freed once below.
        unsafe {
            if DnsQuery_W(
                wide.as_ptr(),
                DNS_TYPE_TEXT,
                0,
                std::ptr::null_mut(),
                &mut list,
                std::ptr::null_mut(),
            ) != 0
                || list.is_null()
            {
                return records;
            }
            let mut record = list;
            let mut walked = 0;
            while !record.is_null() && walked < MAX_RECORDS {
                walked += 1;
                if (*record).kind == DNS_TYPE_TEXT {
                    let count = (*record).string_count.min(MAX_STRINGS) as usize;
                    let first = std::ptr::addr_of!((*record).strings) as *const *mut u16;
                    let mut joined = String::new();
                    for n in 0..count {
                        let mut p = *first.add(n) as *const u16;
                        if p.is_null() {
                            continue;
                        }
                        let mut units = Vec::new();
                        while *p != 0 && units.len() < MAX_CHARS {
                            units.push(*p);
                            p = p.add(1);
                        }
                        joined.push_str(&String::from_utf16_lossy(&units));
                    }
                    records.push(joined);
                }
                record = (*record).next;
            }
            DnsFree(list as *mut c_void, DNS_FREE_RECORD_LIST);
        }
        records
    }
}

#[cfg(not(windows))]
mod dns {
    /// No resolver binding off Windows: BIMI is skipped, site icons still work.
    pub fn txt(_name: &str) -> Vec<String> {
        Vec::new()
    }
}

/// A logo found by a [`Source`]: a raster as PNG (at most 128 px) or a sanitized SVG.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Found {
    Raster(Vec<u8>),
    Svg(String),
}

/// Where logos come from. The real one is [`NetSource`]; tests use fakes.
pub trait Source {
    /// Looks a domain up (`host` is the sender's full domain, `org` its registrable domain).
    /// `live` turns false when the user switches logos off: stop making requests.
    fn find<'a>(
        &'a self,
        org: &'a str,
        host: &'a str,
        live: &'a AtomicBool,
    ) -> impl Future<Output = Option<Found>> + Send + 'a;
}

pub struct NetSource;

impl Source for NetSource {
    fn find<'a>(
        &'a self,
        org: &'a str,
        host: &'a str,
        live: &'a AtomicBool,
    ) -> impl Future<Output = Option<Found>> + Send + 'a {
        async move {
            if let Ok(Some(svg)) =
                tokio::time::timeout(Duration::from_secs(9), bimi_logo(org, host, live)).await
            {
                return Some(Found::Svg(svg));
            }
            if !live.load(Ordering::Relaxed) {
                return None;
            }
            tokio::time::timeout(Duration::from_secs(14), site_icon(org, live))
                .await
                .ok()
                .flatten()
        }
    }
}

async fn bimi_logo(org: &str, host: &str, live: &AtomicBool) -> Option<String> {
    let mut names = vec![host.to_string()];
    if host != org {
        names.push(org.to_string());
    }
    for name in names {
        if !live.load(Ordering::Relaxed) {
            return None;
        }
        for record in dns_txt(&format!("default._bimi.{name}")).await {
            let Some(url) = parse_bimi(&record) else {
                continue;
            };
            // The domain owner published this URL in its own DNS: any public https
            // host is fine, but redirects may not leave that host.
            let Some(logo_host) = url::Url::parse(&url)
                .ok()
                .and_then(|u| u.host_str().map(str::to_string))
            else {
                continue;
            };
            if !live.load(Ordering::Relaxed) {
                return None;
            }
            let Ok(file) =
                fetch(&url, MAX_BIMI_SVG, "image/svg+xml", Scope::Host(&logo_host)).await
            else {
                continue;
            };
            if let Some(svg) = std::str::from_utf8(&file.bytes).ok().and_then(sanitize_svg) {
                return Some(svg);
            }
        }
    }
    None
}

async fn site_icon(domain: &str, live: &AtomicBool) -> Option<Found> {
    let scope = Scope::Within(domain);
    let home = format!("https://{domain}/");
    let mut base = url::Url::parse(&home).ok()?;
    let mut candidates = Vec::new();
    if let Ok(page) = fetch(&home, MAX_HTML, "text/html,application/xhtml+xml", scope).await {
        base = page.url.clone();
        candidates = icon_links(&String::from_utf8_lossy(&page.bytes), &base);
    }
    // Icons hosted elsewhere (a CDN) are never contacted.
    candidates.retain(|c| url::Url::parse(&c.url).is_ok_and(|u| scope.allows(&u)));
    if let Ok(favicon) = base.join("/favicon.ico") {
        let favicon = favicon.to_string();
        if !candidates.iter().any(|c| c.url == favicon) {
            candidates.push(IconLink {
                url: favicon,
                size: 0,
            });
        }
    }
    candidates.truncate(MAX_CANDIDATES);
    let mut best: Option<(u32, Found)> = None;
    for candidate in candidates {
        if !live.load(Ordering::Relaxed) {
            return None;
        }
        let Ok(file) = fetch(&candidate.url, MAX_ICON, "image/png,image/x-icon,image/vnd.microsoft.icon,image/webp,image/jpeg,image/svg+xml,*/*;q=0.1", scope).await else { continue };
        let Some((side, found)) = process_icon(&file.bytes, &file.content_type) else {
            continue;
        };
        if best.as_ref().is_none_or(|(b, _)| side > *b) {
            best = Some((side, found));
        }
        if best.as_ref().is_some_and(|(b, _)| *b >= PREFERRED_PX) {
            break;
        }
    }
    best.map(|(_, f)| f)
}

// ---------------------------------------------------------------------------
// Cache
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
enum Kind {
    Png,
    Svg,
}

impl Kind {
    fn extension(self) -> &'static str {
        match self {
            Kind::Png => "png",
            Kind::Svg => "svg",
        }
    }

    fn mime(self) -> &'static str {
        match self {
            Kind::Png => "image/png",
            Kind::Svg => "image/svg+xml",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct Entry {
    /// `None`: the domain has no logo (negative result).
    kind: Option<Kind>,
    /// Unix seconds of the lookup.
    fetched: u64,
    /// Unix seconds of the last use (drives pruning).
    used: u64,
}

#[derive(Debug, Default, Serialize, Deserialize)]
struct Index {
    #[serde(default)]
    entries: BTreeMap<String, Entry>,
}

impl Index {
    /// The entry when still inside its time to live (30 days found, 7 days not).
    fn fresh(&self, domain: &str, now: u64) -> Option<&Entry> {
        let entry = self.entries.get(domain)?;
        let ttl = if entry.kind.is_some() {
            HIT_TTL
        } else {
            MISS_TTL
        };
        (now.saturating_sub(entry.fetched) < ttl).then_some(entry)
    }

    fn touch(&mut self, domain: &str, now: u64) {
        if let Some(entry) = self.entries.get_mut(domain) {
            entry.used = now;
        }
    }

    /// Adds or replaces an entry and drops the least recently used ones beyond
    /// `max`; returns the dropped domains.
    fn insert(&mut self, domain: &str, kind: Option<Kind>, now: u64, max: usize) -> Vec<String> {
        self.entries.insert(
            domain.to_string(),
            Entry {
                kind,
                fetched: now,
                used: now,
            },
        );
        let mut dropped = Vec::new();
        while self.entries.len() > max {
            let oldest = self
                .entries
                .iter()
                .filter(|(d, _)| d.as_str() != domain)
                .min_by_key(|(_, e)| e.used)
                .map(|(d, _)| d.clone());
            let Some(oldest) = oldest else { break };
            self.entries.remove(&oldest);
            dropped.push(oldest);
        }
        dropped
    }
}

fn file_stem(domain: &str) -> String {
    let digest = Sha256::digest(domain.as_bytes());
    digest.iter().take(8).map(|b| format!("{b:02x}")).collect()
}

fn now_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

/// `%LOCALAPPDATA%\<identifier>\logos` (the system temp folder without it).
pub fn logos_dir(identifier: &str) -> PathBuf {
    let base = std::env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .unwrap_or_else(std::env::temp_dir);
    base.join(identifier).join("logos")
}

/// A cached logo ready to show.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Logo {
    pub mime: &'static str,
    pub bytes: Vec<u8>,
}

impl Logo {
    pub fn data_uri(&self) -> String {
        format!(
            "data:{};base64,{}",
            self.mime,
            base64::engine::general_purpose::STANDARD.encode(&self.bytes)
        )
    }
}

#[derive(Serialize, Deserialize)]
struct Settings {
    enabled: bool,
}

pub struct BrandLogos {
    dir: PathBuf,
    settings_path: PathBuf,
    enabled: AtomicBool,
    index: Mutex<Index>,
    /// One gate per domain being looked up, so concurrent requests share one lookup.
    gates: Mutex<HashMap<String, Arc<tokio::sync::Mutex<()>>>>,
    permits: tokio::sync::Semaphore,
}

impl BrandLogos {
    /// `config_dir` holds the setting; `logos_dir` the cache. A missing or
    /// unreadable setting means on; an unreadable index starts empty.
    pub fn new(config_dir: &Path, logos_dir: &Path) -> Self {
        let settings_path = config_dir.join(SETTINGS_FILE);
        let enabled = std::fs::read(&settings_path)
            .ok()
            .and_then(|raw| serde_json::from_slice::<Settings>(&raw).ok())
            .map_or(true, |s| s.enabled);
        let index = std::fs::read(logos_dir.join(INDEX_FILE))
            .ok()
            .and_then(|raw| serde_json::from_slice::<Index>(&raw).ok())
            .unwrap_or_default();
        Self {
            dir: logos_dir.to_path_buf(),
            settings_path,
            enabled: AtomicBool::new(enabled),
            index: Mutex::new(index),
            gates: Mutex::new(HashMap::new()),
            permits: tokio::sync::Semaphore::new(MAX_CONCURRENT),
        }
    }

    pub fn enabled(&self) -> bool {
        self.enabled.load(Ordering::Relaxed)
    }

    /// Saves first; the live value only changes once the file is written.
    pub fn set_enabled(&self, enabled: bool) -> AppResult<()> {
        let json = serde_json::to_vec_pretty(&Settings { enabled })
            .map_err(|e| AppError::Storage(e.to_string()))?;
        write_atomic(&self.settings_path, &json)?;
        self.enabled.store(enabled, Ordering::Relaxed);
        Ok(())
    }

    fn path(&self, domain: &str, suffix: &str) -> PathBuf {
        self.dir.join(format!("{}{suffix}", file_stem(domain)))
    }

    fn logo_path(&self, domain: &str, kind: Kind) -> PathBuf {
        self.path(domain, &format!(".{}", kind.extension()))
    }

    fn lock_index(&self) -> std::sync::MutexGuard<'_, Index> {
        self.index.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// `None`: look it up. `Some(None)`: known to have no logo. `Some(Some)`: cached.
    fn cached(&self, org: &str, now: u64) -> Option<Option<Logo>> {
        let mut index = self.lock_index();
        let kind = index.fresh(org, now)?.kind;
        let Some(kind) = kind else { return Some(None) };
        let bytes = std::fs::read(self.logo_path(org, kind)).ok()?;
        index.touch(org, now);
        Some(Some(Logo {
            mime: kind.mime(),
            bytes,
        }))
    }

    fn save_index(&self, index: &Index) {
        if let Ok(json) = serde_json::to_vec(index) {
            if let Err(e) = write_atomic(&self.dir.join(INDEX_FILE), &json) {
                eprintln!("mindy: could not save the logo index: {e}");
            }
        }
    }

    fn remove_files(&self, domain: &str) {
        for suffix in [".png", ".toast.png", ".svg"] {
            let _ = std::fs::remove_file(self.path(domain, suffix));
        }
    }

    /// Records the outcome of a lookup (a miss too) and returns the logo.
    fn store(&self, org: &str, found: Option<Found>, now: u64) -> Option<Logo> {
        let _ = std::fs::create_dir_all(&self.dir);
        self.remove_files(org);
        let (kind, logo) = match found {
            Some(Found::Raster(png)) => {
                if let Some(toast) = toast_png(&png) {
                    let _ = std::fs::write(self.path(org, ".toast.png"), toast);
                }
                (
                    Some(Kind::Png),
                    Some(Logo {
                        mime: Kind::Png.mime(),
                        bytes: png,
                    }),
                )
            }
            Some(Found::Svg(svg)) => (
                Some(Kind::Svg),
                Some(Logo {
                    mime: Kind::Svg.mime(),
                    bytes: svg.into_bytes(),
                }),
            ),
            None => (None, None),
        };
        if let (Some(kind), Some(logo)) = (kind, &logo) {
            if std::fs::write(self.logo_path(org, kind), &logo.bytes).is_err() {
                return Some(logo.clone());
            }
        }
        let dropped = {
            let mut index = self.lock_index();
            let dropped = index.insert(org, kind, now, MAX_DOMAINS);
            self.save_index(&index);
            dropped
        };
        for domain in dropped {
            self.remove_files(&domain);
        }
        logo
    }

    /// The sender's logo, looking the domain up at most once per cache lifetime.
    /// `None` when the setting is off (nothing is looked up or shown), the
    /// address has no usable domain or the domain has no logo.
    pub async fn logo<S: Source>(&self, email: &str, source: &S) -> Option<Logo> {
        if !self.enabled() {
            return None;
        }
        let (host, org) = email_domains(email)?;
        if let Some(known) = self.cached(&org, now_secs()) {
            return known;
        }
        let gate = {
            let mut gates = self.gates.lock().unwrap_or_else(|e| e.into_inner());
            gates.entry(org.clone()).or_default().clone()
        };
        let result = {
            let _turn = gate.lock().await;
            // The lookup that held the gate may have filled the cache meanwhile.
            if !self.enabled() {
                None
            } else if let Some(known) = self.cached(&org, now_secs()) {
                known
            } else {
                let _permit = self.permits.acquire().await.ok()?;
                // The setting may have been switched off while waiting for a turn.
                if self.enabled() {
                    let found = source.find(&org, &host, &self.enabled).await;
                    if self.enabled() {
                        self.store(&org, found, now_secs())
                    } else {
                        None
                    }
                } else {
                    None
                }
            }
        };
        let mut gates = self.gates.lock().unwrap_or_else(|e| e.into_inner());
        if gates.get(&org).is_some_and(|g| Arc::strong_count(g) <= 2) {
            gates.remove(&org);
        }
        result
    }

    /// Path of the cached raster logo prepared for a toast; never fetches.
    pub fn cached_toast_png(&self, email: &str) -> Option<PathBuf> {
        if !self.enabled() {
            return None;
        }
        let (_, org) = email_domains(email)?;
        let kind = self.lock_index().fresh(&org, now_secs())?.kind;
        if kind != Some(Kind::Png) {
            return None;
        }
        let path = self.path(&org, ".toast.png");
        path.is_file().then_some(path)
    }

    /// Deletes every cached logo and the index.
    pub fn clear(&self) -> AppResult<()> {
        let mut index = self.lock_index();
        let domains: Vec<String> = index.entries.keys().cloned().collect();
        for domain in &domains {
            self.remove_files(domain);
        }
        if let Ok(entries) = std::fs::read_dir(&self.dir) {
            for entry in entries.flatten() {
                let path = entry.path();
                if path.is_file()
                    && path
                        .extension()
                        .is_some_and(|x| x == "png" || x == "svg" || x == "json")
                {
                    let _ = std::fs::remove_file(path);
                }
            }
        }
        *index = Index::default();
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn site_icons_cannot_cross_a_nested_private_suffix() {
        let scope = Scope::Within("amazonaws.com");
        let home = url::Url::parse("https://amazonaws.com/").unwrap();
        let icon = url::Url::parse("https://tenant.s3.amazonaws.com/icon.png").unwrap();
        assert_eq!(
            registrable_domain(icon.host_str().unwrap()).as_deref(),
            Some("tenant.s3.amazonaws.com")
        );
        assert!(!scope.allows(&icon));
        assert!(next_hop(&home, icon.as_str(), 0, scope).is_err());
        let ok = url::Url::parse("https://www.amazonaws.com/favicon.ico").unwrap();
        assert!(scope.allows(&ok));
    }

    use super::*;
    use std::sync::atomic::AtomicUsize;

    struct TempDir(PathBuf);

    impl TempDir {
        fn new() -> Self {
            let dir =
                std::env::temp_dir().join(format!("mindy-logos-test-{}", uuid::Uuid::new_v4()));
            std::fs::create_dir_all(&dir).unwrap();
            Self(dir)
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn png(w: u32, h: u32) -> Vec<u8> {
        encode_png(&DynamicImage::ImageRgba8(RgbaImage::from_pixel(
            w,
            h,
            Rgba([200, 30, 30, 255]),
        )))
        .unwrap()
    }

    struct Fake {
        calls: AtomicUsize,
        result: Option<Found>,
    }

    impl Fake {
        fn new(result: Option<Found>) -> Self {
            Self {
                calls: AtomicUsize::new(0),
                result,
            }
        }
        fn calls(&self) -> usize {
            self.calls.load(Ordering::SeqCst)
        }
    }

    impl Source for Fake {
        fn find<'a>(
            &'a self,
            _org: &'a str,
            _host: &'a str,
            _live: &'a AtomicBool,
        ) -> impl Future<Output = Option<Found>> + Send + 'a {
            async move {
                self.calls.fetch_add(1, Ordering::SeqCst);
                tokio::task::yield_now().await;
                self.result.clone()
            }
        }
    }

    fn logos(dir: &TempDir) -> BrandLogos {
        BrandLogos::new(&dir.0, &dir.0.join("logos"))
    }

    #[test]
    fn domains_reduce_to_the_registrable_domain() {
        assert_eq!(
            registrable_domain("mail.github.com").as_deref(),
            Some("github.com")
        );
        assert_eq!(
            registrable_domain("GitHub.com.").as_deref(),
            Some("github.com")
        );
        assert_eq!(
            registrable_domain("a.b.c.example.org").as_deref(),
            Some("example.org")
        );
        assert_eq!(
            registrable_domain("bancos.galicia.com.ar").as_deref(),
            Some("galicia.com.ar")
        );
        assert_eq!(
            registrable_domain("news.bbc.co.uk").as_deref(),
            Some("bbc.co.uk")
        );
        assert_eq!(
            registrable_domain("mail.example.com.ar").as_deref(),
            Some("example.com.ar")
        );
        assert_eq!(
            registrable_domain("example.co.uk").as_deref(),
            Some("example.co.uk")
        );
        // Private suffixes: tenants are separate registrants.
        assert_eq!(
            registrable_domain("tenant.github.io").as_deref(),
            Some("tenant.github.io")
        );
        assert_eq!(
            registrable_domain("www.tenant.github.io").as_deref(),
            Some("tenant.github.io")
        );
        assert_eq!(registrable_domain("github.io"), None);
        assert_eq!(registrable_domain("com.ar"), None);
        assert_eq!(registrable_domain("co.uk"), None);
        assert_eq!(registrable_domain("localhost"), None);
        assert_eq!(registrable_domain("192.168.0.1"), None);
        assert_eq!(registrable_domain("exa mple.com"), None);
        assert_eq!(registrable_domain("bücher.de"), None);
        assert_eq!(registrable_domain(""), None);
        assert_eq!(registrable_domain("a..com"), None);
    }

    #[test]
    fn email_domains_take_the_part_after_the_last_at() {
        assert_eq!(
            email_domains(" <No.Reply@Mail.GitHub.com> "),
            Some(("mail.github.com".into(), "github.com".into()))
        );
        assert_eq!(
            email_domains("x@y@shop.example.com"),
            Some(("shop.example.com".into(), "example.com".into()))
        );
        assert_eq!(email_domains("nobody"), None);
        assert_eq!(email_domains("me@localhost"), None);
    }

    #[test]
    fn bimi_records_are_parsed() {
        assert_eq!(
            parse_bimi("v=BIMI1; l=https://x.example/logo.svg; a=https://x.example/vmc.pem")
                .as_deref(),
            Some("https://x.example/logo.svg")
        );
        assert_eq!(
            parse_bimi(" V=bimi1 ;L=https://x.example/a.svg;").as_deref(),
            Some("https://x.example/a.svg")
        );
        assert_eq!(parse_bimi("v=BIMI1; l="), None); // the domain declined
        assert_eq!(parse_bimi("v=BIMI1; l=http://x.example/a.svg"), None);
        assert_eq!(parse_bimi("v=BIMI1; l=https://user@x.example/a.svg"), None);
        assert_eq!(parse_bimi("v=BIMI1; l=data:image/svg+xml,<svg/>"), None);
        assert_eq!(parse_bimi("l=https://x.example/a.svg; v=BIMI1"), None);
        assert_eq!(parse_bimi("v=spf1 -all"), None);
        assert_eq!(parse_bimi("v=BIMI1; a=https://x.example/vmc.pem"), None);
    }

    #[test]
    fn the_sanitizer_keeps_shapes_and_gradients() {
        let svg = r##"<?xml version="1.0"?><svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 10 10" baseProfile="tiny-ps"><title>Acme</title><defs><linearGradient id="g"><stop offset="0" stop-color="#fff"/></linearGradient></defs><g fill="url(#g)"><path d="M0 0h10v10z" fill-rule="evenodd"/><circle cx="5" cy="5" r="3" stroke="#000"/></g></svg>"##;
        let clean = sanitize_svg(svg).unwrap();
        assert!(clean.starts_with(r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 10 10" baseProfile="tiny-ps">"#), "{clean}");
        for kept in [
            "<title>Acme</title>",
            "<linearGradient id=\"g\">",
            "<stop offset=\"0\" stop-color=\"#fff\"/>",
            "fill=\"url(#g)\"",
            "<path d=\"M0 0h10v10z\" fill-rule=\"evenodd\"/>",
            "<circle cx=\"5\"",
        ] {
            assert!(clean.contains(kept), "{kept} missing from {clean}");
        }
        assert!(clean.ends_with("</svg>"));
    }

    #[test]
    fn the_sanitizer_drops_active_and_external_content() {
        let svg = r##"<svg xmlns="http://www.w3.org/2000/svg" onload="alert(1)" viewBox="0 0 10 10">
            <script>alert(1)</script>
            <foreignObject><div xmlns="http://www.w3.org/1999/xhtml">hi<script>x()</script></div></foreignObject>
            <style>@import url(http://evil.example/x.css); rect { fill: url(http://evil.example/p) }</style>
            <image href="https://evil.example/t.png"/>
            <use href="https://evil.example/s.svg#a"/>
            <a href="javascript:alert(1)"><rect width="1" height="1"/></a>
            <rect width="5" height="5" onclick="x()" style="fill:url(http://evil.example)" fill="url(https://evil.example/p)" stroke="url(#ok)" href="https://evil.example" xlink:href="#a"/>
            <circle r="2" fill="javascript:alert(1)" cx="&#49;"/>
            <path d="M0 0" id="a b"/>
            <linearGradient id="l" xlink:href="#other"/>
            <linearGradient id="m" href="http://evil.example/g"/>
        </svg>"##;
        let clean = sanitize_svg(svg).unwrap();
        for bad in [
            "script",
            "foreignObject",
            "alert",
            "evil",
            "style",
            "<image",
            "<use",
            "<a ",
            "onload",
            "onclick",
            "javascript",
            "div",
            "xlink",
            "&#",
            "id=\"a b\"",
        ] {
            assert!(!clean.contains(bad), "{bad} survived in {clean}");
        }
        assert!(clean.contains("stroke=\"url(#ok)\""), "{clean}");
        assert!(clean.contains("<rect width=\"5\" height=\"5\""), "{clean}");
        assert!(
            clean.contains("<linearGradient id=\"l\" href=\"#other\"/>"),
            "{clean}"
        );
        assert!(clean.contains("<linearGradient id=\"m\"/>"), "{clean}");
    }

    #[test]
    fn the_sanitizer_rejects_what_is_not_a_clean_svg() {
        assert_eq!(sanitize_svg("<html><body>x</body></html>"), None);
        assert_eq!(sanitize_svg("<svg><g></svg>"), None);
        assert_eq!(sanitize_svg("<svg><g></g>"), None);
        assert_eq!(sanitize_svg("not xml"), None);
        assert_eq!(
            sanitize_svg("<!DOCTYPE svg [<!ENTITY x \"y\">]><svg/>"),
            None
        );
        assert_eq!(
            sanitize_svg(&format!("<svg>{}</svg>", " ".repeat(200 * 1024))),
            None
        );
        // A second root and content after it never reach the output.
        let clean = sanitize_svg("<svg><rect/></svg><svg><circle/></svg><rect/>").unwrap();
        assert_eq!(
            clean,
            "<svg xmlns=\"http://www.w3.org/2000/svg\"><rect/></svg>"
        );
    }

    #[test]
    fn fetches_stay_inside_the_senders_domain() {
        let url = |s: &str| url::Url::parse(s).unwrap();
        let site = Scope::Within("example.com.ar");
        assert!(site.allows(&url("https://example.com.ar/favicon.ico")));
        assert!(site.allows(&url("https://www.example.com.ar/a.png")));
        assert!(!site.allows(&url("https://evilexample.com.ar/a.png")));
        assert!(!site.allows(&url("https://example.com.ar.evil.test/a.png")));
        assert!(!site.allows(&url("https://com.ar/a.png")));
        assert!(!site.allows(&url("https://cdn.other.com/a.png")));
        assert!(!site.allows(&url("https://203.0.113.9/a.png")));
        assert!(!Scope::Within("tenant.github.io").allows(&url("https://other.github.io/a.png")));
        assert!(Scope::Within("tenant.github.io").allows(&url("https://tenant.github.io/a.png")));
        // A site's own redirect inside the domain is followed; one leaving it is not.
        let here = url("https://example.com.ar/");
        assert_eq!(
            next_hop(&here, "https://www.example.com.ar/home", 0, site)
                .unwrap()
                .as_str(),
            "https://www.example.com.ar/home"
        );
        assert_eq!(
            next_hop(&here, "/x", 0, site).unwrap().as_str(),
            "https://example.com.ar/x"
        );
        assert!(next_hop(&here, "https://evil.test/", 0, site).is_err());
        assert!(next_hop(&here, "https://example.com.ar.evil.test/", 0, site).is_err());
        assert!(next_hop(&here, "http://example.com.ar/", 0, site).is_err());
        assert!(next_hop(&here, "/x", crate::signature_images::MAX_REDIRECTS, site).is_err());
    }

    #[test]
    fn a_bimi_logo_url_may_be_anywhere_but_its_redirects_stay_on_its_host() {
        let logo = url::Url::parse("https://assets.cdn-host.test/bimi/logo.svg").unwrap();
        let scope = Scope::Host("assets.cdn-host.test");
        assert!(scope.allows(&logo));
        assert!(next_hop(&logo, "/other.svg", 0, scope).is_ok());
        assert!(next_hop(&logo, "https://elsewhere.test/logo.svg", 0, scope).is_err());
        assert!(next_hop(&logo, "https://sub.assets.cdn-host.test/logo.svg", 0, scope).is_err());
        assert!(next_hop(&logo, "https://cdn-host.test/logo.svg", 0, scope).is_err());
    }

    #[tokio::test]
    async fn switching_off_while_waiting_for_a_turn_stops_the_lookup() {
        let dir = TempDir::new();
        let logos = logos(&dir);
        let source = Fake::new(Some(Found::Raster(png(64, 64))));
        let held = logos
            .permits
            .acquire_many(MAX_CONCURRENT as u32)
            .await
            .unwrap();
        let waiting = logos.logo("a@slow.example", &source);
        let switch = async {
            logos.set_enabled(false).unwrap();
            drop(held);
        };
        let (result, ()) = tokio::join!(waiting, switch);
        assert!(result.is_none());
        assert_eq!(source.calls(), 0);
        assert!(logos.cached_toast_png("a@slow.example").is_none());
    }

    #[test]
    fn icon_links_are_resolved_filtered_and_ranked() {
        let html = r#"<html><head>
            <link rel="stylesheet" href="/a.css">
            <link rel="icon" href="/small.png" sizes="16x16">
            <link rel="shortcut icon" href="favicon-plain.ico">
            <link rel="apple-touch-icon" href="//cdn.example.com/apple.png" sizes="180x180">
            <link rel="icon" href="/big.png" sizes="32x32 96x96">
            <link rel="mask-icon" href="/mask.svg">
            <link rel="icon" href="http://example.com/insecure.png">
            <link rel="icon" href="data:image/png;base64,AAAA">
            <link rel="icon" href="/big.png" sizes="96x96">
            </head></html>"#;
        let base = url::Url::parse("https://www.example.com/app/").unwrap();
        let links: Vec<(String, u32)> = icon_links(html, &base)
            .into_iter()
            .map(|l| (l.url, l.size))
            .collect();
        assert_eq!(
            links,
            vec![
                ("https://cdn.example.com/apple.png".to_string(), 180),
                ("https://www.example.com/big.png".to_string(), 96),
                (
                    "https://www.example.com/app/favicon-plain.ico".to_string(),
                    0
                ),
                ("https://www.example.com/small.png".to_string(), 16),
            ]
        );
        assert!(icon_links("<p>no head</p>", &base).is_empty());
    }

    #[test]
    fn rasters_are_normalized_to_at_most_128px() {
        let (side, small) = normalize_raster(&png(300, 150)).unwrap();
        assert_eq!(side, 300);
        let decoded = image::load_from_memory(&small).unwrap();
        assert_eq!((decoded.width(), decoded.height()), (128, 64));
        let (_, tiny) = normalize_raster(&png(32, 32)).unwrap();
        assert_eq!(image::load_from_memory(&tiny).unwrap().width(), 32);
        assert!(normalize_raster(&png(4, 4)).is_none());
        assert!(normalize_raster(b"<html>not an image</html>").is_none());
        let toast = image::load_from_memory(&toast_png(&small).unwrap()).unwrap();
        assert_eq!((toast.width(), toast.height()), (128, 128));
        assert!(matches!(
            process_icon(
                b"<svg xmlns='http://www.w3.org/2000/svg'><rect/></svg>",
                "image/svg+xml"
            ),
            Some((_, Found::Svg(_)))
        ));
        assert!(process_icon(b"<html></html>", "text/html").is_none());
    }

    #[test]
    fn entries_expire_after_30_days_found_and_7_days_missing() {
        let mut index = Index::default();
        index.insert("a.com", Some(Kind::Png), 1000, 10);
        index.insert("b.com", None, 1000, 10);
        assert!(index.fresh("a.com", 1000 + HIT_TTL - 1).is_some());
        assert!(index.fresh("a.com", 1000 + HIT_TTL).is_none());
        assert!(index.fresh("b.com", 1000 + MISS_TTL - 1).is_some());
        assert!(index.fresh("b.com", 1000 + MISS_TTL).is_none());
        assert!(index.fresh("c.com", 1000).is_none());
    }

    #[test]
    fn the_index_drops_the_least_recently_used_domains() {
        let mut index = Index::default();
        index.insert("a.com", Some(Kind::Png), 10, 3);
        index.insert("b.com", None, 20, 3);
        index.insert("c.com", Some(Kind::Svg), 30, 3);
        index.touch("a.com", 40);
        assert_eq!(
            index.insert("d.com", None, 50, 3),
            vec!["b.com".to_string()]
        );
        assert_eq!(
            index.entries.keys().cloned().collect::<Vec<_>>(),
            ["a.com", "c.com", "d.com"]
        );
        assert_eq!(
            index.insert("e.com", None, 60, 3),
            vec!["c.com".to_string()]
        );
    }

    #[tokio::test]
    async fn a_lookup_is_cached_and_not_repeated_for_the_same_domain() {
        let dir = TempDir::new();
        let logos = logos(&dir);
        let source = Fake::new(Some(Found::Raster(png(64, 64))));
        let first = logos.logo("a@mail.example.com", &source).await.unwrap();
        assert_eq!(first.mime, "image/png");
        assert!(first.data_uri().starts_with("data:image/png;base64,"));
        assert!(logos.logo("b@example.com", &source).await.is_some());
        assert_eq!(source.calls(), 1);
        assert!(logos.cached_toast_png("c@example.com").is_some());
        // A new process reads the same cache.
        let again = BrandLogos::new(&dir.0, &dir.0.join("logos"));
        assert!(again.logo("a@example.com", &source).await.is_some());
        assert_eq!(source.calls(), 1);
    }

    #[tokio::test]
    async fn a_missing_logo_is_remembered_too() {
        let dir = TempDir::new();
        let logos = logos(&dir);
        let source = Fake::new(None);
        assert!(logos.logo("a@nologo.example", &source).await.is_none());
        assert!(logos.logo("a@nologo.example", &source).await.is_none());
        assert_eq!(source.calls(), 1);
        assert!(logos.cached_toast_png("a@nologo.example").is_none());
    }

    #[tokio::test]
    async fn concurrent_requests_for_one_domain_share_one_lookup() {
        let dir = TempDir::new();
        let logos = logos(&dir);
        let source = Fake::new(Some(Found::Svg(
            "<svg xmlns=\"http://www.w3.org/2000/svg\"/>".into(),
        )));
        let (a, b, c) = tokio::join!(
            logos.logo("a@x.example", &source),
            logos.logo("b@x.example", &source),
            logos.logo("c@mail.x.example", &source)
        );
        assert!(a.is_some() && b.is_some() && c.is_some());
        assert_eq!(source.calls(), 1);
        assert_eq!(a.unwrap().mime, "image/svg+xml");
        // SVG logos are for the interface only.
        assert!(logos.cached_toast_png("a@x.example").is_none());
    }

    #[tokio::test]
    async fn turned_off_means_no_lookup_and_cached_logos_are_hidden() {
        let dir = TempDir::new();
        let logos = logos(&dir);
        let source = Fake::new(Some(Found::Raster(png(64, 64))));
        assert!(logos.logo("a@one.example", &source).await.is_some());
        logos.set_enabled(false).unwrap();
        assert!(!logos.enabled());
        assert!(logos.logo("a@one.example", &source).await.is_none());
        assert!(logos.logo("a@two.example", &source).await.is_none());
        assert!(logos.cached_toast_png("a@one.example").is_none());
        assert_eq!(source.calls(), 1);
        // The choice survives a restart, and turning it on shows the cache again.
        let restarted = BrandLogos::new(&dir.0, &dir.0.join("logos"));
        assert!(!restarted.enabled());
        restarted.set_enabled(true).unwrap();
        assert!(restarted.logo("a@one.example", &source).await.is_some());
        assert_eq!(source.calls(), 1);
    }

    #[tokio::test]
    async fn clearing_removes_every_cached_logo() {
        let dir = TempDir::new();
        let logos = logos(&dir);
        let source = Fake::new(Some(Found::Raster(png(64, 64))));
        assert!(logos.logo("a@one.example", &source).await.is_some());
        logos.clear().unwrap();
        let left: Vec<_> = std::fs::read_dir(dir.0.join("logos"))
            .unwrap()
            .flatten()
            .collect();
        assert!(left.is_empty(), "{left:?}");
        assert!(logos.logo("a@one.example", &source).await.is_some());
        assert_eq!(source.calls(), 2);
    }

    #[tokio::test]
    async fn addresses_without_a_usable_domain_are_never_looked_up() {
        let dir = TempDir::new();
        let logos = logos(&dir);
        let source = Fake::new(Some(Found::Raster(png(64, 64))));
        assert!(logos.logo("nobody", &source).await.is_none());
        assert!(logos.logo("me@localhost", &source).await.is_none());
        assert_eq!(source.calls(), 0);
    }
}
