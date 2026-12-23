//! Conservative serialization of a small, resource-free subset of CSS: inline
//! `style` attributes and `<style>` blocks share one property allowlist.

#[derive(Clone, Copy)]
enum Kind {
    Lengths,
    /// 1..=max non-negative lengths (no `auto` or `none`), e.g. `gap`, `row-gap`, `column-gap`.
    Gap(usize),
    Color,
    Border,
    Keyword(&'static [&'static str]),
    Font,
    Family,
    FontSize,
    LineHeight,
    Spacing,
    /// A number from 0 to 1 (`opacity`).
    Fraction,
}

struct Declaration<'a> {
    name: &'a str,
    value: &'a str,
    kind: Kind,
}

/// Longest declaration value or selector kept; anything longer is dropped.
const MAX_VALUE: usize = 200;

const DISPLAY: &[&str] = &[
    "block",
    "inline",
    "inline-block",
    "flex",
    "inline-flex",
    "none",
    "table",
    "table-row",
    "table-cell",
    "table-row-group",
    "table-header-group",
    "table-footer-group",
    "table-column",
    "table-column-group",
    "table-caption",
];
const BORDER_STYLES: &[&str] = &["solid", "dashed", "dotted", "double", "none"];
const FONT_SIZES: &[&str] = &[
    "xx-small", "x-small", "small", "medium", "large", "x-large", "xx-large", "smaller", "larger",
];
const FONT_WEIGHTS: &[&str] = &[
    "normal", "bold", "bolder", "lighter", "100", "200", "300", "400", "500", "600", "700", "800",
    "900",
];

fn length(s: &str) -> bool {
    if s == "0" {
        return true;
    }
    let number = ["px", "%", "rem", "em", "pt"]
        .iter()
        .find_map(|u| s.strip_suffix(u));
    number.is_some_and(|n| {
        !n.is_empty()
            && n.chars().all(|c| c.is_ascii_digit() || c == '.')
            && n.parse::<f32>()
                .is_ok_and(|v| v.is_finite() && v <= 10000.0)
    })
}

/// Splits on whitespace that is not inside parentheses, so `rgb(1, 2, 3)` stays whole.
fn tokens(s: &str) -> Vec<&str> {
    let (mut out, mut depth, mut start) = (Vec::new(), 0i32, None);
    for (i, c) in s.char_indices() {
        match c {
            '(' => depth += 1,
            ')' => depth -= 1,
            _ => {}
        }
        if c.is_ascii_whitespace() && depth <= 0 {
            if let Some(st) = start.take() {
                out.push(&s[st..i]);
            }
        } else if start.is_none() {
            start = Some(i);
        }
    }
    if let Some(st) = start {
        out.push(&s[st..]);
    }
    out
}

fn color(s: &str) -> bool {
    if let Some(hex) = s.strip_prefix('#') {
        return matches!(hex.len(), 3 | 4 | 6 | 8) && hex.bytes().all(|b| b.is_ascii_hexdigit());
    }
    for function in ["rgba(", "rgb(", "hsla(", "hsl("] {
        if let Some(inner) = s.strip_prefix(function).and_then(|r| r.strip_suffix(')')) {
            return !inner.is_empty()
                && inner.len() <= 40
                && inner
                    .bytes()
                    .all(|c| c.is_ascii_digit() || matches!(c, b' ' | b',' | b'.' | b'%' | b'/'));
        }
    }
    matches!(
        s,
        "black"
            | "white"
            | "red"
            | "green"
            | "blue"
            | "gray"
            | "grey"
            | "silver"
            | "maroon"
            | "purple"
            | "fuchsia"
            | "lime"
            | "olive"
            | "yellow"
            | "navy"
            | "teal"
            | "aqua"
            | "orange"
            | "brown"
            | "pink"
            | "transparent"
            | "currentcolor"
    )
}

/// A comma-separated list of plain family names, bare or quoted: no functions or escapes.
fn families(s: &str) -> bool {
    !s.is_empty()
        && s.split(',').all(|family| {
            let f = family.trim();
            let f = f
                .strip_prefix('"')
                .and_then(|r| r.strip_suffix('"'))
                .or_else(|| f.strip_prefix('\'').and_then(|r| r.strip_suffix('\'')))
                .unwrap_or(f);
            !f.is_empty()
                && f.bytes()
                    .all(|c| c.is_ascii_alphanumeric() || matches!(c, b' ' | b'-' | b'_'))
        })
}

fn line_height(s: &str) -> bool {
    s == "normal"
        || length(s)
        || s.parse::<f32>()
            .is_ok_and(|n| n.is_finite() && (0.5..=5.0).contains(&n))
}

impl Declaration<'_> {
    fn valid(&self) -> bool {
        let v = self.value;
        match self.kind {
            Kind::Lengths => {
                let parts = tokens(v);
                !parts.is_empty()
                    && parts.len() <= 4
                    && parts
                        .iter()
                        .all(|p| length(p) || *p == "auto" || *p == "none")
            }
            Kind::Gap(max) => {
                let parts = tokens(v);
                !parts.is_empty() && parts.len() <= max && parts.iter().all(|p| length(p))
            }
            Kind::Color => color(v),
            Kind::Border => {
                let parts = tokens(v);
                !parts.is_empty()
                    && parts.len() <= 3
                    && parts
                        .iter()
                        .all(|p| length(p) || color(p) || BORDER_STYLES.contains(p))
            }
            Kind::Keyword(allowed) => allowed.contains(&v),
            Kind::Family => families(v),
            Kind::FontSize => length(v) || FONT_SIZES.contains(&v),
            Kind::LineHeight => line_height(v),
            Kind::Spacing => v == "normal" || length(v),
            Kind::Fraction => {
                !v.is_empty()
                    && v.chars().all(|c| c.is_ascii_digit() || c == '.')
                    && v.parse::<f32>().is_ok_and(|n| (0.0..=1.0).contains(&n))
            }
            Kind::Font => {
                // [style] [weight] size[/line-height] family-list
                let mut rest = v;
                while let Some((word, tail)) = rest.split_once(' ') {
                    if matches!(word, "italic" | "oblique") || FONT_WEIGHTS.contains(&word) {
                        rest = tail.trim_start();
                    } else {
                        break;
                    }
                }
                let Some((size_line, list)) = rest.split_once(' ') else {
                    return false;
                };
                let (size, line) = match size_line.split_once('/') {
                    Some((s, l)) => (s, Some(l)),
                    None => (size_line, None),
                };
                (length(size) || FONT_SIZES.contains(&size))
                    && line.is_none_or(line_height)
                    && families(list)
            }
        }
    }
}

/// Sanitizes a declaration list (a `style` attribute or the body of a rule): only
/// allowlisted properties with resource-free values survive.
pub fn sanitize_inline(input: &str) -> Option<String> {
    let mut output = Vec::new();
    for raw in input.split(';') {
        let Some((name, value)) = raw.split_once(':') else {
            continue;
        };
        let name = name.trim().to_ascii_lowercase();
        let mut original_value = value.trim();
        let mut important = false;
        let lowered = original_value.to_ascii_lowercase();
        if let Some(head) = lowered.strip_suffix("!important") {
            original_value = original_value[..head.trim_end().len()].trim_end();
            important = true;
        }
        if original_value.len() > MAX_VALUE {
            continue;
        }
        let value = original_value.to_ascii_lowercase();
        let kind = match name.as_str() {
            "width"
            | "height"
            | "min-width"
            | "max-width"
            | "min-height"
            | "max-height"
            | "padding"
            | "padding-top"
            | "padding-right"
            | "padding-bottom"
            | "padding-left"
            | "margin"
            | "margin-top"
            | "margin-right"
            | "margin-bottom"
            | "margin-left"
            | "border-spacing"
            | "border-width"
            | "border-top-width"
            | "border-right-width"
            | "border-bottom-width"
            | "border-left-width"
            | "border-radius"
            | "border-top-left-radius"
            | "border-top-right-radius"
            | "border-bottom-left-radius"
            | "border-bottom-right-radius" => Kind::Lengths,
            "font-size" => Kind::FontSize,
            "line-height" => Kind::LineHeight,
            "letter-spacing" => Kind::Spacing,
            "font-family" => Kind::Family,
            "color"
            | "background"
            | "background-color"
            | "border-color"
            | "border-top-color"
            | "border-right-color"
            | "border-bottom-color"
            | "border-left-color" => Kind::Color,
            "border" | "border-top" | "border-right" | "border-bottom" | "border-left" => {
                Kind::Border
            }
            "border-style"
            | "border-top-style"
            | "border-right-style"
            | "border-bottom-style"
            | "border-left-style" => Kind::Keyword(BORDER_STYLES),
            "border-collapse" => Kind::Keyword(&["collapse", "separate"]),
            "display" => Kind::Keyword(DISPLAY),
            "gap" => Kind::Gap(2),
            "row-gap" | "column-gap" => Kind::Gap(1),
            "align-items" => Kind::Keyword(&[
                "stretch",
                "flex-start",
                "flex-end",
                "start",
                "end",
                "center",
                "baseline",
            ]),
            "justify-content" => Kind::Keyword(&[
                "flex-start",
                "flex-end",
                "start",
                "end",
                "center",
                "space-between",
                "space-around",
                "space-evenly",
            ]),
            "flex-direction" => Kind::Keyword(&["row", "row-reverse", "column", "column-reverse"]),
            "flex-wrap" => Kind::Keyword(&["nowrap", "wrap", "wrap-reverse"]),
            "object-fit" => Kind::Keyword(&["fill", "contain", "cover", "none", "scale-down"]),
            // Mail hides its preview text with these (often without `display: none`);
            // dropping them leaves that text visible, squeezed into a zero-width box.
            "overflow" | "overflow-x" | "overflow-y" => {
                Kind::Keyword(&["visible", "hidden", "clip", "auto"])
            }
            "visibility" => Kind::Keyword(&["visible", "hidden"]),
            "opacity" => Kind::Fraction,
            "text-align" => Kind::Keyword(&["left", "right", "center", "justify", "start", "end"]),
            "vertical-align" => Kind::Keyword(&["top", "middle", "bottom", "baseline"]),
            "white-space" => Kind::Keyword(&["normal", "nowrap", "pre", "pre-wrap", "pre-line"]),
            "font-weight" => Kind::Keyword(FONT_WEIGHTS),
            "font-style" => Kind::Keyword(&["normal", "italic", "oblique"]),
            "text-decoration" => Kind::Keyword(&["none", "underline", "line-through"]),
            "font" => Kind::Font,
            _ => continue,
        };
        let declaration = Declaration {
            name: &name,
            value: &value,
            kind,
        };
        if declaration.valid() {
            let shown = if matches!(kind, Kind::Font | Kind::Family) {
                original_value
            } else {
                declaration.value
            };
            output.push(format!(
                "{}: {}{}",
                declaration.name,
                shown,
                if important { " !important" } else { "" }
            ));
        }
    }
    (!output.is_empty()).then(|| output.join("; "))
}

use cssparser::{
    AtRuleParser, CowRcStr, ParseError, Parser, ParserState, QualifiedRuleParser, StyleSheetParser,
};

// Read a parser-delimited section; callers validate all of it before serialization.
fn section<'i>(input: &mut Parser<'i>) -> &'i str {
    let start = input.position();
    while input.next_including_whitespace_and_comments().is_ok() {}
    input.slice_from(start)
}

fn ident(b: &[u8], i: &mut usize) -> bool {
    let ok = |c: u8| c.is_ascii_alphanumeric() || c == b'-' || c == b'_';
    if *i < b.len() && (b[*i].is_ascii_alphabetic() || b[*i] == b'-' || b[*i] == b'_') {
        while *i < b.len() && ok(b[*i]) {
            *i += 1;
        }
        true
    } else {
        false
    }
}

/// `tag`, `.class`, `#id` and chains of them such as `a.btn.primary`.
fn compound(token: &str) -> bool {
    let b = token.as_bytes();
    let mut i = 0;
    if !matches!(b.first(), Some(b'.' | b'#')) {
        if !ident(b, &mut i) {
            return false;
        }
        // The frame's root owns its scrolling: mail may style its body, never the html element.
        if token[..i].eq_ignore_ascii_case("html") {
            return false;
        }
    }
    while i < b.len() {
        if !matches!(b[i], b'.' | b'#') {
            return false;
        }
        i += 1;
        if !ident(b, &mut i) {
            return false;
        }
    }
    true
}

/// One selector: compounds joined by descendant (space) or child (`>`) combinators.
/// Pseudo-classes/elements (`:hover`), attributes, `*` and sibling combinators are
/// unsupported, so a selector using them is ignored.
fn selector(input: &str) -> Option<String> {
    if input.len() > MAX_VALUE {
        return None;
    }
    let spaced = input.replace('>', " > ");
    let parts = spaced.split_ascii_whitespace().collect::<Vec<_>>();
    let mut expect_compound = true;
    for part in &parts {
        if *part == ">" {
            if expect_compound {
                return None;
            }
            expect_compound = true;
        } else if compound(part) {
            expect_compound = false;
        } else {
            return None;
        }
    }
    (!parts.is_empty() && !expect_compound).then(|| parts.join(" "))
}

fn selectors(input: &str) -> Option<String> {
    let out = input
        .split(',')
        .filter_map(|s| selector(s.trim()))
        .collect::<Vec<_>>();
    (!out.is_empty()).then(|| out.join(", "))
}

struct Rules {
    media_allowed: bool,
}

impl<'i> QualifiedRuleParser<'i> for Rules {
    type Prelude = String;
    type QualifiedRule = String;
    type Error = ();
    fn parse_prelude(&mut self, input: &mut Parser<'i>) -> Result<String, ParseError<()>> {
        selectors(section(input)).ok_or_else(ParseError::unexpected_token)
    }
    fn parse_block(
        &mut self,
        selector: String,
        _: &ParserState,
        input: &mut Parser<'i>,
    ) -> Result<String, ParseError<()>> {
        let declarations =
            sanitize_inline(section(input)).ok_or_else(ParseError::unexpected_token)?;
        Ok(format!("{selector} {{ {declarations} }}"))
    }
}

impl<'i> AtRuleParser<'i> for Rules {
    type Prelude = String;
    type AtRule = String;
    type Error = ();
    fn parse_prelude(
        &mut self,
        name: CowRcStr<'i>,
        input: &mut Parser<'i>,
    ) -> Result<String, ParseError<()>> {
        let lowered = section(input).trim().to_ascii_lowercase();
        if !self.media_allowed || !name.eq_ignore_ascii_case("media") {
            return Err(ParseError::unexpected_token());
        }
        let raw = lowered.strip_prefix("only ").unwrap_or(&lowered);
        let raw = raw.strip_prefix("screen and ").unwrap_or(raw).trim();
        let Some(inner) = raw.strip_prefix('(').and_then(|s| s.strip_suffix(')')) else {
            return Err(ParseError::unexpected_token());
        };
        let Some((feature, value)) = inner.split_once(':') else {
            return Err(ParseError::unexpected_token());
        };
        let feature = feature.trim();
        let value = value.trim();
        if feature == "prefers-color-scheme" {
            if !matches!(value, "dark" | "light") {
                return Err(ParseError::unexpected_token());
            }
            return Ok(format!("(prefers-color-scheme: {value})"));
        }
        let Some(pixels) = value.strip_suffix("px") else {
            return Err(ParseError::unexpected_token());
        };
        if !matches!(feature, "min-width" | "max-width")
            || pixels.is_empty()
            || !pixels.bytes().all(|c| c.is_ascii_digit())
            || pixels.parse::<u32>().is_err()
        {
            return Err(ParseError::unexpected_token());
        }
        Ok(format!("({feature}: {pixels}px)"))
    }
    fn parse_block(
        &mut self,
        media: String,
        _: &ParserState,
        input: &mut Parser<'i>,
    ) -> Result<String, ParseError<()>> {
        let rules = StyleSheetParser::new(
            input,
            &mut Rules {
                media_allowed: false,
            },
        )
        .filter_map(Result::ok)
        .collect::<Vec<_>>()
        .join(" ");
        if rules.is_empty() {
            return Err(ParseError::unexpected_token());
        }
        Ok(format!("@media {media} {{ {rules} }}"))
    }
}

/// Sanitizes the text of a `<style>` block into rules that are safe to keep in the
/// message document: simple selectors, allowlisted declarations, no at-rules but
/// width and `prefers-color-scheme` `@media`.
pub fn sanitize_stylesheet(css: &str) -> String {
    let mut parser = Parser::new(css);
    StyleSheetParser::new(
        &mut parser,
        &mut Rules {
            media_allowed: true,
        },
    )
    .filter_map(Result::ok)
    .collect::<Vec<_>>()
    .join(" ")
}

#[cfg(test)]
mod tests {
    use super::{sanitize_inline, sanitize_stylesheet};

    #[test]
    fn allows_flex_display_and_layout_properties() {
        assert_eq!(
            sanitize_inline("display: flex").as_deref(),
            Some("display: flex")
        );
        assert_eq!(
            sanitize_inline("display: inline-flex; flex-direction: column; flex-wrap: wrap")
                .as_deref(),
            Some("display: inline-flex; flex-direction: column; flex-wrap: wrap")
        );
        assert_eq!(
            sanitize_inline("gap: 8px; row-gap: 4px; column-gap: 12px").as_deref(),
            Some("gap: 8px; row-gap: 4px; column-gap: 12px")
        );
        assert_eq!(
            sanitize_inline("gap: 8px 12px").as_deref(),
            Some("gap: 8px 12px")
        );
        assert_eq!(sanitize_inline("gap: 0").as_deref(), Some("gap: 0"));
        assert_eq!(
            sanitize_inline(
                "align-items: center; justify-content: space-between; object-fit: cover"
            )
            .as_deref(),
            Some("align-items: center; justify-content: space-between; object-fit: cover")
        );
    }

    #[test]
    fn allows_all_documented_layout_keywords() {
        for kw in [
            "stretch",
            "flex-start",
            "flex-end",
            "start",
            "end",
            "center",
            "baseline",
        ] {
            let input = format!("align-items: {kw}");
            assert_eq!(sanitize_inline(&input).as_deref(), Some(input.as_str()));
        }
        for kw in [
            "flex-start",
            "flex-end",
            "start",
            "end",
            "center",
            "space-between",
            "space-around",
            "space-evenly",
        ] {
            let input = format!("justify-content: {kw}");
            assert_eq!(sanitize_inline(&input).as_deref(), Some(input.as_str()));
        }
        for kw in ["row", "row-reverse", "column", "column-reverse"] {
            let input = format!("flex-direction: {kw}");
            assert_eq!(sanitize_inline(&input).as_deref(), Some(input.as_str()));
        }
        for kw in ["nowrap", "wrap", "wrap-reverse"] {
            let input = format!("flex-wrap: {kw}");
            assert_eq!(sanitize_inline(&input).as_deref(), Some(input.as_str()));
        }
        for kw in ["fill", "contain", "cover", "none", "scale-down"] {
            let input = format!("object-fit: {kw}");
            assert_eq!(sanitize_inline(&input).as_deref(), Some(input.as_str()));
        }
    }

    #[test]
    fn rejects_invalid_and_hostile_layout_values() {
        for bad in [
            "gap: url(https://evil.example/a.png)",
            "gap: calc(8px + 4px)",
            "gap: -8px",
            "gap: auto",
            "gap: none",
            "gap: 8px 12px 16px",
            "row-gap: 8px 12px",
            "row-gap: -4px",
            "column-gap: 8px 12px",
            "column-gap: auto",
            "align-items: evil",
            "align-items: url(https://evil.example)",
            "justify-content: expression(1)",
            "flex-direction: diagonal",
            "flex-wrap: always",
            "object-fit: expression(1)",
            "object-fit: url(https://evil.example)",
            "position: absolute",
            "z-index: 999",
        ] {
            assert_eq!(sanitize_inline(bad), None, "should reject {bad}");
        }
    }

    #[test]
    fn stylesheet_allows_flex_layout_and_strips_unsafe_rules() {
        let css = ".row { display: flex; gap: 8px; align-items: center; background: url(https://evil.example/bg.png); }";
        assert_eq!(
            sanitize_stylesheet(css),
            ".row { display: flex; gap: 8px; align-items: center }"
        );
    }

    #[test]
    fn gap_and_layout_properties_handle_boundaries_whitespace_comments_and_escapes() {
        assert_eq!(
            sanitize_inline("  GAP : 0.5rem\t10000px !IMPORTANT ; OBJECT-FIT: SCALE-DOWN ")
                .as_deref(),
            Some("gap: 0.5rem\t10000px !important; object-fit: scale-down")
        );
        assert_eq!(
            sanitize_inline("row-gap: 0; column-gap: .5em").as_deref(),
            Some("row-gap: 0; column-gap: .5em")
        );

        for bad in [
            "gap: ",
            "gap: normal",
            "row-gap: normal",
            "column-gap: normal",
            "gap: 10001px",
            "gap: 10000.5px",
            "gap: -0",
            "gap: -0px",
            "gap: +8px",
            "gap: 1..2px",
            "gap: .px",
            "gap: 8px\u{a0}12px",
            "gap: /* c */ 8px",
            "gap: 8\\70x",
            "display: fl\\65x",
            "display: flex /* c */",
            "object-fit: image-set('https://evil.example/a.png' 1x)",
            "object-fit: co\\76er",
        ] {
            assert_eq!(sanitize_inline(bad), None, "should reject {bad:?}");
        }

        let sheet = ".a { gap: /* c */ 8px; display: fl\\65x; object-fit: cover }";
        assert_eq!(sanitize_stylesheet(sheet), ".a { object-fit: cover }");
    }
}
