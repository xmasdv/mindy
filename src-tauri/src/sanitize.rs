//! HTML sanitizing for message bodies.
//!
//! Message HTML is untrusted. It is rendered in a sandboxed frame without
//! scripts, and this module removes active content and every remote resource
//! before it gets there, so opening a message never contacts a third party.
//! The one exception is remote images the user approved (see
//! [`sanitize_html_with`]).

use std::borrow::Cow;
use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

/// Formatting tags kept in message bodies.
const TAGS: &[&str] = &[
    "a", "abbr", "address", "b", "bdi", "bdo", "big", "blockquote", "br", "caption", "center",
    "cite", "code", "col", "colgroup", "dd", "del", "details", "dfn", "div", "dl", "dt", "em",
    "figcaption", "figure", "font", "h1", "h2", "h3", "h4", "h5", "h6", "hr", "i", "img", "ins",
    "kbd", "li", "mark", "ol", "p", "pre", "q", "s", "samp", "small", "span", "strike", "strong",
    "sub", "summary", "sup", "table", "tbody", "td", "tfoot", "th", "thead", "tr", "tt", "u", "ul",
    "var",
];

/// Tags removed together with everything inside them.
const CLEAN_CONTENT_TAGS: &[&str] = &[
    "script", "style", "title", "noscript", "template", "iframe", "object", "embed", "applet",
    "frameset", "frame", "noframes", "svg", "math", "form", "select", "textarea", "button",
];

/// Attributes allowed on every kept tag. `rel` is set by the sanitizer.
const GENERIC_ATTRIBUTES: &[&str] = &[
    "align", "bgcolor", "border", "cellpadding", "cellspacing", "class", "color", "colspan",
    "dir", "height", "lang", "rowspan", "style", "title", "valign", "width",
];

/// A sanitized message body and what was found in the original.
pub struct Sanitized {
    pub html: String,
    /// The original had `http`/`https` images, whether or not they were kept.
    pub remote_images: bool,
}

/// Which remote (non-inline) image sources survive sanitizing.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Images {
    /// Inline `data:` images only.
    Inline,
    /// Absolute `http`/`https` images too: approved by the reader.
    Remote,
    /// `https` images too: chosen by the user in HTML they write.
    HttpsOnly,
}

/// Builds a cleaner. `seen_remote` is set when an http(s) image source is met.
fn cleaner(images: Images, seen_remote: Arc<AtomicBool>) -> ammonia::Builder<'static> {
    let mut tag_attributes = HashMap::new();
    tag_attributes.insert("a", HashSet::from(["href", "name"]));
    tag_attributes.insert("img", HashSet::from(["src", "alt"]));
    tag_attributes.insert("font", HashSet::from(["face", "size"]));
    tag_attributes.insert("ol", HashSet::from(["start", "type"]));
    tag_attributes.insert("td", HashSet::from(["nowrap"]));
    tag_attributes.insert("th", HashSet::from(["nowrap", "scope"]));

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
            filter_attribute(element, attribute, value, images, &seen_remote)
        });
    if images == Images::Remote {
        // Remote images must never leak the page or the reader as referrer.
        builder.set_tag_attribute_value("img", "referrerpolicy", "no-referrer");
    }
    builder
}

fn filter_attribute<'u>(
    element: &str,
    attribute: &str,
    value: &'u str,
    images: Images,
    seen_remote: &AtomicBool,
) -> Option<Cow<'u, str>> {
    let trimmed = value.trim();
    let lower = trimmed.to_ascii_lowercase();
    match (element, attribute) {
        ("img", "src") if lower.starts_with("data:") => Some(Cow::Borrowed(value)),
        // Remote images are tracking beacons: only absolute http(s) sources
        // load, and only when allowed.
        ("img", "src") if lower.starts_with("http://") || lower.starts_with("https://") => {
            seen_remote.store(true, Ordering::Relaxed);
            let allowed = match images {
                Images::Inline => false,
                Images::Remote => true,
                Images::HttpsOnly => lower.starts_with("https://"),
            };
            allowed.then(|| Cow::Borrowed(trimmed))
        }
        ("img", "src") => None,
        ("a", "href") if lower.starts_with("data:") => None,
        // CSS can fetch remote resources or run legacy expressions.
        (_, "style")
            if lower.contains("url(")
                || lower.contains("image-set(")
                || lower.contains("src(")
                || lower.contains("@import")
                || lower.contains("expression(")
                || lower.contains('\\') =>
        {
            None
        }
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
    let seen = Arc::new(AtomicBool::new(false));
    let html = cleaner(if allow_remote_images { Images::Remote } else { Images::Inline }, seen.clone()).clean(html).to_string();
    Sanitized { html, remote_images: seen.load(Ordering::Relaxed) }
}

/// Sanitizes untrusted message HTML with every remote resource blocked.
pub fn sanitize_html(html: &str) -> String {
    sanitize_html_with(html, false).html
}

/// Sanitizes HTML the user writes (signatures and outgoing bodies): like
/// [`sanitize_html`], but `https` images are kept because the sender chose
/// them. Scripts, forms, frames, event handlers and remote CSS stay removed.
pub fn sanitize_signature_html(html: &str) -> String {
    cleaner(Images::HttpsOnly, Arc::new(AtomicBool::new(false))).clean(html).to_string()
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
            assert!(!out.to_ascii_lowercase().contains("javascript"), "{case} -> {out}");
            assert!(!out.contains("onerror"), "{case} -> {out}");
        }
    }

    #[test]
    fn signatures_keep_https_and_inline_images_but_nothing_active() {
        let out = sanitize_signature_html(
            r#"<p onclick="x()">Hi <b>there</b></p><script>alert(1)</script><img src="https://ok.example/logo.png" alt="logo"><img src="data:image/png;base64,AAAA"><img src="http://plain.example/a.png"><img src="javascript:alert(1)"><p style="background:url(https://x.example/a.png)">t</p><iframe src="https://x.example"></iframe>"#,
        );
        assert!(out.contains("<b>there</b>"), "{out}");
        assert!(out.contains(r#"src="https://ok.example/logo.png""#), "{out}");
        assert!(out.contains("data:image/png;base64,AAAA"), "{out}");
        assert!(!out.contains("plain.example"), "{out}");
        assert!(!out.contains("script"), "{out}");
        assert!(!out.contains("onclick"), "{out}");
        assert!(!out.contains("x.example"), "{out}");
        assert!(!out.contains("iframe"), "{out}");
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
        assert!(allowed.html.contains("https://img.example/p.png"), "{}", allowed.html);
        assert!(allowed.html.contains(r#"referrerpolicy="no-referrer""#), "{}", allowed.html);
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
        assert!(!sanitize_html_with(r#"<img src="data:image/png;base64,AAAA">"#, false).remote_images);
        assert!(!sanitize_html_with(r#"<a href="https://a.example">x</a>"#, false).remote_images);
        assert!(sanitize_html_with(r#"<img src=" HTTP://a.example/x.gif">"#, false).remote_images);
    }
}
