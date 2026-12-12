//! Saved signatures. They are settings, not mail: `signatures.json` in the
//! app config directory holds the signatures and the default one per account.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use serde::{Deserialize, Serialize};

use crate::error::{AppError, AppResult, invalid};
use crate::logging::{Stage, log_note};
use crate::safe_http::{DestinationPolicy, PublicInternet};
use crate::sanitize::sanitize_signature_html;
use crate::signature_images::{
    Cause, ImageFailure, ImageFailureKind, ImageReplacement, embed_images,
};
use crate::store::write_atomic;

const FILE_NAME: &str = "signatures.json";
/// Longest signature name, in characters.
const MAX_NAME_CHARS: usize = 80;
/// Largest signature HTML (embedded images are base64 in it).
pub const MAX_HTML_BYTES: usize = 1536 * 1024;
/// Absolute cap on the HTML accepted over IPC; only absurd input is rejected.
const MAX_INPUT_BYTES: usize = 64 * 1024 * 1024;
/// An `<img>` tag (its embedded data included) larger than this is dropped before anything else.
const MAX_IMAGE_TAG_BYTES: usize = 4 * 1024 * 1024;

/// A named HTML signature.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
pub struct Signature {
    /// Empty when creating; the store assigns one.
    #[serde(default)]
    pub id: String,
    pub name: String,
    pub html: String,
}

/// Everything in `signatures.json`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(test, derive(ts_rs::TS))]
#[cfg_attr(test, ts(rename = "SignaturesData"))]
pub struct Signatures {
    pub signatures: Vec<Signature>,
    /// Default signature id by account id.
    #[serde(default)]
    pub defaults: BTreeMap<String, String>,
    /// Default signature id by account id for replies and forwards. Files
    /// written before this existed have none; their single default applies to
    /// replies too (see `read`).
    #[serde(default)]
    pub reply_defaults: BTreeMap<String, String>,
}

/// Which message kinds a default applies to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DefaultScope {
    New,
    Reply,
    Both,
}

impl DefaultScope {
    /// `None` (an older caller) sets both.
    pub fn parse(value: Option<&str>) -> AppResult<Self> {
        match value {
            None | Some("both") => Ok(Self::Both),
            Some("new") => Ok(Self::New),
            Some("reply") => Ok(Self::Reply),
            Some(_) => Err(AppError::rejected(
                invalid::SIGNATURE_DEFAULT_KIND,
                "Unknown signature default kind",
            )),
        }
    }
}

/// The file shape; `reply_defaults` is optional so old files can be told apart.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct RawSignatures {
    signatures: Vec<Signature>,
    #[serde(default)]
    defaults: BTreeMap<String, String>,
    #[serde(default)]
    reply_defaults: Option<BTreeMap<String, String>>,
}

/// Result of optimizing every saved signature.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(test, derive(ts_rs::TS))]
pub struct OptimizeSummary {
    /// Signatures whose HTML changed.
    pub updated: usize,
    /// Remote images downloaded and embedded.
    pub embedded: usize,
    /// Images re-encoded or downscaled.
    pub optimized: usize,
    pub failed: Vec<SignatureImageFailure>,
}

/// An image of a saved signature that could not be embedded, by signature name.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
pub struct SignatureImageFailure {
    pub signature: String,
    pub url: String,
    pub kind: ImageFailureKind,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(test, ts(optional))]
    pub detail: Option<String>,
}

pub struct SignatureStore {
    path: PathBuf,
    /// Serializes read-modify-write cycles on the file.
    lock: Mutex<()>,
    /// Where signature images may be downloaded from.
    destinations: Arc<dyn DestinationPolicy>,
}

/// Notes (kind only, no address) that images were not embedded.
fn log_failures(failures: &[ImageFailure]) {
    for _ in failures {
        log_note("-", Stage::SignatureImages, "signature image not embedded");
    }
}

impl SignatureStore {
    /// Images are downloaded from the public internet only.
    pub fn new(dir: &Path) -> Self {
        Self::with_destinations(dir, Arc::new(PublicInternet))
    }

    /// A store whose image downloads follow another outbound rule.
    pub(crate) fn with_destinations(dir: &Path, destinations: Arc<dyn DestinationPolicy>) -> Self {
        Self {
            path: dir.join(FILE_NAME),
            lock: Mutex::new(()),
            destinations,
        }
    }

    fn guard(&self) -> std::sync::MutexGuard<'_, ()> {
        crate::state::lock(&self.lock)
    }

    /// Reads the file; a missing file means nothing saved yet.
    fn read(&self) -> AppResult<Signatures> {
        let raw = match std::fs::read(&self.path) {
            Ok(raw) => raw,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Signatures::default()),
            Err(e) => return Err(AppError::Storage(format!("{FILE_NAME} is unreadable: {e}"))),
        };
        let raw: RawSignatures = serde_json::from_slice(&raw)
            .map_err(|e| AppError::Storage(format!("{FILE_NAME} is unreadable: {e}")))?;
        // An old file has one default per account: it applies to replies too.
        let reply_defaults = raw.reply_defaults.unwrap_or_else(|| raw.defaults.clone());
        Ok(Signatures {
            signatures: raw.signatures,
            defaults: raw.defaults,
            reply_defaults,
        })
    }

    fn write(&self, data: &Signatures) -> AppResult<()> {
        let json = serde_json::to_vec_pretty(data).map_err(|e| AppError::Storage(e.to_string()))?;
        write_atomic(&self.path, &json)
    }

    pub fn list(&self) -> AppResult<Signatures> {
        let _guard = self.guard();
        self.read()
    }

    /// Creates (empty id) or updates a signature; its HTML is sanitized.
    /// Images that do not fit the size limit are dropped (see [`save_report`](Self::save_report)).
    pub fn save(&self, signature: Signature) -> AppResult<Signature> {
        Ok(self.save_report(signature)?.0)
    }

    /// [`save`](Self::save) that also reports the images dropped to fit the
    /// size limit. Only text that is too large on its own is rejected.
    pub fn save_report(&self, signature: Signature) -> AppResult<(Signature, Vec<ImageFailure>)> {
        let name = valid_name(&signature.name)?;
        let (html, dropped) = prepare_html(&signature.html)?;
        Ok((self.commit(&signature.id, name, html)?, dropped))
    }

    /// Stores an already prepared signature (see [`prepare_html`]).
    fn commit(&self, id: &str, name: String, html: String) -> AppResult<Signature> {
        let _guard = self.guard();
        let mut data = self.read()?;
        let id = id.trim();
        let saved = if id.is_empty() {
            let saved = Signature {
                id: uuid::Uuid::new_v4().to_string(),
                name,
                html,
            };
            data.signatures.push(saved.clone());
            saved
        } else {
            let existing = data
                .signatures
                .iter_mut()
                .find(|s| s.id == id)
                .ok_or_else(not_found)?;
            existing.name = name;
            existing.html = html;
            existing.clone()
        };
        self.write(&data)?;
        Ok(saved)
    }

    /// Like [`save`](Self::save), but first embeds the signature's images
    /// (downloading remote ones once) so sending never needs the network.
    /// An image that cannot be embedded stays as it was and never fails the save.
    pub async fn save_with_images(&self, signature: Signature) -> AppResult<Signature> {
        Ok(self.save_with_images_report(signature, &[]).await?.0)
    }

    /// [`save_with_images`](Self::save_with_images) that also returns the images
    /// that could not be embedded or kept, and the exact `src` replacements made
    /// (only those present in the saved HTML). Remote sources in `skip` are not fetched.
    /// The user's text is always saved: if the embedded images would not fit
    /// the size limit, the version that loses fewer images is saved.
    pub async fn save_with_images_report(
        &self,
        signature: Signature,
        skip: &[String],
    ) -> AppResult<(Signature, Vec<ImageFailure>, Vec<ImageReplacement>)> {
        let name = valid_name(&signature.name)?;
        let (stripped, mut failures) = drop_oversized_images(&signature.html)?;
        let (mut html, mut dropped) = prepare_html(&stripped)?;
        let mut replacements = Vec::new();
        let report = embed_images(&stripped, skip, &self.destinations).await;
        log_failures(&report.failures);
        failures.extend(report.failures);
        if report.html != stripped {
            // Embedding may push the signature over the limit: keep whichever
            // version loses fewer images (the embedded one on a tie).
            if let Ok((embedded_html, embedded_dropped)) = prepare_html(&report.html)
                && embedded_dropped.len() <= dropped.len()
            {
                html = embedded_html;
                dropped = embedded_dropped;
                // A mapping only when EVERY occurrence of the original src was replaced and kept.
                let saved = image_sources(&html);
                replacements = report
                    .replacements
                    .into_iter()
                    .filter(|r| saved.contains(&r.replacement) && !saved.contains(&r.src))
                    .collect();
            }
        }
        failures.extend(dropped);
        let saved = self.commit(&signature.id, name, html)?;
        Ok((saved, failures, replacements))
    }

    /// Runs the image pipeline over every saved signature. A signature edited
    /// meanwhile is left alone.
    pub async fn optimize_all(&self) -> AppResult<OptimizeSummary> {
        let snapshot = {
            let _guard = self.guard();
            self.read()?.signatures
        };
        let mut summary = OptimizeSummary::default();
        let mut updates = Vec::new();
        for s in &snapshot {
            let report = embed_images(&s.html, &[], &self.destinations).await;
            log_failures(&report.failures);
            for f in report.failures {
                summary.failed.push(SignatureImageFailure {
                    signature: s.name.clone(),
                    url: f.url,
                    kind: f.kind,
                    detail: f.detail,
                });
            }
            if report.html != s.html {
                updates.push((
                    s.id.clone(),
                    s.html.clone(),
                    report.html,
                    s.name.clone(),
                    report.embedded,
                    report.optimized,
                ));
            }
        }
        if updates.is_empty() {
            return Ok(summary);
        }
        let _guard = self.guard();
        let mut data = self.read()?;
        // The counters count only what is committed.
        for (id, old, new, name, embedded, optimized) in updates {
            let Some(existing) = data
                .signatures
                .iter_mut()
                .find(|s| s.id == id && s.html == old)
            else {
                continue;
            };
            let clean = sanitize_signature_html(&new);
            if clean.len() > MAX_HTML_BYTES {
                summary.failed.push(SignatureImageFailure {
                    signature: name,
                    url: String::new(),
                    kind: ImageFailureKind::SizeLimit,
                    detail: None,
                });
                continue;
            }
            if clean == existing.html {
                continue;
            }
            existing.html = clean;
            summary.updated += 1;
            summary.embedded += embedded;
            summary.optimized += optimized;
        }
        if summary.updated > 0 {
            self.write(&data)?;
        }
        Ok(summary)
    }

    /// Deletes a signature and clears the defaults that pointed at it.
    pub fn delete(&self, id: &str) -> AppResult<()> {
        let _guard = self.guard();
        let mut data = self.read()?;
        if !data.signatures.iter().any(|s| s.id == id) {
            return Err(not_found());
        }
        data.signatures.retain(|s| s.id != id);
        data.defaults.retain(|_, default| default != id);
        data.reply_defaults.retain(|_, default| default != id);
        self.write(&data)
    }

    /// Sets or clears (`None`) the default signature of an account for both
    /// new messages and replies.
    pub fn set_default(&self, account_id: &str, signature_id: Option<&str>) -> AppResult<()> {
        self.set_default_for(account_id, signature_id, DefaultScope::Both)
    }

    /// Sets or clears (`None`) the default signature of an account for new
    /// messages, for replies and forwards, or both.
    pub fn set_default_for(
        &self,
        account_id: &str,
        signature_id: Option<&str>,
        scope: DefaultScope,
    ) -> AppResult<()> {
        let _guard = self.guard();
        let mut data = self.read()?;
        if let Some(id) = signature_id
            && !data.signatures.iter().any(|s| s.id == id)
        {
            return Err(not_found());
        }
        let apply = |map: &mut BTreeMap<String, String>| match signature_id {
            Some(id) => {
                map.insert(account_id.to_string(), id.to_string());
            }
            None => {
                map.remove(account_id);
            }
        };
        if scope != DefaultScope::Reply {
            apply(&mut data.defaults);
        }
        if scope != DefaultScope::New {
            apply(&mut data.reply_defaults);
        }
        self.write(&data)
    }

    /// Forgets the default of a removed account.
    pub fn forget_account(&self, account_id: &str) -> AppResult<()> {
        let _guard = self.guard();
        let mut data = self.read()?;
        let new = data.defaults.remove(account_id).is_some();
        let reply = data.reply_defaults.remove(account_id).is_some();
        if new || reply {
            self.write(&data)?;
        }
        Ok(())
    }
}

fn valid_name(name: &str) -> AppResult<String> {
    let name = name.trim().to_string();
    if name.is_empty() {
        return Err(AppError::rejected(
            invalid::SIGNATURE_NAME_REQUIRED,
            "Signature name is required",
        ));
    }
    if name.chars().count() > MAX_NAME_CHARS {
        return Err(AppError::rejected(
            invalid::SIGNATURE_NAME_TOO_LONG,
            "Signature name is too long",
        ));
    }
    Ok(name)
}

/// Removes every `<img>` whose `src` is larger than [`MAX_IMAGE_TAG_BYTES`] and
/// reports it; the rest, text included, is kept. The HTML is processed with the
/// HTML parser (never scanned as text), so comments and attribute values are
/// never mistaken for tags. Only input over [`MAX_INPUT_BYTES`] is rejected.
fn drop_oversized_images(raw: &str) -> AppResult<(String, Vec<ImageFailure>)> {
    if raw.len() > MAX_INPUT_BYTES {
        return Err(AppError::rejected(
            invalid::SIGNATURE_TOO_BIG,
            "Signature is too large (more than 64 MB)",
        ));
    }
    // An image whose `src` exceeds the limit cannot fit in a smaller document.
    if raw.len() <= MAX_IMAGE_TAG_BYTES {
        return Ok((raw.to_string(), Vec::new()));
    }
    let document = dom_query::Document::fragment(raw);
    let mut failures = Vec::new();
    let selection = document.select("img");
    for node in selection.nodes() {
        if node
            .attr("src")
            .is_some_and(|src| src.len() > MAX_IMAGE_TAG_BYTES)
        {
            node.remove_from_parent();
            failures.push(ImageFailure::without_url(ImageFailureKind::TagTooLarge));
        }
    }
    if failures.is_empty() {
        return Ok((raw.to_string(), failures));
    }
    Ok((document.html_root().inner_html().to_string(), failures))
}

/// The `src` values of the images in `html`.
fn image_sources(html: &str) -> std::collections::HashSet<String> {
    let document = dom_query::Document::fragment(html);
    let selection = document.select("img");
    selection
        .nodes()
        .iter()
        .filter_map(|n| n.attr("src"))
        .map(|s| s.to_string())
        .collect()
}

/// Sanitizes `raw` and makes it fit [`MAX_HTML_BYTES`]. Text that is too large
/// on its own is rejected; otherwise oversized images and images that do not
/// fit are dropped (and reported).
fn prepare_html(raw: &str) -> AppResult<(String, Vec<ImageFailure>)> {
    let (raw, mut dropped) = drop_oversized_images(raw)?;
    let (html, fit) = fit_images(sanitize_signature_html(&raw))
        .ok_or_else(|| AppError::rejected(invalid::SIGNATURE_TOO_BIG, "Signature is too large"))?;
    dropped.extend(fit);
    Ok((html, dropped))
}

/// Keeps the images of `clean` that fit [`MAX_HTML_BYTES`] next to its text, in
/// document order, and reports the dropped ones. `None` when the text alone is too large.
pub(crate) fn fit_images(clean: String) -> Option<(String, Vec<ImageFailure>)> {
    if clean.len() <= MAX_HTML_BYTES {
        return Some((clean, Vec::new()));
    }
    let document = dom_query::Document::fragment(clean.as_str());
    let selection = document.select("img");
    let nodes = selection.nodes();
    let sizes: Vec<usize> = nodes.iter().map(|n| n.html().len()).collect();
    let text = clean.len().saturating_sub(sizes.iter().sum::<usize>());
    if text > MAX_HTML_BYTES {
        return None;
    }
    let mut room = MAX_HTML_BYTES - text;
    let mut keep: Vec<bool> = sizes
        .iter()
        .map(|&size| {
            let fits = size <= room;
            if fits {
                room -= size;
            }
            fits
        })
        .collect();
    let html = loop {
        let fresh = dom_query::Document::fragment(clean.as_str());
        for (node, kept) in fresh.select("img").nodes().iter().zip(&keep) {
            if !kept {
                node.remove_from_parent();
            }
        }
        let html = fresh.html_root().inner_html().to_string();
        if html.len() <= MAX_HTML_BYTES {
            break html;
        }
        // Serialization differs slightly from the estimate: drop the last kept image.
        let i = keep.iter().rposition(|k| *k)?;
        keep[i] = false;
    };
    let failures = nodes
        .iter()
        .zip(&keep)
        .filter(|(_, kept)| !**kept)
        .map(|(node, _)| {
            let src = node
                .attr("src")
                .map(|s| s.trim().to_string())
                .unwrap_or_default();
            let url = if src.starts_with("data:") {
                String::new()
            } else {
                src
            };
            ImageFailure::new(&url, Cause::of(ImageFailureKind::SizeLimit))
        })
        .collect();
    Some((html, failures))
}

fn not_found() -> AppError {
    AppError::rejected(invalid::SIGNATURE_NOT_FOUND, "Signature not found")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::safe_http::test_destinations::Loopback;
    use crate::test_support::TempDir;

    /// A store that may download from the loopback servers of the current test.
    fn local_store(dir: &TempDir) -> SignatureStore {
        SignatureStore::with_destinations(&dir.0, Loopback::rule())
    }

    fn sig(id: &str, name: &str, html: &str) -> Signature {
        Signature {
            id: id.into(),
            name: name.into(),
            html: html.into(),
        }
    }

    fn data_img(bytes: usize) -> String {
        format!(r#"<img src="data:image/png;base64,{}">"#, "A".repeat(bytes))
    }

    #[test]
    fn existing_data_images_cannot_cost_the_user_their_text() {
        let dir = TempDir::new();
        let store = SignatureStore::new(&dir.0);
        // Three embedded images of ~600 KB each: the first two fit next to the text, the third does not.
        let html = format!(
            "<p>Ana</p>{}<p>middle</p>{}{}<p>end</p>",
            data_img(600_000),
            data_img(600_000),
            data_img(600_000)
        );
        let (saved, dropped) = store.save_report(sig("", "Big", &html)).unwrap();
        assert!(saved.html.len() <= MAX_HTML_BYTES);
        assert!(
            saved.html.contains("<p>Ana</p>")
                && saved.html.contains("<p>middle</p>")
                && saved.html.contains("<p>end</p>")
        );
        assert_eq!(
            saved.html.matches("<img").count(),
            2,
            "images are kept in document order while they fit"
        );
        assert_eq!(dropped.len(), 1, "{dropped:?}");
        assert_eq!(dropped[0].kind, ImageFailureKind::SizeLimit);
        assert_eq!(store.list().unwrap().signatures[0], saved);
        // Text that is too large on its own is still rejected, with or without images.
        let text = "x".repeat(MAX_HTML_BYTES + 1);
        assert_eq!(
            store
                .save(sig("", "T", &format!("{text}{}", data_img(10))))
                .unwrap_err()
                .to_string(),
            "Signature is too large"
        );
    }

    #[test]
    fn oversized_images_are_dropped_and_reported_but_the_text_is_kept() {
        let dir = TempDir::new();
        let store = SignatureStore::new(&dir.0);
        // A 5 MB embedded image (over the per-image cap, and over the old 16 MiB pre-check once repeated), plus a small one.
        let huge = data_img(5 * 1024 * 1024);
        let html = format!(
            "<p>Ana</p>{huge}<p>mid</p>{huge}{huge}{huge}<p>end</p>{}",
            data_img(100)
        );
        assert!(html.len() > 16 * 1024 * 1024);
        let (saved, dropped) = store.save_report(sig("", "Huge", &html)).unwrap();
        assert!(
            saved.html.contains("<p>Ana</p>")
                && saved.html.contains("<p>mid</p>")
                && saved.html.contains("<p>end</p>")
        );
        assert_eq!(
            saved.html.matches("<img").count(),
            1,
            "only the small image stays"
        );
        assert_eq!(dropped.len(), 4, "{dropped:?}");
        assert!(
            dropped
                .iter()
                .all(|d| d.kind == ImageFailureKind::TagTooLarge)
        );
        // Only absurd input is rejected, with a clear error and nothing stored.
        let before = std::fs::read(dir.0.join(FILE_NAME)).unwrap();
        let absurd = "x".repeat(MAX_INPUT_BYTES + 1);
        assert_eq!(
            store
                .save(sig("", "Absurd", &absurd))
                .unwrap_err()
                .to_string(),
            "Signature is too large (more than 64 MB)"
        );
        assert_eq!(std::fs::read(dir.0.join(FILE_NAME)).unwrap(), before);
    }

    #[test]
    fn oversized_images_are_removed_through_the_parser_not_by_scanning_text() {
        let big = "A".repeat(MAX_IMAGE_TAG_BYTES);
        // An apostrophe in a comment before the image, and tag-looking text in a comment and an attribute.
        let raw = format!(
            r#"<p>Contact Ana</p><!-- Ana's note --><img src="data:image/png;base64,{big}"><!-- <img src='x'> --><p title="<img src='z'>">kept</p><IMG alt="x>y" src="https://ok.example/l.png">"#
        );
        let (out, failures) = drop_oversized_images(&raw).unwrap();
        assert!(out.contains("<p>Contact Ana</p>"), "text before is kept");
        assert!(
            out.contains("kept</p>") && out.contains("Ana's note") && out.contains("<img src='x'>"),
            "{}",
            &out[..out.len().min(400)]
        );
        assert!(!out.contains("base64"), "the oversized image is gone");
        assert!(
            out.contains("https://ok.example/l.png"),
            "other images stay"
        );
        assert_eq!(failures.len(), 1);
        // Large documents without an oversized src come back untouched.
        let ok = format!(
            "<p>{}</p><img src=\"https://ok.example/l.png\">",
            "t".repeat(MAX_IMAGE_TAG_BYTES)
        );
        assert_eq!(drop_oversized_images(&ok).unwrap(), (ok.clone(), vec![]));
    }

    #[tokio::test]
    async fn the_drop_report_of_the_chosen_version_is_returned() {
        let dir = TempDir::new();
        let store = SignatureStore::new(&dir.0);
        // Local images only: the chosen result drops one for size and the report says so.
        let html = format!(
            "<p>Ana</p>{}{}{}",
            data_img(700_000),
            data_img(700_000),
            data_img(700_000)
        );
        let (saved, failures, replacements) = store
            .save_with_images_report(sig("", "Big", &html), &[])
            .await
            .unwrap();
        assert_eq!(saved.html.matches("<img").count(), 2);
        assert_eq!(failures.len(), 1, "{failures:?}");
        assert_eq!(failures[0].kind, ImageFailureKind::SizeLimit);
        assert!(replacements.is_empty(), "{replacements:?}");
    }

    #[tokio::test]
    async fn replacements_map_each_original_src_to_its_saved_src() {
        let (base, _) = serve_png(tiny_png()).await;
        let dir = TempDir::new();
        let store = local_store(&dir);
        let remote = "https://127.0.0.1:1/none.png";
        let html = format!(r#"<p>Ana</p><img src="{base}/logo.png"><img src="{remote}">"#);
        let (saved, _, replacements) = store
            .save_with_images_report(sig("", "R", &html), &[])
            .await
            .unwrap();
        // Only the image that was embedded is mapped; the one that failed keeps its link and is not.
        assert_eq!(replacements.len(), 1, "{replacements:?}");
        assert_eq!(replacements[0].src, format!("{base}/logo.png"));
        assert!(
            replacements[0]
                .replacement
                .starts_with("data:image/png;base64,")
                && saved.html.contains(&replacements[0].replacement)
        );
        let plain = store
            .save_with_images_report(sig("", "P", "<p>x</p>"), &[])
            .await
            .unwrap();
        assert!(plain.2.is_empty());
    }

    #[test]
    fn fitting_keeps_everything_when_it_fits() {
        let html = format!("<p>a</p>{}", data_img(100));
        assert_eq!(fit_images(html.clone()), Some((html, vec![])));
    }

    #[tokio::test]
    async fn saving_with_images_also_fits_existing_data_images() {
        let dir = TempDir::new();
        let store = SignatureStore::new(&dir.0);
        let html = format!(
            "<p>Ana</p>{}{}{}",
            data_img(700_000),
            data_img(700_000),
            data_img(700_000)
        );
        let (saved, failures, _) = store
            .save_with_images_report(sig("", "Big", &html), &[])
            .await
            .unwrap();
        assert!(saved.html.starts_with("<p>Ana</p>") && saved.html.len() <= MAX_HTML_BYTES);
        assert_eq!(saved.html.matches("<img").count(), 2);
        assert_eq!(failures.len(), 1, "{failures:?}");
    }

    fn file(dir: &TempDir) -> Vec<u8> {
        std::fs::read(dir.0.join(FILE_NAME)).unwrap()
    }

    #[test]
    fn missing_file_lists_nothing() {
        let dir = TempDir::new();
        let data = SignatureStore::new(&dir.0).list().unwrap();
        assert_eq!(data, Signatures::default());
    }

    #[test]
    fn signatures_round_trip_and_get_ids() {
        let dir = TempDir::new();
        let store = SignatureStore::new(&dir.0.join("nested"));
        let work = store.save(sig("", " Work ", "<p>Ana<br>Acme</p>")).unwrap();
        let home = store.save(sig("", "Home", "<p>Ana</p>")).unwrap();
        assert!(!work.id.is_empty() && work.id != home.id);
        assert_eq!(work.name, "Work", "names are trimmed");

        let reopened = SignatureStore::new(&dir.0.join("nested"));
        let data = reopened.list().unwrap();
        assert_eq!(data.signatures, vec![work.clone(), home]);
        assert!(data.defaults.is_empty());

        let edited = reopened
            .save(sig(&work.id, "Work 2", "<p>New</p>"))
            .unwrap();
        let data = reopened.list().unwrap();
        assert_eq!(data.signatures.len(), 2);
        assert_eq!(data.signatures[0], edited);
        // No temporary file is left behind.
        let names: Vec<_> = std::fs::read_dir(dir.0.join("nested"))
            .unwrap()
            .map(|e| e.unwrap().file_name().into_string().unwrap())
            .collect();
        assert_eq!(names, vec![FILE_NAME.to_string()]);
    }

    #[test]
    fn file_uses_camel_case_keys() {
        let dir = TempDir::new();
        let store = SignatureStore::new(&dir.0);
        let s = store.save(sig("", "Work", "<p>x</p>")).unwrap();
        store.set_default("a1", Some(&s.id)).unwrap();
        let raw = String::from_utf8(file(&dir)).unwrap();
        assert!(raw.contains("\"signatures\""), "{raw}");
        assert!(raw.contains("\"defaults\""), "{raw}");
        assert!(raw.contains("\"a1\""), "{raw}");
    }

    #[test]
    fn html_is_sanitized_on_save() {
        let dir = TempDir::new();
        let store = SignatureStore::new(&dir.0);
        let saved = store
            .save(sig(
                "",
                "Work",
                r#"<p onclick="x()">Ana</p><script>alert(1)</script><img src="https://ok.example/l.png"><img src="http://plain.example/l.png"><iframe src="https://x.example"></iframe>"#,
            ))
            .unwrap();
        assert!(saved.html.contains("Ana"));
        assert!(saved.html.contains("https://ok.example/l.png"));
        for bad in ["script", "onclick", "plain.example", "iframe", "alert"] {
            assert!(!saved.html.contains(bad), "{bad}: {}", saved.html);
        }
        assert_eq!(store.list().unwrap().signatures[0], saved);
        assert!(!String::from_utf8(file(&dir)).unwrap().contains("onclick"));
    }

    #[test]
    fn defaults_are_per_account_and_can_be_cleared() {
        let dir = TempDir::new();
        let store = SignatureStore::new(&dir.0);
        let a = store.save(sig("", "A", "<p>a</p>")).unwrap();
        let b = store.save(sig("", "B", "<p>b</p>")).unwrap();
        store.set_default("acc1", Some(&a.id)).unwrap();
        store.set_default("acc2", Some(&b.id)).unwrap();
        store.set_default("acc1", Some(&b.id)).unwrap();
        let defaults = store.list().unwrap().defaults;
        assert_eq!(defaults.get("acc1"), Some(&b.id));
        assert_eq!(defaults.get("acc2"), Some(&b.id));

        store.set_default("acc1", None).unwrap();
        let defaults = store.list().unwrap().defaults;
        assert_eq!(defaults.get("acc1"), None);
        assert_eq!(defaults.get("acc2"), Some(&b.id));
    }

    #[test]
    fn deleting_a_signature_clears_defaults_pointing_at_it() {
        let dir = TempDir::new();
        let store = SignatureStore::new(&dir.0);
        let a = store.save(sig("", "A", "<p>a</p>")).unwrap();
        let b = store.save(sig("", "B", "<p>b</p>")).unwrap();
        store.set_default("acc1", Some(&a.id)).unwrap();
        store.set_default("acc2", Some(&b.id)).unwrap();
        store.delete(&a.id).unwrap();
        let data = store.list().unwrap();
        assert_eq!(data.signatures, vec![b.clone()]);
        assert_eq!(data.defaults.len(), 1);
        assert_eq!(data.defaults.get("acc2"), Some(&b.id));
    }

    #[test]
    fn forgetting_an_account_clears_only_its_default() {
        let dir = TempDir::new();
        let store = SignatureStore::new(&dir.0);
        let a = store.save(sig("", "A", "<p>a</p>")).unwrap();
        store.set_default("acc1", Some(&a.id)).unwrap();
        store.set_default("acc2", Some(&a.id)).unwrap();
        store.forget_account("acc1").unwrap();
        let defaults = store.list().unwrap().defaults;
        assert_eq!(defaults.len(), 1);
        assert!(defaults.contains_key("acc2"));
    }

    #[test]
    fn rejected_input_leaves_the_file_unchanged() {
        let dir = TempDir::new();
        let store = SignatureStore::new(&dir.0);
        let a = store.save(sig("", "A", "<p>a</p>")).unwrap();
        store.set_default("acc1", Some(&a.id)).unwrap();
        let before = file(&dir);

        let too_big = "x".repeat(MAX_HTML_BYTES + 1);
        let cases: Vec<(AppResult<()>, &str)> = vec![
            (
                store.save(sig("", "  ", "<p>x</p>")).map(|_| ()),
                "Signature name is required",
            ),
            (
                store.save(sig("", &"n".repeat(81), "<p>x</p>")).map(|_| ()),
                "Signature name is too long",
            ),
            (
                store.save(sig("", "Big", &too_big)).map(|_| ()),
                "Signature is too large",
            ),
            (
                store.save(sig("missing", "A", "<p>x</p>")).map(|_| ()),
                "Signature not found",
            ),
            (store.delete("missing"), "Signature not found"),
            (
                store.set_default("acc1", Some("missing")),
                "Signature not found",
            ),
        ];
        for (result, message) in cases {
            assert_eq!(result.unwrap_err().to_string(), message);
            assert_eq!(file(&dir), before, "{message}");
        }
    }

    #[test]
    fn old_file_default_applies_to_new_and_replies() {
        let dir = TempDir::new();
        std::fs::write(
            dir.0.join(FILE_NAME),
            br#"{"signatures":[{"id":"s1","name":"A","html":"<p>a</p>"}],"defaults":{"acc1":"s1"}}"#,
        )
        .unwrap();
        let data = SignatureStore::new(&dir.0).list().unwrap();
        assert_eq!(data.defaults.get("acc1").map(String::as_str), Some("s1"));
        assert_eq!(
            data.reply_defaults.get("acc1").map(String::as_str),
            Some("s1")
        );
    }

    #[test]
    fn new_and_reply_defaults_are_independent() {
        let dir = TempDir::new();
        let store = SignatureStore::new(&dir.0);
        let a = store.save(sig("", "A", "<p>a</p>")).unwrap();
        let b = store.save(sig("", "B", "<p>b</p>")).unwrap();
        store.set_default("acc1", Some(&a.id)).unwrap();
        store
            .set_default_for("acc1", Some(&b.id), DefaultScope::Reply)
            .unwrap();
        let data = store.list().unwrap();
        assert_eq!(data.defaults.get("acc1"), Some(&a.id));
        assert_eq!(data.reply_defaults.get("acc1"), Some(&b.id));

        // Clearing replies keeps the new-message default (and survives a reload).
        store
            .set_default_for("acc1", None, DefaultScope::Reply)
            .unwrap();
        let data = SignatureStore::new(&dir.0).list().unwrap();
        assert_eq!(data.defaults.get("acc1"), Some(&a.id));
        assert!(data.reply_defaults.is_empty());

        store
            .set_default_for("acc1", Some(&b.id), DefaultScope::New)
            .unwrap();
        let data = store.list().unwrap();
        assert_eq!(data.defaults.get("acc1"), Some(&b.id));
        assert!(data.reply_defaults.is_empty());
    }

    #[test]
    fn delete_and_forget_clear_reply_defaults_and_bad_input_is_rejected() {
        let dir = TempDir::new();
        let store = SignatureStore::new(&dir.0);
        let a = store.save(sig("", "A", "<p>a</p>")).unwrap();
        store
            .set_default_for("acc1", Some(&a.id), DefaultScope::Reply)
            .unwrap();
        store
            .set_default_for("acc2", Some(&a.id), DefaultScope::Reply)
            .unwrap();
        store.forget_account("acc2").unwrap();
        assert_eq!(store.list().unwrap().reply_defaults.len(), 1);
        let before = file(&dir);
        assert_eq!(
            store
                .set_default_for("acc1", Some("missing"), DefaultScope::Reply)
                .unwrap_err()
                .to_string(),
            "Signature not found"
        );
        assert_eq!(file(&dir), before);
        assert!(DefaultScope::parse(Some("other")).is_err());
        assert_eq!(DefaultScope::parse(None).unwrap(), DefaultScope::Both);
        store.delete(&a.id).unwrap();
        assert!(store.list().unwrap().reply_defaults.is_empty());
    }

    #[test]
    fn corrupt_file_is_an_error_not_an_empty_list() {
        let dir = TempDir::new();
        std::fs::write(dir.0.join(FILE_NAME), b"{not json").unwrap();
        let store = SignatureStore::new(&dir.0);
        assert!(
            store
                .list()
                .unwrap_err()
                .to_string()
                .contains("signatures.json is unreadable")
        );
        // Saving must not overwrite a file that could not be read.
        assert!(store.save(sig("", "A", "<p>a</p>")).is_err());
        assert_eq!(file(&dir), b"{not json");
    }

    /// One-image HTTP server; returns its address and how many requests it served.
    async fn serve_png(png: Vec<u8>) -> (String, std::sync::Arc<std::sync::atomic::AtomicUsize>) {
        use std::sync::atomic::Ordering;
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        Loopback::allow(listener.local_addr().unwrap().port());
        let base = format!("http://{}", listener.local_addr().unwrap());
        let hits = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let counter = hits.clone();
        tokio::spawn(async move {
            loop {
                let Ok((mut socket, _)) = listener.accept().await else {
                    return;
                };
                let (png, counter) = (png.clone(), counter.clone());
                tokio::spawn(async move {
                    let mut buf = [0u8; 2048];
                    let _ = socket.read(&mut buf).await;
                    counter.fetch_add(1, Ordering::SeqCst);
                    let head = format!(
                        "HTTP/1.1 200 OK\r\nConnection: close\r\nContent-Type: image/png\r\nContent-Length: {}\r\n\r\n",
                        png.len()
                    );
                    let _ = socket.write_all(head.as_bytes()).await;
                    let _ = socket.write_all(&png).await;
                    let _ = socket.shutdown().await;
                });
            }
        });
        (base, hits)
    }

    fn tiny_png() -> Vec<u8> {
        let img = image::DynamicImage::ImageRgba8(image::RgbaImage::from_pixel(
            6,
            4,
            image::Rgba([200, 30, 30, 255]),
        ));
        let mut out = std::io::Cursor::new(Vec::new());
        img.write_to(&mut out, image::ImageFormat::Png).unwrap();
        out.into_inner()
    }

    #[tokio::test]
    async fn saving_embeds_remote_images_once_and_keeps_links() {
        use std::sync::atomic::Ordering;
        let (base, hits) = serve_png(tiny_png()).await;
        let dir = TempDir::new();
        let store = local_store(&dir);
        let html = format!(
            r#"<p>Ana</p><a href="https://acme.example/"><img src="{base}/logo.png" alt="Acme"></a>"#
        );
        let saved = store
            .save_with_images(sig("", "Work", &html))
            .await
            .unwrap();
        assert_eq!(hits.load(Ordering::SeqCst), 1);
        assert!(
            saved.html.contains("data:image/png;base64,"),
            "{}",
            saved.html
        );
        assert!(!saved.html.contains(&base), "{}", saved.html);
        assert!(
            saved.html.contains(r#"href="https://acme.example/""#)
                && saved.html.contains(r#"alt="Acme""#),
            "{}",
            saved.html
        );
        assert_eq!(store.list().unwrap().signatures[0], saved);
        assert!(!String::from_utf8(file(&dir)).unwrap().contains(&base));

        // Editing again does not download again.
        let again = store
            .save_with_images(Signature {
                name: "Work 2".into(),
                ..saved.clone()
            })
            .await
            .unwrap();
        assert_eq!(hits.load(Ordering::SeqCst), 1);
        assert_eq!(again.html, saved.html);
    }

    #[tokio::test]
    async fn images_that_do_not_fit_keep_their_link_and_the_text_is_always_saved() {
        let (base, _) = serve_png(tiny_png()).await;
        let url = format!("{base}/logo.png");
        let dir = TempDir::new();
        let store = local_store(&dir);
        // Text that leaves no room for the embedded logo (nor for its margin).
        let tag = format!(r#"<img src="{url}">"#);
        let text = "b".repeat(MAX_HTML_BYTES - 3 * tag.len() - 150);
        let html = format!("<p>{text}</p>{tag}{tag}{tag}");
        let (saved, failures, _) = store
            .save_with_images_report(sig("", "Big", &html), &[])
            .await
            .unwrap();
        assert!(saved.html.contains(&text), "the user's text is saved");
        // The test server is plain http, which the sanitizer never keeps; an https link would stay.
        assert!(!saved.html.contains("data:image/"), "nothing was embedded");
        assert_eq!(failures.len(), 1, "{failures:?}");
        assert_eq!(failures[0].kind, ImageFailureKind::SizeLimit);
        assert!(
            failures[0].url.starts_with("http://"),
            "the report keeps the scheme so the interface can say http links are removed"
        );
        // A URL known to fail is not fetched again.
        let (_, skipped, _) = store
            .save_with_images_report(sig("", "Big 2", &html), std::slice::from_ref(&url))
            .await
            .unwrap();
        assert!(skipped.is_empty());
        // http links that cannot be embedded are reported as removed.
        let (gone, reported, _) = store
            .save_with_images_report(
                sig(
                    "",
                    "Http",
                    r#"<p>t</p><img src="http://127.0.0.1:1/x.png">"#,
                ),
                &[],
            )
            .await
            .unwrap();
        assert!(!gone.html.contains("127.0.0.1"), "{}", gone.html);
        assert_eq!(reported[0].kind, ImageFailureKind::Refused);
        assert!(reported[0].url.starts_with("http://"));
    }

    #[tokio::test]
    async fn a_failing_image_never_fails_the_save_and_plain_signatures_are_unchanged() {
        let dir = TempDir::new();
        let store = SignatureStore::new(&dir.0);
        let saved = store
            .save_with_images(sig(
                "",
                "A",
                r#"<p>x</p><img src="http://127.0.0.1:1/none.png">"#,
            ))
            .await
            .unwrap();
        assert!(saved.html.contains("<p>x</p>"), "{}", saved.html);
        let plain = "<p>Ana<br>Acme</p>";
        assert_eq!(
            store
                .save_with_images(sig("", "B", plain))
                .await
                .unwrap()
                .html,
            plain
        );
        // Validation still applies.
        assert_eq!(
            store
                .save_with_images(sig("", " ", plain))
                .await
                .unwrap_err()
                .to_string(),
            "Signature name is required"
        );
        let big = "x".repeat(MAX_HTML_BYTES + 1);
        assert_eq!(
            store
                .save_with_images(sig("", "C", &big))
                .await
                .unwrap_err()
                .to_string(),
            "Signature is too large"
        );
    }

    #[tokio::test]
    async fn optimizing_embeds_saved_images_and_summarizes() {
        use std::sync::atomic::Ordering;
        let (base, hits) = serve_png(tiny_png()).await;
        let dir = TempDir::new();
        let content = serde_json::json!({
            "signatures": [
                {"id": "s1", "name": "Remote", "html": format!(r#"<img src="{base}/a.png">"#)},
                {"id": "s2", "name": "Plain", "html": "<p>plain</p>"},
                {"id": "s3", "name": "Broken", "html": "<img src=\"http://127.0.0.1:1/x.png\">"}
            ],
            "defaults": {"acc": "s2"}
        });
        std::fs::write(dir.0.join(FILE_NAME), content.to_string()).unwrap();
        let store = local_store(&dir);
        let summary = store.optimize_all().await.unwrap();
        assert_eq!(
            (summary.updated, summary.embedded, summary.optimized),
            (1, 1, 0)
        );
        assert_eq!(summary.failed.len(), 1);
        assert_eq!(
            (
                summary.failed[0].signature.as_str(),
                summary.failed[0].url.as_str()
            ),
            ("Broken", "http://127.0.0.1:1/x.png")
        );
        assert_eq!(summary.failed[0].kind, ImageFailureKind::Refused);
        assert_eq!(summary.failed[0].detail, None);
        let data = store.list().unwrap();
        assert!(data.signatures[0].html.contains("data:image/png;base64,"));
        assert_eq!(data.signatures[1].html, "<p>plain</p>");
        assert_eq!(data.defaults.get("acc").map(String::as_str), Some("s2"));

        let before = file(&dir);
        let again = store.optimize_all().await.unwrap();
        assert_eq!((again.updated, again.embedded), (0, 0));
        assert_eq!(hits.load(Ordering::SeqCst), 1);
        assert_eq!(file(&dir), before, "nothing to change: file untouched");
    }
}
