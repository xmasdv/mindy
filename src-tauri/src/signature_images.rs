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
//! A failing image is left as it was and reported; it never fails a save.
//!
//! Optimization: images wider than 600 px, larger than 150 KB, or WebP (not
//! shown by Outlook) are decoded and re-encoded (JPEG stays JPEG, everything
//! else becomes PNG), downscaled to 600 px wide when needed. An animated GIF
//! is only touched when it needs that; then only its first frame is kept.
//! Re-encoding that does not make a file smaller keeps the original bytes.

use std::collections::HashMap;
use std::io::Cursor;
use std::path::Path;
use std::time::Duration;

use base64::Engine;
use image::{DynamicImage, ExtendedColorType, ImageEncoder, ImageFormat};
use serde::Serialize;

use crate::error::{AppError, AppResult};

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
        return Ok(Prepared { content_type: kind.mime(), bytes: bytes.to_vec(), width, height, optimized: false });
    }
    let decoded = image::load_from_memory_with_format(bytes, kind.format())
        .map_err(|e| format!("unreadable image: {e}"))?;
    let decoded = if wide {
        let new_height = ((u64::from(height) * u64::from(MAX_WIDTH) + u64::from(width) / 2) / u64::from(width)).max(1) as u32;
        decoded.resize_exact(MAX_WIDTH, new_height, image::imageops::FilterType::Lanczos3)
    } else {
        decoded
    };
    let (out_kind, out) = encode(&decoded, kind).map_err(|e| format!("could not optimize image: {e}"))?;
    if !wide && kind != Kind::Webp && out.len() >= bytes.len() {
        return Ok(Prepared { content_type: kind.mime(), bytes: bytes.to_vec(), width, height, optimized: false });
    }
    Ok(Prepared { content_type: out_kind.mime(), bytes: out, width: decoded.width(), height: decoded.height(), optimized: true })
}

/// JPEG stays JPEG; everything else is written as PNG.
fn encode(image: &DynamicImage, source: Kind) -> image::ImageResult<(Kind, Vec<u8>)> {
    let mut out = Vec::new();
    if source == Kind::Jpeg {
        let rgb = image.to_rgb8();
        image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, JPEG_QUALITY)
            .write_image(rgb.as_raw(), rgb.width(), rgb.height(), ExtendedColorType::Rgb8)?;
        return Ok((Kind::Jpeg, out));
    }
    let encoder = image::codecs::png::PngEncoder::new_with_quality(
        &mut out,
        image::codecs::png::CompressionType::Best,
        image::codecs::png::FilterType::Adaptive,
    );
    if image.color().has_alpha() {
        let rgba = image.to_rgba8();
        encoder.write_image(rgba.as_raw(), rgba.width(), rgba.height(), ExtendedColorType::Rgba8)?;
    } else {
        let rgb = image.to_rgb8();
        encoder.write_image(rgb.as_raw(), rgb.width(), rgb.height(), ExtendedColorType::Rgb8)?;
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
    let meta = std::fs::metadata(path).map_err(|e| invalid(format!("Cannot read that image: {e}")))?;
    if !meta.is_file() {
        return Err(invalid("Cannot read that image: not a file".into()));
    }
    if meta.len() > MAX_LOCAL_BYTES {
        return Err(invalid("Image is too large (limit 10 MB)".into()));
    }
    let bytes = std::fs::read(path).map_err(|e| invalid(format!("Cannot read that image: {e}")))?;
    let prepared = prepare(&bytes).map_err(|e| invalid(format!("Cannot use that image: {e}")))?;
    let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    Ok(LocalImage { src: prepared.data_uri(), width: prepared.width, height: prepared.height, name })
}

/// An image that could not be embedded.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ImageFailure {
    pub url: String,
    pub reason: String,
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
}

fn is_data_image(src: &str) -> bool {
    src.get(..11).is_some_and(|p| p.eq_ignore_ascii_case("data:image/"))
}

fn is_remote(src: &str) -> bool {
    let lower = src.get(..8).unwrap_or(src).to_ascii_lowercase();
    lower.starts_with("https://") || lower.starts_with("http://")
}

/// The distinct image sources worth processing, in document order.
fn collect_sources(html: &str) -> Vec<String> {
    let document = dom_query::Document::fragment(html);
    let images = document.select("img");
    let mut seen = Vec::new();
    for node in images.nodes() {
        let Some(src) = node.attr("src") else { continue };
        let src = src.trim().to_string();
        if (is_remote(&src) || is_data_image(&src)) && !seen.contains(&src) {
            seen.push(src);
        }
    }
    seen
}

fn http_client() -> Result<reqwest::Client, String> {
    // reqwest needs a process-wide TLS provider (the app installs it at start-up).
    let _ = rustls::crypto::ring::default_provider().install_default();
    let policy = reqwest::redirect::Policy::custom(|attempt| {
        let downgrade = attempt.previous().last().is_some_and(|p| p.scheme() == "https") && attempt.url().scheme() != "https";
        if attempt.previous().len() >= 3 {
            attempt.error("too many redirects")
        } else if !matches!(attempt.url().scheme(), "http" | "https") || downgrade {
            attempt.error("redirect to a disallowed address")
        } else {
            attempt.follow()
        }
    });
    reqwest::Client::builder()
        .timeout(Duration::from_secs(10))
        .redirect(policy)
        .user_agent("Mindy")
        .build()
        .map_err(|e| e.to_string())
}

/// Downloads one image, enforcing the limits while streaming.
async fn download(client: &reqwest::Client, url: &str) -> Result<Vec<u8>, String> {
    let parsed = url::Url::parse(url).map_err(|_| "invalid address".to_string())?;
    if !matches!(parsed.scheme(), "http" | "https") || parsed.host_str().is_none() {
        return Err("only http and https addresses are supported".into());
    }
    let mut response = client
        .get(parsed)
        .header("Accept", "image/png,image/jpeg,image/gif,image/webp")
        .send()
        .await
        .map_err(|e| request_error(e))?;
    if !response.status().is_success() {
        return Err(format!("the server answered HTTP {}", response.status().as_u16()));
    }
    let content_type = response
        .headers()
        .get(reqwest::header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .map(|v| v.split(';').next().unwrap_or_default().trim().to_ascii_lowercase())
        .unwrap_or_default();
    let Some(declared) = Kind::from_mime(&content_type) else {
        let shown = if content_type.is_empty() { "none" } else { content_type.as_str() };
        return Err(format!("not a supported image (Content-Type: {shown})"));
    };
    let too_large = || "larger than 2 MB".to_string();
    if response.content_length().is_some_and(|n| n > MAX_DOWNLOAD_BYTES as u64) {
        return Err(too_large());
    }
    let mut bytes = Vec::new();
    while let Some(chunk) = response.chunk().await.map_err(|e| request_error(e))? {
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
    } else if e.is_redirect() {
        "too many redirects or a disallowed redirect".into()
    } else {
        format!("could not download: {}", e.without_url())
    }
}

/// Bytes of a `data:image/...;base64,` URI.
fn data_uri_bytes(src: &str) -> Result<Vec<u8>, String> {
    let (_, payload) = src.split_once(',').ok_or("malformed data address")?;
    let compact: String = payload.chars().filter(|c| !c.is_whitespace()).collect();
    base64::engine::general_purpose::STANDARD.decode(compact).map_err(|_| "malformed data address".to_string())
}

async fn resolve(client: Result<&reqwest::Client, &str>, src: &str) -> Result<Prepared, String> {
    let bytes = if is_data_image(src) {
        data_uri_bytes(src)?
    } else {
        download(client.map_err(str::to_string)?, src).await?
    };
    tokio::task::spawn_blocking(move || prepare(&bytes)).await.map_err(|e| e.to_string())?
}

/// Sets the missing `width`/`height` (Outlook ignores CSS sizing) from the
/// attribute that is there, or the image's pixel size. Returns whether it changed.
fn set_dimensions(node: &dom_query::NodeRef<'_>, image: &Prepared) -> bool {
    let attr = |name: &str| node.attr(name).map(|v| v.trim().to_string());
    let scaled = |known: u32, known_px: u32, other_px: u32| ((u64::from(known) * u64::from(other_px) + u64::from(known_px) / 2) / u64::from(known_px)).max(1);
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
/// docs). Every distinct image is fetched at most once. Input that needs no
/// change comes back byte for byte.
pub async fn embed_images(html: &str) -> ImageReport {
    let mut sources = collect_sources(html);
    let mut failures = Vec::new();
    if sources.len() > MAX_IMAGES {
        for extra in sources.split_off(MAX_IMAGES) {
            if is_remote(&extra) {
                failures.push(ImageFailure { url: extra, reason: format!("only {MAX_IMAGES} images per signature are processed") });
            }
        }
    }
    let unchanged = |failures| ImageReport { html: html.to_string(), embedded: 0, optimized: 0, failures };
    if sources.is_empty() {
        return unchanged(failures);
    }
    let client = if sources.iter().any(|s| is_remote(s)) { Some(http_client()) } else { None };
    let client_ref: Result<&reqwest::Client, &str> = match &client {
        Some(Ok(c)) => Ok(c),
        Some(Err(e)) => Err(e.as_str()),
        None => Err("no network needed"),
    };
    let results = futures::future::join_all(sources.iter().map(|src| resolve(client_ref, src))).await;
    let mut done: HashMap<String, Prepared> = HashMap::new();
    let (mut embedded, mut optimized) = (0, 0);
    for (src, result) in sources.into_iter().zip(results) {
        match result {
            Ok(image) => {
                embedded += usize::from(is_remote(&src));
                optimized += usize::from(image.optimized);
                done.insert(src, image);
            }
            // An unusable image already stored in the signature is left alone, silently.
            Err(reason) if is_remote(&src) => failures.push(ImageFailure { url: src, reason }),
            Err(_) => {}
        }
    }

    let document = dom_query::Document::fragment(html);
    let images = document.select("img");
    let mut changed = false;
    for node in images.nodes() {
        let Some(src) = node.attr("src") else { continue };
        let src = src.trim().to_string();
        let Some(image) = done.get(&src) else { continue };
        if is_remote(&src) || image.optimized {
            node.set_attr("src", &image.data_uri());
            changed = true;
        }
        changed |= set_dimensions(node, image);
    }
    if !changed {
        return unchanged(failures);
    }
    let html = document.html_root().inner_html().to_string();
    ImageReport { html, embedded, optimized, failures }
}

#[cfg(test)]
mod tests {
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
        Reply { status: "200 OK", headers: vec![("Content-Type", content_type.into())], body, stream: false }
    }

    /// A local HTTP server; returns its base address and the number of requests served.
    async fn serve(routes: Vec<(&'static str, Reply)>) -> (String, Arc<AtomicUsize>) {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        let hits = Arc::new(AtomicUsize::new(0));
        let counter = hits.clone();
        tokio::spawn(async move {
            loop {
                let Ok((mut socket, _)) = listener.accept().await else { return };
                let routes = routes.clone();
                let counter = counter.clone();
                tokio::spawn(async move {
                    let mut buf = vec![0u8; 4096];
                    let n = socket.read(&mut buf).await.unwrap_or(0);
                    let request = String::from_utf8_lossy(&buf[..n]).to_string();
                    let path = request.split_whitespace().nth(1).unwrap_or("/").to_string();
                    counter.fetch_add(1, Ordering::SeqCst);
                    let found = routes.iter().find(|(p, _)| *p == path).map(|(_, r)| r.clone());
                    let r = found.unwrap_or(Reply { status: "404 Not Found", headers: vec![], body: vec![], stream: false });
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
            image::Rgba([(x * 7 % 256) as u8, (y * 13 % 256) as u8, ((x + y) % 256) as u8, 255])
        });
        let img = DynamicImage::ImageRgba8(img);
        let img = if format == ImageFormat::Jpeg { DynamicImage::ImageRgb8(img.to_rgb8()) } else { img };
        let mut out = Cursor::new(Vec::new());
        img.write_to(&mut out, format).unwrap();
        out.into_inner()
    }

    fn png(w: u32, h: u32) -> Vec<u8> {
        encode_as(w, h, ImageFormat::Png)
    }

    /// The bytes of the first `data:` image in the HTML.
    fn stored_image(html: &str) -> Vec<u8> {
        let uri = html.split("src=\"").nth(1).unwrap().split('"').next().unwrap();
        assert!(uri.starts_with("data:image/"), "{html}");
        data_uri_bytes(uri).unwrap()
    }

    #[tokio::test]
    async fn remote_image_is_fetched_once_and_stored_as_data_uri() {
        let original = png(8, 8);
        let (base, hits) = serve(vec![("/logo.png", reply("image/png", original.clone()))]).await;
        let html = format!(r#"<p>Ana</p><img src="{base}/logo.png"><img src="{base}/logo.png">"#);
        let report = embed_images(&html).await;
        assert_eq!(hits.load(Ordering::SeqCst), 1, "one download for a repeated image");
        assert_eq!((report.embedded, report.optimized), (1, 0));
        assert!(report.failures.is_empty());
        assert!(!report.html.contains("http://"), "{}", report.html);
        assert_eq!(report.html.matches("data:image/png;base64,").count(), 2);
        assert_eq!(stored_image(&report.html), original, "small images keep their bytes");
        assert!(report.html.contains(r#"width="8""#) && report.html.contains(r#"height="8""#), "{}", report.html);

        // Embedded images are not fetched again.
        let again = embed_images(&report.html).await;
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
            ("/loop", Reply { status: "302 Found", headers: vec![("Location", "/loop".into())], body: vec![], stream: false }),
            ("/liar.png", reply("image/png", b"GIF89a\x01\x00\x01\x00".to_vec())),
            ("/text.png", reply("image/png", b"hello, not an image".to_vec())),
            ("/missing-type", Reply { status: "200 OK", headers: vec![], body: png(2, 2), stream: false }),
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
            let html = format!(r#"<p>Hi</p><a href="https://x.example/"><img src="{base}{path}" alt="logo"></a>"#);
            let report = embed_images(&html).await;
            assert_eq!(report.html, html, "{path}: left untouched");
            assert_eq!((report.embedded, report.optimized), (0, 0), "{path}");
            assert_eq!(report.failures.len(), 1, "{path}");
            assert_eq!(report.failures[0].url, format!("{base}{path}"));
            assert!(report.failures[0].reason.contains(reason), "{path}: {}", report.failures[0].reason);
        }
    }

    #[tokio::test]
    async fn one_failing_image_does_not_stop_the_others() {
        let (base, _) = serve(vec![("/ok.png", reply("image/png", png(4, 4)))]).await;
        let html = format!(r#"<img src="{base}/bad.png"><img src="{base}/ok.png">"#);
        let report = embed_images(&html).await;
        assert_eq!(report.embedded, 1);
        assert_eq!(report.failures.len(), 1);
        assert!(report.html.contains(&format!(r#"src="{base}/bad.png""#)), "{}", report.html);
        assert!(report.html.contains("data:image/png;base64,"));
    }

    #[tokio::test]
    async fn non_http_addresses_are_never_fetched() {
        let html = r#"<img src="ftp://x.example/a.png"><img src="file:///c:/a.png"><img src="cid:abc"><img src="javascript:1">"#;
        let report = embed_images(html).await;
        assert_eq!(report.html, html);
        assert!(report.failures.is_empty());
    }

    #[tokio::test]
    async fn wide_images_are_downscaled_and_sized() {
        let (base, _) = serve(vec![("/wide.png", reply("image/png", png(1200, 400)))]).await;
        let html = format!(r#"<img src="{base}/wide.png">"#);
        let report = embed_images(&html).await;
        assert_eq!((report.embedded, report.optimized), (1, 1));
        let stored = image::load_from_memory(&stored_image(&report.html)).unwrap();
        assert_eq!((stored.width(), stored.height()), (600, 200));
        assert!(report.html.contains(r#"width="600""#) && report.html.contains(r#"height="200""#), "{}", report.html);
    }

    #[tokio::test]
    async fn existing_dimensions_are_kept_and_the_missing_one_is_derived() {
        let (base, _) = serve(vec![("/a.png", reply("image/png", png(40, 20)))]).await;
        let html = format!(r#"<img src="{base}/a.png" width="100"><img src="{base}/a.png" width="90" height="10">"#);
        let report = embed_images(&html).await;
        assert!(report.html.contains(r#"width="100""#) && report.html.contains(r#"height="50""#), "{}", report.html);
        assert!(report.html.contains(r#"width="90""#) && report.html.contains(r#"height="10""#), "{}", report.html);
    }

    #[tokio::test]
    async fn links_alt_and_style_are_preserved() {
        let (base, _) = serve(vec![("/l.png", reply("image/png", png(6, 6)))]).await;
        let html = format!(r#"<p>Ana</p><a href="https://acme.example/?a=1&amp;b=2"><img src="{base}/l.png" alt="Acme logo" style="border:0"></a>"#);
        let report = embed_images(&html).await;
        assert!(report.html.contains(r#"href="https://acme.example/?a=1&amp;b=2""#), "{}", report.html);
        assert!(report.html.contains(r#"alt="Acme logo""#) && report.html.contains(r#"style="border:0""#), "{}", report.html);
        assert!(report.html.starts_with("<p>Ana</p><a "), "{}", report.html);
    }

    #[tokio::test]
    async fn html_without_images_is_returned_byte_for_byte() {
        for html in ["", "<p>Ana<br>Acme</p>", "<p style=\"x\">odd  <b>spacing</b></p>\n<img>"] {
            let report = embed_images(html).await;
            assert_eq!(report.html, html);
            assert_eq!((report.embedded, report.optimized, report.failures.len()), (0, 0, 0));
        }
    }

    #[tokio::test]
    async fn oversized_stored_images_are_reencoded_and_small_ones_left_alone() {
        let wide = encode_as(900, 300, ImageFormat::Jpeg);
        let uri = format!("data:image/jpeg;base64,{}", base64::engine::general_purpose::STANDARD.encode(&wide));
        let report = embed_images(&format!(r#"<img src="{uri}">"#)).await;
        assert_eq!((report.embedded, report.optimized), (0, 1));
        assert!(report.html.contains("data:image/jpeg;base64,"));
        let stored = image::load_from_memory(&stored_image(&report.html)).unwrap();
        assert_eq!((stored.width(), stored.height()), (600, 200));

        let small = format!("data:image/png;base64,{}", base64::engine::general_purpose::STANDARD.encode(png(5, 5)));
        let html = format!(r#"<img src="{small}" width="5" height="5">"#);
        assert_eq!(embed_images(&html).await.html, html, "nothing to do: unchanged");
        let sized = embed_images(&format!(r#"<img src="{small}">"#)).await;
        assert_eq!(sized.html, format!(r#"<img src="{small}" width="5" height="5">"#));
        // A stored image that cannot be read is neither changed nor reported.
        let junk = r#"<img src="data:image/png;base64,AAEC">"#;
        let report = embed_images(junk).await;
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
        assert_eq!((kept.content_type, kept.optimized, kept.bytes.as_slice()), ("image/gif", false, gif.as_slice()));
        // A wide one is downscaled to PNG (first frame).
        let wide = prepare(&encode_as(800, 100, ImageFormat::Gif)).unwrap();
        assert_eq!((wide.content_type, wide.width, wide.height), ("image/png", 600, 75));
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
        assert_eq!((picked.width, picked.height, picked.name.as_str()), (600, 300, "logo.png"));
        assert!(picked.src.starts_with("data:image/png;base64,"));
        assert_eq!(local_image(&fake).unwrap_err().to_string(), "Cannot use that image: not a PNG, JPEG, GIF or WebP image");
        assert!(local_image(&dir.join("missing.png")).unwrap_err().to_string().starts_with("Cannot read that image"));
        assert!(local_image(&dir).is_err());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
