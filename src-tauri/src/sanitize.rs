//! HTML sanitizing for message bodies.
//!
//! Message HTML is untrusted. It is rendered in a sandboxed frame without
//! scripts, and this module removes active content and every remote resource
//! before it gets there, so opening a message never contacts a third party.
//! The one exception is remote images the user approved (see
//! [`sanitize_html_with`]).

use std::borrow::Cow;
use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

/// Formatting tags kept in message bodies.
const TAGS: &[&str] = &[
    "a",
    "abbr",
    "address",
    "b",
    "bdi",
    "bdo",
    "big",
    "blockquote",
    "br",
    "caption",
    "center",
    "cite",
    "code",
    "col",
    "colgroup",
    "dd",
    "del",
    "details",
    "dfn",
    "div",
    "dl",
    "dt",
    "em",
    "figcaption",
    "figure",
    "font",
    "h1",
    "h2",
    "h3",
    "h4",
    "h5",
    "h6",
    "hr",
    "i",
    "img",
    "ins",
    "kbd",
    "li",
    "mark",
    "ol",
    "p",
    "pre",
    "q",
    "s",
    "samp",
    "small",
    "span",
    "strike",
    "strong",
    "sub",
    "summary",
    "sup",
    "table",
    "tbody",
    "td",
    "tfoot",
    "th",
    "thead",
    "tr",
    "tt",
    "u",
    "ul",
    "var",
];

/// Tags removed together with everything inside them.
const CLEAN_CONTENT_TAGS: &[&str] = &[
    "script", "style", "title", "noscript", "template", "iframe", "object", "embed", "applet",
    "frameset", "frame", "noframes", "svg", "math", "form", "select", "textarea", "button",
];

/// Attributes allowed on every kept tag. `rel` is set by the sanitizer.
const GENERIC_ATTRIBUTES: &[&str] = &[
    "align",
    "bgcolor",
    "border",
    "cellpadding",
    "cellspacing",
    "class",
    "color",
    "colspan",
    "dir",
    "height",
    "id",
    "lang",
    "rowspan",
    "style",
    "title",
    "valign",
    "width",
];

/// A sanitized message body and what was found in the original.
pub struct Sanitized {
    pub html: String,
    /// The original had `http`/`https` images, whether or not they were kept.
    pub remote_images: bool,
    /// Remote image elements that matched a tracker rule in the original HTML.
    pub trackers: u32,
}

/// Bundled list of dedicated tracking-pixel hosts (lowercase, sorted, unique).
const TRACKER_HOSTS_RAW: &str = include_str!("tracker_hosts.txt");

/// Ancestor levels inspected above an `<img>` for inline `display: none` or `visibility: hidden`.
const MAX_HIDDEN_ANCESTOR_DEPTH: usize = 3;

/// Maximum pixel dimension (both width and height) treated as a tracking pixel.
const TRACKER_MAX_PX: f32 = 1.0;

fn tracker_hosts() -> impl Iterator<Item = &'static str> {
    TRACKER_HOSTS_RAW
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty() && !line.starts_with('#'))
}

fn is_http_url(trimmed: &str) -> bool {
    trimmed
        .get(..7)
        .is_some_and(|prefix| prefix.eq_ignore_ascii_case("http://"))
        || trimmed
            .get(..8)
            .is_some_and(|prefix| prefix.eq_ignore_ascii_case("https://"))
}

fn strip_ascii_suffix<'a>(s: &'a str, suffix: &str) -> Option<&'a str> {
    let head_len = s.len().checked_sub(suffix.len())?;
    let (head, tail) = s.split_at_checked(head_len)?;
    tail.eq_ignore_ascii_case(suffix).then_some(head)
}

fn strip_css_important(raw: &str) -> &str {
    let trimmed = raw.trim_matches(|c: char| c.is_ascii_whitespace());
    let Some(before_important) = strip_ascii_suffix(trimmed, "important") else {
        return trimmed;
    };
    let before_bang = before_important.trim_end_matches(|c: char| c.is_ascii_whitespace());
    match before_bang.strip_suffix('!') {
        Some(rest) => rest.trim_end_matches(|c: char| c.is_ascii_whitespace()),
        None => trimmed,
    }
}

fn inline_declarations(style: &str) -> impl Iterator<Item = (&str, &str)> {
    style.split(';').filter_map(|decl| {
        let (name, value) = decl.split_once(':')?;
        let name = name.trim_matches(|c: char| c.is_ascii_whitespace());
        let value = strip_css_important(value);
        (!name.is_empty() && !value.is_empty()).then_some((name, value))
    })
}

fn parse_px(raw: &str, allow_unitless: bool) -> Option<f32> {
    let s = raw.trim_matches(|c: char| c.is_ascii_whitespace());
    if s.is_empty() {
        return None;
    }
    let num = if let Some(prefix) = strip_ascii_suffix(s, "px") {
        prefix.trim_end_matches(|c: char| c.is_ascii_whitespace())
    } else if allow_unitless || s == "0" {
        s
    } else {
        return None;
    };
    if num.is_empty() || !num.bytes().all(|b| b.is_ascii_digit() || b == b'.') {
        return None;
    }
    let value: f32 = num.parse().ok()?;
    (value.is_finite() && value >= 0.0).then_some(value)
}

#[derive(Clone, Copy)]
enum StyleLength {
    Px(f32),
    Other,
}

fn is_tiny_dimensions(node: &dom_query::NodeRef<'_>) -> bool {
    let attr_w = node.attr("width").and_then(|v| parse_px(&v, true));
    let attr_h = node.attr("height").and_then(|v| parse_px(&v, true));

    let mut style_w: Option<StyleLength> = None;
    let mut style_h: Option<StyleLength> = None;
    if let Some(style) = node.attr("style") {
        for (name, value) in inline_declarations(&style) {
            if name.eq_ignore_ascii_case("width") {
                style_w = Some(parse_px(value, false).map_or(StyleLength::Other, StyleLength::Px));
            } else if name.eq_ignore_ascii_case("height") {
                style_h = Some(parse_px(value, false).map_or(StyleLength::Other, StyleLength::Px));
            }
        }
    }

    let width = match style_w {
        Some(StyleLength::Px(v)) => Some(v),
        Some(StyleLength::Other) => None,
        None => attr_w,
    };
    let height = match style_h {
        Some(StyleLength::Px(v)) => Some(v),
        Some(StyleLength::Other) => None,
        None => attr_h,
    };

    matches!((width, height), (Some(w), Some(h)) if w <= TRACKER_MAX_PX && h <= TRACKER_MAX_PX)
}

fn has_hidden_inline_style(node: &dom_query::NodeRef<'_>) -> bool {
    let Some(style) = node.attr("style") else {
        return false;
    };
    let mut display_none = false;
    let mut visibility_hidden = false;
    for (name, value) in inline_declarations(&style) {
        if name.eq_ignore_ascii_case("display") {
            display_none = value.eq_ignore_ascii_case("none");
        } else if name.eq_ignore_ascii_case("visibility") {
            visibility_hidden = value.eq_ignore_ascii_case("hidden");
        }
    }
    display_none || visibility_hidden
}

fn is_hidden_element(node: &dom_query::NodeRef<'_>) -> bool {
    if has_hidden_inline_style(node) {
        return true;
    }
    let mut parent = node.parent();
    for _ in 0..MAX_HIDDEN_ANCESTOR_DEPTH {
        let Some(anc) = parent else {
            break;
        };
        if has_hidden_inline_style(&anc) {
            return true;
        }
        parent = anc.parent();
    }
    false
}

fn host_matches_list<'a>(host: &str, mut list: impl Iterator<Item = &'a str>) -> bool {
    let normalized = host.trim_end_matches('.');
    if normalized.is_empty() {
        return false;
    }
    list.any(|entry| {
        if normalized.eq_ignore_ascii_case(entry) {
            return true;
        }
        let Some(prefix_len) = normalized.len().checked_sub(entry.len() + 1) else {
            return false;
        };
        if prefix_len == 0 {
            return false;
        }
        let Some(dot_and_tail) = normalized.get(prefix_len..) else {
            return false;
        };
        dot_and_tail
            .strip_prefix('.')
            .is_some_and(|tail| tail.eq_ignore_ascii_case(entry))
    })
}

fn in_clean_content_tag(node: &dom_query::NodeRef<'_>) -> bool {
    let mut current = node.parent();
    while let Some(anc) = current {
        if let Some(name) = anc.node_name()
            && CLEAN_CONTENT_TAGS
                .iter()
                .any(|&tag| name.eq_ignore_ascii_case(tag))
        {
            return true;
        }
        current = anc.parent();
    }
    false
}

fn is_tracker_image(node: &dom_query::NodeRef<'_>) -> bool {
    if in_clean_content_tag(node) {
        return false;
    }
    let Some(raw_src) = node.attr("src") else {
        return false;
    };
    let trimmed = raw_src.trim_matches(|c: char| c.is_ascii_whitespace());
    if !is_http_url(trimmed) {
        return false;
    }
    if is_tiny_dimensions(node) || is_hidden_element(node) {
        return true;
    }
    url::Url::parse(trimmed).ok().is_some_and(|parsed| {
        parsed
            .host_str()
            .is_some_and(|host| host_matches_list(host, tracker_hosts()))
    })
}

/// Which remote (non-inline) image sources survive sanitizing.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Images {
    /// Inline `data:` images only.
    Inline,
    /// Absolute `https` images too (`http` sources are upgraded to `https`): approved by the reader.
    Remote,
    /// `https` images too: chosen by the user in HTML they write.
    HttpsOnly,
}

/// Builds a cleaner. `seen_remote` is set when an http(s) image source is met.
fn cleaner(
    images: Images,
    seen_remote: Arc<AtomicBool>,
    keep_signature_marker: bool,
) -> ammonia::Builder<'static> {
    let mut tag_attributes = HashMap::new();
    tag_attributes.insert("a", HashSet::from(["href", "name"]));
    tag_attributes.insert("img", HashSet::from(["src", "alt"]));
    tag_attributes.insert("font", HashSet::from(["face", "size"]));
    tag_attributes.insert("ol", HashSet::from(["start", "type"]));
    tag_attributes.insert("td", HashSet::from(["nowrap"]));
    tag_attributes.insert("th", HashSet::from(["nowrap", "scope"]));
    if keep_signature_marker {
        tag_attributes.insert("div", HashSet::from(["data-mindy-signature"]));
    }

    let mut builder = ammonia::Builder::empty();
    builder
        .tags(TAGS.iter().copied().collect())
        .clean_content_tags(CLEAN_CONTENT_TAGS.iter().copied().collect())
        .generic_attributes(GENERIC_ATTRIBUTES.iter().copied().collect())
        .tag_attributes(tag_attributes)
        .url_schemes(HashSet::from(["http", "https", "mailto", "data"]))
        .url_relative(ammonia::UrlRelative::Deny)
        .link_rel(Some("noopener noreferrer"))
        .strip_comments(true)
        .attribute_filter(move |element, attribute, value| {
            filter_attribute(
                element,
                attribute,
                value,
                images,
                &seen_remote,
                keep_signature_marker,
            )
        });
    if images == Images::Remote {
        // Remote images must never leak the page or the reader as referrer.
        builder.set_tag_attribute_value("img", "referrerpolicy", "no-referrer");
    }
    builder
}

fn is_strict_base64(s: &str) -> bool {
    let bytes = s.as_bytes();
    if bytes.is_empty() || !bytes.len().is_multiple_of(4) {
        return false;
    }
    let pad = bytes.iter().rev().take_while(|&&b| b == b'=').count();
    if pad > 2 || pad == bytes.len() {
        return false;
    }
    bytes[..bytes.len() - pad]
        .iter()
        .all(|b| b.is_ascii_alphanumeric() || *b == b'+' || *b == b'/')
}

fn canonicalize_data_image(trimmed: &str) -> Option<String> {
    use base64::Engine;
    let rest = trimmed.get(5..)?;
    let (meta, payload) = rest.split_once(',')?;
    let meta_lower = meta.to_ascii_lowercase();
    let mime = meta_lower.strip_suffix(";base64")?;
    if !matches!(
        mime,
        "image/png" | "image/jpeg" | "image/gif" | "image/webp"
    ) {
        return None;
    }
    let compact: String = payload.chars().filter(|c| !c.is_whitespace()).collect();
    if !is_strict_base64(&compact) {
        return None;
    }
    base64::engine::general_purpose::STANDARD
        .decode(compact.as_bytes())
        .ok()?;
    Some(format!("data:{mime};base64,{compact}"))
}

fn is_valid_signature_id(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= 64
        && value
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-')
}

fn filter_attribute<'u>(
    element: &str,
    attribute: &str,
    value: &'u str,
    images: Images,
    seen_remote: &AtomicBool,
    keep_signature_marker: bool,
) -> Option<Cow<'u, str>> {
    // HTML strips only ASCII whitespace around URL attributes; a trailing
    // non-breaking space is part of the address and must survive.
    let trimmed = value.trim_matches(|c: char| c.is_ascii_whitespace());
    let lower = trimmed.to_ascii_lowercase();
    match (element, attribute) {
        ("div", "data-mindy-signature") => {
            (keep_signature_marker && is_valid_signature_id(value)).then_some(Cow::Borrowed(value))
        }
        // HTML the user writes (outgoing mail, signatures): only canonical png/jpeg/gif/webp
        // base64 images, so the size limit and the cid extraction see every one of them.
        ("img", "src") if lower.starts_with("data:") && images == Images::HttpsOnly => {
            canonicalize_data_image(trimmed).map(Cow::Owned)
        }
        // Received mail is shown as the sender wrote it (unchanged reading behaviour).
        ("img", "src") if lower.starts_with("data:") => Some(Cow::Borrowed(value)),
        // Remote images are tracking beacons: only absolute http(s) sources
        // load, and only when allowed.
        ("img", "src") if lower.starts_with("http://") || lower.starts_with("https://") => {
            seen_remote.store(true, Ordering::Relaxed);
            let is_https = lower.starts_with("https://");
            match images {
                Images::Inline => None,
                // The page's CSP loads https images only: an http source is
                // upgraded (never fetched in the clear); if the host has no
                // https the image simply does not show.
                Images::Remote if is_https => Some(Cow::Borrowed(trimmed)),
                Images::Remote => Some(Cow::Owned(format!(
                    "https://{}",
                    &trimmed["http://".len()..]
                ))),
                Images::HttpsOnly => is_https.then_some(Cow::Borrowed(trimmed)),
            }
        }
        ("img", "src") => None,
        ("a", "href") if lower.starts_with("data:") => None,
        // Serialize only recognized, resource-free declarations; never return raw CSS.
        (_, "style") => crate::css::sanitize_inline(value).map(Cow::Owned),
        _ => Some(Cow::Borrowed(value)),
    }
}

/// Sanitizes untrusted message HTML and reports whether it had remote images.
///
/// Scripts, event handlers, forms, frames, and styles that can fetch remote
/// resources are removed. Images keep inline `data:` sources, plus absolute
/// `http`/`https` sources (with `referrerpolicy="no-referrer"`) only when
/// `allow_remote_images` is set. CSS `url()`, `srcset`, and every other remote
/// resource are dropped either way. Links keep `http`, `https`, and `mailto`
/// targets so the UI can open them externally.
pub fn sanitize_html_with(html: &str, allow_remote_images: bool) -> Sanitized {
    sanitize_html_with_options(html, allow_remote_images, false)
}

/// Like [`sanitize_html_with`], but keeps valid `data-mindy-signature` markers
/// on `div` elements when reopening a saved draft in the composer.
pub fn sanitize_draft_html_with(html: &str, allow_remote_images: bool) -> Sanitized {
    sanitize_html_with_options(html, allow_remote_images, true)
}

fn sanitize_html_with_options(
    html: &str,
    allow_remote_images: bool,
    keep_signature_marker: bool,
) -> Sanitized {
    let seen = Arc::new(AtomicBool::new(false));
    let (html, trackers) = sanitize_document(
        html,
        if allow_remote_images {
            Images::Remote
        } else {
            Images::Inline
        },
        seen.clone(),
        keep_signature_marker,
    );
    Sanitized {
        html,
        remote_images: seen.load(Ordering::Relaxed),
        trackers,
    }
}

/// Sanitizes untrusted message HTML with every remote resource blocked.
pub fn sanitize_html(html: &str) -> String {
    sanitize_html_with(html, false).html
}

/// Sanitizes HTML the user writes (signatures and outgoing bodies): like
/// [`sanitize_html`], but `https` images are kept because the sender chose
/// them. Scripts, forms, frames, event handlers and remote CSS stay removed.
pub fn sanitize_signature_html(html: &str) -> String {
    sanitize_document(
        html,
        Images::HttpsOnly,
        Arc::new(AtomicBool::new(false)),
        false,
    )
    .0
}

/// Like [`sanitize_signature_html`], but keeps valid `data-mindy-signature`
/// markers on `div` elements when saving a draft.
pub fn sanitize_draft_body_html(html: &str) -> String {
    sanitize_document(
        html,
        Images::HttpsOnly,
        Arc::new(AtomicBool::new(false)),
        true,
    )
    .0
}

fn sanitize_document(
    html: &str,
    images: Images,
    seen: Arc<AtomicBool>,
    keep_signature_marker: bool,
) -> (String, u32) {
    let mut styles = Vec::new();
    let mut trackers: u32 = 0;
    let mut stripped_html: Option<String> = None;

    if images != Images::HttpsOnly {
        // Extract style text and detect tracking pixels from an HTML5 tree,
        // not by scanning the source markup. User-authored signatures and
        // outgoing bodies retain their original policy: style elements are
        // removed, safe inline formatting is kept, and tracker detection is skipped.
        let source = dom_query::Document::fragment(html);
        for node in source.select("style").nodes() {
            let css = crate::css::sanitize_stylesheet(&node.text());
            if !css.is_empty() {
                styles.push(css);
            }
        }
        for node in source.select("img").nodes() {
            if is_tracker_image(node) {
                trackers = trackers.saturating_add(1);
                seen.store(true, Ordering::Relaxed);
                if images == Images::Remote {
                    node.remove_attr("src");
                }
            }
        }
        if images == Images::Remote && trackers > 0 {
            stripped_html = Some(source.html_root().inner_html().to_string());
        }
    }
    let input = stripped_html.as_deref().unwrap_or(html);
    let clean = cleaner(images, seen, keep_signature_marker)
        .clean(input)
        .to_string();
    let document = dom_query::Document::fragment(clean);
    document.select("img:not([src])").remove();
    let body = document.html_root().inner_html().to_string();
    let out = if styles.is_empty() {
        body
    } else {
        format!("<style>{}</style>{body}", styles.join(" "))
    };
    (out, trackers)
}

/// Escapes plain text and keeps its line breaks, for text-only messages.
pub fn text_to_html(text: &str) -> String {
    let mut out = String::with_capacity(text.len() + 64);
    out.push_str("<div style=\"white-space: pre-wrap\">");
    let normalized = text.replace("\r\n", "\n");
    for (i, line) in normalized.split('\n').enumerate() {
        if i > 0 {
            out.push_str("<br>");
        }
        for c in line.chars() {
            match c {
                '&' => out.push_str("&amp;"),
                '<' => out.push_str("&lt;"),
                '>' => out.push_str("&gt;"),
                '"' => out.push_str("&quot;"),
                '\'' => out.push_str("&#39;"),
                '\r' => {}
                c => out.push(c),
            }
        }
    }
    out.push_str("</div>");
    out
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_trailing_non_breaking_space_in_a_signature_image_address_is_kept() {
        let out =
            super::sanitize_signature_html("<img src=\"https://cdn.example/logo.png\u{a0}\">");
        assert!(
            out.contains("logo.png\u{a0}")
                || out.contains("logo.png&nbsp;")
                || out.contains("logo.png%C2%A0"),
            "{out}"
        );
    }

    use super::*;

    #[test]
    fn removes_scripts_and_event_handlers() {
        let out = sanitize_html(r#"<p onclick="steal()">Hi</p><script>alert(1)</script>"#);
        assert!(out.contains("Hi"));
        assert!(!out.contains("script"));
        assert!(!out.contains("onclick"));
        assert!(!out.contains("alert"));
    }

    #[test]
    fn blocks_remote_images_and_keeps_inline_images() {
        let out = sanitize_html(
            r#"<img src="https://tracker.example/p.gif"><img src="data:image/png;base64,AAAA">"#,
        );
        assert!(!out.contains("tracker.example"));
        assert!(out.contains("data:image/png;base64,AAAA"));
    }

    #[test]
    fn drops_svg_and_malformed_data_images_and_canonicalizes_valid_ones() {
        let html = concat!(
            r#"<img src="data:image/svg+xml;base64,PHN2Zz4=">"#,
            r#"<img src="data:image/png;base64,AAAAA">"#,
            r#"<img src="data:image/png;base64,A=AA">"#,
            r#"<img src="data:image/png;base64,====">"#,
            "<img src=\"  DATA:IMAGE/PNG;BASE64,AA\nAA  \">",
        );
        // HTML the user writes (outgoing mail and signatures) is canonicalized.
        let out = sanitize_signature_html(html);
        assert!(!out.contains("svg+xml"), "{out}");
        assert!(!out.contains("AAAAA"), "{out}");
        assert!(!out.contains("A=AA"), "{out}");
        assert!(!out.contains("===="), "{out}");
        assert!(out.contains(r#"src="data:image/png;base64,AAAA""#), "{out}");
    }

    #[test]
    fn drops_data_images_with_non_zero_trailing_padding_bits() {
        let out = sanitize_signature_html(
            r#"<p>Hi</p><img src="data:image/png;base64,AB=="><img src="data:image/png;base64,AAB=">"#,
        );
        assert_eq!(out, "<p>Hi</p>");
    }

    #[test]
    fn received_mail_keeps_its_data_images_as_before() {
        // Reading behaviour is unchanged: a received data image is not rewritten.
        let out = sanitize_html(
            r#"<img src="data:image/png;base64,AAAA"><img src="data:image/gif;base64,R0lGODlhAQABAAAAACw=">"#,
        );
        assert!(out.contains(r#"src="data:image/png;base64,AAAA""#), "{out}");
        assert!(
            out.contains(r#"src="data:image/gif;base64,R0lGODlhAQABAAAAACw=""#),
            "{out}"
        );
    }

    #[test]
    fn removes_remote_css_and_frames() {
        let out = sanitize_html(
            r#"<link rel="stylesheet" href="https://x.example/a.css"><iframe src="https://x.example"></iframe><p style="background:url(https://x.example/b.png)">t</p>"#,
        );
        assert!(!out.contains("x.example"));
        assert!(out.contains('t'));
    }

    #[test]
    fn keeps_safe_links_and_drops_javascript_links() {
        let out = sanitize_html(
            r#"<a href="https://ok.example">ok</a><a href="javascript:alert(1)">bad</a><a href="mailto:a@b.c">mail</a>"#,
        );
        assert!(out.contains("https://ok.example"));
        assert!(out.contains("mailto:a@b.c"));
        assert!(!out.contains("javascript"));
    }

    #[test]
    fn adversarial_inputs_leave_no_remote_or_active_content() {
        let cases = [
            r#"<p style="background:url&#40;https://x.example/a.png)">t</p>"#,
            r#"<p style="background:-webkit-image-set('https://x.example/a.png' 1x)">t</p>"#,
            r#"<p style="background:u\72l(https://x.example/a.png)">t</p>"#,
            r#"<p style="background:src('https://x.example/a.png')">t</p>"#,
            r#"<img srcset="https://x.example/a.png 1x" src="data:image/png;base64,AAAA">"#,
            r#"<table background="https://x.example/bg.png"><tr><td>t</td></tr></table>"#,
            r#"<svg><image href="https://x.example/a.png"></image></svg>"#,
            r#"<a href="java&#x09;script:alert(1)">a</a><a href=" JaVaScRiPt:alert(1)">b</a>"#,
            r#"<base href="https://x.example/"><meta http-equiv="refresh" content="0;url=https://x.example/"><p>t</p>"#,
            r#"<video poster="https://x.example/p.png"></video><a href="//x.example/">c</a>"#,
            r#"<noscript><p title="</noscript><img src=x onerror=alert(1)>"></noscript>"#,
        ];
        for case in cases {
            let out = sanitize_html(case);
            assert!(!out.contains("x.example"), "{case} -> {out}");
            assert!(
                !out.to_ascii_lowercase().contains("javascript"),
                "{case} -> {out}"
            );
            assert!(!out.contains("onerror"), "{case} -> {out}");
        }
    }

    #[test]
    fn stylesheet_is_kept_for_mail_but_not_signatures() {
        let html =
            r#"<style>.note { color: red }</style><p class="note" style="color: red">Hello</p>"#;
        let received = sanitize_html(html);
        assert!(
            received.contains("<style>.note { color: red }</style>"),
            "{received}"
        );
        let signature = sanitize_signature_html(html);
        assert_eq!(signature, r#"<p class="note" style="color: red">Hello</p>"#);
    }

    #[test]
    fn signatures_keep_https_and_inline_images_but_nothing_active() {
        let out = sanitize_signature_html(
            r#"<p onclick="x()">Hi <b>there</b></p><script>alert(1)</script><img src="https://ok.example/logo.png" alt="logo"><img src="data:image/png;base64,AAAA"><img src="http://plain.example/a.png"><img src="javascript:alert(1)"><p style="background:url(https://x.example/a.png)">t</p><iframe src="https://x.example"></iframe>"#,
        );
        assert!(out.contains("<b>there</b>"), "{out}");
        assert!(
            out.contains(r#"src="https://ok.example/logo.png""#),
            "{out}"
        );
        assert!(out.contains("data:image/png;base64,AAAA"), "{out}");
        assert!(!out.contains("plain.example"), "{out}");
        assert!(!out.contains("script"), "{out}");
        assert!(!out.contains("onclick"), "{out}");
        assert!(!out.contains("x.example"), "{out}");
        assert!(!out.contains("iframe"), "{out}");
    }

    #[test]
    fn approved_remote_images_never_keep_a_plain_http_source() {
        let out = sanitize_html_with(
            r#"<img src="http://cdn.example/a.png"><img src="https://cdn.example/b.png">"#,
            true,
        );
        assert!(out.remote_images);
        assert!(
            out.html.contains(r#"src="https://cdn.example/a.png""#),
            "{}",
            out.html
        );
        assert!(
            out.html.contains(r#"src="https://cdn.example/b.png""#),
            "{}",
            out.html
        );
        assert!(!out.html.contains("http://"), "{}", out.html);
        let blocked = sanitize_html_with(r#"<img src="http://cdn.example/a.png">"#, false);
        assert!(
            blocked.remote_images && !blocked.html.contains("cdn.example"),
            "{}",
            blocked.html
        );
    }

    #[test]
    fn message_sanitizer_still_blocks_https_images() {
        let out = sanitize_html(r#"<img src="https://ok.example/logo.png">"#);
        assert!(!out.contains("ok.example"), "{out}");
    }

    #[test]
    fn keeps_basic_formatting() {
        let out = sanitize_html("<table><tr><td><b>bold</b></td></tr></table>");
        assert!(out.contains("<b>bold</b>"));
        assert!(out.contains("<td>"));
    }

    #[test]
    fn plain_text_is_escaped_and_keeps_lines() {
        let out = text_to_html("a < b\nnext");
        assert!(out.contains("a &lt; b"));
        assert!(out.contains("<br>"));
    }

    #[test]
    fn remote_images_are_kept_with_no_referrer_when_allowed() {
        let html = r#"<img src="https://img.example/p.png" alt="logo">"#;
        let allowed = sanitize_html_with(html, true);
        assert!(
            allowed.html.contains("https://img.example/p.png"),
            "{}",
            allowed.html
        );
        assert!(
            allowed.html.contains(r#"referrerpolicy="no-referrer""#),
            "{}",
            allowed.html
        );
        assert!(allowed.remote_images);
        let blocked = sanitize_html_with(html, false);
        assert!(!blocked.html.contains("img.example"), "{}", blocked.html);
        assert!(blocked.remote_images);
        assert_eq!(sanitize_html(html), blocked.html);
    }

    #[test]
    fn only_http_and_https_images_load_when_allowed() {
        let out = sanitize_html_with(
            r#"<img src="ftp://x.example/a.png"><img src="file:///c:/a.png"><img src="javascript:alert(1)"><img src="//x.example/a.png"><img src="data:image/png;base64,AAAA">"#,
            true,
        );
        assert!(!out.html.contains("x.example"), "{}", out.html);
        assert!(!out.html.contains("file:"), "{}", out.html);
        assert!(!out.html.contains("javascript"), "{}", out.html);
        assert!(out.html.contains("data:image/png;base64,AAAA"));
        assert!(!out.remote_images);
    }

    #[test]
    fn allowing_images_still_drops_remote_css_and_srcset() {
        let out = sanitize_html_with(
            r#"<img srcset="https://x.example/a.png 1x" src="https://img.example/p.png"><p style="background:url(https://x.example/b.png)">t</p><table background="https://x.example/bg.png"><tr><td>t</td></tr></table><link rel="stylesheet" href="https://x.example/a.css"><video poster="https://x.example/p.png"></video>"#,
            true,
        );
        assert!(!out.html.contains("x.example"), "{}", out.html);
        assert!(out.html.contains("img.example/p.png"), "{}", out.html);
    }

    #[test]
    fn detects_remote_images_in_the_original() {
        assert!(!sanitize_html_with("<p>text src=\"https://a.example\"</p>", false).remote_images);
        assert!(
            !sanitize_html_with(r#"<img src="data:image/png;base64,AAAA">"#, false).remote_images
        );
        assert!(!sanitize_html_with(r#"<a href="https://a.example">x</a>"#, false).remote_images);
        assert!(sanitize_html_with(r#"<img src=" HTTP://a.example/x.gif">"#, false).remote_images);
    }

    #[test]
    fn keeps_simple_selectors_and_width_media_queries() {
        let out = sanitize_html(
            "<style>#main { color: red } @media (min-width: 400px) { .box { width: 100% } }</style><div id=\"main\" class=\"box\">Text</div>",
        );
        assert!(out.contains("#main { color: red }"), "{out}");
        assert!(out.contains("@media (min-width: 400px)"), "{out}");
        assert!(out.contains(".box { width: 100% }"), "{out}");
        assert!(out.contains("id=\"main\""), "{out}");
    }

    #[test]
    fn removes_images_without_approved_sources_but_reports_remote_images() {
        let out = sanitize_html_with(
            r#"<img><img src="https://img.example/p.png"><img src="data:image/png;base64,AAAA">"#,
            false,
        );
        assert!(out.remote_images);
        assert_eq!(out.html.matches("<img").count(), 1, "{}", out.html);
        assert!(
            out.html.contains("data:image/png;base64,AAAA"),
            "{}",
            out.html
        );
    }

    #[test]
    fn keeps_table_layout_styles() {
        let out = sanitize_html(
            r#"<table style="width:600px;border:1px solid #ccc;border-collapse:collapse"><tr><td style="padding:8px 12px;color:#333;font:14px/1.4 Arial,sans-serif;text-align:center;background-color:#f6f8fa;white-space:nowrap">Status</td></tr></table>"#,
        );
        for needle in [
            "width: 600px",
            "padding: 8px 12px",
            "border: 1px solid #ccc",
            "color: #333",
            "font: 14px/1.4 Arial,sans-serif",
            "text-align: center",
            "background-color: #f6f8fa",
            "border-collapse: collapse",
        ] {
            assert!(out.contains(needle), "missing {needle}: {out}");
        }
    }

    #[test]
    fn keeps_style_blocks_and_drops_dangerous_declarations() {
        let out = sanitize_html(
            "<style>.btn { color: #fff; background: #0a7f7d; padding: 4px } td { position: fixed; behavior: url(x.htc); -moz-binding: url(x); width: expression(alert(1)); text-align: right }\n@media (max-width: 600px) { .btn { width: 100% } .x { position: sticky; height: 2px } }</style><p class=\"btn\">t</p>",
        );
        assert!(out.contains("<style>"), "{out}");
        assert!(out.contains(".btn"), "{out}");
        assert!(out.contains("color: #fff"), "{out}");
        assert!(out.contains("text-align: right"), "{out}");
        assert!(out.contains("@media"), "{out}");
        assert!(out.contains("width: 100%"), "{out}");
        assert!(out.contains("height: 2px"), "{out}");
        for bad in [
            "fixed",
            "sticky",
            "behavior",
            "binding",
            "expression",
            "url(",
            "x.htc",
        ] {
            assert!(!out.contains(bad), "{bad} survived: {out}");
        }
    }

    #[test]
    fn style_blocks_drop_import_font_face_and_urls() {
        let out = sanitize_html_with(
            "<style>@import url(https://x.example/a.css);@import 'https://x.example/b.css';@font-face{font-family:F;src:url(https://x.example/f.woff)}@namespace svg url(http://x.example/);.a{background:url(https://x.example/a.png);background-image:image-set('https://x.example/a.png' 1x);list-style-image:url(https://x.example/a.png);color:red}.b{background:-webkit-image-set(url(https://x.example/a.png) 1x);cursor:url(https://x.example/c.cur),auto;width:10px}</style><p class=\"a b\">t</p>",
            true,
        );
        assert!(!out.html.contains("x.example"), "{}", out.html);
        assert!(
            !out.html.contains("@import")
                && !out.html.contains("@font-face")
                && !out.html.contains("@namespace"),
            "{}",
            out.html
        );
        assert!(out.html.contains("color: red"), "{}", out.html);
        assert!(out.html.contains("width: 10px"), "{}", out.html);
    }

    #[test]
    fn css_escapes_and_comments_cannot_smuggle_urls() {
        let cases = [
            "<style>.a{background:u\\72l(https://x.example/a.png)}</style><p class=a>t</p>",
            "<style>.a{background:\\75rl(https://x.example/a.png)}</style><p class=a>t</p>",
            "<style>.a{background:u/**/rl(https://x.example/a.png)}</style><p class=a>t</p>",
            "<style>.a{background:url/**/(https://x.example/a.png)}</style><p class=a>t</p>",
            "<style>.a{background:ur/* ) */l(https://x.example/a.png)}</style><p class=a>t</p>",
            "<style>@im/**/port 'https://x.example/a.css';.a{color:red}</style><p class=a>t</p>",
            "<style>@\\69mport 'https://x.example/a.css';.a{color:red}</style><p class=a>t</p>",
            "<style>.a{background:URL(\"https://x.example/a.png\")}</style><p class=a>t</p>",
            "<style>.a{background:\\55RL(https://x.example/a.png)}</style><p class=a>t</p>",
            "<style>.a{color:red}</style><style>.a{background:url(https://x.example/a.png)}</style><p class=a>t</p>",
            "<p style=\"background:u/**/rl(https://x.example/a.png)\">t</p>",
            "<p style=\"background:u\\72l(https://x.example/a.png)\">t</p>",
            "<p title=\"<style>\" style=\"color:red\">t</p><style>.a{background:url(https://x.example/a.png)}</style>",
        ];
        for case in cases {
            for allow in [false, true] {
                let out = sanitize_html_with(case, allow).html;
                let lower = out.to_ascii_lowercase();
                assert!(!lower.contains("x.example"), "{case} -> {out}");
                assert!(!lower.contains("url("), "{case} -> {out}");
                assert!(!lower.contains("@import"), "{case} -> {out}");
                assert!(!out.contains('\\'), "{case} -> {out}");
            }
        }
    }

    #[test]
    fn style_content_cannot_close_the_style_element() {
        let out = sanitize_html(
            r#"<style>.a{font-family:"</style><img src=x onerror=alert(1)>"}</style><p>t</p>"#,
        );
        assert!(!out.contains("onerror"), "{out}");
        assert!(!out.contains("<img"), "{out}");
    }

    #[test]
    fn style_attribute_keeps_safe_declarations_only() {
        let out = sanitize_html(
            r#"<p style="color:red;position:fixed;background:url(https://x.example/a.png);margin:0 auto">t</p>"#,
        );
        assert!(out.contains("color: red"), "{out}");
        assert!(out.contains("margin: 0 auto"), "{out}");
        assert!(
            !out.contains("fixed") && !out.contains("x.example"),
            "{out}"
        );
    }

    #[test]
    fn hidden_preview_text_stays_hidden() {
        // The usual preheader of newsletters: hidden by size, overflow and opacity, no `display: none`.
        let out = sanitize_html(
            r#"<div style="max-height:0;max-width:0;overflow:hidden;opacity:0;visibility:hidden;mso-hide:all">Preview text</div><p>Body</p>"#,
        );
        for kept in [
            "max-height: 0",
            "max-width: 0",
            "overflow: hidden",
            "opacity: 0",
            "visibility: hidden",
        ] {
            assert!(out.contains(kept), "{kept} missing: {out}");
        }
        assert!(!out.contains("mso-hide"), "{out}");
    }

    #[test]
    fn overflow_opacity_and_visibility_accept_only_safe_values() {
        let out = sanitize_html(
            r#"<p style="opacity:2;overflow:url(x);visibility:inherit expression(alert(1))">a</p><p style="opacity:0.5;overflow-x:clip;overflow-y:auto">b</p>"#,
        );
        assert!(
            !out.contains("opacity: 2") && !out.contains("url(") && !out.contains("expression"),
            "{out}"
        );
        for kept in ["opacity: 0.5", "overflow-x: clip", "overflow-y: auto"] {
            assert!(out.contains(kept), "{kept} missing: {out}");
        }
    }

    #[test]
    fn opacity_overflow_and_visibility_boundaries() {
        for (style, kept) in [
            ("opacity:0", true),
            ("opacity:1", true),
            ("opacity:1.0", true),
            ("opacity:1.5", false),
            ("opacity:-0.1", false),
            ("opacity:50%", false),
            ("overflow:scroll", false),
            ("visibility:collapse", false),
        ] {
            let out = sanitize_html(&format!(r#"<p style="{style}">a</p>"#));
            let declaration = style.replace(':', ": ");
            assert_eq!(out.contains(&declaration), kept, "{style}: {out}");
        }
    }

    #[test]
    fn a_preview_hidden_by_a_style_rule_stays_hidden() {
        let out = sanitize_html(
            r#"<style>.pre { max-width: 0; max-height: 0; overflow: hidden; opacity: 0 }</style><div class="pre">Preview</div>"#,
        );
        let lower = out.to_ascii_lowercase();
        for kept in ["overflow: hidden", "opacity: 0", "max-width: 0"] {
            assert!(lower.contains(kept), "{kept} missing: {out}");
        }
    }

    #[test]
    fn mail_styles_cannot_target_the_frame_root() {
        // The frame's html element owns the scrolling; mail may style its body, never the root.
        let out = sanitize_html(
            "<style>html { overflow-x: hidden } HTML.x { overflow: hidden } body { color: red }</style><p>t</p>",
        );
        let lower = out.to_ascii_lowercase();
        assert!(!lower.contains("html"), "{out}");
        assert!(
            lower.contains("body { color: red }")
                || lower.contains("body {color: red}")
                || lower.contains("color: red"),
            "{out}"
        );
    }

    const GITHUB: &str = include_str!("../tests/fixtures/github_actions.html");
    const NEWSLETTER: &str = include_str!("../tests/fixtures/newsletter.html");

    fn flat(s: &str) -> String {
        s.split_whitespace().collect::<Vec<_>>().join(" ")
    }

    #[test]
    fn github_actions_mail_keeps_button_card_and_title_styles() {
        let out = flat(&sanitize_html(GITHUB));
        for needle in [
            "h1 { font-size: 20px; font-weight: normal; text-align: center; margin: 0 0 16px 0 }",
            ".container { max-width: 544px; margin: 0 auto; padding: 24px 16px }",
            ".card { border: 1px solid #d0d7de; border-radius: 6px; padding: 24px; background-color: #ffffff }",
            ".card td { font-size: 14px; line-height: 1.5; color: #24292f }",
            "a.btn-primary, .btn-primary { background-color: #2da44e; color: #ffffff !important; border-radius: 6px; padding: 8px 16px; display: inline-block; font-weight: 600; text-decoration: none; letter-spacing: 0.2px }",
            ".status > td { color: #cf222e }",
            "font-family: -apple-system, \"Segoe UI\", Helvetica, Arial, sans-serif",
            "@media (max-width: 480px) { .container { padding: 8px } }",
            "class=\"btn-primary\"",
            "background-color: #2da44e; border-radius: 6px; color: #ffffff; display: inline-block; padding: 8px 16px; text-decoration: none; font-weight: 600",
            "border: 1px solid rgb(208, 215, 222)",
            "View workflow run",
            "https://github.com/acme/app/actions/runs/1",
        ] {
            assert!(out.contains(needle), "missing {needle}: {out}");
        }
    }

    #[test]
    fn github_actions_mail_stays_safe_and_blocks_remote_images() {
        let out = sanitize_html_with(GITHUB, false);
        assert!(out.remote_images);
        let lower = out.html.to_ascii_lowercase();
        for bad in [
            "tracker.example",
            "evil.example",
            "githubassets",
            "beacon",
            "onclick",
            "position",
            "100vw",
            "100vh",
            "behavior",
            "url(",
            "@import",
            "@font-face",
            "hover",
            "<title",
            "<meta",
        ] {
            assert!(!lower.contains(bad), "{bad} survived: {}", out.html);
        }
        assert!(
            lower.contains(".hidden-preview { display: none; max-height: 0 }"),
            "{}",
            out.html
        );
    }

    #[test]
    fn newsletter_keeps_descendant_child_and_list_selectors() {
        let out = flat(&sanitize_html(NEWSLETTER));
        for needle in [
            "#wrapper { width: 100%; background-color: #f4f4f4 }",
            ".content table { border-collapse: collapse }",
            ".hero h2, .hero h3 { font-family: Georgia, \"Times New Roman\", serif; font-size: 28px; line-height: 1.3; font-weight: 700; color: #111111 }",
            ".cta { display: inline-block; background: #e63946; color: #ffffff; padding: 12px 24px; border: 2px solid #b02a37; border-radius: 4px; text-align: center; font: bold 16px/1.2 Arial, sans-serif }",
            ".footer, .footer a { color: #888888; font-size: 12px; text-decoration: underline }",
            ".box > p { margin: 0 0 10px; white-space: normal }",
            ".bg { background-color: #fafafa }",
            "id=\"wrapper\"",
        ] {
            assert!(out.contains(needle), "missing {needle}: {out}");
        }
    }

    #[test]
    fn newsletter_drops_unsupported_selectors_and_remote_resources() {
        let out = sanitize_html(NEWSLETTER);
        for bad in [
            "hover",
            "data-x",
            "* {",
            "td + td",
            "cdn.example",
            "news.example/open.gif",
            "url(",
        ] {
            assert!(!out.contains(bad), "{bad} survived: {out}");
        }
        assert!(out.contains("https://news.example/unsub"), "{out}");
    }

    fn rules(css: &str) -> String {
        sanitize_html(&format!("<style>{css}</style><p>t</p>"))
    }

    #[test]
    fn every_rejected_value_class_is_dropped_in_blocks_and_attributes() {
        let bad = [
            "background-image: url(https://x.example/a.png)",
            "background: url(a.png) #fff",
            "width: expression(alert(1))",
            "color: javascript:alert(1)",
            "behavior: url(x.htc)",
            "-moz-binding: url(x)",
            "position: fixed",
            "position: absolute",
            "display: grid",
            "display: -webkit-box",
            "height: 100vh",
            "width: 100vw",
            "font-family: Arial, url(x)",
            "content: \"x\"",
            "z-index: 9999",
            "cursor: pointer",
            "float: left",
            "transform: scale(2)",
            "filter: blur(2px)",
            "width: calc(100% - 4px)",
            "font-weight: expression(1)",
            "line-height: 99",
            "letter-spacing: 1vw",
            "color: var(--x)",
            "margin: 1px 2px 3px 4px 5px",
        ];
        for declaration in bad {
            let block = rules(&format!(".a {{ {declaration} }}"));
            assert!(
                !block.contains("<style>"),
                "block kept {declaration}: {block}"
            );
            let attribute = sanitize_html(&format!(
                "<p style=\"{}\">t</p>",
                declaration.replace('"', "&quot;")
            ));
            assert!(
                !attribute.contains("style="),
                "attribute kept {declaration}: {attribute}"
            );
        }
        let long = format!("font-family: {}", "a".repeat(300));
        assert!(!rules(&format!(".a {{ {long} }}")).contains("<style>"));
    }

    #[test]
    fn prefers_color_scheme_media_rules_are_kept_and_invalid_values_dropped() {
        let out = rules(
            "@media (prefers-color-scheme: dark) { .card { background-color: #111; color: #eee } } @media only screen and (prefers-color-scheme: light) { .card { color: #222 } } @media (prefers-color-scheme: custom) { .bad { color: red } }",
        );
        assert!(
            out.contains("@media (prefers-color-scheme: dark) { .card { background-color: #111; color: #eee } }"),
            "{out}"
        );
        assert!(
            out.contains("@media (prefers-color-scheme: light) { .card { color: #222 } }"),
            "{out}"
        );
        assert!(!out.contains(".bad") && !out.contains("custom"), "{out}");
    }

    #[test]
    fn at_rules_other_than_width_media_are_dropped() {
        let out = rules(
            "@import 'a.css'; @font-face { font-family: F } @keyframes k { from { color: red } } @page { margin: 0 } @media print { .a { color: red } } @media (max-width: 1px) { .b { color: blue } } @supports (display: grid) { .c { color: red } }",
        );
        assert!(out.contains(".b { color: blue }"), "{out}");
        for bad in [
            "@import",
            "@font-face",
            "@keyframes",
            "@page",
            "print",
            ".a",
            ".c",
            "@supports",
        ] {
            assert!(!out.contains(bad), "{bad}: {out}");
        }
    }

    #[test]
    fn selectors_are_simple_and_cannot_target_outside_the_message() {
        let out = rules(
            "a.b#c > d e, :root, html:hover, .x::before, [href], *, a + b, a ~ b, > p, p >, a { color: red } .ok, a[x] { color: blue } body { color: green } .q<img> { color: red }",
        );
        assert!(out.contains("a.b#c > d e, a { color: red }"), "{out}");
        assert!(out.contains(".ok { color: blue }"), "{out}");
        assert!(out.contains("body { color: green }"), "{out}");
        for bad in [":root", "hover", "::", "[", "*", "+", "~", "<img"] {
            assert!(!out.contains(bad), "{bad}: {out}");
        }
    }

    #[test]
    fn accepted_values_are_normalized_and_important_is_kept() {
        let out = flat(&sanitize_html(
            "<p style=\"COLOR: RGBA(1, 2, 3, 0.5) !IMPORTANT; Display: Inline-Block; border-radius: 4px 8px; font-weight: 600; font-style: italic; vertical-align: middle; width: 50%; min-width: 10px; max-width: 600px; height: 2em; line-height: 24px; letter-spacing: 1px; white-space: nowrap; font-family: Arial, 'Helvetica Neue'\">t</p>",
        ));
        for needle in [
            "color: rgba(1, 2, 3, 0.5) !important",
            "display: inline-block",
            "border-radius: 4px 8px",
            "font-weight: 600",
            "font-style: italic",
            "vertical-align: middle",
            "width: 50%",
            "min-width: 10px",
            "max-width: 600px",
            "height: 2em",
            "line-height: 24px",
            "letter-spacing: 1px",
            "white-space: nowrap",
            "font-family: Arial, 'Helvetica Neue'",
        ] {
            assert!(out.contains(needle), "missing {needle}: {out}");
        }
    }

    #[test]
    fn detects_one_by_one_image() {
        let cases = [
            r#"<img src="https://cdn.example/p.gif" width="1" height="1">"#,
            r#"<img src="http://cdn.example/p.gif" width="1px" height="1px">"#,
            r#"<img src="https://cdn.example/p.gif" width="0" height="0">"#,
            r#"<img src="https://cdn.example/p.gif" width="0.5px" height="0.5px">"#,
            r#"<img src="https://cdn.example/p.gif" style="width: 1px; height: 1px">"#,
            r#"<img src="https://cdn.example/p.gif" style="WIDTH: 0; HEIGHT: 0px !important">"#,
            r#"<img src="https://cdn.example/p.gif" style="width:0.5px;height:1px!IMPORTANT">"#,
            r#"<img src="https://cdn.example/p.gif" width="1" style="height: 1px">"#,
        ];
        for html in cases {
            let out = sanitize_html_with(html, false);
            assert!(out.remote_images, "{html}");
            assert_eq!(out.trackers, 1, "{html}");
        }

        // Only one dimension or an inline style overriding to a real image size is not tiny.
        let not_tiny = [
            r#"<img src="https://cdn.example/a.png" width="1">"#,
            r#"<img src="https://cdn.example/a.png" width="1" height="100">"#,
            r#"<img src="https://cdn.example/a.png" width="2" height="2">"#,
            r#"<img src="https://cdn.example/a.png" width="1" height="1" style="width: 600px; height: 200px">"#,
            r#"<img src="https://cdn.example/a.png" width="1" height="1" style="width: 100%">"#,
        ];
        for html in not_tiny {
            let out = sanitize_html_with(html, false);
            assert!(out.remote_images, "{html}");
            assert_eq!(out.trackers, 0, "{html}");
        }
    }

    #[test]
    fn detects_display_none_and_visibility_hidden() {
        let hidden = [
            r#"<img src="https://cdn.example/p.gif" style="display: none">"#,
            r#"<img src="https://cdn.example/p.gif" style="DISPLAY : NONE !important">"#,
            r#"<img src="https://cdn.example/p.gif" style="visibility: hidden !IMPORTANT">"#,
            // Ancestor depth 1, 2, and 3.
            r#"<div style="display:none"><img src="https://cdn.example/p.gif"></div>"#,
            r#"<div style="visibility: hidden"><p><img src="https://cdn.example/p.gif"></p></div>"#,
            r#"<div style="display: none !important"><span><p><img src="https://cdn.example/p.gif"></p></span></div>"#,
        ];
        for html in hidden {
            let out = sanitize_html_with(html, false);
            assert_eq!(out.trackers, 1, "{html}");
            assert!(out.remote_images, "{html}");
        }

        // Ancestor at depth 4 is outside the inspected ancestor window.
        let depth_four = r#"<div style="display: none"><div><span><p><img src="https://cdn.example/p.gif" width="40" height="40"></p></span></div></div>"#;
        assert_eq!(sanitize_html_with(depth_four, false).trackers, 0);

        // Overridden back to visible in the same style attribute is not hidden.
        let visible =
            r#"<img src="https://cdn.example/p.png" style="display: none; display: block">"#;
        assert_eq!(sanitize_html_with(visible, false).trackers, 0);
    }

    #[test]
    fn detects_listed_host_and_subdomain() {
        let list = ["tracker.example"];
        assert!(host_matches_list("tracker.example", list.iter().copied()));
        assert!(host_matches_list(
            "pixel.tracker.example",
            list.iter().copied()
        ));
        assert!(host_matches_list(
            "A.B.TRACKER.EXAMPLE.",
            list.iter().copied()
        ));
        assert!(!host_matches_list(
            "nottracker.example",
            list.iter().copied()
        ));
        assert!(!host_matches_list(".tracker.example", list.iter().copied()));
        assert!(!host_matches_list(
            "tracker.example.org",
            list.iter().copied()
        ));

        // End-to-end against bundled tracker_hosts.txt (exact host, subdomain, plain http).
        let html = concat!(
            r#"<img src="https://track.hubspot.com/open.gif" width="40" height="40">"#,
            r#"<img src="http://pixel.emltrk.com/v1/abc.png" width="40" height="40">"#,
            r#"<img src="https://notemltrk.com/photo.png" width="40" height="40">"#,
        );
        let out = sanitize_html_with(html, false);
        assert!(out.remote_images);
        assert_eq!(out.trackers, 2);
    }

    #[test]
    fn normal_newsletter_images_are_not_counted() {
        let html = concat!(
            r#"<img src="https://cdn.example/banner.jpg" width="600" height="200" alt="Banner">"#,
            r#"<img src="https://cdn.example/logo.png" style="width: 120px; height: 32px">"#,
            r#"<img src="https://cdn.example/social.png" width="24" height="24">"#,
        );
        let out = sanitize_html_with(html, false);
        assert!(out.remote_images);
        assert_eq!(out.trackers, 0);
    }

    #[test]
    fn data_images_are_never_counted() {
        let html = concat!(
            r#"<img src="data:image/gif;base64,R0lGODlhAQABAAAAACw=" width="1" height="1">"#,
            r#"<img src="data:image/png;base64,AAAA" style="display: none">"#,
            r#"<img src="cid:pixel@example.com" width="1" height="1">"#,
            r#"<img width="1" height="1">"#,
        );
        let out = sanitize_html_with(html, false);
        assert!(!out.remote_images);
        assert_eq!(out.trackers, 0);
    }

    #[test]
    fn showing_images_removes_tracker_src_but_keeps_other_images() {
        let html = concat!(
            r#"<p>Hello</p>"#,
            r#"<img src="https://cdn.example/photo.png" width="600" height="200" alt="Photo">"#,
            r#"<img src="https://cdn.example/pixel.gif" width="1" height="1">"#,
            r#"<div style="display: none"><img src="https://cdn.example/hidden.gif"></div>"#,
            r#"<img src="https://open.emltrk.com/track.png" width="20" height="20">"#,
        );
        let out = sanitize_html_with(html, true);
        assert!(out.remote_images);
        assert_eq!(out.trackers, 3);
        assert!(
            out.html.contains(r#"src="https://cdn.example/photo.png""#),
            "{}",
            out.html
        );
        assert!(
            out.html.contains(r#"referrerpolicy="no-referrer""#),
            "{}",
            out.html
        );
        for stripped in ["pixel.gif", "hidden.gif", "emltrk.com"] {
            assert!(!out.html.contains(stripped), "{stripped}: {}", out.html);
        }

        // A message whose only remote image is a tracker still reports remote_images = true.
        let tracker_only =
            r#"<p>Hi</p><img src="https://cdn.example/open.gif" width="1" height="1">"#;
        let shown = sanitize_html_with(tracker_only, true);
        assert!(shown.remote_images);
        assert_eq!(shown.trackers, 1);
        assert!(!shown.html.contains("open.gif"), "{}", shown.html);
        assert!(!shown.html.contains("<img"), "{}", shown.html);
    }

    #[test]
    fn blocked_mode_reports_count_without_loading() {
        let html = concat!(
            r#"<img src="https://cdn.example/banner.png" width="600" height="200">"#,
            r#"<img src="https://cdn.example/pixel.gif" width="1" height="1">"#,
            r#"<img src="https://track.hubspot.com/t.png" width="20" height="20">"#,
        );
        let out = sanitize_html_with(html, false);
        assert!(out.remote_images);
        assert_eq!(out.trackers, 2);
        assert!(!out.html.contains("cdn.example"), "{}", out.html);
        assert!(!out.html.contains("hubspot.com"), "{}", out.html);
        assert!(!out.html.contains("<img"), "{}", out.html);
    }

    #[test]
    fn bundled_list_is_lowercase_and_unique() {
        let entries: Vec<&str> = TRACKER_HOSTS_RAW
            .lines()
            .filter(|line| {
                let trimmed = line.trim();
                !trimmed.is_empty() && !trimmed.starts_with('#')
            })
            .collect();
        assert!(!entries.is_empty(), "tracker_hosts.txt must not be empty");
        for &entry in &entries {
            assert_eq!(entry, entry.trim(), "unexpected whitespace in {entry:?}");
            assert_eq!(
                entry,
                entry.to_ascii_lowercase(),
                "host must be lowercase: {entry:?}"
            );
            assert!(
                entry.contains('.'),
                "host must contain at least one dot: {entry:?}"
            );
            for label in entry.split('.') {
                assert!(
                    !label.is_empty() && label.len() <= 63,
                    "invalid label in {entry:?}"
                );
                assert!(
                    label.starts_with(|c: char| c.is_ascii_alphanumeric())
                        && label.ends_with(|c: char| c.is_ascii_alphanumeric()),
                    "label must start and end with alphanumeric in {entry:?}"
                );
                assert!(
                    label
                        .bytes()
                        .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-'),
                    "invalid character in {entry:?}"
                );
            }
        }
        for pair in entries.windows(2) {
            assert!(
                pair[0] < pair[1],
                "tracker_hosts.txt must be strictly sorted and unique: {:?} vs {:?}",
                pair[0],
                pair[1]
            );
        }
    }

    #[test]
    fn signatures_skip_tracker_detection() {
        let html = r#"<img src="https://ok.example/spacer.png" width="1" height="1">"#;
        let out = sanitize_signature_html(html);
        assert!(out.contains("https://ok.example/spacer.png"), "{out}");
    }

    #[test]
    fn fixture_messages_report_trackers_and_keep_real_images_when_shown() {
        let gh_blocked = sanitize_html_with(GITHUB, false);
        assert!(gh_blocked.remote_images);
        assert_eq!(gh_blocked.trackers, 1);

        let gh_shown = sanitize_html_with(GITHUB, true);
        assert!(gh_shown.remote_images);
        assert_eq!(gh_shown.trackers, 1);
        assert!(
            gh_shown.html.contains("github.githubassets.com"),
            "{}",
            gh_shown.html
        );
        assert!(!gh_shown.html.contains("beacon"), "{}", gh_shown.html);

        let nl_blocked = sanitize_html_with(NEWSLETTER, false);
        assert!(nl_blocked.remote_images);
        assert_eq!(nl_blocked.trackers, 1);
    }

    #[test]
    fn signature_marker_is_kept_only_for_drafts_with_valid_id_on_div() {
        let html =
            r#"<div data-mindy-signature="sig-123"><table><tr><td>Ana</td></tr></table></div>"#;
        let saved_draft = sanitize_draft_body_html(html);
        assert!(
            saved_draft.contains(r#"data-mindy-signature="sig-123""#),
            "{saved_draft}"
        );

        let read_draft = sanitize_draft_html_with(html, false).html;
        assert!(
            read_draft.contains(r#"data-mindy-signature="sig-123""#),
            "{read_draft}"
        );

        let sent = sanitize_signature_html(html);
        assert!(!sent.contains("data-mindy-signature"), "{sent}");

        let incoming = sanitize_html_with(html, false).html;
        assert!(!incoming.contains("data-mindy-signature"), "{incoming}");

        let invalid_chars =
            sanitize_draft_body_html(r#"<div data-mindy-signature="bad id!"><p>Ana</p></div>"#);
        assert!(
            !invalid_chars.contains("data-mindy-signature"),
            "{invalid_chars}"
        );

        let wrong_tag = sanitize_draft_body_html(r#"<p data-mindy-signature="sig-123">Ana</p>"#);
        assert!(!wrong_tag.contains("data-mindy-signature"), "{wrong_tag}");

        let too_long = format!(
            r#"<div data-mindy-signature="{}"><p>Ana</p></div>"#,
            "a".repeat(65)
        );
        let dropped_long = sanitize_draft_body_html(&too_long);
        assert!(
            !dropped_long.contains("data-mindy-signature"),
            "{dropped_long}"
        );
    }

    #[test]
    fn signature_keeps_flex_layout_and_object_fit_while_stripping_unsafe_css() {
        let html = concat!(
            r#"<table><tr><td>"#,
            r#"<div style="display: flex; gap: 8px; align-items: center; background: linear-gradient(red, blue)">"#,
            r#"<img src="https://ok.example/avatar.png" style="width: 48px; height: 48px; border-radius: 50%; object-fit: cover; background: url(https://evil.example/bg.png)">"#,
            r#"<span>Ana</span>"#,
            r#"</div>"#,
            r#"</td></tr></table>"#,
        );
        let out = sanitize_signature_html(html);
        assert!(out.contains("display: flex"), "{out}");
        assert!(out.contains("gap: 8px"), "{out}");
        assert!(out.contains("align-items: center"), "{out}");
        assert!(out.contains("object-fit: cover"), "{out}");
        assert!(out.contains("border-radius: 50%"), "{out}");
        assert!(!out.contains("linear-gradient"), "{out}");
        assert!(!out.contains("url("), "{out}");
        assert!(!out.contains("evil.example"), "{out}");
    }

    #[test]
    fn tracker_detection_still_catches_tiny_and_hidden_images_inside_flex_containers() {
        let tiny_in_flex = r#"<div style="display: flex; gap: 8px"><img src="https://cdn.example/p.gif" width="1" height="1" style="object-fit: none"></div>"#;
        let hidden_flex_parent = r#"<div style="display: none"><div style="display: flex"><img src="https://cdn.example/p.gif" width="40" height="40" style="object-fit: cover"></div></div>"#;
        for html in [tiny_in_flex, hidden_flex_parent] {
            let shown = sanitize_html_with(html, true);
            assert_eq!(shown.trackers, 1, "{html}");
            assert!(!shown.html.contains("cdn.example"), "{}", shown.html);
        }
    }
}
