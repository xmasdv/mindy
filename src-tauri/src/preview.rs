//! Message previews: a short plain-text snippet for the message list.
//!
//! The snippet is built from the first bytes of a message fetched with
//! `BODY.PEEK` (never marks as read, never stored). Everything here is pure.

/// Longest preview, in characters.
pub const MAX_PREVIEW_CHARS: usize = 200;

/// IMAP items that fetch only the MIME header fields (never a partial range,
/// so a long DKIM/ARC/Received block cannot cut off the multipart boundary)
/// and the first bytes of the body. The server answers
/// `BODY[HEADER.FIELDS (...)]`, which async-imap exposes via `Fetch::header()`.
pub const PREVIEW_ITEMS: &str = "(UID BODY.PEEK[HEADER.FIELDS (CONTENT-TYPE CONTENT-TRANSFER-ENCODING MIME-VERSION)] BODY.PEEK[TEXT]<0.4096>)";

/// Builds a preview from a partial header block and a partial body.
///
/// The two are re-joined so the MIME parser sees the content type and
/// transfer encoding; a truncated body is fine.
pub fn preview_from_parts(header: &[u8], text: &[u8]) -> String {
    let mut raw = Vec::with_capacity(header.len() + text.len() + 4);
    let trimmed_len = header
        .iter()
        .rposition(|b| !matches!(b, b'\r' | b'\n'))
        .map_or(0, |i| i + 1);
    raw.extend_from_slice(&header[..trimmed_len]);
    raw.extend_from_slice(b"\r\n\r\n");
    raw.extend_from_slice(text);
    preview_from_raw(&raw)
}

/// Builds a preview from (the start of) a raw RFC 5322 message.
pub fn preview_from_raw(raw: &[u8]) -> String {
    let Some(message) = mail_parser::MessageParser::default().parse(raw) else {
        return String::new();
    };
    // HTML-only mail: strip the HTML ourselves. mail_parser's own HTML-to-text
    // conversion glues adjacent blocks together ("WelcomeYour order").
    let has_plain = message
        .parts
        .iter()
        .any(|part| matches!(part.body, mail_parser::PartType::Text(_)));
    if !has_plain && let Some(html) = message.body_html(0) {
        return clean_preview(&html);
    }
    match message.body_text(0) {
        Some(text) => clean_preview(&text),
        None => String::new(),
    }
}

/// Largest slice of a single body part fetched for a preview, in bytes.
pub const PART_SLICE_BYTES: u32 = 8192;
/// Second, larger slice tried once when the first one held only markup
/// (a long `<style>` block ahead of the text).
pub const PART_SLICE_RETRY_BYTES: u32 = 32768;

/// A message's MIME tree reduced to what choosing a preview part needs.
/// Built from IMAP `BODYSTRUCTURE`; nothing here touches the network.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PartNode {
    Multipart {
        subtype: String,
        attachment: bool,
        children: Vec<PartNode>,
    },
    Leaf {
        ty: String,
        subtype: String,
        charset: Option<String>,
        encoding: String,
        octets: u32,
        attachment: bool,
        inline: bool,
        has_cid: bool,
    },
}

/// A body part worth fetching for a preview.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Candidate {
    /// IMAP section number, e.g. `[1, 2]` for `1.2`.
    pub section: Vec<u32>,
    pub html: bool,
    pub charset: Option<String>,
    /// Content-Transfer-Encoding, lowercase.
    pub encoding: String,
}

impl Candidate {
    /// The IMAP section string (`1.2`).
    pub fn section_string(&self) -> String {
        self.section
            .iter()
            .map(u32::to_string)
            .collect::<Vec<_>>()
            .join(".")
    }
}

/// Parts to try for a preview, best first: the first inline `text/plain`,
/// then the first inline `text/html`. Attachments, nested messages and
/// anything inside `multipart/encrypted` are never candidates, so encrypted,
/// signed-only binary (`application/pkcs7-*`) and attachment-only mail yield
/// an empty list.
pub fn candidates(root: &PartNode) -> Vec<Candidate> {
    let mut plain = None;
    let mut html = None;
    walk(root, &mut Vec::new(), &mut plain, &mut html);
    plain.into_iter().chain(html).collect()
}

fn walk(
    node: &PartNode,
    path: &mut Vec<u32>,
    plain: &mut Option<Candidate>,
    html: &mut Option<Candidate>,
) {
    match node {
        PartNode::Multipart {
            subtype,
            attachment,
            children,
        } => {
            if *attachment || subtype.eq_ignore_ascii_case("encrypted") {
                return;
            }
            for (i, child) in children.iter().enumerate() {
                path.push(i as u32 + 1);
                walk(child, path, plain, html);
                path.pop();
            }
        }
        PartNode::Leaf {
            ty,
            subtype,
            charset,
            encoding,
            octets,
            attachment,
            ..
        } => {
            if *attachment || *octets == 0 || !ty.eq_ignore_ascii_case("text") {
                return;
            }
            let is_html = subtype.eq_ignore_ascii_case("html");
            if !is_html && !subtype.eq_ignore_ascii_case("plain") {
                return;
            }
            let slot = if is_html { html } else { plain };
            if slot.is_none() {
                let section = if path.is_empty() {
                    vec![1]
                } else {
                    path.clone()
                };
                *slot = Some(Candidate {
                    section,
                    html: is_html,
                    charset: charset.clone(),
                    encoding: encoding.to_ascii_lowercase(),
                });
            }
        }
    }
}

/// True when the MIME tree contains at least one non-inline attachment.
/// Body parts (`text/plain`, `text/html` unless marked `Content-Disposition:
/// attachment`), inline images (`multipart/related`, `inline`, or `Content-ID`),
/// S/MIME & PGP signatures inside `multipart/signed`, and `multipart/encrypted`
/// payloads do not count.
pub fn has_attachments(root: &PartNode) -> bool {
    walk_attachments(root, false, false)
}

fn walk_attachments(node: &PartNode, in_related: bool, in_signed: bool) -> bool {
    match node {
        PartNode::Multipart {
            subtype,
            attachment,
            children,
        } => {
            if *attachment {
                return true;
            }
            if subtype.eq_ignore_ascii_case("encrypted") {
                return false;
            }
            let related = in_related || subtype.eq_ignore_ascii_case("related");
            let signed = in_signed || subtype.eq_ignore_ascii_case("signed");
            children
                .iter()
                .any(|child| walk_attachments(child, related, signed))
        }
        PartNode::Leaf {
            ty,
            subtype,
            attachment,
            inline,
            has_cid,
            ..
        } => {
            if *attachment {
                return true;
            }
            if ty.eq_ignore_ascii_case("text")
                && (subtype.eq_ignore_ascii_case("plain") || subtype.eq_ignore_ascii_case("html"))
            {
                return false;
            }
            if in_signed
                && ty.eq_ignore_ascii_case("application")
                && (subtype.eq_ignore_ascii_case("pgp-signature")
                    || subtype.eq_ignore_ascii_case("pkcs7-signature")
                    || subtype.eq_ignore_ascii_case("x-pkcs7-signature"))
            {
                return false;
            }
            if (in_related || *inline || *has_cid) && ty.eq_ignore_ascii_case("image") {
                return false;
            }
            true
        }
    }
}

/// Builds a preview from a (possibly truncated) slice of one body part:
/// decodes its transfer encoding and charset, strips HTML to text, cleans up.
/// `truncated` is true when the slice filled the requested size.
pub fn preview_from_slice(candidate: &Candidate, data: &[u8], truncated: bool) -> String {
    let body = match candidate.encoding.as_str() {
        "base64" => trim_base64(data),
        "quoted-printable" if truncated => trim_qp(data),
        _ => data.to_vec(),
    };
    let charset: String = candidate
        .charset
        .as_deref()
        .unwrap_or("")
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.' | ':'))
        .collect();
    let encoding = match candidate.encoding.as_str() {
        "base64" | "quoted-printable" | "7bit" | "8bit" | "binary" => candidate.encoding.as_str(),
        _ => "7bit",
    };
    let mut raw = format!(
        "Content-Type: text/{}{}\r\nContent-Transfer-Encoding: {}\r\n\r\n",
        if candidate.html { "html" } else { "plain" },
        if charset.is_empty() {
            String::new()
        } else {
            format!("; charset=\"{charset}\"")
        },
        encoding,
    )
    .into_bytes();
    raw.extend_from_slice(&body);
    let Some(message) = mail_parser::MessageParser::default().parse(&raw[..]) else {
        return String::new();
    };
    let text = message
        .parts
        .first()
        .and_then(|part| part.text_contents())
        .map(str::to_string)
        .or_else(|| message.body_html(0).map(|h| h.into_owned()))
        .or_else(|| message.body_text(0).map(|t| t.into_owned()))
        .unwrap_or_default();
    let text = if truncated {
        drop_partial_entity(&text)
    } else {
        text.as_str()
    };
    clean_preview(text)
        .trim_end_matches('\u{FFFD}')
        .trim_end()
        .to_string()
}

/// Keeps only base64 characters and drops an incomplete final quantum, so a
/// slice cut mid-way still decodes everything before the cut.
fn trim_base64(data: &[u8]) -> Vec<u8> {
    let mut clean: Vec<u8> = data
        .iter()
        .copied()
        .filter(|b| b.is_ascii_alphanumeric() || matches!(b, b'+' | b'/' | b'='))
        .collect();
    clean.truncate(clean.len() / 4 * 4);
    clean
}

/// Drops a trailing, incomplete `=XX` escape from a quoted-printable slice.
fn trim_qp(data: &[u8]) -> Vec<u8> {
    let mut end = data.len();
    if let Some(p) = data.iter().rposition(|b| *b == b'=')
        && data.len() - p < 3
    {
        end = p;
    }
    data[..end].to_vec()
}

/// Drops an entity cut off by truncation (`&am`, `&#82`).
fn drop_partial_entity(s: &str) -> &str {
    if let Some(p) = s.rfind('&') {
        let tail = &s[p + 1..];
        if tail.len() <= 10 && tail.chars().all(|c| c.is_ascii_alphanumeric() || c == '#') {
            return &s[..p];
        }
    }
    s
}

/// Turns body text into a preview: HTML stripped, whitespace collapsed,
/// at most [`MAX_PREVIEW_CHARS`] characters.
pub fn clean_preview(input: &str) -> String {
    let stripped = if input.contains('<') {
        strip_html(input)
    } else {
        input.to_string()
    };
    let stripped = strip_invisible(&decode_entities(&strip_mime_noise(&stripped)));
    if stripped.split_whitespace().any(looks_like_base64) {
        return String::new();
    }
    let mut out = String::new();
    for word in stripped.split_whitespace() {
        if !out.is_empty() {
            out.push(' ');
        }
        out.push_str(word);
        if out.chars().count() >= MAX_PREVIEW_CHARS {
            break;
        }
    }
    if out.chars().count() > MAX_PREVIEW_CHARS {
        out = out.chars().take(MAX_PREVIEW_CHARS).collect();
    }
    out
}

/// Safety net: drops MIME preamble, boundary lines and part header lines that
/// leak into a preview when a message was parsed without its multipart header.
fn strip_mime_noise(input: &str) -> String {
    input
        .lines()
        .filter(|line| {
            let t = line.trim();
            let lower = t.to_ascii_lowercase();
            let is_boundary =
                t.len() > 2 && t.starts_with("--") && !t.contains(char::is_whitespace);
            let is_preamble = lower.starts_with("this is a multi-part message in mime format")
                || lower.starts_with("this is a multipart message in mime format");
            let is_part_header = [
                "content-type:",
                "content-transfer-encoding:",
                "content-disposition:",
            ]
            .iter()
            .any(|h| lower.starts_with(h));
            !(is_boundary || is_preamble || is_part_header)
        })
        .collect::<Vec<_>>()
        .join("\n")
}

/// A long run of base64 characters with no spaces is not readable text.
fn looks_like_base64(word: &str) -> bool {
    word.len() >= 60
        && word
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'+' | b'/' | b'='))
}

/// Tag name of the tag starting at `lower` (which begins with `<`), lowercase.
fn tag_name(lower: &str) -> &str {
    let s = lower[1..].trim_start_matches('/');
    let end = s
        .find(|c: char| !c.is_ascii_alphanumeric())
        .unwrap_or(s.len());
    &s[..end]
}

/// Tags that sit inside a word or line and must not add a space.
fn is_inline_tag(name: &str) -> bool {
    matches!(
        name,
        "a" | "b"
            | "i"
            | "u"
            | "em"
            | "strong"
            | "span"
            | "font"
            | "small"
            | "big"
            | "sub"
            | "sup"
            | "abbr"
            | "code"
            | "mark"
            | "s"
    )
}

fn strip_html(input: &str) -> String {
    let lower = input.to_ascii_lowercase();
    let mut out = String::with_capacity(input.len());
    let mut i = 0;
    while i < input.len() {
        let rest = &input[i..];
        if let Some(after) = rest.strip_prefix('<') {
            let next = after.chars().next();
            if matches!(next, Some(c) if c.is_ascii_alphabetic() || c == '/' || c == '!' || c == '?')
            {
                let name = tag_name(&lower[i..]);
                let closing = lower[i..].starts_with("</");
                // Drop whole style/script/head elements, content included
                // (a text preheader inside the body is kept).
                if !closing && matches!(name, "style" | "script" | "head") {
                    let close = format!("</{name}");
                    i = lower[i..].find(&close).map_or(input.len(), |p| i + p);
                }
                if lower[i..].starts_with("<!--") {
                    i = lower[i..].find("-->").map_or(input.len(), |p| i + p + 3);
                } else {
                    i = input[i..].find('>').map_or(input.len(), |p| i + p + 1);
                }
                if !is_inline_tag(name) {
                    out.push(' ');
                }
                continue;
            }
        }
        let c = rest.chars().next().unwrap_or(' ');
        out.push(c);
        i += c.len_utf8();
    }
    out
}

/// Invisible filler characters newsletters use to pad preheaders.
fn is_invisible(c: char) -> bool {
    matches!(
        c,
        '\u{034F}' | '\u{200B}'..='\u{200D}' | '\u{2007}' | '\u{00AD}' | '\u{FEFF}' | '\u{2060}'
    )
}

fn strip_invisible(s: &str) -> String {
    s.chars().filter(|c| !is_invisible(*c)).collect()
}

fn named_entity(name: &str) -> Option<char> {
    Some(match name {
        "nbsp" => '\u{00A0}',
        "lt" => '<',
        "gt" => '>',
        "quot" => '"',
        "apos" => '\'',
        "amp" => '&',
        "zwnj" => '\u{200C}',
        "zwj" => '\u{200D}',
        "shy" => '\u{00AD}',
        "ensp" => '\u{2002}',
        "emsp" => '\u{2003}',
        "thinsp" => '\u{2009}',
        "hellip" => '\u{2026}',
        "ndash" => '\u{2013}',
        "mdash" => '\u{2014}',
        "lsquo" => '\u{2018}',
        "rsquo" => '\u{2019}',
        "ldquo" => '\u{201C}',
        "rdquo" => '\u{201D}',
        "copy" => '\u{00A9}',
        "reg" => '\u{00AE}',
        "middot" => '\u{00B7}',
        "bull" => '\u{2022}',
        _ => return None,
    })
}

/// Decodes named (common) and numeric HTML entities in a single pass.
fn decode_entities(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(pos) = rest.find('&') {
        out.push_str(&rest[..pos]);
        let after = &rest[pos + 1..];
        let decoded = after
            .as_bytes()
            .iter()
            .take(11)
            .position(|&b| b == b';')
            .filter(|&end| end > 0)
            .and_then(|end| {
                let body = &after[..end];
                let ch = if let Some(num) = body.strip_prefix('#') {
                    let code = match num.strip_prefix(['x', 'X']) {
                        Some(hex) => u32::from_str_radix(hex, 16).ok(),
                        None => num.parse::<u32>().ok(),
                    };
                    code.and_then(char::from_u32)
                } else {
                    named_entity(body)
                };
                ch.map(|c| (c, end))
            });
        match decoded {
            Some((c, end)) => {
                out.push(c);
                rest = &after[end + 1..];
            }
            None => {
                out.push('&');
                rest = after;
            }
        }
    }
    out.push_str(rest);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decodes_numeric_and_named_entities_and_drops_filler() {
        let raw = "Hola &#847; &zwnj; &#8199; &shy; &#x200B; mundo &amp; &#169; &lt;3";
        assert_eq!(clean_preview(raw), "Hola mundo & \u{a9} <3");
    }

    #[test]
    fn decodes_entities_without_markup_and_keeps_unknown() {
        assert_eq!(
            clean_preview("Tom &amp; Jerry &unknown; AT&T"),
            "Tom & Jerry &unknown; AT&T"
        );
        assert_eq!(clean_preview("&amp;lt;"), "&lt;");
    }

    #[test]
    fn strips_raw_invisible_characters() {
        assert_eq!(
            clean_preview("A\u{34F}\u{200B}\u{2007}\u{AD}\u{FEFF}\u{2060}B  C"),
            "AB C"
        );
    }

    #[test]
    fn collapses_whitespace() {
        assert_eq!(
            clean_preview("  Hola\r\n\r\n  mundo\t\tqué   tal \n"),
            "Hola mundo qué tal"
        );
    }

    #[test]
    fn strips_html_tags_style_and_entities() {
        let html = "<html><head><title>x</title></head><body><style>p{color:red}</style><p>Hello&nbsp;<b>Ada</b> &amp; Bob</p><!-- hidden --><script>alert(1)</script></body></html>";
        assert_eq!(clean_preview(html), "Hello Ada & Bob");
    }

    #[test]
    fn keeps_plain_less_than() {
        assert_eq!(clean_preview("if a < b then c"), "if a < b then c");
    }

    #[test]
    fn truncates_to_200_chars_on_char_boundaries() {
        let long = "á".repeat(500);
        let p = clean_preview(&long);
        assert_eq!(p.chars().count(), MAX_PREVIEW_CHARS);
        let words = "palabra ".repeat(100);
        assert!(clean_preview(&words).chars().count() <= MAX_PREVIEW_CHARS);
    }

    #[test]
    fn empty_input_is_empty() {
        assert_eq!(clean_preview(""), "");
        assert_eq!(preview_from_raw(b""), "");
    }

    #[test]
    fn plain_text_message() {
        let raw = b"Subject: x\r\nContent-Type: text/plain; charset=utf-8\r\n\r\nHi Ada,\r\n\r\nSee you   soon.\r\n";
        assert_eq!(preview_from_raw(raw), "Hi Ada, See you soon.");
    }

    #[test]
    fn quoted_printable_body_is_decoded() {
        let header = b"Content-Type: text/plain; charset=utf-8\r\nContent-Transfer-Encoding: quoted-printable\r\n\r\n";
        assert_eq!(
            preview_from_parts(header, b"Caf=C3=A9 con le=\r\nche"),
            "Café con leche"
        );
    }

    #[test]
    fn truncated_multipart_prefers_text_part() {
        let header = b"Content-Type: multipart/alternative; boundary=\"b1\"\r\n";
        let text = b"--b1\r\nContent-Type: text/plain; charset=utf-8\r\n\r\nHello plain\r\n--b1\r\nContent-Type: text/html\r\n\r\n<p>Hello <b>html</b></p>\r\n--b1";
        assert_eq!(preview_from_parts(header, text), "Hello plain");
    }

    #[test]
    fn html_only_message_is_stripped() {
        let header = b"Content-Type: text/html; charset=utf-8\r\n\r\n";
        let p = preview_from_parts(
            header,
            b"<div>\r\n<style>.a{}</style>\r\n<h1>Welcome</h1>\r\n<p>Your   order</p>\r\n</div>",
        );
        assert_eq!(p, "Welcome Your order");
    }

    #[test]
    fn base64_body_is_decoded() {
        let header = b"Content-Type: text/plain\r\nContent-Transfer-Encoding: base64\r\n\r\n";
        assert_eq!(
            preview_from_parts(header, b"SGVsbG8gd29ybGQ="),
            "Hello world"
        );
    }

    #[test]
    fn long_header_block_still_yields_text_part() {
        // Content-Type sits past 4096 bytes: full header block parses fine.
        let mut header = String::new();
        while header.len() < 5000 {
            header.push_str("Received: from mail.example.com (mail.example.com [192.0.2.1]) by mx.example.org with ESMTPS id abc123\r\n");
        }
        header.push_str("Content-Type: multipart/alternative; boundary=\"b1_44Gx\"\r\n");
        let text = b"This is a multi-part message in MIME format.\r\n--b1_44Gx\r\nContent-Type: text/plain; charset=utf-8\r\n\r\nHello plain\r\n--b1_44Gx\r\nContent-Type: text/html\r\n\r\n<p>Hello html</p>\r\n--b1_44Gx--";
        assert_eq!(preview_from_parts(header.as_bytes(), text), "Hello plain");
        // Fields-only block, as returned by BODY[HEADER.FIELDS (...)].
        let fields = b"Content-Type: multipart/alternative; boundary=\"b1_44Gx\"\r\nMIME-Version: 1.0\r\n\r\n";
        assert_eq!(preview_from_parts(fields, text), "Hello plain");
        assert!(
            PREVIEW_ITEMS
                .contains("HEADER.FIELDS (CONTENT-TYPE CONTENT-TRANSFER-ENCODING MIME-VERSION)")
        );
        assert!(!PREVIEW_ITEMS.contains("<0.4096> BODY"));
    }

    #[test]
    fn safety_net_strips_preamble_boundaries_and_part_headers() {
        let leaked = "This is a multi-part message in MIME format.\r\n--b1_44GxfOfSOXSjmikBjly70W7zc7FWqDnTvdcKMC18\r\nContent-Type: text/plain; charset=utf-8\r\nContent-Transfer-Encoding: 7bit\r\nContent-Disposition: inline\r\n\r\nHello Ada\r\n--b1_44GxfOfSOXSjmikBjly70W7zc7FWqDnTvdcKMC18--";
        assert_eq!(clean_preview(leaked), "Hello Ada");
        assert_eq!(clean_preview("Thanks\n-- \nBob"), "Thanks -- Bob");
    }

    fn leaf(ty: &str, subtype: &str, encoding: &str, octets: u32, attachment: bool) -> PartNode {
        PartNode::Leaf {
            ty: ty.into(),
            subtype: subtype.into(),
            charset: Some("utf-8".into()),
            encoding: encoding.into(),
            octets,
            attachment,
            inline: false,
            has_cid: false,
        }
    }

    fn inline_image(subtype: &str, inline: bool, has_cid: bool) -> PartNode {
        PartNode::Leaf {
            ty: "image".into(),
            subtype: subtype.into(),
            charset: None,
            encoding: "base64".into(),
            octets: 512,
            attachment: false,
            inline,
            has_cid,
        }
    }

    fn multi(subtype: &str, children: Vec<PartNode>) -> PartNode {
        PartNode::Multipart {
            subtype: subtype.into(),
            attachment: false,
            children,
        }
    }

    fn cand(html: bool, charset: &str, encoding: &str) -> Candidate {
        Candidate {
            section: vec![1],
            html,
            charset: Some(charset.into()),
            encoding: encoding.into(),
        }
    }

    #[test]
    fn html_only_base64_slice() {
        // "<html><head><style>p{}</style></head><body><h1>Hola</h1><p>mundo nuevo</p></body></html>"
        let b64 = "PGh0bWw+PGhlYWQ+PHN0eWxlPnB7fTwvc3R5bGU+PC9oZWFkPjxib2R5PjxoMT5Ib2xhPC9oMT48cD5tdW5kbyBudWV2bzwvcD48L2JvZHk+PC9odG1sPg==";
        let wrapped: String = b64
            .as_bytes()
            .chunks(20)
            .map(|c| format!("{}\r\n", std::str::from_utf8(c).unwrap()))
            .collect();
        assert_eq!(
            preview_from_slice(&cand(true, "utf-8", "base64"), wrapped.as_bytes(), false),
            "Hola mundo nuevo"
        );
    }

    #[test]
    fn quoted_printable_html_with_soft_breaks() {
        let qp =
            b"<p style=3D\"color:red\">Hola, esto es un men=\r\nsaje largo con acci=C3=B3n</p>";
        assert_eq!(
            preview_from_slice(&cand(true, "utf-8", "quoted-printable"), qp, false),
            "Hola, esto es un mensaje largo con acción"
        );
    }

    #[test]
    fn truncated_base64_keeps_the_decodable_prefix() {
        let full = "SGVsbG8gd29ybGQsIHRoaXMgaXMgYSBsb25nIG1lc3NhZ2U=";
        let cut = &full.as_bytes()[..22];
        let p = preview_from_slice(&cand(false, "utf-8", "base64"), cut, true);
        assert!(p.starts_with("Hello world"), "got {p:?}");
    }

    #[test]
    fn truncated_quoted_printable_escape_and_entity_are_dropped() {
        let p = preview_from_slice(
            &cand(false, "utf-8", "quoted-printable"),
            b"Hola caf=C3=A9 y m=C",
            true,
        );
        assert_eq!(p, "Hola café y m");
        let p = preview_from_slice(
            &cand(true, "utf-8", "7bit"),
            b"<p>Tom &amp; Jerry &am",
            true,
        );
        assert_eq!(p, "Tom & Jerry");
    }

    #[test]
    fn latin1_and_windows_1252_charsets() {
        assert_eq!(
            preview_from_slice(
                &cand(false, "ISO-8859-1", "8bit"),
                b"Informaci\xf3n de env\xedo",
                false
            ),
            "Información de envío"
        );
        // 0x80 is the euro sign and 0x93/0x94 curly quotes in windows-1252.
        assert_eq!(
            preview_from_slice(
                &cand(true, "windows-1252", "quoted-printable"),
                b"<p>Total: =80 10 =93ok=94</p>",
                false
            ),
            "Total: \u{20AC} 10 \u{201C}ok\u{201D}"
        );
    }

    #[test]
    fn preheader_keeps_text_and_drops_zwnj_spacers() {
        let html = b"<html><head><style>.x{}</style></head><body><div style=\"display:none;max-height:0\">Tu resumen semanal &zwnj;&nbsp;&zwnj;&nbsp;&#847;&zwnj;&nbsp;</div><table><tr><td>Hola</td></tr></table></body></html>";
        assert_eq!(
            preview_from_slice(&cand(true, "utf-8", "7bit"), html, false),
            "Tu resumen semanal Hola"
        );
    }

    #[test]
    fn html_header_element_is_not_treated_as_head() {
        assert_eq!(
            clean_preview("<header>Brand</header><p>Body</p>"),
            "Brand Body"
        );
        assert_eq!(clean_preview("Wel<b>come</b> back"), "Welcome back");
    }

    #[test]
    fn multipart_alternative_prefers_plain_then_html() {
        let tree = multi(
            "alternative",
            vec![
                leaf("text", "plain", "7bit", 10, false),
                leaf("text", "html", "7bit", 90, false),
            ],
        );
        let c = candidates(&tree);
        assert_eq!(c.len(), 2);
        assert_eq!((c[0].section_string(), c[0].html), ("1".to_string(), false));
        assert_eq!((c[1].section_string(), c[1].html), ("2".to_string(), true));
    }

    #[test]
    fn nested_mixed_alternative_finds_section_1_1_and_skips_attachments() {
        let tree = multi(
            "mixed",
            vec![
                multi(
                    "alternative",
                    vec![
                        leaf("text", "plain", "base64", 100, false),
                        leaf("text", "html", "base64", 400, false),
                    ],
                ),
                leaf("text", "plain", "base64", 50, true),
                leaf("application", "pdf", "base64", 5000, true),
            ],
        );
        let c = candidates(&tree);
        assert_eq!(
            c.iter().map(Candidate::section_string).collect::<Vec<_>>(),
            vec!["1.1", "1.2"]
        );
        assert_eq!(c[0].encoding, "base64");
    }

    #[test]
    fn single_part_html_is_section_1() {
        let c = candidates(&leaf("text", "html", "quoted-printable", 3000, false));
        assert_eq!(c.len(), 1);
        assert_eq!(c[0].section_string(), "1");
        assert!(c[0].html);
    }

    #[test]
    fn encrypted_signed_binary_and_attachment_only_get_no_preview() {
        let encrypted = multi(
            "encrypted",
            vec![
                leaf("application", "pgp-encrypted", "7bit", 11, false),
                leaf("text", "plain", "7bit", 900, false),
            ],
        );
        assert!(candidates(&encrypted).is_empty());
        assert!(candidates(&leaf("application", "pkcs7-mime", "base64", 4000, false)).is_empty());
        let signed_only = multi(
            "signed",
            vec![
                leaf("application", "octet-stream", "base64", 900, false),
                leaf("application", "pkcs7-signature", "base64", 300, false),
            ],
        );
        assert!(candidates(&signed_only).is_empty());
        let attachment_only = multi(
            "mixed",
            vec![leaf("application", "pdf", "base64", 9000, true)],
        );
        assert!(candidates(&attachment_only).is_empty());
        assert!(candidates(&leaf("text", "plain", "7bit", 0, false)).is_empty());
    }

    #[test]
    fn many_ampersands_without_semicolon_stay_literal() {
        let input = "&a ".repeat(5000);
        assert_eq!(
            clean_preview(&input),
            "&a "
                .repeat(5000)
                .split_whitespace()
                .collect::<Vec<_>>()
                .join(" ")
                .chars()
                .take(MAX_PREVIEW_CHARS)
                .collect::<String>()
                .trim_end()
                .to_string()
        );
        assert_eq!(
            decode_entities("&&&&&&&&&&&&&&&&&&&&;"),
            "&&&&&&&&&&&&&&&&&&&&;"
        );
        assert_eq!(decode_entities("&amp;&0123456789ab;x"), "&&0123456789ab;x");
    }

    #[test]
    fn attached_multipart_subtree_is_skipped() {
        let tree = PartNode::Multipart {
            subtype: "mixed".into(),
            attachment: false,
            children: vec![
                leaf("text", "html", "7bit", 90, false),
                PartNode::Multipart {
                    subtype: "alternative".into(),
                    attachment: true,
                    children: vec![leaf("text", "plain", "7bit", 10, false)],
                },
            ],
        };
        assert_eq!(
            candidates(&tree)
                .iter()
                .map(Candidate::section_string)
                .collect::<Vec<_>>(),
            vec!["1"]
        );
    }

    #[test]
    fn signed_text_message_still_previews() {
        let tree = multi(
            "signed",
            vec![
                leaf("text", "plain", "7bit", 40, false),
                leaf("application", "pkcs7-signature", "base64", 300, false),
            ],
        );
        assert_eq!(candidates(&tree)[0].section_string(), "1");
    }

    #[test]
    fn base64_looking_content_is_empty() {
        let blob = "SGVsbG8gd29ybGQgdGhpcyBpcyBhIGxvbmcgYmFzZTY0IGJsb2Igd2l0aG91dCBhbnkgc3BhY2VzIGF0IGFsbA==";
        assert_eq!(clean_preview(blob), "");
        assert_eq!(
            clean_preview(&format!("Content-Type: text/plain\r\n\r\n{blob}")),
            ""
        );
    }

    #[test]
    fn has_attachments_detects_mixed_attachments_and_ignores_inline_and_plain() {
        let plain = leaf("text", "plain", "7bit", 20, false);
        assert!(!has_attachments(&plain));

        let alt = multi(
            "alternative",
            vec![
                leaf("text", "plain", "7bit", 20, false),
                leaf("text", "html", "7bit", 40, false),
            ],
        );
        assert!(!has_attachments(&alt));

        let related_inline = multi(
            "related",
            vec![
                leaf("text", "html", "7bit", 40, false),
                inline_image("png", false, true),
                inline_image("jpeg", true, false),
            ],
        );
        assert!(!has_attachments(&related_inline));

        let mixed_with_explicit = multi(
            "mixed",
            vec![
                leaf("text", "plain", "7bit", 20, false),
                leaf("application", "pdf", "base64", 1024, true),
            ],
        );
        assert!(has_attachments(&mixed_with_explicit));

        let mixed_without_disposition = multi(
            "mixed",
            vec![
                leaf("text", "plain", "7bit", 20, false),
                leaf("application", "pdf", "base64", 1024, false),
            ],
        );
        assert!(has_attachments(&mixed_without_disposition));

        let signed = multi(
            "signed",
            vec![
                leaf("text", "plain", "7bit", 20, false),
                leaf("application", "pgp-signature", "7bit", 200, false),
            ],
        );
        assert!(!has_attachments(&signed));

        let encrypted = multi(
            "encrypted",
            vec![
                leaf("application", "pgp-encrypted", "7bit", 11, false),
                leaf("application", "octet-stream", "7bit", 500, false),
            ],
        );
        assert!(!has_attachments(&encrypted));
    }
}
