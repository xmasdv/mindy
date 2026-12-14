//! Helpers for building outgoing mail: plain-text alternatives, inline images
//! and attachments.

use std::path::Path;

use crate::error::{AppError, AppResult, invalid};
use crate::model::{AttachmentFile, AttachmentRef};

/// Largest total size of attachments on one message (most servers refuse more).
pub const MAX_ATTACHMENT_BYTES: usize = 25 * 1024 * 1024;

/// An attachment ready to be put in a message.
#[derive(Debug, Clone)]
pub struct FileAttachment {
    pub name: String,
    pub content_type: String,
    pub bytes: Vec<u8>,
}

/// An image referenced from the HTML body as `cid:<cid>`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InlineImage {
    pub cid: String,
    pub content_type: String,
    pub bytes: Vec<u8>,
}

/// Derives the plain-text alternative from an HTML body.
pub fn html_to_text(html: &str) -> String {
    let mut out = TextOut::default();
    // Name of a tag whose content is dropped (script, style) until it closes.
    let mut skipping: Option<String> = None;
    let mut pre = 0usize;
    // One entry per open list: `None` for bullets, `Some(n)` for numbers.
    let mut lists: Vec<Option<u32>> = Vec::new();
    let mut links: Vec<(String, usize)> = Vec::new();

    let mut rest = html;
    while !rest.is_empty() {
        let Some(lt) = rest.find('<') else {
            if skipping.is_none() {
                out.text(&decode_entities(rest), pre > 0);
            }
            break;
        };
        if skipping.is_none() {
            out.text(&decode_entities(&rest[..lt]), pre > 0);
        }
        rest = &rest[lt..];
        if let Some(after) = rest.strip_prefix("<!--") {
            rest = after.find("-->").map_or("", |end| &after[end + 3..]);
            continue;
        }
        let looks_like_tag = rest[1..]
            .chars()
            .next()
            .is_some_and(|c| c.is_ascii_alphabetic() || c == '/');
        let Some(end) = looks_like_tag.then(|| tag_end(rest)).flatten() else {
            // A stray "<": plain text.
            if skipping.is_none() {
                out.text("<", pre > 0);
            }
            rest = &rest[1..];
            continue;
        };
        let inner = &rest[1..end];
        rest = &rest[end + 1..];
        let closing = inner.starts_with('/');
        let inner = inner.trim_start_matches('/');
        let name_len = inner
            .find(|c: char| c.is_whitespace() || c == '/')
            .unwrap_or(inner.len());
        let name = inner[..name_len].to_ascii_lowercase();
        let attrs = &inner[name_len..];

        if let Some(skipped) = &skipping {
            if closing && *skipped == name {
                skipping = None;
            }
            continue;
        }
        match (name.as_str(), closing) {
            ("script" | "style" | "head" | "title", false) => skipping = Some(name),
            ("br", _) => out.line_break(),
            ("p" | "h1" | "h2" | "h3" | "h4" | "h5" | "h6" | "figure" | "table", _) => {
                out.ensure_break(2)
            }
            ("div" | "tr" | "address" | "section" | "article" | "header" | "footer", _) => {
                out.ensure_break(1)
            }
            ("hr", _) => {
                out.ensure_break(1);
                out.raw("---");
                out.ensure_break(1);
            }
            ("td" | "th", true) => out.pending_space = true,
            ("pre", false) => {
                out.ensure_break(2);
                pre += 1;
            }
            ("pre", true) => {
                pre = pre.saturating_sub(1);
                out.ensure_break(2);
            }
            ("blockquote", false) => {
                out.ensure_break(2);
                out.depth += 1;
            }
            ("blockquote", true) => {
                out.ensure_break(1);
                out.depth = out.depth.saturating_sub(1);
                out.ensure_break(2);
            }
            ("ul" | "ol", false) => {
                out.ensure_break(if lists.is_empty() { 2 } else { 1 });
                lists.push((name == "ol").then_some(0));
            }
            ("ul" | "ol", true) => {
                lists.pop();
                out.ensure_break(if lists.is_empty() { 2 } else { 1 });
            }
            ("li", false) => {
                out.ensure_break(1);
                let indent = "  ".repeat(lists.len().saturating_sub(1));
                let marker = match lists.last_mut() {
                    Some(Some(n)) => {
                        *n += 1;
                        format!("{n}. ")
                    }
                    _ => "- ".to_string(),
                };
                out.raw(&format!("{indent}{marker}"));
            }
            ("li", true) => out.ensure_break(1),
            ("a", false) => {
                links.push((attribute(attrs, "href").unwrap_or_default(), out.buf.len()))
            }
            ("a", true) => {
                if let Some((href, start)) = links.pop() {
                    let shown = out.buf.get(start..).unwrap_or_default().trim();
                    let target = href.strip_prefix("mailto:").unwrap_or(&href);
                    let linkable = href.starts_with("http://")
                        || href.starts_with("https://")
                        || href.starts_with("mailto:");
                    if linkable && shown != href && shown != target {
                        out.raw(&format!(" ({href})"));
                    }
                }
            }
            _ => {}
        }
    }
    out.finish()
}

/// Index of the `>` that closes the tag starting at `html[0]`, ignoring `>`
/// inside quoted attribute values.
fn tag_end(html: &str) -> Option<usize> {
    let mut quote: Option<char> = None;
    for (i, c) in html.char_indices() {
        match (quote, c) {
            (None, '>') => return Some(i),
            (None, '"' | '\'') => quote = Some(c),
            (Some(q), c) if c == q => quote = None,
            _ => {}
        }
    }
    None
}

/// Value of an attribute in the raw text of a tag.
fn attribute(attrs: &str, name: &str) -> Option<String> {
    let lower = attrs.to_ascii_lowercase();
    let mut from = 0;
    while let Some(found) = lower[from..].find(name) {
        let at = from + found;
        from = at + name.len();
        let boundary = at == 0 || lower[..at].ends_with(|c: char| c.is_whitespace());
        let after = attrs[from..].trim_start();
        let Some(value) = after.strip_prefix('=').filter(|_| boundary) else {
            continue;
        };
        let value = value.trim_start();
        let raw = match value.chars().next() {
            Some(q @ ('"' | '\'')) => value[1..].split(q).next().unwrap_or_default(),
            _ => value.split(char::is_whitespace).next().unwrap_or_default(),
        };
        return Some(decode_entities(raw));
    }
    None
}

fn decode_entities(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(amp) = rest.find('&') {
        out.push_str(&rest[..amp]);
        rest = &rest[amp..];
        let decoded = rest.find(';').filter(|&semi| semi <= 10).and_then(|semi| {
            let entity = &rest[1..semi];
            let c = match entity {
                "amp" => '&',
                "lt" => '<',
                "gt" => '>',
                "quot" => '"',
                "apos" => '\'',
                "nbsp" => ' ',
                "ndash" => '\u{2013}',
                "mdash" => '\u{2014}',
                "hellip" => '\u{2026}',
                _ => {
                    let number = entity.strip_prefix('#')?;
                    let code = match number.strip_prefix(['x', 'X']) {
                        Some(hex) => u32::from_str_radix(hex, 16).ok()?,
                        None => number.parse().ok()?,
                    };
                    char::from_u32(code)?
                }
            };
            Some((c, semi))
        });
        match decoded {
            Some((c, semi)) => {
                out.push(c);
                rest = &rest[semi + 1..];
            }
            None => {
                out.push('&');
                rest = &rest[1..];
            }
        }
    }
    out.push_str(rest);
    out
}

/// Plain-text writer that tracks line starts, quote depth and spacing.
#[derive(Default)]
struct TextOut {
    buf: String,
    depth: usize,
    pending_space: bool,
}

impl TextOut {
    fn at_line_start(&self) -> bool {
        self.buf.is_empty() || self.buf.ends_with('\n')
    }

    fn push_char(&mut self, c: char) {
        if self.at_line_start() && self.depth > 0 && c != '\n' {
            self.buf.push_str(&"> ".repeat(self.depth));
        }
        self.buf.push(c);
    }

    /// Writes text; HTML whitespace collapses unless inside `<pre>`.
    fn text(&mut self, text: &str, pre: bool) {
        for c in text.chars() {
            if pre {
                self.push_char(c);
            } else if c.is_whitespace() {
                self.pending_space = true;
            } else {
                if self.pending_space && !self.at_line_start() && !self.buf.ends_with(' ') {
                    self.buf.push(' ');
                }
                self.pending_space = false;
                self.push_char(c);
            }
        }
    }

    /// Writes text as is.
    fn raw(&mut self, text: &str) {
        self.pending_space = false;
        for c in text.chars() {
            self.push_char(c);
        }
    }

    fn line_break(&mut self) {
        self.pending_space = false;
        self.push_char('\n');
    }

    /// Number of line breaks at the end, not counting empty quote lines
    /// (\`>\`) as content.
    fn trailing_breaks(&self) -> usize {
        let mut count = 0;
        let mut rest = self.buf.as_str();
        while let Some(before) = rest.strip_suffix('\n') {
            count += 1;
            let line_start = before.rfind('\n').map_or(0, |p| p + 1);
            if before[line_start..]
                .trim_matches(|c| c == '>' || c == ' ')
                .is_empty()
                && line_start > 0
            {
                rest = &before[..line_start];
            } else {
                break;
            }
        }
        count
    }

    /// Makes the text end with \`count\` line breaks (1 = new line, 2 = blank line).
    fn ensure_break(&mut self, count: usize) {
        self.pending_space = false;
        if self.buf.is_empty() {
            return;
        }
        for i in self.trailing_breaks()..count {
            if i >= 1 && self.depth > 0 {
                self.buf.push_str(&">".repeat(self.depth));
            }
            self.buf.push('\n');
        }
    }

    fn finish(self) -> String {
        let mut text = self.buf.trim_end().to_string();
        loop {
            let line_start = text.rfind('\n').map_or(0, |p| p + 1);
            if line_start > 0
                && text[line_start..]
                    .trim_matches(|c| c == '>' || c == ' ')
                    .is_empty()
            {
                text.truncate(line_start);
                text.truncate(text.trim_end().len());
            } else {
                return text;
            }
        }
    }
}

fn find_src_attr(html: &str) -> Option<usize> {
    html.as_bytes()
        .windows(5)
        .position(|w| w.eq_ignore_ascii_case(b"src=\""))
}

enum ImgTagStart {
    Out(usize),
    Before(usize),
}

/// Finds the start of an unclosed `<img ...` tag across `out` followed by `before`,
/// ignoring `<` and `>` inside quoted attribute values.
fn find_open_img_tag_start(out: &str, before: &str) -> Option<ImgTagStart> {
    let mut quote: Option<char> = None;
    let mut in_tag = false;
    let mut open_tag_start: Option<usize> = None;
    let out_len = out.len();
    for (idx, ch) in out
        .char_indices()
        .chain(before.char_indices().map(|(i, c)| (out_len + i, c)))
    {
        if let Some(q) = quote {
            if ch == q {
                quote = None;
            }
        } else if in_tag {
            if ch == '"' || ch == '\'' {
                quote = Some(ch);
            } else if ch == '>' {
                in_tag = false;
                open_tag_start = None;
            }
        } else if ch == '<' {
            in_tag = true;
            open_tag_start = Some(idx);
        }
    }
    let start = open_tag_start.filter(|_| in_tag)?;
    let prefix: String = if start < out_len {
        out[start + 1..]
            .chars()
            .chain(before.chars())
            .take(4)
            .collect()
    } else {
        before[start - out_len + 1..].chars().take(4).collect()
    };
    let is_img = prefix
        .get(..3)
        .is_some_and(|p| p.eq_ignore_ascii_case("img"))
        && prefix
            .get(3..)
            .and_then(|s| s.chars().next())
            .is_some_and(|c| c.is_ascii_whitespace());
    if !is_img {
        return None;
    }
    Some(if start < out_len {
        ImgTagStart::Out(start)
    } else {
        ImgTagStart::Before(start - out_len)
    })
}

/// Replaces `data:image/...;base64,` image sources with `cid:` references and
/// returns the images as inline parts. Many mail clients strip `data:` images.
/// Expects sanitized HTML (attributes in double quotes).
pub fn extract_inline_images(html: &str) -> (String, Vec<InlineImage>) {
    use base64::Engine;
    let mut out = String::with_capacity(html.len());
    let mut images: Vec<InlineImage> = Vec::new();
    let mut rest = html;
    while let Some(at) = find_src_attr(rest) {
        let (before, after) = rest.split_at(at);
        let value = &after[5..];
        let is_attr = before.ends_with(char::is_whitespace);
        let close_quote = value.find('"');
        let uri_opt = is_attr.then(|| close_quote.map(|q| &value[..q])).flatten();
        let is_data_uri = uri_opt.is_some_and(|u| {
            u.trim_matches(|c: char| c.is_ascii_whitespace())
                .get(..5)
                .is_some_and(|p| p.eq_ignore_ascii_case("data:"))
        });
        if !is_data_uri {
            out.push_str(before);
            out.push_str(&after[..5]);
            rest = value;
            continue;
        }
        let uri = uri_opt.unwrap_or_default();
        let parsed = (|| {
            let trimmed = uri.trim_matches(|c: char| c.is_ascii_whitespace());
            let (meta, payload) = trimmed[5..].split_once(',')?;
            let meta_lower = meta.to_ascii_lowercase();
            let mime = meta_lower.strip_suffix(";base64")?;
            let valid_mime = mime.starts_with("image/")
                && mime.len() > 6
                && mime
                    .chars()
                    .all(|c| c.is_ascii_alphanumeric() || "/+-.".contains(c));
            if !valid_mime {
                return None;
            }
            let compact: String = payload.chars().filter(|c| !c.is_whitespace()).collect();
            if compact.is_empty() {
                return None;
            }
            let bytes = base64::engine::general_purpose::STANDARD
                .decode(compact)
                .ok()?;
            Some((mime.to_string(), bytes))
        })();
        match parsed {
            Some((content_type, bytes)) => {
                out.push_str(before);
                let cid = match images
                    .iter()
                    .find(|i| i.content_type == content_type && i.bytes == bytes)
                {
                    Some(existing) => existing.cid.clone(),
                    None => {
                        let cid = format!("{}@mindy.inline", uuid::Uuid::new_v4().simple());
                        images.push(InlineImage {
                            cid: cid.clone(),
                            content_type,
                            bytes,
                        });
                        cid
                    }
                };
                out.push_str(&format!("src=\"cid:{cid}"));
                // Keep the closing quote and what follows.
                rest = &value[uri.len()..];
            }
            None => {
                let after_quote = &value[uri.len() + 1..];
                match (find_open_img_tag_start(&out, before), tag_end(after_quote)) {
                    (Some(ImgTagStart::Before(tag_start)), Some(end_gt)) => {
                        out.push_str(&before[..tag_start]);
                        rest = &after_quote[end_gt + 1..];
                    }
                    (Some(ImgTagStart::Out(out_start)), Some(end_gt)) => {
                        out.truncate(out_start);
                        rest = &after_quote[end_gt + 1..];
                    }
                    _ => {
                        out.push_str(before);
                        out.push_str(&after[..5]);
                        rest = value;
                    }
                }
            }
        }
    }
    out.push_str(rest);
    (out, images)
}

/// Fails when attachments together exceed [`MAX_ATTACHMENT_BYTES`].
pub fn enforce_size_limit(total: usize) -> AppResult<()> {
    if total > MAX_ATTACHMENT_BYTES {
        return Err(AppError::rejected(
            invalid::ATTACHMENTS_TOO_BIG,
            format!(
                "Attachments total {:.1} MB; the limit is {} MB",
                total as f64 / (1024.0 * 1024.0),
                MAX_ATTACHMENT_BYTES / (1024 * 1024)
            ),
        ));
    }
    Ok(())
}

/// The MIME type for a file name, from its extension.
pub fn content_type_for(name: &str) -> String {
    mime_guess::from_path(name)
        .first_or_octet_stream()
        .essence_str()
        .to_string()
}

/// Name and size of a file the user picked to attach.
pub fn attachment_file(path: &Path) -> AppResult<AttachmentFile> {
    let name = file_name(path);
    let unreadable = |e: &dyn std::fmt::Display| {
        AppError::rejected(
            invalid::ATTACHMENT_UNREADABLE,
            format!("Cannot read attachment {name}: {e}"),
        )
    };
    let metadata = std::fs::metadata(path).map_err(|e| unreadable(&e))?;
    if !metadata.is_file() {
        return Err(unreadable(&"it is not a file"));
    }
    Ok(AttachmentFile {
        path: path.to_string_lossy().into_owned(),
        name,
        size: metadata.len(),
    })
}

fn file_name(path: &Path) -> String {
    path.file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .filter(|n| !n.is_empty())
        .unwrap_or_else(|| "attachment".into())
}

/// Reads the picked files at send time. The size limit is checked on file
/// sizes first, so an oversized selection is refused without reading it.
pub async fn load_attachments(refs: &[AttachmentRef]) -> AppResult<Vec<FileAttachment>> {
    let mut total: u64 = 0;
    for r in refs {
        total += attachment_file(Path::new(&r.path))?.size;
    }
    enforce_size_limit(usize::try_from(total).unwrap_or(usize::MAX))?;

    let mut files = Vec::with_capacity(refs.len());
    for r in refs {
        let path = Path::new(&r.path);
        let name = file_name(path);
        let bytes = tokio::fs::read(path).await.map_err(|e| {
            AppError::rejected(
                invalid::ATTACHMENT_UNREADABLE,
                format!("Cannot read attachment {name}: {e}"),
            )
        })?;
        files.push(FileAttachment {
            content_type: content_type_for(&name),
            name,
            bytes,
        });
    }
    Ok(files)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::TempDir;

    #[test]
    fn text_alternative_keeps_paragraphs_and_line_breaks() {
        let text = html_to_text("<p>Hello <b>Ana</b></p><p>Second<br>line</p>");
        assert_eq!(text, "Hello Ana\n\nSecond\nline");
    }

    #[test]
    fn text_alternative_decodes_entities_and_collapses_whitespace() {
        let text = html_to_text("<p>a &lt; b &amp;&nbsp;c &#233; &#x41;\n   d</p>");
        assert_eq!(text, "a < b & c é A d");
    }

    #[test]
    fn text_alternative_renders_lists_and_links() {
        let text = html_to_text(
            r#"<ul><li>one</li><li>two</li></ul><ol><li>first</li><li>second</li></ol><p><a href="https://example.com/x">site</a> <a href="https://same.example">https://same.example</a></p>"#,
        );
        assert_eq!(
            text,
            "- one\n- two\n\n1. first\n2. second\n\nsite (https://example.com/x) https://same.example"
        );
    }

    #[test]
    fn text_alternative_prefixes_quotes() {
        let text = html_to_text(
            "<p>Reply</p><blockquote><p>On Monday, Bob wrote:</p><p>Hi</p></blockquote>",
        );
        assert_eq!(text, "Reply\n\n> On Monday, Bob wrote:\n>\n> Hi");
    }

    #[test]
    fn text_alternative_drops_scripts_and_styles() {
        let text = html_to_text("<style>p{color:red}</style><p>Hi</p><script>alert(1)</script>");
        assert_eq!(text, "Hi");
    }

    #[test]
    fn text_alternative_keeps_preformatted_lines() {
        assert_eq!(html_to_text("<pre>a\n  b</pre>"), "a\n  b");
    }

    #[test]
    fn data_images_become_inline_parts() {
        let html = r#"<p>Hi</p><img src="data:image/png;base64,AAEC" alt="logo"><img src="data:image/png;base64,AAEC">"#;
        let (out, images) = extract_inline_images(html);
        assert_eq!(images.len(), 1, "identical images share one part");
        let image = &images[0];
        assert_eq!(image.content_type, "image/png");
        assert_eq!(image.bytes, vec![0, 1, 2]);
        assert!(!out.contains("data:"), "{out}");
        assert_eq!(
            out.matches(&format!("src=\"cid:{}\"", image.cid)).count(),
            2,
            "{out}"
        );
        assert!(out.contains(r#"alt="logo""#));
    }

    #[test]
    fn other_sources_are_left_alone() {
        let html =
            r#"<img src="https://ok.example/a.png"><a href="data:image/png;base64,AAEC">x</a>"#;
        let (out, images) = extract_inline_images(html);
        assert!(images.is_empty());
        assert_eq!(out, html);
    }

    #[test]
    fn extract_inline_images_removes_undecodable_data_images() {
        let html = r#"<p>Hi</p><img src="data:image/png;base64,@@@@" alt="bad"><img src="data:text/plain;base64,AAEC"><p>Bye</p>"#;
        let (out, images) = extract_inline_images(html);
        assert!(images.is_empty());
        assert!(!out.contains("data:"), "{out}");
        assert_eq!(out, "<p>Hi</p><p>Bye</p>");
    }

    #[test]
    fn extract_inline_images_removes_undecodable_img_even_with_gt_in_prior_attrs() {
        let raw = r#"<p>Hi</p><img alt="a > b" data-src="x" src="data:image/png;base64,AB==" width="10"><p>Bye</p>"#;
        let sanitized = crate::sanitize::sanitize_signature_html(raw);
        assert!(!sanitized.contains("data:"), "{sanitized}");
        let (out, images) = extract_inline_images(raw);
        assert!(images.is_empty(), "{images:?}");
        assert_eq!(out, "<p>Hi</p><p>Bye</p>");
    }

    #[test]
    fn extract_inline_images_handles_case_and_whitespace_variants() {
        let raw = concat!(
            r#"<p>Hi</p>"#,
            r#"<img src="  DATA:IMAGE/PNG;BASE64,AAAA  ">"#,
            r#"<img src="data:image/jpeg;BASE64,AQIDBA==">"#,
        );
        let clean = crate::sanitize::sanitize_signature_html(raw);
        let (out, images) = extract_inline_images(&clean);
        assert_eq!(images.len(), 2, "{images:?}");
        let total_bytes: usize = images.iter().map(|i| i.bytes.len()).sum();
        assert_eq!(total_bytes, 7);
        assert!(!out.to_ascii_lowercase().contains("data:"), "{out}");
    }

    #[test]
    fn size_limit_accepts_the_limit_and_names_the_excess() {
        enforce_size_limit(MAX_ATTACHMENT_BYTES).unwrap();
        let err = enforce_size_limit(26 * 1024 * 1024 + 512 * 1024).unwrap_err();
        assert_eq!(
            err.to_string(),
            "Attachments total 26.5 MB; the limit is 25 MB"
        );
    }

    #[test]
    fn content_types_come_from_the_extension() {
        assert_eq!(content_type_for("report.pdf"), "application/pdf");
        assert_eq!(content_type_for("photo.JPG"), "image/jpeg");
        assert_eq!(
            content_type_for("data.unknownext"),
            "application/octet-stream"
        );
        assert_eq!(content_type_for("noextension"), "application/octet-stream");
    }

    #[tokio::test]
    async fn picked_files_are_read_with_name_and_type() {
        let dir = TempDir::new();
        let path = dir.0.join("notes.txt");
        std::fs::write(&path, b"hello").unwrap();
        let path = path.to_string_lossy().into_owned();

        let info = attachment_file(Path::new(&path)).unwrap();
        assert_eq!((info.name.as_str(), info.size), ("notes.txt", 5));
        assert_eq!(info.path, path);

        let files = load_attachments(&[AttachmentRef { path }]).await.unwrap();
        assert_eq!(files.len(), 1);
        assert_eq!(files[0].name, "notes.txt");
        assert_eq!(files[0].content_type, "text/plain");
        assert_eq!(files[0].bytes, b"hello");
    }

    #[tokio::test]
    async fn oversized_selection_is_refused_before_reading() {
        let dir = TempDir::new();
        let mut refs = Vec::new();
        for name in ["a.bin", "b.bin"] {
            let path = dir.0.join(name);
            // A sparse file: the size counts, nothing is written.
            std::fs::File::create(&path)
                .unwrap()
                .set_len(13 * 1024 * 1024)
                .unwrap();
            refs.push(AttachmentRef {
                path: path.to_string_lossy().into_owned(),
            });
        }
        let err = load_attachments(&refs).await.unwrap_err();
        assert_eq!(
            err.to_string(),
            "Attachments total 26.0 MB; the limit is 25 MB"
        );
    }

    #[tokio::test]
    async fn missing_file_is_a_clear_error() {
        let dir = TempDir::new();
        let path = dir.0.join("gone.txt").to_string_lossy().into_owned();
        let err = load_attachments(&[AttachmentRef { path }])
            .await
            .unwrap_err();
        assert!(
            err.to_string()
                .starts_with("Cannot read attachment gone.txt"),
            "{err}"
        );
    }

    #[test]
    fn extract_inline_images_preserves_width_and_height() {
        let html =
            r#"<p>Hi</p><img src="data:image/png;base64,AAAA" alt="pic" width="320" height="240">"#;
        let (out, images) = extract_inline_images(html);
        assert_eq!(images.len(), 1);
        let cid = &images[0].cid;
        assert_eq!(
            out,
            format!(r#"<p>Hi</p><img src="cid:{cid}" alt="pic" width="320" height="240">"#)
        );
        assert_eq!(html_to_text(&out), "Hi");
    }
}
