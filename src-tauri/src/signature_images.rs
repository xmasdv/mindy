//! Signature images. Images in a signature are embedded once, when the
//! signature is saved (or optimized): remote ones are downloaded, checked,
//! optimized and stored as `data:` URIs inside the signature HTML. Sending
//! then turns every `data:` image into an inline MIME part (`cid:`), so a
//! message never depends on a server the recipient's client may block, and
//! nothing is downloaded when sending.
//!
//! Fetching goes through [`crate::safe_http`] (https only, 10 s per image, 3
//! redirects, 2 MB while streaming, every hop resolved, vetted as a public
//! internet address and pinned, no proxy, cookies or credentials; see that
//! module). Here the `Content-Type` must be PNG, JPEG, GIF or WebP and the
//! magic bytes ([`ImageKind::sniff`], shared with brand logos) must agree.
//! An `http` image is refused and, because the signature sanitizer keeps only
//! `https`, removed on save (the report's `url` keeps its scheme, so the
//! interface can say so).
//! A failing image is left as it was and reported as a typed [`ImageFailure`]
//! (`kind` plus an optional code `detail`, never prose); it never fails a save.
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
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use base64::Engine;
use image::{DynamicImage, ExtendedColorType, ImageEncoder};
use serde::Serialize;

use crate::error::{AppError, AppResult, invalid};
use crate::safe_http::{self, DestinationPolicy, ImageKind as Kind, Policy};
use crate::signatures::MAX_HTML_BYTES;

/// Largest download of one remote image.
const MAX_DOWNLOAD_BYTES: usize = 2 * 1024 * 1024;
/// Largest local image file the picker accepts.
const MAX_LOCAL_BYTES: u64 = 10 * 1024 * 1024;
/// Widest image kept as is in a signature; wider ones are downscaled to this.
const MAX_WIDTH: u32 = 600;
/// Widest image kept as is in a message body; wider ones are downscaled to this.
pub const BODY_IMAGE_MAX_WIDTH: u32 = 1600;
/// Larger files are re-encoded.
const OPTIMIZE_ABOVE_BYTES: usize = 150 * 1024;
/// Decoding a bigger picture could exhaust memory.
const MAX_PIXELS: u64 = 25_000_000;
/// Images processed per signature.
const MAX_IMAGES: usize = 20;
const JPEG_QUALITY: u8 = 82;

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

/// Why an image could not be used: the interface words each `kind`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
#[cfg_attr(test, derive(ts_rs::TS))]
pub enum ImageFailureKind {
    /// Not a PNG, JPEG, GIF or WebP image (`detail`: the declared media type, when that was the problem).
    NotSupported,
    /// The declared media type and the file's own signature disagree.
    ContentMismatch,
    /// The bytes cannot be decoded.
    Unreadable,
    /// Zero-sized or too many pixels to decode safely.
    Dimensions,
    /// Re-encoding failed.
    OptimizeFailed,
    /// A `data:` address that is not valid base64.
    Malformed,
    Timeout,
    Network,
    /// Mindy's own outbound rules or the server said no (not https, not a
    /// public address, a redirect, an HTTP error status).
    Refused,
    /// The download is over the size cap.
    TooLarge,
    /// The image would not fit in the signature's size limit.
    SizeLimit,
    /// One image's `data:` address alone is over the per-image limit.
    TagTooLarge,
    /// More images than are processed per signature (`detail`: that number).
    TooManyImages,
}

/// An [`ImageFailureKind`] with its optional code detail.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Cause {
    kind: ImageFailureKind,
    detail: Option<String>,
}

impl Cause {
    pub(crate) fn of(kind: ImageFailureKind) -> Self {
        Self { kind, detail: None }
    }

    fn with(kind: ImageFailureKind, detail: impl Into<String>) -> Self {
        Self {
            kind,
            detail: Some(detail.into()),
        }
    }
}

/// Validates and, when worthwhile, optimizes image bytes.
fn prepare(bytes: &[u8]) -> Result<Prepared, Cause> {
    prepare_with_max_width(bytes, MAX_WIDTH)
}

fn prepare_with_max_width(bytes: &[u8], max_width: u32) -> Result<Prepared, Cause> {
    let unreadable = |_| Cause::of(ImageFailureKind::Unreadable);
    let kind = Kind::sniff(bytes)
        .filter(|k| *k != Kind::Ico)
        .ok_or(Cause::of(ImageFailureKind::NotSupported))?;
    let (width, height) = image::ImageReader::with_format(Cursor::new(bytes), kind.format())
        .into_dimensions()
        .map_err(unreadable)?;
    if width == 0 || height == 0 || u64::from(width) * u64::from(height) > MAX_PIXELS {
        return Err(Cause::of(ImageFailureKind::Dimensions));
    }
    let wide = width > max_width;
    if !wide && bytes.len() <= OPTIMIZE_ABOVE_BYTES && kind != Kind::Webp {
        return Ok(Prepared {
            content_type: kind.mime(),
            bytes: bytes.to_vec(),
            width,
            height,
            optimized: false,
        });
    }
    let decoded = image::load_from_memory_with_format(bytes, kind.format()).map_err(unreadable)?;
    let decoded = if wide {
        let new_height = ((u64::from(height) * u64::from(max_width) + u64::from(width) / 2)
            / u64::from(width))
        .max(1) as u32;
        decoded.resize_exact(max_width, new_height, image::imageops::FilterType::Lanczos3)
    } else {
        decoded
    };
    let (out_kind, out) =
        encode(&decoded, kind).map_err(|_| Cause::of(ImageFailureKind::OptimizeFailed))?;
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
#[cfg_attr(test, derive(ts_rs::TS))]
#[cfg_attr(test, ts(rename = "SignatureImage"))]
pub struct LocalImage {
    pub src: String,
    pub width: u32,
    pub height: u32,
    pub name: String,
}

/// Validates and optimizes raw image bytes into a `data:` URI. Refusals are
/// [`invalid::IMAGE_UNREADABLE`], [`invalid::IMAGE_TOO_BIG`] and
/// [`invalid::IMAGE_UNSUPPORTED`].
pub fn prepare_inline_image(bytes: &[u8], name: &str, max_width: u32) -> AppResult<LocalImage> {
    let unreadable = |detail: String| AppError::rejected(invalid::IMAGE_UNREADABLE, detail);
    if bytes.len() as u64 > MAX_LOCAL_BYTES {
        return Err(AppError::rejected(
            invalid::IMAGE_TOO_BIG,
            "image is over 10 MB",
        ));
    }
    let prepared = prepare_with_max_width(bytes, max_width).map_err(|cause| match cause.kind {
        ImageFailureKind::NotSupported => AppError::rejected(
            invalid::IMAGE_UNSUPPORTED,
            "not a PNG, JPEG, GIF or WebP image",
        ),
        ImageFailureKind::Dimensions => {
            AppError::rejected(invalid::IMAGE_TOO_BIG, "image dimensions are too large")
        }
        _ => unreadable("the image cannot be decoded".into()),
    })?;
    Ok(LocalImage {
        src: prepared.data_uri(),
        width: prepared.width,
        height: prepared.height,
        name: name.to_string(),
    })
}

/// Reads, validates and optimizes a local image file up to `max_width`.
pub fn local_image_with_max_width(path: &Path, max_width: u32) -> AppResult<LocalImage> {
    let unreadable = |detail: String| AppError::rejected(invalid::IMAGE_UNREADABLE, detail);
    let meta = std::fs::metadata(path).map_err(|e| unreadable(e.to_string()))?;
    if !meta.is_file() {
        return Err(unreadable("not a file".into()));
    }
    if meta.len() > MAX_LOCAL_BYTES {
        return Err(AppError::rejected(
            invalid::IMAGE_TOO_BIG,
            "image is over 10 MB",
        ));
    }
    let bytes = std::fs::read(path).map_err(|e| unreadable(e.to_string()))?;
    let name = path
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    prepare_inline_image(&bytes, &name, max_width)
}

/// Reads, validates and optimizes a local image file for a signature. Refusals are
/// [`invalid::IMAGE_UNREADABLE`], [`invalid::IMAGE_TOO_BIG`] and
/// [`invalid::IMAGE_UNSUPPORTED`].
pub fn local_image(path: &Path) -> AppResult<LocalImage> {
    local_image_with_max_width(path, MAX_WIDTH)
}

/// An image that could not be embedded. `url` never has credentials, query or
/// fragment; `kind` and `detail` are codes the interface words.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
pub struct ImageFailure {
    pub url: String,
    pub kind: ImageFailureKind,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(test, ts(optional))]
    pub detail: Option<String>,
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
    pub(crate) fn new(url: &str, cause: Cause) -> Self {
        Self {
            url: redact_url(url),
            kind: cause.kind,
            detail: cause.detail,
        }
    }

    /// A failure with no address (an image removed before it had one).
    pub(crate) fn without_url(kind: ImageFailureKind) -> Self {
        Self::new("", Cause::of(kind))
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
#[cfg_attr(test, derive(ts_rs::TS))]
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

const FETCH_TIMEOUT: Duration = Duration::from_secs(10);
/// Room kept for attributes added when the signature is serialized and sanitized.
const BUDGET_MARGIN: usize = 512;

/// The cause of a failed download, by the error's kind.
fn download_cause(error: &AppError) -> Cause {
    use crate::error::ErrorKind;
    Cause::of(match error.kind() {
        ErrorKind::Timeout => ImageFailureKind::Timeout,
        ErrorKind::Network => ImageFailureKind::Network,
        ErrorKind::TooLarge => ImageFailureKind::TooLarge,
        _ => ImageFailureKind::Refused,
    })
}

/// A declared media type that is safe to hand to the interface as a code:
/// short and made of the characters a media type has.
fn media_type_code(declared: &str) -> Option<&str> {
    let ok = !declared.is_empty()
        && declared.len() <= 64
        && declared
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '/' | '.' | '+' | '-'));
    ok.then_some(declared)
}

/// Downloads one image over https under the shared outbound policy, then checks
/// that its declared type and its magic bytes agree.
async fn download(url: &str, destinations: &Arc<dyn DestinationPolicy>) -> Result<Vec<u8>, Cause> {
    let mut policy =
        Policy::new(MAX_DOWNLOAD_BYTES, FETCH_TIMEOUT).with_destinations(destinations.clone());
    policy.accept = "image/png,image/jpeg,image/gif,image/webp";
    let response = safe_http::get(url, &policy)
        .await
        .map_err(|e| download_cause(&e))?;
    let Some(declared) = Kind::from_mime(&response.content_type) else {
        return Err(match media_type_code(&response.content_type) {
            Some(code) => Cause::with(ImageFailureKind::NotSupported, code),
            None => Cause::of(ImageFailureKind::NotSupported),
        });
    };
    if Kind::sniff(&response.bytes) != Some(declared) {
        return Err(Cause::of(ImageFailureKind::ContentMismatch));
    }
    Ok(response.bytes)
}

/// Bytes of a `data:image/...;base64,` URI.
fn data_uri_bytes(src: &str) -> Result<Vec<u8>, Cause> {
    let malformed = || Cause::of(ImageFailureKind::Malformed);
    let (_, payload) = src.split_once(',').ok_or_else(malformed)?;
    let compact: String = payload.chars().filter(|c| !c.is_whitespace()).collect();
    base64::engine::general_purpose::STANDARD
        .decode(compact)
        .map_err(|_| malformed())
}

async fn resolve(src: &str, destinations: &Arc<dyn DestinationPolicy>) -> Result<Prepared, Cause> {
    let bytes = if is_data_image(src) {
        data_uri_bytes(src)?
    } else {
        download(src, destinations).await?
    };
    tokio::task::spawn_blocking(move || prepare(&bytes))
        .await
        .map_err(|_| Cause::of(ImageFailureKind::Unreadable))?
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
/// `destinations` is the outbound rule (see [`safe_http::DestinationPolicy`]).
pub async fn embed_images(
    html: &str,
    skip: &[String],
    destinations: &Arc<dyn DestinationPolicy>,
) -> ImageReport {
    let mut sources = collect_sources(html);
    sources.retain(|s| !skip.contains(s));
    let mut failures = Vec::new();
    if sources.len() > MAX_IMAGES {
        for extra in sources.split_off(MAX_IMAGES) {
            if is_remote(&extra) {
                failures.push(ImageFailure::new(
                    &extra,
                    Cause::with(ImageFailureKind::TooManyImages, MAX_IMAGES.to_string()),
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
    let results =
        futures::future::join_all(sources.iter().map(|src| resolve(src, destinations))).await;
    let mut done: HashMap<String, Prepared> = HashMap::new();
    for (src, result) in sources.into_iter().zip(results) {
        match result {
            Ok(image) => {
                done.insert(src, image);
            }
            // An unusable image already stored in the signature is left alone, silently.
            Err(cause) if is_remote(&src) => failures.push(ImageFailure::new(&src, cause)),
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
                        Cause::of(ImageFailureKind::SizeLimit),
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
    use crate::safe_http::test_destinations::Loopback;
    use image::ImageFormat;
    use std::sync::Arc;
    use std::sync::atomic::Ordering;

    /// [`embed_images`] with the loopback servers of the current test reachable.
    async fn embed(html: &str, skip: &[String]) -> ImageReport {
        embed_images(html, skip, &Loopback::rule()).await
    }

    use crate::test_support::fake_http::{Reply, counting_listener, serve};

    fn reply(content_type: &str, body: Vec<u8>) -> Reply {
        Reply::ok(content_type, body)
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
        let report = embed(&html, &[]).await;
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
        let again = embed(&report.html, &[]).await;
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
        use ImageFailureKind as K;
        let cases = [
            ("/page", K::NotSupported, Some("text/html")),
            ("/svg", K::NotSupported, Some("image/svg+xml")),
            ("/big", K::TooLarge, None),
            ("/stream", K::TooLarge, None),
            ("/loop", K::Refused, None),
            ("/liar.png", K::ContentMismatch, None),
            ("/text.png", K::ContentMismatch, None),
            ("/missing-type", K::NotSupported, None),
            ("/nope", K::Refused, None),
        ];
        for (path, kind, detail) in cases {
            let html = format!(
                r#"<p>Hi</p><a href="https://x.example/"><img src="{base}{path}" alt="logo"></a>"#
            );
            let report = embed(&html, &[]).await;
            assert_eq!(report.html, html, "{path}: left untouched");
            assert_eq!((report.embedded, report.optimized), (0, 0), "{path}");
            assert_eq!(report.failures.len(), 1, "{path}");
            assert_eq!(report.failures[0].url, format!("{base}{path}"));
            assert_eq!(report.failures[0].kind, kind, "{path}");
            assert_eq!(report.failures[0].detail.as_deref(), detail, "{path}");
        }
    }

    #[tokio::test]
    async fn one_failing_image_does_not_stop_the_others() {
        let (base, _) = serve(vec![("/ok.png", reply("image/png", png(4, 4)))]).await;
        let html = format!(r#"<img src="{base}/bad.png"><img src="{base}/ok.png">"#);
        let report = embed(&html, &[]).await;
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
        let report = embed(html, &[]).await;
        assert_eq!(report.html, html);
        assert!(report.failures.is_empty());
    }

    #[tokio::test]
    async fn wide_images_are_downscaled_and_sized() {
        let (base, _) = serve(vec![("/wide.png", reply("image/png", png(1200, 400)))]).await;
        let html = format!(r#"<img src="{base}/wide.png">"#);
        let report = embed(&html, &[]).await;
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
        let report = embed(&html, &[]).await;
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
        let report = embed(&html, &[]).await;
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
            let report = embed(html, &[]).await;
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
        let report = embed(&format!(r#"<img src="{uri}">"#), &[]).await;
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
            embed(&html, &[]).await.html,
            html,
            "nothing to do: unchanged"
        );
        let sized = embed(&format!(r#"<img src="{small}">"#), &[]).await;
        assert_eq!(
            sized.html,
            format!(r#"<img src="{small}" width="5" height="5">"#)
        );
        // A stored image that cannot be read is neither changed nor reported.
        let junk = r#"<img src="data:image/png;base64,AAEC">"#;
        let report = embed(junk, &[]).await;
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
        assert_eq!(
            prepare(b"hello").unwrap_err(),
            Cause::of(ImageFailureKind::NotSupported)
        );
        let mut truncated = png(10, 10);
        truncated.truncate(20);
        assert_eq!(
            prepare(&truncated).unwrap_err(),
            Cause::of(ImageFailureKind::Unreadable)
        );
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
        let code = |e: AppError| e.detail();
        assert_eq!(
            code(local_image(&fake).unwrap_err()).as_deref(),
            Some(invalid::IMAGE_UNSUPPORTED)
        );
        assert_eq!(
            code(local_image(&dir.join("missing.png")).unwrap_err()).as_deref(),
            Some(invalid::IMAGE_UNREADABLE)
        );
        assert_eq!(
            code(local_image(&dir).unwrap_err()).as_deref(),
            Some(invalid::IMAGE_UNREADABLE)
        );
        let _ = std::fs::remove_dir_all(&dir);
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

    #[tokio::test]
    async fn loopback_is_rejected_without_the_test_allowance() {
        let (port, hits) = counting_listener().await; // port not allowed
        for host in ["127.0.0.1", "localhost", "[::1]"] {
            let url = format!("https://{host}:{port}/logo.png");
            let report = embed(&format!(r#"<p>Ana</p><img src="{url}">"#), &[]).await;
            assert_eq!(report.failures.len(), 1, "{host}");
            assert_eq!(report.failures[0].kind, ImageFailureKind::Refused, "{host}");
            assert_eq!(report.embedded, 0);
        }
        assert_eq!(hits.load(Ordering::SeqCst), 0, "no connection was made");
    }

    #[tokio::test]
    async fn a_redirect_to_a_private_address_is_rejected_before_connecting() {
        let (target_port, target_hits) = counting_listener().await; // not allowed
        let location = format!("https://127.0.0.1:{target_port}/secret.png");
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
                    headers: vec![("Location", "https://169.254.169.254/latest".into())],
                    body: vec![],
                    stream: false,
                },
            ),
        ])
        .await;
        for path in ["/go", "/meta"] {
            let report = embed(&format!(r#"<img src="{base}{path}">"#), &[]).await;
            assert_eq!(report.failures.len(), 1, "{path}");
            assert_eq!(report.failures[0].kind, ImageFailureKind::Refused, "{path}");
        }
        assert_eq!(target_hits.load(Ordering::SeqCst), 0);
    }

    #[tokio::test]
    async fn http_images_are_refused_without_a_request_and_keep_their_scheme_in_the_report() {
        let (port, hits) = counting_listener().await;
        for url in [
            format!("http://127.0.0.1:{port}/a.png"),
            "http://cdn.example/a.png".to_string(),
        ] {
            let html = format!(r#"<p>Ana</p><img src="{url}">"#);
            let report = embed(&html, &[]).await;
            assert_eq!(report.html, html, "{url}: left as it was");
            assert_eq!(report.failures.len(), 1, "{url}");
            assert_eq!(report.failures[0].kind, ImageFailureKind::Refused);
            assert!(report.failures[0].url.starts_with("http://"), "{url}");
        }
        assert_eq!(hits.load(Ordering::SeqCst), 0);
    }

    #[tokio::test]
    async fn urls_with_user_info_are_rejected_and_never_shown() {
        let (base, hits) = serve(vec![("/logo.png", reply("image/png", png(4, 4)))]).await;
        let authority = base.trim_start_matches("http://");
        let url = format!("http://ana:s3cret@{authority}/logo.png?token=abc");
        let report = embed(&format!(r#"<img src="{url}">"#), &[]).await;
        assert_eq!(hits.load(Ordering::SeqCst), 0);
        assert_eq!(report.failures.len(), 1);
        let failure = &report.failures[0];
        assert_eq!(failure.kind, ImageFailureKind::Refused);
        for secret in ["ana", "s3cret", "token", "abc", "?"] {
            assert!(!failure.url.contains(secret), "{}", failure.url);
            let shown = serde_json::to_string(failure).unwrap();
            assert!(!shown.contains(secret), "{shown}");
        }
    }

    #[test]
    fn urls_are_redacted_for_logs_and_reports() {
        assert_eq!(
            redact_url("https://u:p@cdn.example/a/logo.png?sig=1#x"),
            "https://cdn.example/a/logo.png"
        );
        assert_eq!(redact_url("not a url"), "(invalid address)");
        let failure = ImageFailure::new(
            "https://u:p@cdn.example/logo.png?sig=1",
            Cause::of(ImageFailureKind::Network),
        );
        assert_eq!(
            serde_json::to_value(&failure).unwrap(),
            serde_json::json!({"url": "https://cdn.example/logo.png", "kind": "network"})
        );
        let typed = ImageFailure::new(
            "http://cdn.example/logo.png?k=1",
            Cause::with(ImageFailureKind::NotSupported, "text/html"),
        );
        assert_eq!(
            serde_json::to_value(&typed).unwrap(),
            serde_json::json!({
                "url": "http://cdn.example/logo.png",
                "kind": "not_supported",
                "detail": "text/html"
            })
        );
        assert_eq!(media_type_code("text/html"), Some("text/html"));
        let long = "a".repeat(65);
        for bad in ["", "text/html; charset=\"x\"", "a b", long.as_str()] {
            assert_eq!(media_type_code(bad), None, "{bad}");
        }
    }

    #[tokio::test]
    async fn the_default_rule_refuses_a_loopback_server_even_when_a_test_is_serving() {
        let (base, hits) = serve(vec![("/a.png", reply("image/png", png(4, 4)))]).await;
        let html = format!(r#"<img src="{base}/a.png">"#);
        let public: Arc<dyn DestinationPolicy> = Arc::new(safe_http::PublicInternet);
        let report = embed_images(&html, &[], &public).await;
        assert_eq!(report.html, html);
        assert_eq!(report.failures[0].kind, ImageFailureKind::Refused);
        assert_eq!(hits.load(Ordering::SeqCst), 0);
    }

    #[tokio::test]
    async fn skipped_urls_are_not_fetched() {
        let (base, hits) = serve(vec![("/a.png", reply("image/png", png(4, 4)))]).await;
        let html = format!(r#"<p>x</p><img src="{base}/a.png">"#);
        let report = embed(&html, &[format!("{base}/a.png")]).await;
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
        let report = embed(&html, &[]).await;
        assert!(report.html.contains(&text), "the user's text is untouched");
        assert_eq!(report.html.matches("data:image/png;base64,").count(), 1);
        assert_eq!(
            report.html.matches(&url).count(),
            1,
            "the one that did not fit keeps its link"
        );
        assert_eq!((report.embedded, report.optimized), (1, 0));
        assert_eq!(report.failures.len(), 1);
        assert_eq!(report.failures[0].kind, ImageFailureKind::SizeLimit);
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
        let first = embed(&html, &[]).await;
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
        let second = embed(&edited, &[]).await;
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
        let first = embed(&html, &[]).await;
        assert_eq!(
            (first.embedded, first.optimized),
            (0, 1),
            "one distinct image changed"
        );
        assert_ne!(first.html, html);
        let second = embed(&first.html, &[]).await;
        assert_eq!(second.html, first.html, "already optimized: untouched");
        assert_eq!((second.embedded, second.optimized), (0, 0));

        // A large JPEG within the width limit is not re-encoded again and again.
        let large = noisy_jpeg(590, 590);
        assert!(large.len() > OPTIMIZE_ABOVE_BYTES);
        let html = format!(
            r#"<img src="{}" width="590" height="590">"#,
            data_uri_of("image/jpeg", &large)
        );
        let once = embed(&html, &[]).await;
        let twice = embed(&once.html, &[]).await;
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

    #[test]
    fn prepare_inline_image_accepts_formats_converts_webp_and_downscales_body_width() {
        // PNG passes through
        let png_bytes = png(20, 10);
        let out_png = prepare_inline_image(&png_bytes, "a.png", BODY_IMAGE_MAX_WIDTH).unwrap();
        assert!(out_png.src.starts_with("data:image/png;base64,"));
        assert_eq!((out_png.width, out_png.height), (20, 10));

        // JPEG passes through
        let jpeg_bytes = noisy_jpeg(20, 10);
        let out_jpg = prepare_inline_image(&jpeg_bytes, "a.jpg", BODY_IMAGE_MAX_WIDTH).unwrap();
        assert!(out_jpg.src.starts_with("data:image/jpeg;base64,"));

        // GIF passes through
        let mut gif_bytes = Vec::new();
        image::codecs::gif::GifEncoder::new(&mut gif_bytes)
            .encode_frame(image::Frame::new(image::RgbaImage::new(4, 4)))
            .unwrap();
        let out_gif = prepare_inline_image(&gif_bytes, "a.gif", BODY_IMAGE_MAX_WIDTH).unwrap();
        assert!(out_gif.src.starts_with("data:image/gif;base64,"));

        // WebP is converted to PNG
        let mut webp_bytes = Vec::new();
        image::DynamicImage::ImageRgba8(image::RgbaImage::new(8, 6))
            .write_to(&mut Cursor::new(&mut webp_bytes), image::ImageFormat::WebP)
            .unwrap();
        let out_webp = prepare_inline_image(&webp_bytes, "a.webp", BODY_IMAGE_MAX_WIDTH).unwrap();
        assert!(out_webp.src.starts_with("data:image/png;base64,"));

        // Wider than BODY_IMAGE_MAX_WIDTH (1600) is downscaled preserving aspect ratio
        let wide = png(2000, 1000);
        let out_wide = prepare_inline_image(&wide, "wide.png", BODY_IMAGE_MAX_WIDTH).unwrap();
        assert_eq!(
            (out_wide.width, out_wide.height),
            (BODY_IMAGE_MAX_WIDTH, 800)
        );
    }

    #[test]
    fn prepare_inline_image_rejects_non_image_oversized_and_bomb_dimensions() {
        let not_img =
            prepare_inline_image(b"not an image", "bad.txt", BODY_IMAGE_MAX_WIDTH).unwrap_err();
        assert!(matches!(
            not_img,
            AppError::Rejected {
                code: invalid::IMAGE_UNSUPPORTED,
                ..
            }
        ));

        let too_big = vec![0u8; MAX_LOCAL_BYTES as usize + 1];
        let oversized =
            prepare_inline_image(&too_big, "huge.png", BODY_IMAGE_MAX_WIDTH).unwrap_err();
        assert!(matches!(
            oversized,
            AppError::Rejected {
                code: invalid::IMAGE_TOO_BIG,
                ..
            }
        ));

        // PNG header declaring 10000 x 10000 = 100M pixels (> MAX_PIXELS 25M)
        let mut bomb = png(10, 10);
        bomb[16..20].copy_from_slice(&10_000u32.to_be_bytes());
        bomb[20..24].copy_from_slice(&10_000u32.to_be_bytes());
        let mut crc = 0xFFFF_FFFFu32;
        for &b in &bomb[12..29] {
            crc ^= u32::from(b);
            for _ in 0..8 {
                if crc & 1 != 0 {
                    crc = (crc >> 1) ^ 0xEDB8_8320;
                } else {
                    crc >>= 1;
                }
            }
        }
        bomb[29..33].copy_from_slice(&(!crc).to_be_bytes());
        let bomb_err = prepare_inline_image(&bomb, "bomb.png", BODY_IMAGE_MAX_WIDTH).unwrap_err();
        assert!(matches!(
            bomb_err,
            AppError::Rejected {
                code: invalid::IMAGE_TOO_BIG,
                ..
            }
        ));
    }
}
