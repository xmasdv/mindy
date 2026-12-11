//! Signature images. Images in a signature are embedded once, when the
//! signature is saved (or optimized): remote ones are downloaded, checked,
//! optimized and stored as `data:` URIs inside the signature HTML. Sending
//! then turns every `data:` image into an inline MIME part (`cid:`), so a
//! message never depends on a server the recipient's client may block, and
//! nothing is downloaded when sending.
//!
//! Limits: only `http`/`https`, 10 s per image, 3 redirects (never from
//! https to http), 2 MB while streaming, `Content-Type` must be PNG, JPEG,
//! GIF or WebP and the magic bytes must agree. No cookies or credentials.
//! Destinations: every hop (the first request and each redirect) is resolved
//! by Mindy and must be a public internet address (no loopback, private,
//! link-local, CGNAT, multicast, documentation, ULA or IPv4-mapped forms);
//! the request is pinned to the vetted address, so DNS cannot change its mind
//! between the check and the connection. URLs with a user name or password are
//! refused and system proxies are not used.
//! A failing image is left as it was and reported; it never fails a save.
//! Embedded images are budgeted against the signature size limit: one that
//! does not fit keeps its link and is reported.
//!
//! Optimization: images wider than 600 px, larger than 150 KB, or WebP (not
//! shown by Outlook) are decoded and re-encoded (JPEG stays JPEG, everything
//! else becomes PNG), downscaled to 600 px wide when needed. An animated GIF
//! is only touched when it needs that; then only its first frame is kept.
//! Re-encoding that does not shrink a file by at least 10% keeps the original
//! bytes, so optimizing an already optimized image changes nothing.

use std::collections::{HashMap, HashSet};
use std::io::Cursor;
use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::path::Path;
use std::time::Duration;

use base64::Engine;
use image::{DynamicImage, ExtendedColorType, ImageEncoder, ImageFormat};
use serde::Serialize;

use crate::error::{AppError, AppResult};
use crate::signatures::MAX_HTML_BYTES;

/// Largest download of one remote image.
const MAX_DOWNLOAD_BYTES: usize = 2 * 1024 * 1024;
/// Largest local image file the picker accepts.
const MAX_LOCAL_BYTES: u64 = 10 * 1024 * 1024;
/// Widest image kept as is; wider ones are downscaled to this.
const MAX_WIDTH: u32 = 600;
/// Larger files are re-encoded.
const OPTIMIZE_ABOVE_BYTES: usize = 150 * 1024;
/// Decoding a bigger picture could exhaust memory.
const MAX_PIXELS: u64 = 25_000_000;
/// Images processed per signature.
const MAX_IMAGES: usize = 20;
const JPEG_QUALITY: u8 = 82;

/// Image formats mail clients show.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    Png,
    Jpeg,
    Gif,
    Webp,
}

impl Kind {
    /// Recognizes the format by its magic bytes.
    fn sniff(bytes: &[u8]) -> Option<Self> {
        if bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
            Some(Self::Png)
        } else if bytes.starts_with(&[0xFF, 0xD8, 0xFF]) {
            Some(Self::Jpeg)
        } else if bytes.starts_with(b"GIF87a") || bytes.starts_with(b"GIF89a") {
            Some(Self::Gif)
        } else if bytes.len() > 12 && &bytes[..4] == b"RIFF" && &bytes[8..12] == b"WEBP" {
            Some(Self::Webp)
        } else {
            None
        }
    }

    fn from_mime(mime: &str) -> Option<Self> {
        match mime {
            "image/png" => Some(Self::Png),
            "image/jpeg" => Some(Self::Jpeg),
            "image/gif" => Some(Self::Gif),
            "image/webp" => Some(Self::Webp),
            _ => None,
        }
    }

    fn mime(self) -> &'static str {
        match self {
            Self::Png => "image/png",
            Self::Jpeg => "image/jpeg",
            Self::Gif => "image/gif",
            Self::Webp => "image/webp",
        }
    }

    fn format(self) -> ImageFormat {
        match self {
            Self::Png => ImageFormat::Png,
            Self::Jpeg => ImageFormat::Jpeg,
            Self::Gif => ImageFormat::Gif,
            Self::Webp => ImageFormat::WebP,
        }
    }
}

/// An image ready to be stored in a signature.
#[derive(Debug, Clone)]
struct Prepared {
    content_type: &'static str,
    bytes: Vec<u8>,
    /// Pixel size of `bytes`.
    width: u32,
    height: u32,
    /// The bytes were re-encoded or downscaled.
    optimized: bool,
}

impl Prepared {
    fn data_uri(&self) -> String {
        let payload = base64::engine::general_purpose::STANDARD.encode(&self.bytes);
        format!("data:{};base64,{payload}", self.content_type)
    }
}

/// Validates and, when worthwhile, optimizes image bytes.
fn prepare(bytes: &[u8]) -> Result<Prepared, String> {
    let kind = Kind::sniff(bytes).ok_or("not a PNG, JPEG, GIF or WebP image")?;
    let (width, height) = image::ImageReader::with_format(Cursor::new(bytes), kind.format())
        .into_dimensions()
        .map_err(|e| format!("unreadable image: {e}"))?;
    if width == 0 || height == 0 || u64::from(width) * u64::from(height) > MAX_PIXELS {
        return Err("image dimensions are too large".into());
    }
    let wide = width > MAX_WIDTH;
    if !wide && bytes.len() <= OPTIMIZE_ABOVE_BYTES && kind != Kind::Webp {
        return Ok(Prepared {
            content_type: kind.mime(),
            bytes: bytes.to_vec(),
            width,
            height,
            optimized: false,
        });
    }
    let decoded = image::load_from_memory_with_format(bytes, kind.format())
        .map_err(|e| format!("unreadable image: {e}"))?;
    let decoded = if wide {
        let new_height = ((u64::from(height) * u64::from(MAX_WIDTH) + u64::from(width) / 2)
            / u64::from(width))
        .max(1) as u32;
        decoded.resize_exact(MAX_WIDTH, new_height, image::imageops::FilterType::Lanczos3)
    } else {
        decoded
    };
    let (out_kind, out) =
        encode(&decoded, kind).map_err(|e| format!("could not optimize image: {e}"))?;
    // Keep the original unless the gain is real (>= 10%): re-encoding a file
    // that was already optimized would only lose quality.
    if !wide && kind != Kind::Webp && out.len() * 10 > bytes.len() * 9 {
        return Ok(Prepared {
            content_type: kind.mime(),
            bytes: bytes.to_vec(),
            width,
            height,
            optimized: false,
        });
    }
    Ok(Prepared {
        content_type: out_kind.mime(),
        bytes: out,
        width: decoded.width(),
        height: decoded.height(),
        optimized: true,
    })
}

/// JPEG stays JPEG; everything else is written as PNG.
fn encode(image: &DynamicImage, source: Kind) -> image::ImageResult<(Kind, Vec<u8>)> {
    let mut out = Vec::new();
    if source == Kind::Jpeg {
        let rgb = image.to_rgb8();
        image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, JPEG_QUALITY).write_image(
            rgb.as_raw(),
            rgb.width(),
            rgb.height(),
            ExtendedColorType::Rgb8,
        )?;
        return Ok((Kind::Jpeg, out));
    }
    let encoder = image::codecs::png::PngEncoder::new_with_quality(
        &mut out,
        image::codecs::png::CompressionType::Best,
        image::codecs::png::FilterType::Adaptive,
    );
    if image.color().has_alpha() {
        let rgba = image.to_rgba8();
        encoder.write_image(
            rgba.as_raw(),
            rgba.width(),
            rgba.height(),
            ExtendedColorType::Rgba8,
        )?;
    } else {
        let rgb = image.to_rgb8();
        encoder.write_image(
            rgb.as_raw(),
            rgb.width(),
            rgb.height(),
            ExtendedColorType::Rgb8,
        )?;
    }
    Ok((Kind::Png, out))
}

/// An image picked from disk, as a `data:` URI the editor can insert.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LocalImage {
    pub src: String,
    pub width: u32,
    pub height: u32,
    pub name: String,
}

/// Reads, validates and optimizes a local image file.
pub fn local_image(path: &Path) -> AppResult<LocalImage> {
    let invalid = |m: String| AppError::Invalid(m);
    let meta =
        std::fs::metadata(path).map_err(|e| invalid(format!("Cannot read that image: {e}")))?;
    if !meta.is_file() {
        return Err(invalid("Cannot read that image: not a file".into()));
    }
    if meta.len() > MAX_LOCAL_BYTES {
        return Err(invalid("Image is too large (limit 10 MB)".into()));
    }
    let bytes = std::fs::read(path).map_err(|e| invalid(format!("Cannot read that image: {e}")))?;
    let prepared = prepare(&bytes).map_err(|e| invalid(format!("Cannot use that image: {e}")))?;
    let name = path
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    Ok(LocalImage {
        src: prepared.data_uri(),
        width: prepared.width,
        height: prepared.height,
        name,
    })
}

/// An image that could not be embedded. `url` never has credentials, query or fragment.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ImageFailure {
    pub url: String,
    pub reason: String,
}

/// The address without user info, query string or fragment, safe to show or log.
pub fn redact_url(url: &str) -> String {
    match url::Url::parse(url.trim_matches(|c: char| c.is_ascii_whitespace())) {
        Ok(mut parsed) => {
            let _ = parsed.set_username("");
            let _ = parsed.set_password(None);
            parsed.set_query(None);
            parsed.set_fragment(None);
            parsed.to_string()
        }
        Err(_) => "(invalid address)".to_string(),
    }
}

impl ImageFailure {
    pub(crate) fn new(url: &str, reason: impl Into<String>) -> Self {
        let mut reason = reason.into();
        // The signature sanitizer keeps only https images, so an http link that
        // could not be embedded is removed when the signature is saved.
        if url
            .trim_matches(|c: char| c.is_ascii_whitespace())
            .get(..7)
            .is_some_and(|p| p.eq_ignore_ascii_case("http://"))
        {
            reason.push_str(" (http images are not kept in signatures and the link is removed on save; use https)");
        }
        Self {
            url: redact_url(url),
            reason,
        }
    }

    /// One log line, without credentials or query strings.
    pub fn log_line(&self) -> String {
        format!(
            "mindy: signature image {} was not embedded: {}",
            redact_url(&self.url),
            self.reason
        )
    }
}

/// What [`embed_images`] did to a signature.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ImageReport {
    /// The signature HTML; byte-identical to the input when nothing changed.
    pub html: String,
    /// Remote images downloaded and stored in the signature.
    pub embedded: usize,
    /// Images (remote or already stored) that were re-encoded or downscaled.
    pub optimized: usize,
    pub failures: Vec<ImageFailure>,
    /// Every `src` of the input that now has another value, by exact original string.
    pub replacements: Vec<ImageReplacement>,
}

/// An image whose `src` the backend changed (remote embedded, or re-encoded).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ImageReplacement {
    pub src: String,
    pub replacement: String,
}

fn is_data_image(src: &str) -> bool {
    let src = ascii_trim(src);
    src.get(..11)
        .is_some_and(|p| p.eq_ignore_ascii_case("data:image/"))
}

/// Leading/trailing ASCII whitespace only, as HTML does for URL attributes.
fn ascii_trim(src: &str) -> &str {
    src.trim_matches(|c: char| c.is_ascii_whitespace())
}

fn is_remote(src: &str) -> bool {
    let src = ascii_trim(src);
    let lower = src.get(..8).unwrap_or(src).to_ascii_lowercase();
    lower.starts_with("https://") || lower.starts_with("http://")
}

/// The distinct image sources worth processing, in document order.
fn collect_sources(html: &str) -> Vec<String> {
    let document = dom_query::Document::fragment(html);
    let images = document.select("img");
    let mut seen = Vec::new();
    for node in images.nodes() {
        let Some(src) = node.attr("src") else {
            continue;
        };
        // The exact attribute value is the identity: no trimming.
        let src = src.to_string();
        if (is_remote(&src) || is_data_image(&src)) && !seen.contains(&src) {
            seen.push(src);
        }
    }
    seen
}

pub(crate) const MAX_REDIRECTS: usize = 3;
const FETCH_TIMEOUT: Duration = Duration::from_secs(10);
/// Room kept for attributes added when the signature is serialized and sanitized.
const BUDGET_MARGIN: usize = 512;

// Ports of the loopback servers tests may fetch from. Production has no
// allowance: loopback is never a valid destination.
#[cfg(test)]
thread_local! {
    static TEST_LOOPBACK_PORTS: std::cell::RefCell<Vec<u16>> = const { std::cell::RefCell::new(Vec::new()) };
}

/// Test-only: lets the current test fetch from `127.0.0.1:port`.
#[cfg(test)]
pub(crate) fn allow_test_loopback_port(port: u16) {
    TEST_LOOPBACK_PORTS.with(|p| p.borrow_mut().push(port));
}

fn test_loopback_allowed(ip: IpAddr, port: u16) -> bool {
    #[cfg(test)]
    {
        ip.is_loopback() && TEST_LOOPBACK_PORTS.with(|p| p.borrow().contains(&port))
    }
    #[cfg(not(test))]
    {
        let _ = (ip, port);
        false
    }
}

fn is_public_v4(ip: Ipv4Addr) -> bool {
    let o = ip.octets();
    !(ip.is_unspecified()
        || ip.is_loopback()
        || ip.is_private()
        || ip.is_link_local()
        || ip.is_broadcast()
        || ip.is_multicast()
        || ip.is_documentation()
        || o[0] == 0 // "this network"
        || (o[0] == 100 && (o[1] & 0xc0) == 64) // CGNAT 100.64.0.0/10
        || (o[0] == 192 && o[1] == 0 && o[2] == 0) // IETF protocol assignments
        || (o[0] == 198 && (o[1] & 0xfe) == 18) // benchmarking
        || o[0] >= 240) // reserved
}

/// Whether the address is on the public internet. IPv4-mapped IPv6
/// addresses are judged by their IPv4 address; any other
/// IPv6 address must be global unicast (2000::/3) outside the special-use blocks.
fn is_public_ip(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => is_public_v4(v4),
        IpAddr::V6(v6) => {
            if let Some(v4) = v6.to_ipv4_mapped() {
                return is_public_v4(v4);
            }
            let s = v6.segments();
            (s[0] & 0xe000) == 0x2000 // default-deny: only 2000::/3 (so all of ::/96 is denied)
                && s[0] != 0x3ffe // retired 6bone 3ffe::/16
                && !(s[0] == 0x2001 && s[1] < 0x0200) // 2001::/23 IETF protocol assignments (Teredo, ORCHID)
                && !(s[0] == 0x2001 && s[1] == 0x0db8) // 2001:db8::/32 documentation (outside the /23)
                && s[0] != 0x2002 // 6to4
                && !(s[0] == 0x3fff && (s[1] & 0xf000) == 0) // 3fff::/20 documentation
        }
    }
}

fn check_destination(ip: IpAddr, port: u16) -> Result<(), String> {
    if is_public_ip(ip) || test_loopback_allowed(ip, port) {
        Ok(())
    } else {
        Err("the address is not a public internet address".into())
    }
}

/// Checks one hop's destination. For a host name, resolves it, requires every
/// answer to be public and returns the address the request must be pinned to.
pub(crate) async fn vet(url: &url::Url) -> Result<Option<(String, SocketAddr)>, String> {
    if !matches!(url.scheme(), "http" | "https") {
        return Err("only http and https addresses are supported".into());
    }
    if !url.username().is_empty() || url.password().is_some() {
        return Err("addresses with a user name or password are not allowed".into());
    }
    let port = url.port_or_known_default().ok_or("invalid address")?;
    match url.host().ok_or("invalid address")? {
        url::Host::Ipv4(ip) => check_destination(IpAddr::V4(ip), port).map(|_| None),
        url::Host::Ipv6(ip) => check_destination(IpAddr::V6(ip), port).map(|_| None),
        url::Host::Domain(domain) => {
            let addrs: Vec<SocketAddr> = tokio::net::lookup_host((domain, port))
                .await
                .map_err(|_| "could not resolve the host".to_string())?
                .collect();
            let first = *addrs.first().ok_or("could not resolve the host")?;
            for addr in &addrs {
                check_destination(addr.ip(), port)?;
            }
            Ok(Some((domain.to_string(), first)))
        }
    }
}

/// Downloads one image, enforcing the limits while streaming.
async fn download(url: &str) -> Result<Vec<u8>, String> {
    tokio::time::timeout(FETCH_TIMEOUT, fetch(url))
        .await
        .unwrap_or_else(|_| Err("timed out after 10 seconds".into()))
}

/// Follows redirects by hand so that every hop is vetted and pinned.
async fn fetch(url: &str) -> Result<Vec<u8>, String> {
    crate::install_tls_provider();
    let mut current = url::Url::parse(url.trim_matches(|c: char| c.is_ascii_whitespace()))
        .map_err(|_| "invalid address".to_string())?;
    let mut redirects = 0;
    let mut response = loop {
        let pinned = vet(&current).await?;
        let mut builder = reqwest::Client::builder()
            .timeout(FETCH_TIMEOUT)
            .redirect(reqwest::redirect::Policy::none())
            // A proxy would make the connection somewhere Mindy has not vetted.
            .no_proxy()
            .user_agent("Mindy");
        if let Some((host, addr)) = pinned {
            builder = builder.resolve(&host, addr);
        }
        let client = builder.build().map_err(|e| e.to_string())?;
        let response = client
            .get(current.clone())
            .header("Accept", "image/png,image/jpeg,image/gif,image/webp")
            .send()
            .await
            .map_err(request_error)?;
        if !response.status().is_redirection() {
            break response;
        }
        let location = response
            .headers()
            .get(reqwest::header::LOCATION)
            .and_then(|v| v.to_str().ok())
            .map(str::to_string)
            .ok_or("a redirect without a destination")?;
        let next = current
            .join(&location)
            .map_err(|_| "a redirect to an invalid address".to_string())?;
        if redirects >= MAX_REDIRECTS {
            return Err("too many redirects".into());
        }
        if current.scheme() == "https" && next.scheme() != "https" {
            return Err("a redirect from https to http is not allowed".into());
        }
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
    let Some(declared) = Kind::from_mime(&content_type) else {
        let shown = if content_type.is_empty() {
            "none"
        } else {
            content_type.as_str()
        };
        return Err(format!("not a supported image (Content-Type: {shown})"));
    };
    let too_large = || "larger than 2 MB".to_string();
    if response
        .content_length()
        .is_some_and(|n| n > MAX_DOWNLOAD_BYTES as u64)
    {
        return Err(too_large());
    }
    let mut bytes = Vec::new();
    while let Some(chunk) = response.chunk().await.map_err(request_error)? {
        if bytes.len() + chunk.len() > MAX_DOWNLOAD_BYTES {
            return Err(too_large());
        }
        bytes.extend_from_slice(&chunk);
    }
    if Kind::sniff(&bytes) != Some(declared) {
        return Err("the content does not match its image type".into());
    }
    Ok(bytes)
}

fn request_error(e: reqwest::Error) -> String {
    if e.is_timeout() {
        "timed out after 10 seconds".into()
    } else {
        format!("could not download: {}", e.without_url())
    }
}

/// Bytes of a `data:image/...;base64,` URI.
fn data_uri_bytes(src: &str) -> Result<Vec<u8>, String> {
    let (_, payload) = src.split_once(',').ok_or("malformed data address")?;
    let compact: String = payload.chars().filter(|c| !c.is_whitespace()).collect();
    base64::engine::general_purpose::STANDARD
        .decode(compact)
        .map_err(|_| "malformed data address".to_string())
}

async fn resolve(src: &str) -> Result<Prepared, String> {
    let bytes = if is_data_image(src) {
        data_uri_bytes(src)?
    } else {
        download(src).await?
    };
    tokio::task::spawn_blocking(move || prepare(&bytes))
        .await
        .map_err(|e| e.to_string())?
}

/// Sets the missing `width`/`height` (Outlook ignores CSS sizing) from the
/// attribute that is there, or the image's pixel size. Returns whether it changed.
fn set_dimensions(node: &dom_query::NodeRef<'_>, image: &Prepared) -> bool {
    let attr = |name: &str| node.attr(name).map(|v| v.trim().to_string());
    let scaled = |known: u32, known_px: u32, other_px: u32| {
        ((u64::from(known) * u64::from(other_px) + u64::from(known_px) / 2) / u64::from(known_px))
            .max(1)
    };
    match (attr("width"), attr("height")) {
        (None, None) => {
            node.set_attr("width", &image.width.to_string());
            node.set_attr("height", &image.height.to_string());
            true
        }
        (Some(w), None) => match w.parse::<u32>() {
            Ok(w) if w > 0 => {
                node.set_attr("height", &scaled(w, image.width, image.height).to_string());
                true
            }
            _ => false,
        },
        (None, Some(h)) => match h.parse::<u32>() {
            Ok(h) if h > 0 => {
                node.set_attr("width", &scaled(h, image.height, image.width).to_string());
                true
            }
            _ => false,
        },
        _ => false,
    }
}

/// Embeds, optimizes and sizes the images of a signature (see the module
/// docs). Every distinct image is fetched at most once; remote sources in
/// `skip` (known to fail) are not fetched at all. Input that needs no change
/// comes back byte for byte. The counters count only what is in the result.
pub async fn embed_images(html: &str, skip: &[String]) -> ImageReport {
    let mut sources = collect_sources(html);
    sources.retain(|s| !skip.contains(s));
    let mut failures = Vec::new();
    if sources.len() > MAX_IMAGES {
        for extra in sources.split_off(MAX_IMAGES) {
            if is_remote(&extra) {
                failures.push(ImageFailure::new(
                    &extra,
                    format!("only {MAX_IMAGES} images per signature are processed"),
                ));
            }
        }
    }
    let unchanged = |failures| ImageReport {
        html: html.to_string(),
        embedded: 0,
        optimized: 0,
        failures,
        replacements: Vec::new(),
    };
    if sources.is_empty() {
        return unchanged(failures);
    }
    let results = futures::future::join_all(sources.iter().map(|src| resolve(src))).await;
    let mut done: HashMap<String, Prepared> = HashMap::new();
    for (src, result) in sources.into_iter().zip(results) {
        match result {
            Ok(image) => {
                done.insert(src, image);
            }
            // An unusable image already stored in the signature is left alone, silently.
            Err(reason) if is_remote(&src) => failures.push(ImageFailure::new(&src, reason)),
            Err(_) => {}
        }
    }

    let document = dom_query::Document::fragment(html);
    let images = document.select("img");
    let mut changed = false;
    let mut size = html.len();
    let mut embedded: HashSet<String> = HashSet::new();
    let mut optimized: HashSet<String> = HashSet::new();
    let mut unfit: HashSet<String> = HashSet::new();
    let mut replacements: Vec<ImageReplacement> = Vec::new();
    let mut occurrences: HashMap<String, usize> = HashMap::new();
    let mut replaced_count: HashMap<String, usize> = HashMap::new();
    for node in images.nodes() {
        let Some(src) = node.attr("src") else {
            continue;
        };
        // The exact attribute value is the identity: no trimming.
        let src = src.to_string();
        *occurrences.entry(src.clone()).or_default() += 1;
        let Some(image) = done.get(&src) else {
            continue;
        };
        if is_remote(&src) || image.optimized {
            let uri = image.data_uri();
            if uri.len() > src.len()
                && size + uri.len() - src.len() + BUDGET_MARGIN > MAX_HTML_BYTES
            {
                // Keeps its link; the text of the signature is saved regardless.
                if is_remote(&src) && unfit.insert(src.clone()) {
                    failures.push(ImageFailure::new(
                        &src,
                        "it does not fit in the signature size limit",
                    ));
                }
                continue;
            }
            size = (size + uri.len()).saturating_sub(src.len());
            node.set_attr("src", &uri);
            *replaced_count.entry(src.clone()).or_default() += 1;
            if !replacements.iter().any(|r| r.src == src) {
                replacements.push(ImageReplacement {
                    src: src.clone(),
                    replacement: uri,
                });
            }
            changed = true;
            if is_remote(&src) {
                embedded.insert(src.clone());
            }
            if image.optimized {
                optimized.insert(src.clone());
            }
        }
        if set_dimensions(node, image) {
            size += 32;
            changed = true;
        }
    }
    if !changed {
        return unchanged(failures);
    }
    // A mapping only when EVERY occurrence of the src was replaced.
    replacements.retain(|r| occurrences.get(&r.src) == replaced_count.get(&r.src));
    let html = document.html_root().inner_html().to_string();
    ImageReport {
        html,
        embedded: embedded.len(),
        optimized: optimized.len(),
        failures,
        replacements,
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn sources_are_classified_on_an_ascii_trimmed_view_but_keyed_exactly() {
        let html = "<img src=\" http://cdn.example/logo.png\"><img src=\"https://cdn.example/a.png\u{a0}\">";
        assert_eq!(
            collect_sources(html),
            vec![
                " http://cdn.example/logo.png".to_string(),
                "https://cdn.example/a.png\u{a0}".to_string()
            ]
        );
        assert!(is_remote(" http://x.example/a.png"));
        assert!(!is_remote("\u{a0}http://x.example/a.png"));
    }

    use super::*;
    use std::sync::Arc;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use tokio::io::{AsyncReadExt, AsyncWriteExt};

    #[derive(Clone)]
    struct Reply {
        status: &'static str,
        headers: Vec<(&'static str, String)>,
        body: Vec<u8>,
        /// Close-delimited body: no Content-Length, so the limit must be enforced while streaming.
        stream: bool,
    }

    fn reply(content_type: &str, body: Vec<u8>) -> Reply {
        Reply {
            status: "200 OK",
            headers: vec![("Content-Type", content_type.into())],
            body,
            stream: false,
        }
    }

    /// A local HTTP server; returns its base address and the number of requests served.
    async fn serve(routes: Vec<(&'static str, Reply)>) -> (String, Arc<AtomicUsize>) {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        allow_test_loopback_port(listener.local_addr().unwrap().port());
        let base = format!("http://{}", listener.local_addr().unwrap());
        let hits = Arc::new(AtomicUsize::new(0));
        let counter = hits.clone();
        tokio::spawn(async move {
            loop {
                let Ok((mut socket, _)) = listener.accept().await else {
                    return;
                };
                let routes = routes.clone();
                let counter = counter.clone();
                tokio::spawn(async move {
                    let mut buf = vec![0u8; 4096];
                    let n = socket.read(&mut buf).await.unwrap_or(0);
                    let request = String::from_utf8_lossy(&buf[..n]).to_string();
                    let path = request.split_whitespace().nth(1).unwrap_or("/").to_string();
                    counter.fetch_add(1, Ordering::SeqCst);
                    let found = routes
                        .iter()
                        .find(|(p, _)| *p == path)
                        .map(|(_, r)| r.clone());
                    let r = found.unwrap_or(Reply {
                        status: "404 Not Found",
                        headers: vec![],
                        body: vec![],
                        stream: false,
                    });
                    let mut head = format!("HTTP/1.1 {}\r\nConnection: close\r\n", r.status);
                    for (k, v) in &r.headers {
                        head.push_str(&format!("{k}: {v}\r\n"));
                    }
                    if !r.stream {
                        head.push_str(&format!("Content-Length: {}\r\n", r.body.len()));
                    }
                    head.push_str("\r\n");
                    let _ = socket.write_all(head.as_bytes()).await;
                    let _ = socket.write_all(&r.body).await;
                    let _ = socket.shutdown().await;
                });
            }
        });
        (base, hits)
    }

    fn encode_as(w: u32, h: u32, format: ImageFormat) -> Vec<u8> {
        let img = image::RgbaImage::from_fn(w, h, |x, y| {
            image::Rgba([
                (x * 7 % 256) as u8,
                (y * 13 % 256) as u8,
                ((x + y) % 256) as u8,
                255,
            ])
        });
        let img = DynamicImage::ImageRgba8(img);
        let img = if format == ImageFormat::Jpeg {
            DynamicImage::ImageRgb8(img.to_rgb8())
        } else {
            img
        };
        let mut out = Cursor::new(Vec::new());
        img.write_to(&mut out, format).unwrap();
        out.into_inner()
    }

    fn png(w: u32, h: u32) -> Vec<u8> {
        encode_as(w, h, ImageFormat::Png)
    }

    /// The bytes of the first `data:` image in the HTML.
    fn stored_image(html: &str) -> Vec<u8> {
        let uri = html
            .split("src=\"")
            .nth(1)
            .unwrap()
            .split('"')
            .next()
            .unwrap();
        assert!(uri.starts_with("data:image/"), "{html}");
        data_uri_bytes(uri).unwrap()
    }

    #[tokio::test]
    async fn remote_image_is_fetched_once_and_stored_as_data_uri() {
        let original = png(8, 8);
        let (base, hits) = serve(vec![("/logo.png", reply("image/png", original.clone()))]).await;
        let html = format!(r#"<p>Ana</p><img src="{base}/logo.png"><img src="{base}/logo.png">"#);
        let report = embed_images(&html, &[]).await;
        assert_eq!(
            hits.load(Ordering::SeqCst),
            1,
            "one download for a repeated image"
        );
        assert_eq!((report.embedded, report.optimized), (1, 0));
        assert!(report.failures.is_empty());
        assert!(!report.html.contains("http://"), "{}", report.html);
        assert_eq!(report.html.matches("data:image/png;base64,").count(), 2);
        assert_eq!(
            stored_image(&report.html),
            original,
            "small images keep their bytes"
        );
        assert!(
            report.html.contains(r#"width="8""#) && report.html.contains(r#"height="8""#),
            "{}",
            report.html
        );

        // Embedded images are not fetched again.
        let again = embed_images(&report.html, &[]).await;
        assert_eq!(hits.load(Ordering::SeqCst), 1);
        assert_eq!(again.html, report.html);
        assert_eq!(again.embedded, 0);
    }

    #[tokio::test]
    async fn rejected_images_stay_untouched_with_a_reason() {
        let big = vec![0u8; MAX_DOWNLOAD_BYTES + 1000];
        let mut streamed = reply("image/png", big.clone());
        streamed.stream = true;
        let (base, _) = serve(vec![
            ("/page", reply("text/html", b"<html></html>".to_vec())),
            ("/svg", reply("image/svg+xml", b"<svg/>".to_vec())),
            ("/big", reply("image/png", big)),
            ("/stream", streamed),
            (
                "/loop",
                Reply {
                    status: "302 Found",
                    headers: vec![("Location", "/loop".into())],
                    body: vec![],
                    stream: false,
                },
            ),
            (
                "/liar.png",
                reply("image/png", b"GIF89a\x01\x00\x01\x00".to_vec()),
            ),
            (
                "/text.png",
                reply("image/png", b"hello, not an image".to_vec()),
            ),
            (
                "/missing-type",
                Reply {
                    status: "200 OK",
                    headers: vec![],
                    body: png(2, 2),
                    stream: false,
                },
            ),
        ])
        .await;
        let cases = [
            ("/page", "Content-Type: text/html"),
            ("/svg", "Content-Type: image/svg+xml"),
            ("/big", "larger than 2 MB"),
            ("/stream", "larger than 2 MB"),
            ("/loop", "redirect"),
            ("/liar.png", "does not match"),
            ("/text.png", "does not match"),
            ("/missing-type", "Content-Type: none"),
            ("/nope", "HTTP 404"),
        ];
        for (path, reason) in cases {
            let html = format!(
                r#"<p>Hi</p><a href="https://x.example/"><img src="{base}{path}" alt="logo"></a>"#
            );
            let report = embed_images(&html, &[]).await;
            assert_eq!(report.html, html, "{path}: left untouched");
            assert_eq!((report.embedded, report.optimized), (0, 0), "{path}");
            assert_eq!(report.failures.len(), 1, "{path}");
            assert_eq!(report.failures[0].url, format!("{base}{path}"));
            assert!(
                report.failures[0].reason.contains(reason),
                "{path}: {}",
                report.failures[0].reason
            );
        }
    }

    #[tokio::test]
    async fn one_failing_image_does_not_stop_the_others() {
        let (base, _) = serve(vec![("/ok.png", reply("image/png", png(4, 4)))]).await;
        let html = format!(r#"<img src="{base}/bad.png"><img src="{base}/ok.png">"#);
        let report = embed_images(&html, &[]).await;
        assert_eq!(report.embedded, 1);
        assert_eq!(report.failures.len(), 1);
        assert!(
            report.html.contains(&format!(r#"src="{base}/bad.png""#)),
            "{}",
            report.html
        );
        assert!(report.html.contains("data:image/png;base64,"));
    }

    #[tokio::test]
    async fn non_http_addresses_are_never_fetched() {
        let html = r#"<img src="ftp://x.example/a.png"><img src="file:///c:/a.png"><img src="cid:abc"><img src="javascript:1">"#;
        let report = embed_images(html, &[]).await;
        assert_eq!(report.html, html);
        assert!(report.failures.is_empty());
    }

    #[tokio::test]
    async fn wide_images_are_downscaled_and_sized() {
        let (base, _) = serve(vec![("/wide.png", reply("image/png", png(1200, 400)))]).await;
        let html = format!(r#"<img src="{base}/wide.png">"#);
        let report = embed_images(&html, &[]).await;
        assert_eq!((report.embedded, report.optimized), (1, 1));
        let stored = image::load_from_memory(&stored_image(&report.html)).unwrap();
        assert_eq!((stored.width(), stored.height()), (600, 200));
        assert!(
            report.html.contains(r#"width="600""#) && report.html.contains(r#"height="200""#),
            "{}",
            report.html
        );
    }

    #[tokio::test]
    async fn existing_dimensions_are_kept_and_the_missing_one_is_derived() {
        let (base, _) = serve(vec![("/a.png", reply("image/png", png(40, 20)))]).await;
        let html = format!(
            r#"<img src="{base}/a.png" width="100"><img src="{base}/a.png" width="90" height="10">"#
        );
        let report = embed_images(&html, &[]).await;
        assert!(
            report.html.contains(r#"width="100""#) && report.html.contains(r#"height="50""#),
            "{}",
            report.html
        );
        assert!(
            report.html.contains(r#"width="90""#) && report.html.contains(r#"height="10""#),
            "{}",
            report.html
        );
    }

    #[tokio::test]
    async fn links_alt_and_style_are_preserved() {
        let (base, _) = serve(vec![("/l.png", reply("image/png", png(6, 6)))]).await;
        let html = format!(
            r#"<p>Ana</p><a href="https://acme.example/?a=1&amp;b=2"><img src="{base}/l.png" alt="Acme logo" style="border:0"></a>"#
        );
        let report = embed_images(&html, &[]).await;
        assert!(
            report
                .html
                .contains(r#"href="https://acme.example/?a=1&amp;b=2""#),
            "{}",
            report.html
        );
        assert!(
            report.html.contains(r#"alt="Acme logo""#)
                && report.html.contains(r#"style="border:0""#),
            "{}",
            report.html
        );
        assert!(report.html.starts_with("<p>Ana</p><a "), "{}", report.html);
    }

    #[tokio::test]
    async fn html_without_images_is_returned_byte_for_byte() {
        for html in [
            "",
            "<p>Ana<br>Acme</p>",
            "<p style=\"x\">odd  <b>spacing</b></p>\n<img>",
        ] {
            let report = embed_images(html, &[]).await;
            assert_eq!(report.html, html);
            assert_eq!(
                (report.embedded, report.optimized, report.failures.len()),
                (0, 0, 0)
            );
        }
    }

    #[tokio::test]
    async fn oversized_stored_images_are_reencoded_and_small_ones_left_alone() {
        let wide = encode_as(900, 300, ImageFormat::Jpeg);
        let uri = format!(
            "data:image/jpeg;base64,{}",
            base64::engine::general_purpose::STANDARD.encode(&wide)
        );
        let report = embed_images(&format!(r#"<img src="{uri}">"#), &[]).await;
        assert_eq!((report.embedded, report.optimized), (0, 1));
        assert!(report.html.contains("data:image/jpeg;base64,"));
        let stored = image::load_from_memory(&stored_image(&report.html)).unwrap();
        assert_eq!((stored.width(), stored.height()), (600, 200));

        let small = format!(
            "data:image/png;base64,{}",
            base64::engine::general_purpose::STANDARD.encode(png(5, 5))
        );
        let html = format!(r#"<img src="{small}" width="5" height="5">"#);
        assert_eq!(
            embed_images(&html, &[]).await.html,
            html,
            "nothing to do: unchanged"
        );
        let sized = embed_images(&format!(r#"<img src="{small}">"#), &[]).await;
        assert_eq!(
            sized.html,
            format!(r#"<img src="{small}" width="5" height="5">"#)
        );
        // A stored image that cannot be read is neither changed nor reported.
        let junk = r#"<img src="data:image/png;base64,AAEC">"#;
        let report = embed_images(junk, &[]).await;
        assert_eq!(report.html, junk);
        assert!(report.failures.is_empty());
    }

    #[test]
    fn webp_and_gif_become_png_when_they_need_optimizing() {
        let webp = encode_as(10, 10, ImageFormat::WebP);
        let prepared = prepare(&webp).unwrap();
        assert_eq!(prepared.content_type, "image/png");
        assert!(prepared.optimized);
        assert_eq!(Kind::sniff(&prepared.bytes), Some(Kind::Png));

        // A small GIF (animated or not) is kept as it is.
        let gif = encode_as(10, 10, ImageFormat::Gif);
        let kept = prepare(&gif).unwrap();
        assert_eq!(
            (kept.content_type, kept.optimized, kept.bytes.as_slice()),
            ("image/gif", false, gif.as_slice())
        );
        // A wide one is downscaled to PNG (first frame).
        let wide = prepare(&encode_as(800, 100, ImageFormat::Gif)).unwrap();
        assert_eq!(
            (wide.content_type, wide.width, wide.height),
            ("image/png", 600, 75)
        );
    }

    #[test]
    fn prepare_rejects_what_is_not_an_image() {
        assert!(prepare(b"hello").unwrap_err().contains("not a PNG"));
        let mut truncated = png(10, 10);
        truncated.truncate(20);
        assert!(prepare(&truncated).unwrap_err().contains("unreadable"));
    }

    #[test]
    fn local_images_are_validated_and_optimized() {
        let dir = std::env::temp_dir().join(format!("mindy-test-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let ok = dir.join("logo.png");
        std::fs::write(&ok, png(1000, 500)).unwrap();
        let fake = dir.join("fake.png");
        std::fs::write(&fake, b"just text").unwrap();

        let picked = local_image(&ok).unwrap();
        assert_eq!(
            (picked.width, picked.height, picked.name.as_str()),
            (600, 300, "logo.png")
        );
        assert!(picked.src.starts_with("data:image/png;base64,"));
        assert_eq!(
            local_image(&fake).unwrap_err().to_string(),
            "Cannot use that image: not a PNG, JPEG, GIF or WebP image"
        );
        assert!(
            local_image(&dir.join("missing.png"))
                .unwrap_err()
                .to_string()
                .starts_with("Cannot read that image")
        );
        assert!(local_image(&dir).is_err());
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A listener that only counts connections (never answers).
    async fn counting_listener() -> (u16, Arc<AtomicUsize>) {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let hits = Arc::new(AtomicUsize::new(0));
        let counter = hits.clone();
        tokio::spawn(async move {
            while listener.accept().await.is_ok() {
                counter.fetch_add(1, Ordering::SeqCst);
            }
        });
        (port, hits)
    }

    fn noisy_jpeg(w: u32, h: u32) -> Vec<u8> {
        let mut state = 0x2545F491u32;
        let img = image::RgbImage::from_fn(w, h, |_, _| {
            let mut next = || {
                state = state.wrapping_mul(1664525).wrapping_add(1013904223);
                (state >> 24) as u8
            };
            image::Rgb([next(), next(), next()])
        });
        let mut out = Cursor::new(Vec::new());
        DynamicImage::ImageRgb8(img)
            .write_to(&mut out, ImageFormat::Jpeg)
            .unwrap();
        out.into_inner()
    }

    fn data_uri_of(mime: &str, bytes: &[u8]) -> String {
        format!(
            "data:{mime};base64,{}",
            base64::engine::general_purpose::STANDARD.encode(bytes)
        )
    }

    #[test]
    fn only_public_addresses_are_accepted() {
        let public = [
            "8.8.8.8",
            "1.1.1.1",
            "93.184.216.34",
            "100.63.255.255",
            "100.128.0.1",
            "2606:4700:4700::1111",
            "2a00:1450:4001::200e",
        ];
        for ip in public {
            assert!(is_public_ip(ip.parse().unwrap()), "{ip} should be public");
        }
        let private = [
            "127.0.0.1",
            "127.255.255.254",
            "10.0.0.1",
            "172.16.0.1",
            "172.31.255.255",
            "192.168.1.1",
            "169.254.169.254",
            "100.64.0.1",
            "100.127.255.255",
            "0.0.0.0",
            "0.1.2.3",
            "224.0.0.1",
            "239.255.255.250",
            "255.255.255.255",
            "192.0.2.1",
            "198.51.100.7",
            "203.0.113.9",
            "198.18.0.1",
            "240.0.0.1",
            "192.0.0.1",
            "::",
            "::1",
            "fc00::1",
            "fd12:3456::1",
            "fe80::1",
            "febf::1",
            "ff02::1",
            "2001:db8::1",
            "::ffff:127.0.0.1",
            "::ffff:10.0.0.1",
            "::ffff:169.254.169.254",
            "::ffff:100.64.0.1",
            "::127.0.0.1",
            "::8.8.8.8",
            "::808:808",
            "3ffe::1",
            "3ffe:831f::1",
            "64:ff9b::7f00:1",
            "2002:7f00:1::1",
            "fec0::1",
        ];
        for ip in private {
            assert!(
                !is_public_ip(ip.parse().unwrap()),
                "{ip} must not be public"
            );
        }
        assert!(is_public_ip("::ffff:8.8.8.8".parse().unwrap()));
    }

    #[test]
    fn discard_only_ipv6_is_not_public() {
        let denied = [
            "100::",
            "100::1",
            "100:0:0:1::1", // 100::/64 discard-only
            "2001::1",
            "2001:1::1",
            "2001:db8::1",
            "2001:1ff::1", // 2001::/23 incl. documentation
            "2002::1",
            "2002:808:808::1", // 6to4
            "3fff::1",
            "3fff:fff::1", // documentation
            "64:ff9b::808:808",
            "64:ff9b:1::1",
            "4000::1",
            "1000::1",
            "8000::1",
            "e000::1",
        ];
        for ip in denied {
            let ip: IpAddr = ip.parse().unwrap();
            assert!(!is_public_ip(ip), "{ip} must not be public");
        }
        for ip in [
            "2000::1",
            "2001:200::1",
            "2400:cb00::1",
            "3fff:1000::1",
            "2a03:2880::1",
            "3fff:ffff::1",
        ] {
            assert!(is_public_ip(ip.parse().unwrap()), "{ip} should be public");
        }
    }

    #[tokio::test]
    async fn loopback_is_rejected_without_the_test_allowance() {
        let (port, hits) = counting_listener().await; // port not allowed
        for host in ["127.0.0.1", "localhost", "[::1]"] {
            let url = format!("http://{host}:{port}/logo.png");
            let report = embed_images(&format!(r#"<p>Ana</p><img src="{url}">"#), &[]).await;
            assert_eq!(report.failures.len(), 1, "{host}");
            assert!(
                report.failures[0]
                    .reason
                    .contains("not a public internet address"),
                "{host}: {}",
                report.failures[0].reason
            );
            assert_eq!(report.embedded, 0);
        }
        assert_eq!(hits.load(Ordering::SeqCst), 0, "no connection was made");
    }

    #[tokio::test]
    async fn a_redirect_to_a_private_address_is_rejected_before_connecting() {
        let (target_port, target_hits) = counting_listener().await; // not allowed
        let location = format!("http://127.0.0.1:{target_port}/secret.png");
        let (base, _) = serve(vec![
            (
                "/go",
                Reply {
                    status: "302 Found",
                    headers: vec![("Location", location)],
                    body: vec![],
                    stream: false,
                },
            ),
            (
                "/meta",
                Reply {
                    status: "302 Found",
                    headers: vec![("Location", "http://169.254.169.254/latest".into())],
                    body: vec![],
                    stream: false,
                },
            ),
        ])
        .await;
        for path in ["/go", "/meta"] {
            let report = embed_images(&format!(r#"<img src="{base}{path}">"#), &[]).await;
            assert_eq!(report.failures.len(), 1, "{path}");
            assert!(
                report.failures[0]
                    .reason
                    .contains("not a public internet address"),
                "{path}: {}",
                report.failures[0].reason
            );
        }
        assert_eq!(target_hits.load(Ordering::SeqCst), 0);
    }

    #[tokio::test]
    async fn urls_with_user_info_are_rejected_and_never_shown() {
        let (base, hits) = serve(vec![("/logo.png", reply("image/png", png(4, 4)))]).await;
        let authority = base.trim_start_matches("http://");
        let url = format!("http://ana:s3cret@{authority}/logo.png?token=abc");
        let report = embed_images(&format!(r#"<img src="{url}">"#), &[]).await;
        assert_eq!(hits.load(Ordering::SeqCst), 0);
        assert_eq!(report.failures.len(), 1);
        let failure = &report.failures[0];
        assert!(
            failure.reason.contains("user name or password"),
            "{}",
            failure.reason
        );
        for secret in ["ana", "s3cret", "token", "abc", "?"] {
            assert!(!failure.url.contains(secret), "{}", failure.url);
            assert!(
                !failure.log_line().contains(secret),
                "{}",
                failure.log_line()
            );
        }
    }

    #[test]
    fn urls_are_redacted_for_logs_and_reports() {
        assert_eq!(
            redact_url("https://u:p@cdn.example/a/logo.png?sig=1#x"),
            "https://cdn.example/a/logo.png"
        );
        assert_eq!(redact_url("not a url"), "(invalid address)");
        let failure = ImageFailure::new("https://u:p@cdn.example/logo.png?sig=1", "boom");
        assert_eq!(
            failure.log_line(),
            "mindy: signature image https://cdn.example/logo.png was not embedded: boom"
        );
        let http = ImageFailure::new("http://cdn.example/logo.png?k=1", "could not download");
        assert!(
            http.reason
                .contains("http images are not kept in signatures"),
            "{}",
            http.reason
        );
        assert_eq!(http.url, "http://cdn.example/logo.png");
    }

    #[tokio::test]
    async fn skipped_urls_are_not_fetched() {
        let (base, hits) = serve(vec![("/a.png", reply("image/png", png(4, 4)))]).await;
        let html = format!(r#"<p>x</p><img src="{base}/a.png">"#);
        let report = embed_images(&html, &[format!("{base}/a.png")]).await;
        assert_eq!(hits.load(Ordering::SeqCst), 0);
        assert_eq!(report.html, html);
        assert!(report.failures.is_empty());
    }

    #[tokio::test]
    async fn images_that_do_not_fit_the_budget_keep_their_link_and_are_reported_once() {
        let original = png(64, 64);
        let (base, _) = serve(vec![("/logo.png", reply("image/png", original.clone()))]).await;
        let url = format!("{base}/logo.png");
        let uri_len = prepare(&original).unwrap().data_uri().len();
        assert!(uri_len > url.len() + 200);
        let tag = format!(r#"<img src="{url}">"#);
        let rest = "<p></p>".len() + 2 * tag.len();
        let base_len = MAX_HTML_BYTES - (uri_len - url.len()) - 600;
        let text = "a".repeat(base_len - rest);
        let html = format!("<p>{text}</p>{tag}{tag}");
        let report = embed_images(&html, &[]).await;
        assert!(report.html.contains(&text), "the user's text is untouched");
        assert_eq!(report.html.matches("data:image/png;base64,").count(), 1);
        assert_eq!(
            report.html.matches(&url).count(),
            1,
            "the one that did not fit keeps its link"
        );
        assert_eq!((report.embedded, report.optimized), (1, 0));
        assert_eq!(report.failures.len(), 1);
        assert!(
            report.failures[0].reason.contains("size limit"),
            "{}",
            report.failures[0].reason
        );
        assert_eq!(report.failures[0].url, url);
    }

    #[tokio::test]
    async fn a_src_replaced_only_partly_has_no_mapping_and_a_second_save_keeps_both_images() {
        let original = png(64, 64);
        let (base, _) = serve(vec![("/logo.png", reply("image/png", original.clone()))]).await;
        let url = format!("{base}/logo.png");
        let uri_len = prepare(&original).unwrap().data_uri().len();
        let tag = format!(r#"<img src="{url}">"#);
        let rest = "<p></p>".len() + 2 * tag.len();
        let base_len = MAX_HTML_BYTES - (uri_len - url.len()) - 600;
        let html = format!("<p>{}</p>{tag}{tag}", "a".repeat(base_len - rest));
        let first = embed_images(&html, &[]).await;
        assert_eq!(first.html.matches("data:image/png;base64,").count(), 1);
        assert!(
            first.replacements.is_empty(),
            "{:?}",
            first
                .replacements
                .iter()
                .map(|r| &r.src)
                .collect::<Vec<_>>()
        );
        // The user edits and saves again: both images survive, one embedded and one link.
        let edited = first.html.replacen("<p>", "<p>edit ", 1);
        let second = embed_images(&edited, &[]).await;
        assert_eq!(second.html.matches("<img").count(), 2);
        assert_eq!(second.html.matches("data:image/png;base64,").count(), 1);
        assert_eq!(second.html.matches(&url).count(), 1);
    }

    #[tokio::test]
    async fn optimizing_twice_is_byte_stable_and_counts_only_changes() {
        let wide = noisy_jpeg(900, 500);
        let html = format!(
            r#"<p>x</p><img src="{0}"><img src="{0}">"#,
            data_uri_of("image/jpeg", &wide)
        );
        let first = embed_images(&html, &[]).await;
        assert_eq!(
            (first.embedded, first.optimized),
            (0, 1),
            "one distinct image changed"
        );
        assert_ne!(first.html, html);
        let second = embed_images(&first.html, &[]).await;
        assert_eq!(second.html, first.html, "already optimized: untouched");
        assert_eq!((second.embedded, second.optimized), (0, 0));

        // A large JPEG within the width limit is not re-encoded again and again.
        let large = noisy_jpeg(590, 590);
        assert!(large.len() > OPTIMIZE_ABOVE_BYTES);
        let html = format!(
            r#"<img src="{}" width="590" height="590">"#,
            data_uri_of("image/jpeg", &large)
        );
        let once = embed_images(&html, &[]).await;
        let twice = embed_images(&once.html, &[]).await;
        assert_eq!(twice.html, once.html);
        assert_eq!(twice.optimized, 0);
    }

    #[test]
    fn re_encoding_keeps_the_original_unless_it_shrinks_by_ten_percent() {
        let large = noisy_jpeg(590, 590);
        let prepared = prepare(&large).unwrap();
        if prepared.optimized {
            assert!(prepared.bytes.len() * 10 <= large.len() * 9);
        } else {
            assert_eq!(prepared.bytes, large);
        }
        let again = prepare(&prepared.bytes).unwrap();
        assert!(!again.optimized, "a processed image is left alone");
    }
}
