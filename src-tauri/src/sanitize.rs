//! HTML sanitizing for message bodies.
//!
//! Message HTML is untrusted. It is rendered in a sandboxed frame without
//! scripts, and this module removes active content and every remote resource
//! before it gets there, so opening a message never contacts a third party.

use std::borrow::Cow;
use std::collections::{HashMap, HashSet};
use std::sync::LazyLock;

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

static CLEANER: LazyLock<ammonia::Builder<'static>> = LazyLock::new(|| cleaner(false));

/// Like [`CLEANER`] but keeps `https` images, for HTML the user writes.
static AUTHOR_CLEANER: LazyLock<ammonia::Builder<'static>> = LazyLock::new(|| cleaner(true));

fn cleaner(allow_https_images: bool) -> ammonia::Builder<'static> {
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
            filter_attribute(element, attribute, value, allow_https_images)
        });
    builder
}

fn filter_attribute<'u>(
    element: &str,
    attribute: &str,
    value: &'u str,
    allow_https_images: bool,
) -> Option<Cow<'u, str>> {
    let lower = value.trim().to_ascii_lowercase();
    match (element, attribute) {
        // Remote images are tracking beacons; only inline images render
        // (and https images the sender chose, in HTML the user writes).
        ("img", "src")
            if !lower.starts_with("data:") && !(allow_https_images && lower.starts_with("https://")) =>
        {
            None
        }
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

/// Sanitizes untrusted message HTML.
///
/// Scripts, event handlers, forms, frames, and styles that can fetch remote
/// resources are removed. Images keep only inline `data:` sources. Links keep
/// `http`, `https`, and `mailto` targets so the UI can open them externally.
pub fn sanitize_html(html: &str) -> String {
    CLEANER.clean(html).to_string()
}

/// Sanitizes HTML the user writes (signatures and outgoing bodies): like
/// [`sanitize_html`], but `https` images are kept because the sender chose
/// them. Scripts, forms, frames, event handlers and remote CSS stay removed.
pub fn sanitize_signature_html(html: &str) -> String {
    AUTHOR_CLEANER.clean(html).to_string()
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
}
