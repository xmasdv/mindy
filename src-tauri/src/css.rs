//! Conservative serialization of a small, resource-free subset of inline CSS.

#[derive(Clone, Copy)]
enum Kind { Lengths, Color, Border, Keyword(&'static [&'static str]), Font }

struct Declaration<'a> { name: &'a str, value: &'a str, kind: Kind }

fn length(s: &str) -> bool {
    if s == "0" { return true; }
    let number = s.strip_suffix("px").or_else(|| s.strip_suffix('%'))
        .or_else(|| s.strip_suffix("em")).or_else(|| s.strip_suffix("rem"));
    number.is_some_and(|n| !n.is_empty() && n.chars().all(|c| c.is_ascii_digit() || c == '.') && n.parse::<f32>().is_ok_and(|v| v.is_finite() && v <= 10000.0))
}

fn color(s: &str) -> bool {
    if let Some(hex) = s.strip_prefix('#') {
        return matches!(hex.len(), 3 | 4 | 6 | 8) && hex.bytes().all(|b| b.is_ascii_hexdigit());
    }
    matches!(s, "black" | "white" | "red" | "green" | "blue" | "gray" | "grey" | "silver" | "maroon" | "purple" | "fuchsia" | "lime" | "olive" | "yellow" | "navy" | "teal" | "aqua" | "transparent" | "currentcolor")
}

impl Declaration<'_> {
    fn valid(&self) -> bool {
        let v = self.value;
        match self.kind {
            Kind::Lengths => { let parts: Vec<_> = v.split_ascii_whitespace().collect(); !parts.is_empty() && parts.len() <= 4 && parts.iter().all(|p| length(p) || *p == "auto") }
            Kind::Color => color(v),
            Kind::Border => { let parts: Vec<_> = v.split_ascii_whitespace().collect(); !parts.is_empty() && parts.len() <= 3 && parts.iter().all(|p| length(p) || color(p) || matches!(*p, "solid" | "dashed" | "dotted" | "double" | "none")) }
            Kind::Keyword(allowed) => allowed.contains(&v),
            Kind::Font => {
                let Some((size_line, families)) = v.split_once(' ') else { return false };
                let Some((size, line)) = size_line.split_once('/') else { return false };
                length(size) && line.parse::<f32>().is_ok_and(|n| n.is_finite() && (0.5..=5.0).contains(&n))
                    && families.split(',').all(|family| matches!(family.trim(), "arial" | "sans-serif" | "serif" | "monospace" | "verdana" | "georgia" | "tahoma"))
            },
        }
    }
}

pub fn sanitize_inline(input: &str) -> Option<String> {
    let mut output = Vec::new();
    for raw in input.split(';') {
        let Some((name, value)) = raw.split_once(':') else { continue };
        let name = name.trim().to_ascii_lowercase();
        let original_value = value.trim();
        let value = original_value.to_ascii_lowercase();
        let kind = match name.as_str() {
            "width" | "height" | "min-width" | "max-width" | "min-height" | "max-height" | "padding" | "padding-top" | "padding-right" | "padding-bottom" | "padding-left" | "margin" | "margin-top" | "margin-right" | "margin-bottom" | "margin-left" | "font-size" | "border-spacing" => Kind::Lengths,
            "color" | "background" | "background-color" | "border-color" => Kind::Color,
            "border" | "border-top" | "border-right" | "border-bottom" | "border-left" => Kind::Border,
            "border-collapse" => Kind::Keyword(&["collapse", "separate"]),
            "text-align" => Kind::Keyword(&["left", "right", "center", "justify", "start", "end"]),
            "vertical-align" => Kind::Keyword(&["top", "middle", "bottom", "baseline"]),
            "white-space" => Kind::Keyword(&["normal", "nowrap", "pre", "pre-wrap", "pre-line"]),
            "font-weight" => Kind::Keyword(&["normal", "bold", "400", "700"]),
            "font-style" => Kind::Keyword(&["normal", "italic", "oblique"]),
            "text-decoration" => Kind::Keyword(&["none", "underline", "line-through"]),
            "font" => Kind::Font,
            _ => continue,
        };
        let declaration = Declaration { name: &name, value: &value, kind };
        if declaration.valid() { output.push(format!("{}: {}", declaration.name, if matches!(kind, Kind::Font) { original_value } else { declaration.value })); }
    }
    (!output.is_empty()).then(|| output.join("; "))
}

use cssparser::{AtRuleParser, CowRcStr, ParseError, Parser, ParserState, QualifiedRuleParser, StyleSheetParser};

// Read a parser-delimited section; callers validate all of it before serialization.
fn section<'i>(input: &mut Parser<'i>) -> &'i str {
    let start = input.position();
    while input.next_including_whitespace_and_comments().is_ok() {}
    input.slice_from(start)
}

fn selectors(input: &str) -> Option<String> {
    let mut out = Vec::new();
    for selector in input.split(',') {
        let selector = selector.trim();
        let name = selector.strip_prefix('.').or_else(|| selector.strip_prefix('#')).unwrap_or(selector);
        if name.is_empty() || !name.as_bytes()[0].is_ascii_alphabetic()
            || !name.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'-' || c == b'_') {
            return None;
        }
        out.push(selector);
    }
    (!out.is_empty()).then(|| out.join(", "))
}

struct Rules { media_allowed: bool }

impl<'i> QualifiedRuleParser<'i> for Rules {
    type Prelude = String;
    type QualifiedRule = String;
    type Error = ();
    fn parse_prelude(&mut self, input: &mut Parser<'i>) -> Result<String, ParseError<()>> {
        selectors(section(input)).ok_or_else(|| ParseError::unexpected_token())
    }
    fn parse_block(&mut self, selector: String, _: &ParserState, input: &mut Parser<'i>) -> Result<String, ParseError<()>> {
        let declarations = sanitize_inline(section(input)).ok_or_else(|| ParseError::unexpected_token())?;
        Ok(format!("{selector} {{ {declarations} }}"))
    }
}

impl<'i> AtRuleParser<'i> for Rules {
    type Prelude = String;
    type AtRule = String;
    type Error = ();
    fn parse_prelude(&mut self, name: CowRcStr<'i>, input: &mut Parser<'i>) -> Result<String, ParseError<()>> {
        let raw = section(input).trim();
        if !self.media_allowed || !name.eq_ignore_ascii_case("media") { return Err(ParseError::unexpected_token()); }
        let Some(inner) = raw.strip_prefix('(').and_then(|s| s.strip_suffix(')')) else { return Err(ParseError::unexpected_token()); };
        let Some((feature, value)) = inner.split_once(':') else { return Err(ParseError::unexpected_token()); };
        let feature = feature.trim();
        let value = value.trim();
        let Some(pixels) = value.strip_suffix("px") else { return Err(ParseError::unexpected_token()); };
        if !matches!(feature, "min-width" | "max-width") || pixels.is_empty() || !pixels.bytes().all(|c| c.is_ascii_digit()) || pixels.parse::<u32>().is_err() {
            return Err(ParseError::unexpected_token());
        }
        Ok(format!("({feature}: {pixels}px)"))
    }
    fn parse_block(&mut self, media: String, _: &ParserState, input: &mut Parser<'i>) -> Result<String, ParseError<()>> {
        let rules = StyleSheetParser::new(input, &mut Rules { media_allowed: false }).filter_map(Result::ok).collect::<Vec<_>>().join(" ");
        if rules.is_empty() { return Err(ParseError::unexpected_token()); }
        Ok(format!("@media {media} {{ {rules} }}"))
    }
}

pub fn sanitize_stylesheet(css: &str) -> String {
    let mut parser = Parser::new(css);
    StyleSheetParser::new(&mut parser, &mut Rules { media_allowed: true }).filter_map(Result::ok).collect::<Vec<_>>().join(" ")
}
