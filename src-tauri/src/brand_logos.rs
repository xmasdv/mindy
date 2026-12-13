//! Sender brand logos. The message list, the reader and the desktop toast show
//! a sender's logo instead of their initials when one is known.
//!
//! When a logo may be shown or looked up: only for a message whose receiving
//! server vouched for the sender (`Authentication-Results: dmarc=pass` for the
//! `From` domain, stated by the account's authserv-id) and that is not in the
//! Junk folder. That verdict is computed once, when the list is fetched
//! (`senderVerified` on the message row, see [`SenderCheck`]); the interface
//! asks for a logo only for such rows, so a forged `From: someone@bank.example`
//! never gets the bank's logo and Junk mail cannot trigger a lookup. This module
//! is told an address and does no mail access at all: [`BrandLogos::logo`]
//! looks up the address's organisational domain. The desktop toast has no row
//! and gates the cached logo with the message's [`SenderCheck`]
//! ([`BrandLogos::cached_toast_png`]).
//!
//! Where a logo comes from, in order (one lookup per **registrable** domain,
//! never the full host):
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
//! Safety: every request goes through [`crate::safe_http`], which alone decides
//! what an address may be (https only, no user info, every hop resolved and
//! vetted as a public address, pinned, redirects re-checked and kept inside the
//! domain, no proxy, no cookies or credentials); nothing here re-checks that.
//! On Windows the BIMI TXT lookup uses the Windows DNS API; other platforms
//! use `hickory-resolver` with the system DNS configuration under the same
//! timeout and record limits.
//! Lookups run at most four at a time and concurrent requests for one domain
//! share a single lookup.
//!
//! Cache: `%LOCALAPPDATA%\<identifier>\logos\`. `index.json` is encrypted
//! (AES-256-GCM with the same credential-store key as the header cache, random
//! nonce per write) so the sender domains a user hears from are not readable
//! from disk, and the logo file names are derived from that key and the domain,
//! not from the domain alone. An index that cannot be decrypted (an older plain
//! one, tampering, a lost key) is discarded together with the cached logos.
//! A found logo is kept 30 days, "no logo" 7 days; at most 500 domains (least
//! recently used are dropped). When the setting is off nothing is looked up and
//! cached logos are not shown. The setting lives in `brand_logos.json` in the
//! config folder and is on by default (see `docs/SECURITY.md`).

use std::collections::{BTreeMap, HashMap};
use std::future::Future;
use std::io::Cursor;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use aes_gcm::aead::{Aead, KeyInit, Payload};
use aes_gcm::{Aes256Gcm, Nonce};
use base64::Engine;
use image::{DynamicImage, ImageFormat, Rgba, RgbaImage};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::cache::KeyProvider;
use crate::error::{AppError, AppResult};
use crate::safe_http::{self, ImageKind, Policy, Scope, registrable_domain};
use crate::store::write_atomic;
use crate::trusted::SenderCheck;

const KEY_LEN: usize = 32;
const NONCE_LEN: usize = 12;
const TAG_LEN: usize = 16;
const INDEX_MAGIC: &[u8] = b"MDYL1";
/// Authenticated with the index so it cannot be swapped for another file type.
const INDEX_AAD: &[u8] = b"brand-logos-index";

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
// BIMI
// ---------------------------------------------------------------------------

/// The logo URL of a BIMI record (`v=BIMI1; l=<url>`). `None` when the record
/// is not BIMI or the location is empty or not an absolute URL (the domain
/// declined). What the address may be (https, no user info, a public host) is
/// decided where it is fetched, by [`crate::safe_http`].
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
            return url::Url::parse(value.trim())
                .ok()
                .map(|url| url.to_string());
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

/// Returns the normalised attribute value when it may be kept, or `None` when
/// it must be dropped. XML whitespace (`\t`, `\n`, `\r`) is normalised to ASCII
/// space; all other control characters are rejected. `url(...)` survives only
/// as a bare reference to a local id in `fill`/`stroke`; nothing external ever
/// does.
fn safe_value(attr: &str, value: &str) -> Option<String> {
    let value = value.trim();
    if value.len() > MAX_ATTR_VALUE
        || value.chars().any(|c| {
            matches!(c, '<' | '>' | '&' | '\\')
                || (c.is_control() && !matches!(c, '\t' | '\n' | '\r'))
        })
    {
        return None;
    }
    let normalized: String = value
        .chars()
        .map(|c| match c {
            '\t' | '\n' | '\r' => ' ',
            _ => c,
        })
        .collect();
    let lower = normalized.to_ascii_lowercase();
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
        return None;
    }
    if lower.contains("url(") {
        if !matches!(attr, "fill" | "stroke") {
            return None;
        }
        let ok = normalized
            .strip_prefix("url(#")
            .and_then(|r| r.strip_suffix(')'))
            .is_some_and(is_ident);
        return ok.then_some(normalized);
    }
    let ok = match attr {
        "id" => is_ident(&normalized),
        "href" => normalized.strip_prefix('#').is_some_and(is_ident),
        _ => true,
    };
    ok.then_some(normalized)
}

/// Whether a kept SVG shape element still carries its required geometry
/// attributes (so the sanitized document renders something rather than an empty
/// frame).
fn shape_has_geometry(element: &str, attrs: &[(&str, bool)]) -> bool {
    let has = |name: &str| attrs.iter().any(|(k, non_empty)| *k == name && *non_empty);
    match element {
        "path" => has("d"),
        "rect" => has("width") && has("height"),
        "circle" => has("r"),
        "ellipse" => has("rx") && has("ry"),
        "polygon" | "polyline" => has("points"),
        "line" => has("x1") || has("y1") || has("x2") || has("y2"),
        _ => false,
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
/// not a well-formed SVG (mismatched tags, DTD entities, no `<svg>` root), has
/// no shape with geometry left, or is larger than a BIMI logo may be.
pub fn sanitize_svg(input: &str) -> Option<String> {
    if input.len() > MAX_BIMI_SVG.max(MAX_ICON) || input.to_ascii_lowercase().contains("<!entity") {
        return None;
    }
    let mut out = String::new();
    let mut stack: Vec<&'static str> = Vec::new();
    let mut skipping = 0usize;
    let mut root_seen = false;
    let mut has_geometry = false;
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
        let mut seen: Vec<(&str, bool)> = Vec::new();
        for (name, value) in &tag.attrs {
            let name = name.strip_prefix("xlink:").unwrap_or(name);
            let Some((lower, canon)) = SVG_ATTRIBUTES.iter().find(|(l, _)| *l == name) else {
                continue;
            };
            if seen.iter().any(|(s, _)| s == lower) {
                continue;
            }
            if *lower == "href" && !matches!(canonical, "linearGradient" | "radialGradient") {
                continue;
            }
            let Some(clean) = safe_value(lower, value) else {
                continue;
            };
            seen.push((*lower, !clean.is_empty()));
            out.push(' ');
            out.push_str(canon);
            out.push_str("=\"");
            out.push_str(&escape(&clean));
            out.push('"');
        }
        if !stack.contains(&"defs") && shape_has_geometry(canonical, &seen) {
            has_geometry = true;
        }
        if tag.self_closing {
            out.push_str("/>");
        } else {
            out.push('>');
            stack.push(canonical);
        }
    }
    (root_seen && stack.is_empty() && skipping == 0 && has_geometry).then_some(out)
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

/// The icon links of a page, resolved against `base`, best first: declared 64 px
/// or more, then undeclared, then smaller; Apple touch icons win ties. Which
/// addresses may be fetched is [`crate::safe_http`]'s decision, not this list's.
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

/// Raster formats a logo may be: the shared sniffer's, minus GIF.
fn sniff_raster(bytes: &[u8]) -> Option<ImageFormat> {
    ImageKind::sniff(bytes)
        .filter(|k| *k != ImageKind::Gif)
        .map(ImageKind::format)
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

/// One bounded https GET under the shared outbound policy ([`crate::safe_http`]).
async fn fetch(
    url: &str,
    max_bytes: usize,
    accept: &'static str,
    scope: Scope,
) -> AppResult<safe_http::Response> {
    let mut policy = Policy::new(max_bytes, FETCH_TIMEOUT);
    policy.scope = scope;
    policy.accept = accept;
    safe_http::get(url, &policy).await
}

const MAX_DNS_TXT_STRINGS: usize = 16;
const MAX_DNS_TXT_RECORDS: usize = 64;
const MAX_DNS_TXT_CHARS: usize = 1024;

/// TXT records (each record's strings joined) of a name; empty on any failure.
#[cfg(windows)]
async fn dns_txt(name: &str) -> Vec<String> {
    let name = name.to_string();
    let task = tokio::task::spawn_blocking(move || dns::txt(&name));
    tokio::time::timeout(FETCH_TIMEOUT, task)
        .await
        .ok()
        .and_then(Result::ok)
        .unwrap_or_default()
}

/// TXT records (each record's strings joined) of a name; empty on any failure.
#[cfg(not(windows))]
async fn dns_txt(name: &str) -> Vec<String> {
    dns::txt(name).await
}

/// The BIMI TXT lookup through the Windows DNS API.
#[cfg(windows)]
mod dns {
    use windows::Win32::NetworkManagement::Dns::{
        DNS_QUERY_STANDARD, DNS_RECORDA, DNS_RECORDW, DNS_TYPE_TEXT, DnsFree, DnsFreeRecordList,
        DnsQuery_W,
    };
    use windows::core::HSTRING;

    use super::{MAX_DNS_TXT_CHARS, MAX_DNS_TXT_RECORDS, MAX_DNS_TXT_STRINGS};

    /// The TXT records of `name` (each record's strings joined); empty on any failure.
    pub fn txt(name: &str) -> Vec<String> {
        let name = HSTRING::from(name);
        let mut list: *mut DNS_RECORDA = std::ptr::null_mut();
        let mut records = Vec::new();
        // SAFETY: `name` is a NUL-terminated wide string that outlives the call; on
        // success `list` is a record list owned by dnsapi, read only while linked
        // (the W and A record layouts only differ in their string pointer types, and
        // DnsQuery_W fills wide ones) and released exactly once with DnsFree.
        unsafe {
            let status = DnsQuery_W(
                &name,
                DNS_TYPE_TEXT,
                DNS_QUERY_STANDARD,
                None,
                &mut list,
                None,
            );
            if status.0 != 0 || list.is_null() {
                return records;
            }
            let mut record = list.cast::<DNS_RECORDW>().cast_const();
            let mut walked = 0;
            while !record.is_null() && walked < MAX_DNS_TXT_RECORDS {
                walked += 1;
                let current = &*record;
                if current.wType == DNS_TYPE_TEXT.0 {
                    let txt = &current.Data.TXT;
                    let count = (txt.dwStringCount as usize).min(MAX_DNS_TXT_STRINGS);
                    let first = txt.pStringArray.as_ptr();
                    let mut joined = String::new();
                    for n in 0..count {
                        let string = *first.add(n);
                        if string.is_null() {
                            continue;
                        }
                        let wide = string.as_wide();
                        joined.push_str(&String::from_utf16_lossy(
                            &wide[..wide.len().min(MAX_DNS_TXT_CHARS)],
                        ));
                    }
                    records.push(joined);
                }
                record = current.pNext.cast_const();
            }
            DnsFree(Some(list.cast_const().cast()), DnsFreeRecordList);
        }
        records
    }
}

/// Portable BIMI TXT lookup via `hickory-resolver` using the host system DNS configuration.
#[cfg(not(windows))]
mod dns {
    use std::time::Duration;

    use hickory_resolver::TokioResolver;
    use hickory_resolver::proto::rr::RData;

    use super::{FETCH_TIMEOUT, MAX_DNS_TXT_CHARS, MAX_DNS_TXT_RECORDS, MAX_DNS_TXT_STRINGS};

    /// Joins each TXT record's character-strings while enforcing the same record,
    /// chunk, and character limits as the Windows DNS path.
    pub(super) fn collect_txt_records<'a, R, S>(records: R) -> Vec<String>
    where
        R: IntoIterator<Item = S>,
        S: IntoIterator<Item = &'a [u8]>,
    {
        records
            .into_iter()
            .take(MAX_DNS_TXT_RECORDS)
            .map(|chunks| {
                let mut joined = String::new();
                for chunk in chunks.into_iter().take(MAX_DNS_TXT_STRINGS) {
                    let text = String::from_utf8_lossy(chunk);
                    for ch in text.chars().take(MAX_DNS_TXT_CHARS) {
                        joined.push(ch);
                    }
                }
                joined
            })
            .collect()
    }

    /// Queries TXT records for `name` through `resolver`, bounded by `timeout`
    /// and the shared record/string/character limits. Returns an empty `Vec` on
    /// any resolution error or timeout.
    pub(super) async fn txt_with_resolver(
        resolver: &TokioResolver,
        name: &str,
        timeout: Duration,
    ) -> Vec<String> {
        let trimmed = name.trim();
        if trimmed.is_empty() {
            return Vec::new();
        }
        // Always query as an FQDN so local search domains are never appended to
        // BIMI lookups (`default._bimi.<registrable-domain>.`).
        let fqdn = if trimmed.ends_with('.') {
            trimmed.to_string()
        } else {
            format!("{trimmed}.")
        };
        let Ok(Ok(lookup)) = tokio::time::timeout(timeout, resolver.txt_lookup(fqdn)).await else {
            return Vec::new();
        };
        let txt_records = lookup
            .answers()
            .iter()
            .filter_map(|record| match &record.data {
                RData::TXT(txt) => Some(txt.txt_data.iter().map(Box::as_ref)),
                _ => None,
            });
        collect_txt_records(txt_records)
    }

    /// The TXT records of `name` (each record's strings joined); empty on any failure.
    pub async fn txt(name: &str) -> Vec<String> {
        let Ok(mut builder) = TokioResolver::builder_tokio() else {
            return Vec::new();
        };
        builder.options_mut().timeout = FETCH_TIMEOUT;
        builder.options_mut().attempts = 1;
        let Ok(resolver) = builder.build() else {
            return Vec::new();
        };
        txt_with_resolver(&resolver, name, FETCH_TIMEOUT).await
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
    /// Looks a registrable domain up. `live` turns false when the user switches
    /// logos off: stop making requests.
    fn find<'a>(
        &'a self,
        org: &'a str,
        live: &'a AtomicBool,
    ) -> impl Future<Output = Option<Found>> + Send + 'a;
}

pub struct NetSource;

impl Source for NetSource {
    async fn find(&self, org: &str, live: &AtomicBool) -> Option<Found> {
        if let Ok(Some(svg)) =
            tokio::time::timeout(Duration::from_secs(9), bimi_logo(org, live)).await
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

/// The DNS name of a domain's BIMI record. Only the registrable domain is ever
/// asked about, never the sender's full host.
pub fn bimi_name(org: &str) -> String {
    format!("default._bimi.{org}")
}

async fn bimi_logo(org: &str, live: &AtomicBool) -> Option<String> {
    if !live.load(Ordering::Relaxed) {
        return None;
    }
    for record in dns_txt(&bimi_name(org)).await {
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
        let Ok(file) = fetch(
            &url,
            MAX_BIMI_SVG,
            "image/svg+xml",
            Scope::ExactHost(logo_host),
        )
        .await
        else {
            continue;
        };
        if let Some(svg) = std::str::from_utf8(&file.bytes).ok().and_then(sanitize_svg) {
            return Some(svg);
        }
    }
    None
}

async fn site_icon(domain: &str, live: &AtomicBool) -> Option<Found> {
    let scope = Scope::Within(domain.to_string());
    let home = format!("https://{domain}/");
    let mut base = url::Url::parse(&home).ok()?;
    let mut candidates = Vec::new();
    if let Ok(page) = fetch(
        &home,
        MAX_HTML,
        "text/html,application/xhtml+xml",
        scope.clone(),
    )
    .await
    {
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
        let Ok(file) = fetch(&candidate.url, MAX_ICON, "image/png,image/x-icon,image/vnd.microsoft.icon,image/webp,image/jpeg,image/svg+xml,*/*;q=0.1", scope.clone()).await else { continue };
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
    /// The credential-store secret (also encrypts the header cache). `None`
    /// when the store is unavailable: nothing is cached or shown, so nothing
    /// is looked up either.
    secret: Option<[u8; KEY_LEN]>,
    index: Mutex<Index>,
    /// One gate per domain being looked up, so concurrent requests share one lookup.
    gates: Mutex<HashMap<String, Arc<tokio::sync::Mutex<()>>>>,
    permits: tokio::sync::Semaphore,
}

/// `INDEX_MAGIC | nonce | ciphertext+tag`, AES-256-GCM.
fn seal_index(secret: &[u8; KEY_LEN], plain: &[u8]) -> AppResult<Vec<u8>> {
    let storage = |m: &str| AppError::Storage(m.to_string());
    let cipher =
        Aes256Gcm::new_from_slice(secret).map_err(|_| storage("invalid logo index secret"))?;
    let mut nonce = [0u8; NONCE_LEN];
    getrandom::fill(&mut nonce).map_err(|e| AppError::Secret(format!("no random numbers: {e}")))?;
    let sealed = cipher
        .encrypt(
            &Nonce::from(nonce),
            Payload {
                msg: plain,
                aad: INDEX_AAD,
            },
        )
        .map_err(|_| storage("could not encrypt the logo index"))?;
    let mut out = Vec::with_capacity(INDEX_MAGIC.len() + NONCE_LEN + sealed.len());
    out.extend_from_slice(INDEX_MAGIC);
    out.extend_from_slice(&nonce);
    out.extend_from_slice(&sealed);
    Ok(out)
}

/// `None` for anything that is not a valid, untampered index made with this secret.
fn open_index(secret: &[u8; KEY_LEN], file: &[u8]) -> Option<Vec<u8>> {
    let rest = file.strip_prefix(INDEX_MAGIC)?;
    if rest.len() < NONCE_LEN + TAG_LEN {
        return None;
    }
    let (nonce, sealed) = rest.split_at(NONCE_LEN);
    let nonce = Nonce::try_from(nonce).ok()?;
    Aes256Gcm::new_from_slice(secret)
        .ok()?
        .decrypt(
            &nonce,
            Payload {
                msg: sealed,
                aad: INDEX_AAD,
            },
        )
        .ok()
}

/// Deletes every file Mindy keeps in the logos folder (logos and the index).
fn wipe_files(dir: &Path) {
    if let Ok(entries) = std::fs::read_dir(dir) {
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
}

impl BrandLogos {
    /// `config_dir` holds the setting; `logos_dir` the cache. A missing or
    /// unreadable setting means on. An index that is missing starts empty; one
    /// that cannot be decrypted (older plain format, tampering, lost secret) is
    /// discarded with the logos it described.
    pub fn new(config_dir: &Path, logos_dir: &Path, provider: Arc<dyn KeyProvider>) -> Self {
        let settings_path = config_dir.join(SETTINGS_FILE);
        let enabled = std::fs::read(&settings_path)
            .ok()
            .and_then(|raw| serde_json::from_slice::<Settings>(&raw).ok())
            .is_none_or(|s| s.enabled);
        let secret = provider.key().ok();
        let index = match (std::fs::read(logos_dir.join(INDEX_FILE)), &secret) {
            (Ok(raw), Some(secret)) => open_index(secret, &raw)
                .and_then(|plain| serde_json::from_slice::<Index>(&plain).ok())
                .unwrap_or_else(|| {
                    wipe_files(logos_dir);
                    Index::default()
                }),
            _ => Index::default(),
        };
        Self {
            dir: logos_dir.to_path_buf(),
            settings_path,
            enabled: AtomicBool::new(enabled),
            secret,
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

    /// File name stem of a domain: derived from the secret, so the folder does
    /// not reveal which domains were looked up.
    fn stem(secret: &[u8; KEY_LEN], domain: &str) -> String {
        let mut hash = Sha256::new();
        hash.update(secret);
        hash.update(b"|logo|");
        hash.update(domain.as_bytes());
        hash.finalize()
            .iter()
            .take(12)
            .map(|b| format!("{b:02x}"))
            .collect()
    }

    fn path(&self, secret: &[u8; KEY_LEN], domain: &str, suffix: &str) -> PathBuf {
        self.dir
            .join(format!("{}{suffix}", Self::stem(secret, domain)))
    }

    fn logo_path(&self, secret: &[u8; KEY_LEN], domain: &str, kind: Kind) -> PathBuf {
        self.path(secret, domain, &format!(".{}", kind.extension()))
    }

    fn lock_index(&self) -> std::sync::MutexGuard<'_, Index> {
        crate::state::lock(&self.index)
    }

    /// The organisational domain of a host, when logos can be cached at all
    /// (the credential-store secret is available).
    fn org_of(&self, host: &str) -> Option<String> {
        self.secret?;
        registrable_domain(host)
    }

    /// The organisational domain of the message's authenticated sender (a
    /// verified message outside Junk); `None` for anything else.
    fn org_for(&self, check: &SenderCheck) -> Option<String> {
        self.org_of(check.authenticated_domain()?)
    }

    /// `None`: look it up. `Some(None)`: known to have no logo. `Some(Some)`: cached.
    fn cached(&self, org: &str, now: u64) -> Option<Option<Logo>> {
        let secret = self.secret.as_ref()?;
        let mut index = self.lock_index();
        let kind = index.fresh(org, now)?.kind;
        let Some(kind) = kind else { return Some(None) };
        let bytes = std::fs::read(self.logo_path(secret, org, kind)).ok()?;
        if kind == Kind::Svg
            && std::str::from_utf8(&bytes)
                .ok()
                .and_then(sanitize_svg)
                .is_none()
        {
            return None;
        }
        index.touch(org, now);
        Some(Some(Logo {
            mime: kind.mime(),
            bytes,
        }))
    }

    fn save_index(&self, index: &Index) {
        let Some(secret) = &self.secret else { return };
        let result = serde_json::to_vec(index)
            .map_err(|e| AppError::Storage(e.to_string()))
            .and_then(|json| seal_index(secret, &json))
            .and_then(|sealed| write_atomic(&self.dir.join(INDEX_FILE), &sealed));
        if let Err(e) = result {
            crate::logging::log_error("-", crate::logging::Stage::Logos, &e);
        }
    }

    fn remove_files(&self, domain: &str) {
        let Some(secret) = self.secret.as_ref() else {
            return;
        };
        for suffix in [".png", ".toast.png", ".svg"] {
            let _ = std::fs::remove_file(self.path(secret, domain, suffix));
        }
    }

    /// Records the outcome of a lookup (a miss too) and returns the logo.
    fn store(&self, org: &str, found: Option<Found>, now: u64) -> Option<Logo> {
        let secret = self.secret.as_ref()?;
        let _ = std::fs::create_dir_all(&self.dir);
        self.remove_files(org);
        let (kind, logo) = match found {
            Some(Found::Raster(png)) => {
                if let Some(toast) = toast_png(&png) {
                    let _ = std::fs::write(self.path(secret, org, ".toast.png"), toast);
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
        if let (Some(kind), Some(logo)) = (kind, &logo)
            && std::fs::write(self.logo_path(secret, org, kind), &logo.bytes).is_err()
        {
            return Some(logo.clone());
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

    /// The logo for a sender address, looking its organisational domain up at
    /// most once per cache lifetime. `None` (initials) when the setting is off,
    /// when the address has no usable domain, when the credential store is
    /// unavailable or when the domain has no logo; in the first three cases
    /// nothing is looked up and the cache is not consulted. Whether the sender
    /// was verified is the caller's gate (the row's `senderVerified`).
    pub async fn logo<S: Source>(&self, email: &str, source: &S) -> Option<Logo> {
        if !self.enabled() {
            return None;
        }
        let (_, host) = email.trim().rsplit_once('@')?;
        let org = self.org_of(host)?;
        if let Some(known) = self.cached(&org, now_secs()) {
            return known;
        }
        let gate = {
            let mut gates = crate::state::lock(&self.gates);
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
                    let found = source.find(&org, &self.enabled).await;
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
        let mut gates = crate::state::lock(&self.gates);
        if gates.get(&org).is_some_and(|g| Arc::strong_count(g) <= 2) {
            gates.remove(&org);
        }
        result
    }

    /// Path of the cached raster logo prepared for a toast; never fetches, and
    /// only for a verified, non-Junk message like [`logo`](Self::logo).
    pub fn cached_toast_png(&self, check: &SenderCheck) -> Option<PathBuf> {
        if !self.enabled() {
            return None;
        }
        let org = self.org_for(check)?;
        let kind = self.lock_index().fresh(&org, now_secs())?.kind;
        if kind != Some(Kind::Png) {
            return None;
        }
        let path = self.path(self.secret.as_ref()?, &org, ".toast.png");
        path.is_file().then_some(path)
    }

    /// Deletes every cached logo and the index.
    pub fn clear(&self) -> AppResult<()> {
        let mut index = self.lock_index();
        let domains: Vec<String> = index.entries.keys().cloned().collect();
        for domain in &domains {
            self.remove_files(domain);
        }
        wipe_files(&self.dir);
        *index = Index::default();
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::TempDir;
    use std::sync::atomic::AtomicUsize;

    /// Sealed by an independent AES-256-GCM implementation, so an index written
    /// by any earlier Mindy build keeps opening after a cipher crate upgrade.
    #[test]
    fn an_index_sealed_by_another_aes_gcm_implementation_opens() {
        let body = base64::engine::general_purpose::STANDARD
            .decode("AAECAwQFBgcICQoLmTT6rlkrCof6MEPtteOkUaBY6MHwMAyKTj8E5jOLqrHYYur4wPHrff6S")
            .unwrap();
        let file = [INDEX_MAGIC, body.as_slice()].concat();
        assert_eq!(
            open_index(&[9; KEY_LEN], &file).as_deref(),
            Some(b"sealed before aes-gcm 0.11".as_slice())
        );
        assert_eq!(open_index(&[8; KEY_LEN], &file), None);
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
        async fn find(&self, _org: &str, _live: &AtomicBool) -> Option<Found> {
            self.calls.fetch_add(1, Ordering::SeqCst);
            tokio::task::yield_now().await;
            self.result.clone()
        }
    }

    struct Fixed([u8; KEY_LEN]);

    impl KeyProvider for Fixed {
        fn key(&self) -> AppResult<[u8; KEY_LEN]> {
            Ok(self.0)
        }
    }

    struct Unavailable;

    impl KeyProvider for Unavailable {
        fn key(&self) -> AppResult<[u8; KEY_LEN]> {
            Err(AppError::Secret("credential store unavailable".into()))
        }
    }

    fn fixed(byte: u8) -> Arc<dyn KeyProvider> {
        Arc::new(Fixed([byte; KEY_LEN]))
    }

    fn logos(dir: &TempDir) -> BrandLogos {
        BrandLogos::new(&dir.0, &dir.0.join("logos"), fixed(7))
    }

    /// The authserv-id the test account has learned.
    const AUTHSERV: &str = "mx.test";

    /// A message the receiving server authenticated for the address's domain.
    fn ok(email: &str) -> SenderCheck {
        let host = email.rsplit_once('@').map_or("", |(_, h)| h);
        let raw = format!(
            "Authentication-Results: mx.test; dmarc=pass header.from={host}\r\nFrom: {email}\r\n\r\n"
        );
        SenderCheck::from_headers(raw.as_bytes(), false, Some(AUTHSERV))
    }

    /// The same message sitting in the Junk folder.
    fn junk(email: &str) -> SenderCheck {
        let host = email.rsplit_once('@').map_or("", |(_, h)| h);
        let raw = format!(
            "Authentication-Results: mx.test; dmarc=pass header.from={host}\r\nFrom: {email}\r\n\r\n"
        );
        SenderCheck::from_headers(raw.as_bytes(), true, Some(AUTHSERV))
    }

    /// A spoofed message: the server says the sender failed DMARC.
    fn spoofed(email: &str) -> SenderCheck {
        let host = email.rsplit_once('@').map_or("", |(_, h)| h);
        let raw = format!(
            "Authentication-Results: mx.test; dmarc=fail header.from={host}\r\nAuthentication-Results: mx.test; dmarc=pass header.from={host}\r\nFrom: {email}\r\n\r\n"
        );
        SenderCheck::from_headers(raw.as_bytes(), false, Some(AUTHSERV))
    }

    #[tokio::test]
    async fn the_toast_logo_is_gated_by_the_message_verdict_and_never_fetches() {
        let dir = TempDir::new();
        let logos = logos(&dir);
        let source = Fake::new(Some(Found::Raster(png(64, 64))));
        let email = "billing@bank.example";
        let unverified = [
            ("spoofed", spoofed(email)),
            ("junk", junk(email)),
            ("header unavailable", SenderCheck::unverified(false)),
            (
                "no authentication results",
                SenderCheck::from_headers(
                    format!("From: {email}\r\n\r\n").as_bytes(),
                    false,
                    Some(AUTHSERV),
                ),
            ),
            (
                "authserv-id not learned",
                SenderCheck::from_headers(
                    format!(
                        "Authentication-Results: mx.test; dmarc=pass header.from=bank.example\r\nFrom: {email}\r\n\r\n"
                    )
                    .as_bytes(),
                    false,
                    None,
                ),
            ),
        ];
        for (label, check) in &unverified {
            assert!(logos.cached_toast_png(check).is_none(), "{label}");
        }
        assert_eq!(source.calls(), 0, "a toast never looks anything up");
        // The row's gate (senderVerified) let this address through: the lookup is
        // by organisational domain and the logo is cached for it...
        assert!(logos.logo(email, &source).await.is_some());
        assert_eq!(source.calls(), 1);
        assert!(logos.cached_toast_png(&ok(email)).is_some());
        // ...but the toast still gets it only for a verified message outside Junk.
        for (label, check) in &unverified {
            assert!(logos.cached_toast_png(check).is_none(), "{label}");
        }
        assert_eq!(source.calls(), 1);
    }

    #[tokio::test]
    async fn lookups_use_the_registrable_domain_only() {
        struct Spy(Mutex<Vec<String>>);
        impl Source for Spy {
            async fn find(&self, org: &str, _live: &AtomicBool) -> Option<Found> {
                self.0.lock().unwrap().push(org.to_string());
                None
            }
        }
        let dir = TempDir::new();
        let logos = logos(&dir);
        let spy = Spy(Mutex::new(Vec::new()));
        logos.logo("alerts@mail.eu.shop.example.com", &spy).await;
        logos.logo("x@tenant.github.io", &spy).await;
        assert_eq!(
            *spy.0.lock().unwrap(),
            vec!["example.com", "tenant.github.io"]
        );
        assert_eq!(bimi_name("example.com"), "default._bimi.example.com");
    }

    #[tokio::test]
    async fn the_index_on_disk_is_encrypted_and_hides_the_domains() {
        let dir = TempDir::new();
        let logos = logos(&dir);
        let source = Fake::new(Some(Found::Raster(png(64, 64))));
        assert!(logos.logo("a@secret-bank.example", &source).await.is_some());
        let folder = dir.0.join("logos");
        let index = std::fs::read(folder.join(INDEX_FILE)).unwrap();
        assert!(index.starts_with(INDEX_MAGIC));
        assert!(
            serde_json::from_slice::<serde_json::Value>(&index).is_err(),
            "not JSON"
        );
        let needle = b"secret-bank";
        assert!(
            !index.windows(needle.len()).any(|w| w == needle),
            "domain readable in the index"
        );
        // File names do not reveal the domain either: they differ with the secret.
        let names = |d: &Path| -> Vec<String> {
            let mut v: Vec<String> = std::fs::read_dir(d)
                .unwrap()
                .flatten()
                .map(|e| e.file_name().to_string_lossy().into_owned())
                .collect();
            v.sort();
            v
        };
        let other = TempDir::new();
        let other_logos = BrandLogos::new(&other.0, &other.0.join("logos"), fixed(9));
        assert!(
            other_logos
                .logo("a@secret-bank.example", &source)
                .await
                .is_some()
        );
        assert_ne!(names(&folder), names(&other.0.join("logos")));
        let plain_stem: String = Sha256::digest(b"secret-bank.example")
            .iter()
            .take(8)
            .map(|b| format!("{b:02x}"))
            .collect();
        assert!(!names(&folder).iter().any(|n| n.starts_with(&plain_stem)));
    }

    #[tokio::test]
    async fn a_plain_tampered_or_foreign_index_is_discarded_with_its_logos() {
        let dir = TempDir::new();
        let source = Fake::new(Some(Found::Raster(png(64, 64))));
        let first = logos(&dir);
        assert!(first.logo("a@one.example", &source).await.is_some());
        let folder = dir.0.join("logos");
        let index_path = folder.join(INDEX_FILE);
        let populated = || std::fs::read_dir(&folder).unwrap().flatten().count();
        assert!(populated() >= 3, "index, logo and toast logo");

        // Another secret cannot read it: starts empty and wipes.
        let foreign = BrandLogos::new(&dir.0, &folder, fixed(9));
        assert_eq!(populated(), 0);
        assert!(foreign.lock_index().entries.is_empty());

        // A tampered file fails authentication.
        let again = logos(&dir);
        assert!(again.logo("a@one.example", &source).await.is_some());
        let mut tampered = std::fs::read(&index_path).unwrap();
        let last = tampered.len() - 1;
        tampered[last] ^= 1;
        std::fs::write(&index_path, &tampered).unwrap();
        let after = logos(&dir);
        assert!(after.lock_index().entries.is_empty());
        assert_eq!(populated(), 0);

        // The older plain-JSON index is not trusted or read.
        std::fs::create_dir_all(&folder).unwrap();
        std::fs::write(
            &index_path,
            br#"{"entries":{"one.example":{"kind":"png","fetched":1,"used":1}}}"#,
        )
        .unwrap();
        std::fs::write(folder.join("0123456789abcdef.png"), b"old").unwrap();
        let upgraded = logos(&dir);
        assert!(upgraded.lock_index().entries.is_empty());
        assert_eq!(populated(), 0);
    }

    #[tokio::test]
    async fn without_the_credential_store_nothing_is_cached_shown_or_looked_up() {
        let dir = TempDir::new();
        let logos = BrandLogos::new(&dir.0, &dir.0.join("logos"), Arc::new(Unavailable));
        let source = Fake::new(Some(Found::Raster(png(64, 64))));
        assert!(logos.logo("a@one.example", &source).await.is_none());
        assert!(logos.cached_toast_png(&ok("a@one.example")).is_none());
        assert_eq!(source.calls(), 0);
        assert!(!dir.0.join("logos").exists());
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
        assert_eq!(parse_bimi("v=BIMI1; l=not a url"), None);
        // Whether an address may be fetched is safe_http's decision (see its tests).
        assert_eq!(
            parse_bimi("v=BIMI1; l=http://x.example/a.svg").as_deref(),
            Some("http://x.example/a.svg")
        );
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
        let clean = sanitize_svg(
            "<svg><rect width=\"1\" height=\"1\"/></svg><svg><circle r=\"1\"/></svg><rect width=\"1\" height=\"1\"/>",
        )
        .unwrap();
        assert_eq!(
            clean,
            "<svg xmlns=\"http://www.w3.org/2000/svg\"><rect width=\"1\" height=\"1\"/></svg>"
        );
    }

    #[test]
    fn the_sanitizer_normalises_tabs_and_newlines_and_rejects_other_control_chars() {
        let bimi = "<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 100 100\">\
            <path fill=\"#003865\" d=\"M10 10\r\n\tL50 10\n\tL30 50 Z\"/>\
            </svg>";
        let clean = sanitize_svg(bimi).unwrap();
        assert!(
            clean.contains("d=\"M10 10   L50 10  L30 50 Z\""),
            "expected normalised d in {clean}"
        );
        assert!(clean.contains("fill=\"#003865\""), "{clean}");
        assert!(
            !clean.contains(['\t', '\n', '\r']),
            "raw whitespace leaked into {clean}"
        );

        // Other control characters are still rejected.
        for bad in ['\x00', '\x07', '\x1b'] {
            let bad_d = format!(
                "<svg xmlns=\"http://www.w3.org/2000/svg\"><path d=\"M0 0{bad}L10 10\"/></svg>"
            );
            assert_eq!(sanitize_svg(&bad_d), None, "control char {bad:?} in d");

            let bad_fill = format!(
                "<svg xmlns=\"http://www.w3.org/2000/svg\"><path fill=\"#fff{bad}\" d=\"M0 0L10 10\"/></svg>"
            );
            let sanitized = sanitize_svg(&bad_fill).unwrap();
            assert!(
                !sanitized.contains("fill="),
                "control char {bad:?} in fill survived: {sanitized}"
            );
        }
    }

    #[test]
    fn the_sanitizer_returns_none_when_no_shape_keeps_geometry() {
        for empty in [
            "<svg xmlns=\"http://www.w3.org/2000/svg\"></svg>",
            "<svg xmlns=\"http://www.w3.org/2000/svg\"><path fill=\"#003865\"/></svg>",
            "<svg xmlns=\"http://www.w3.org/2000/svg\"><path d=\"  \t\r\n \"/></svg>",
            "<svg xmlns=\"http://www.w3.org/2000/svg\"><rect width=\"10\"/><circle cx=\"5\"/><ellipse rx=\"5\"/><polygon/><polyline/><line stroke=\"#000\"/></svg>",
            "<svg xmlns=\"http://www.w3.org/2000/svg\"><defs><path d=\"M0 0h10z\"/></defs></svg>",
        ] {
            assert_eq!(sanitize_svg(empty), None, "expected None for {empty}");
        }

        for valid in [
            "<svg xmlns=\"http://www.w3.org/2000/svg\"><circle r=\"3\"/></svg>",
            "<svg xmlns=\"http://www.w3.org/2000/svg\"><ellipse rx=\"4\" ry=\"2\"/></svg>",
            "<svg xmlns=\"http://www.w3.org/2000/svg\"><polygon points=\"0,0 10,10 0,10\"/></svg>",
            "<svg xmlns=\"http://www.w3.org/2000/svg\"><line x2=\"10\" y2=\"10\"/></svg>",
        ] {
            assert!(sanitize_svg(valid).is_some(), "expected Some for {valid}");
        }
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
        assert!(logos.cached_toast_png(&ok("a@slow.example")).is_none());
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
                // Not filtered here: safe_http refuses these when they are fetched.
                ("http://example.com/insecure.png".to_string(), 0),
                ("data:image/png;base64,AAAA".to_string(), 0),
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
                b"<svg xmlns='http://www.w3.org/2000/svg'><rect width='10' height='10'/></svg>",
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
        assert!(logos.cached_toast_png(&ok("c@example.com")).is_some());
        // A new process reads the same cache.
        let again = BrandLogos::new(&dir.0, &dir.0.join("logos"), fixed(7));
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
        assert!(logos.cached_toast_png(&ok("a@nologo.example")).is_none());
    }

    #[tokio::test]
    async fn concurrent_requests_for_one_domain_share_one_lookup() {
        let dir = TempDir::new();
        let logos = logos(&dir);
        let source = Fake::new(Some(Found::Svg(
            "<svg xmlns=\"http://www.w3.org/2000/svg\"><rect width=\"1\" height=\"1\"/></svg>"
                .into(),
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
        assert!(logos.cached_toast_png(&ok("a@x.example")).is_none());
    }

    #[tokio::test]
    async fn cached_empty_svg_is_refetched() {
        let dir = TempDir::new();
        let logos = logos(&dir);
        // Simulate a 1.1.0 cache entry whose path `d` attributes were stripped.
        logos.store(
            "rastreator.example",
            Some(Found::Svg(
                "<svg xmlns=\"http://www.w3.org/2000/svg\"><path fill=\"#003865\"/></svg>".into(),
            )),
            now_secs(),
        );
        let repaired = "<svg xmlns=\"http://www.w3.org/2000/svg\"><path fill=\"#003865\" d=\"M0 0L10 10\"/></svg>";
        let source = Fake::new(Some(Found::Svg(repaired.into())));

        let fetched = logos
            .logo("info@rastreator.example", &source)
            .await
            .unwrap();
        assert_eq!(source.calls(), 1);
        assert_eq!(fetched.bytes, repaired.as_bytes());

        // Subsequent reads serve the repaired SVG from cache without refetching.
        let cached = logos
            .logo("info@rastreator.example", &source)
            .await
            .unwrap();
        assert_eq!(source.calls(), 1);
        assert_eq!(cached.bytes, repaired.as_bytes());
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
        assert!(logos.cached_toast_png(&ok("a@one.example")).is_none());
        assert_eq!(source.calls(), 1);
        // The choice survives a restart, and turning it on shows the cache again.
        let restarted = BrandLogos::new(&dir.0, &dir.0.join("logos"), fixed(7));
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

    #[cfg(not(windows))]
    #[test]
    fn portable_dns_collect_txt_records_enforces_limits() {
        // Multi-chunk TXT record is joined in order.
        let joined = dns::collect_txt_records([vec![
            b"v=BIMI1; ".as_slice(),
            b"l=https://example.com/logo.svg".as_slice(),
        ]]);
        assert_eq!(joined, vec!["v=BIMI1; l=https://example.com/logo.svg"]);

        // Record count is capped at MAX_DNS_TXT_RECORDS.
        let many_records: Vec<Vec<&[u8]>> = (0..MAX_DNS_TXT_RECORDS + 10)
            .map(|_| vec![b"v=BIMI1; l=https://example.com/a.svg".as_slice()])
            .collect();
        assert_eq!(
            dns::collect_txt_records(many_records).len(),
            MAX_DNS_TXT_RECORDS
        );

        // Character-string count per record is capped at MAX_DNS_TXT_STRINGS.
        let many_chunks: Vec<&[u8]> = vec![b"x"; MAX_DNS_TXT_STRINGS + 5];
        let capped_chunks = dns::collect_txt_records([many_chunks]);
        assert_eq!(capped_chunks, vec!["x".repeat(MAX_DNS_TXT_STRINGS)]);

        // Each chunk is capped at MAX_DNS_TXT_CHARS.
        let long_chunk = "a".repeat(MAX_DNS_TXT_CHARS + 50);
        let capped_chars = dns::collect_txt_records([[long_chunk.as_bytes()]]);
        assert_eq!(capped_chars[0].chars().count(), MAX_DNS_TXT_CHARS);
    }

    #[cfg(not(windows))]
    fn local_udp_resolver(
        addr: std::net::SocketAddr,
        timeout: Duration,
    ) -> hickory_resolver::TokioResolver {
        use hickory_resolver::TokioResolver;
        use hickory_resolver::config::{ConnectionConfig, NameServerConfig, ResolverConfig};
        use hickory_resolver::net::runtime::TokioRuntimeProvider;

        let mut conn = ConnectionConfig::udp();
        conn.port = addr.port();
        let ns = NameServerConfig::new(addr.ip(), true, vec![conn]);
        let mut builder = TokioResolver::builder_with_config(
            ResolverConfig::from_name_servers(vec![ns]),
            TokioRuntimeProvider::default(),
        );
        builder.options_mut().timeout = timeout;
        builder.options_mut().attempts = 1;
        builder.build().unwrap()
    }

    #[cfg(not(windows))]
    #[tokio::test]
    async fn portable_dns_txt_resolves_multi_chunk_bimi_record_over_local_udp() {
        use hickory_resolver::proto::op::{Message, OpCode, ResponseCode};
        use hickory_resolver::proto::rr::{RData, Record, rdata::TXT};

        let socket = tokio::net::UdpSocket::bind("127.0.0.1:0").await.unwrap();
        let addr = socket.local_addr().unwrap();

        let server = tokio::spawn(async move {
            let mut buf = [0u8; 512];
            let (len, peer) = socket.recv_from(&mut buf).await.unwrap();
            let req = Message::from_vec(&buf[..len]).unwrap();
            let query = req.queries[0].clone();

            let mut resp = Message::response(req.metadata.id, OpCode::Query);
            resp.metadata.recursion_desired = req.metadata.recursion_desired;
            resp.metadata.recursion_available = true;
            resp.metadata.response_code = ResponseCode::NoError;
            resp.add_query(query.clone());
            let txt = TXT::try_new(
                [b"v=BIMI1; ".as_slice(), b"l=https://brand.example/logo.svg"]
                    .into_iter()
                    .map(|chunk| chunk.to_vec().into_boxed_slice()),
            )
            .unwrap();
            resp.add_answer(Record::from_rdata(
                query.name().clone(),
                60,
                RData::TXT(txt),
            ));
            let wire = resp.to_vec().unwrap();
            socket.send_to(&wire, peer).await.unwrap();
        });

        let resolver = local_udp_resolver(addr, FETCH_TIMEOUT);
        let records =
            dns::txt_with_resolver(&resolver, "default._bimi.brand.example", FETCH_TIMEOUT).await;
        server.await.unwrap();

        assert_eq!(records, vec!["v=BIMI1; l=https://brand.example/logo.svg"]);
        assert_eq!(
            parse_bimi(&records[0]).as_deref(),
            Some("https://brand.example/logo.svg")
        );
    }

    #[cfg(not(windows))]
    #[tokio::test]
    async fn portable_dns_txt_returns_empty_on_nxdomain_and_timeout() {
        use hickory_resolver::proto::op::{Message, OpCode, ResponseCode};

        // NXDOMAIN returns an empty Vec.
        let nx_socket = tokio::net::UdpSocket::bind("127.0.0.1:0").await.unwrap();
        let nx_addr = nx_socket.local_addr().unwrap();
        let nx_server = tokio::spawn(async move {
            let mut buf = [0u8; 512];
            let (len, peer) = nx_socket.recv_from(&mut buf).await.unwrap();
            let req = Message::from_vec(&buf[..len]).unwrap();
            let mut resp = Message::response(req.metadata.id, OpCode::Query);
            resp.metadata.recursion_desired = req.metadata.recursion_desired;
            resp.metadata.recursion_available = true;
            resp.metadata.response_code = ResponseCode::NXDomain;
            resp.add_query(req.queries[0].clone());
            nx_socket
                .send_to(&resp.to_vec().unwrap(), peer)
                .await
                .unwrap();
        });

        let nx_resolver = local_udp_resolver(nx_addr, FETCH_TIMEOUT);
        let missing =
            dns::txt_with_resolver(&nx_resolver, "default._bimi.missing.example", FETCH_TIMEOUT)
                .await;
        nx_server.await.unwrap();
        assert!(missing.is_empty());

        // Silent UDP socket hits the timeout and returns an empty Vec.
        let silent = tokio::net::UdpSocket::bind("127.0.0.1:0").await.unwrap();
        let silent_addr = silent.local_addr().unwrap();
        let timeout = Duration::from_millis(120);
        let slow_resolver = local_udp_resolver(silent_addr, timeout);
        let timed_out =
            dns::txt_with_resolver(&slow_resolver, "default._bimi.slow.example", timeout).await;
        assert!(timed_out.is_empty());
        drop(silent);

        // Empty name returns immediately without querying.
        assert!(
            dns::txt_with_resolver(&nx_resolver, "   ", FETCH_TIMEOUT)
                .await
                .is_empty()
        );
    }
}
