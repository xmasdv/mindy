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
pub const PREVIEW_ITEMS: &str =
    "(UID BODY.PEEK[HEADER.FIELDS (CONTENT-TYPE CONTENT-TRANSFER-ENCODING MIME-VERSION)] BODY.PEEK[TEXT]<0.4096>)";

/// Builds a preview from a partial header block and a partial body.
///
/// The two are re-joined so the MIME parser sees the content type and
/// transfer encoding; a truncated body is fine.
pub fn preview_from_parts(header: &[u8], text: &[u8]) -> String {
    let mut raw = Vec::with_capacity(header.len() + text.len() + 4);
    let trimmed_len = header.iter().rposition(|b| !matches!(b, b'\r' | b'\n')).map_or(0, |i| i + 1);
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
    let has_plain = message.parts.iter().any(|part| matches!(part.body, mail_parser::PartType::Text(_)));
    if !has_plain {
        if let Some(html) = message.body_html(0) {
            return clean_preview(&html);
        }
    }
    match message.body_text(0) {
        Some(text) => clean_preview(&text),
        None => String::new(),
    }
}

/// Turns body text into a preview: HTML stripped, whitespace collapsed,
/// at most [`MAX_PREVIEW_CHARS`] characters.
pub fn clean_preview(input: &str) -> String {
    let stripped = if input.contains('<') { strip_html(input) } else { input.to_string() };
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
            let is_boundary = t.len() > 2 && t.starts_with("--") && !t.contains(char::is_whitespace);
            let is_preamble = lower.starts_with("this is a multi-part message in mime format")
                || lower.starts_with("this is a multipart message in mime format");
            let is_part_header = ["content-type:", "content-transfer-encoding:", "content-disposition:"]
                .iter()
                .any(|h| lower.starts_with(h));
            !(is_boundary || is_preamble || is_part_header)
        })
        .collect::<Vec<_>>()
        .join("\n")
}

/// A long run of base64 characters with no spaces is not readable text.
fn looks_like_base64(word: &str) -> bool {
    word.len() >= 60 && word.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'+' | b'/' | b'='))
}

fn strip_html(input: &str) -> String {
    let lower = input.to_ascii_lowercase();
    let mut out = String::with_capacity(input.len());
    let mut i = 0;
    while i < input.len() {
        let rest = &input[i..];
        if rest.starts_with('<') {
            let next = rest[1..].chars().next();
            if matches!(next, Some(c) if c.is_ascii_alphabetic() || c == '/' || c == '!' || c == '?') {
                // Drop whole style/script/head elements, content included.
                let skipped = ["style", "script", "head"].iter().find_map(|name| {
                    if lower[i..].starts_with(&format!("<{name}")) {
                        let close = format!("</{name}");
                        Some(lower[i..].find(&close).map_or(input.len(), |p| i + p))
                    } else {
                        None
                    }
                });
                if let Some(end) = skipped {
                    i = end;
                }
                if lower[i..].starts_with("<!--") {
                    i = lower[i..].find("-->").map_or(input.len(), |p| i + p + 3);
                } else {
                    i = input[i..].find('>').map_or(input.len(), |p| i + p + 1);
                }
                out.push(' ');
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
    matches!(c, '\u{034F}' | '\u{200B}'..='\u{200D}' | '\u{2007}' | '\u{00AD}' | '\u{FEFF}' | '\u{2060}')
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
        let decoded = after.find(';').filter(|&end| end > 0 && end <= 10).and_then(|end| {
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
        assert_eq!(clean_preview("Tom &amp; Jerry &unknown; AT&T"), "Tom & Jerry &unknown; AT&T");
        assert_eq!(clean_preview("&amp;lt;"), "&lt;");
    }

    #[test]
    fn strips_raw_invisible_characters() {
        assert_eq!(clean_preview("A\u{34F}\u{200B}\u{2007}\u{AD}\u{FEFF}\u{2060}B  C"), "AB C");
    }

    #[test]
    fn collapses_whitespace() {
        assert_eq!(clean_preview("  Hola\r\n\r\n  mundo\t\tqué   tal \n"), "Hola mundo qué tal");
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
        assert_eq!(preview_from_parts(header, b"Caf=C3=A9 con le=\r\nche"), "Café con leche");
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
        let p = preview_from_parts(header, b"<div>\r\n<style>.a{}</style>\r\n<h1>Welcome</h1>\r\n<p>Your   order</p>\r\n</div>");
        assert_eq!(p, "Welcome Your order");
    }

    #[test]
    fn base64_body_is_decoded() {
        let header = b"Content-Type: text/plain\r\nContent-Transfer-Encoding: base64\r\n\r\n";
        assert_eq!(preview_from_parts(header, b"SGVsbG8gd29ybGQ="), "Hello world");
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
        assert!(PREVIEW_ITEMS.contains("HEADER.FIELDS (CONTENT-TYPE CONTENT-TRANSFER-ENCODING MIME-VERSION)"));
        assert!(!PREVIEW_ITEMS.contains("<0.4096> BODY"));
    }

    #[test]
    fn safety_net_strips_preamble_boundaries_and_part_headers() {
        let leaked = "This is a multi-part message in MIME format.\r\n--b1_44GxfOfSOXSjmikBjly70W7zc7FWqDnTvdcKMC18\r\nContent-Type: text/plain; charset=utf-8\r\nContent-Transfer-Encoding: 7bit\r\nContent-Disposition: inline\r\n\r\nHello Ada\r\n--b1_44GxfOfSOXSjmikBjly70W7zc7FWqDnTvdcKMC18--";
        assert_eq!(clean_preview(leaked), "Hello Ada");
        assert_eq!(clean_preview("Thanks\n-- \nBob"), "Thanks -- Bob");
    }

    #[test]
    fn base64_looking_content_is_empty() {
        let blob = "SGVsbG8gd29ybGQgdGhpcyBpcyBhIGxvbmcgYmFzZTY0IGJsb2Igd2l0aG91dCBhbnkgc3BhY2VzIGF0IGFsbA==";
        assert_eq!(clean_preview(blob), "");
        assert_eq!(clean_preview(&format!("Content-Type: text/plain\r\n\r\n{blob}")), "");
    }
}
