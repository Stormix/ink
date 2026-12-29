//! Parse untrusted markup off the browser path and rebuild only static content.

#[path = "utility.rs"]
mod utility;

use std::collections::BTreeSet;
use std::io::Cursor;

use base64::{Engine, engine::general_purpose::STANDARD};
use cssparser::{
    AtRuleParser, CowRcStr, DeclarationParser, ParseError, Parser, ParserInput, ParserState,
    QualifiedRuleParser, RuleBodyItemParser, RuleBodyParser, StyleSheetParser, Token,
};
use ego_tree::NodeRef;
use image::{DynamicImage, ImageDecoder, ImageFormat, ImageReader, Limits};
use scraper::{Html, Node};

const MAX_INPUT: usize = 2 * 1024 * 1024;
const MAX_OUTPUT: usize = 4 * 1024 * 1024;
const MAX_CSS: usize = 256 * 1024;
const MAX_ELEMENTS: usize = 4096;
const MAX_DEPTH: usize = 64;
const MAX_PIXELS: u64 = 8_000_000;
const TOO_LARGE: &str = "This HTML is too large to paste. Copy a smaller section and try again.";
const COMPONENT: &str = "This looks like JSX or component code. Paste the rendered HTML or open the running app in Browser on Canvas.";

#[derive(Default, Debug)]
pub struct Clean {
    pub html: String,
    pub css: String,
    pub blocked: Vec<String>,
    pub skipped: Vec<String>,
    pub unsupported: Vec<String>,
}

#[derive(Default)]
struct Intake {
    clean: Clean,
    classes: BTreeSet<String>,
    css_bytes: usize,
    images: usize,
    pixels: u64,
    elements: usize,
}

pub fn parse(raw: &str) -> Result<Clean, String> {
    if raw.len() > MAX_INPUT || raw.matches('<').count() > MAX_ELEMENTS * 2 + 16 {
        return Err(TOO_LARGE.into());
    }
    // Bound attribute scanning before the HTML tokenizer checks for duplicates.
    if raw.split('<').skip(1).any(|tag| {
        tag.split('>')
            .next()
            .unwrap_or("")
            .split_ascii_whitespace()
            .nth(512)
            .is_some()
    }) {
        return Err(TOO_LARGE.into());
    }
    if component(raw) {
        return Err(COMPONENT.into());
    }

    let document = Html::parse_document(raw);
    let mut intake = Intake::default();
    intake.visit(document.tree.root(), 0, false)?;
    let mut clean = intake.clean;
    if intake.elements == 0 {
        return Err(
            "Copy a section of rendered HTML that includes at least one visible element.".into(),
        );
    }
    let mut css = utility::defaults(&intake.classes, &mut clean.unsupported);
    css.push_str(&clean.css);
    clean.css = css;
    if clean.css.len() > MAX_CSS || clean.html.len() + clean.css.len() > MAX_OUTPUT {
        return Err(TOO_LARGE.into());
    }
    Ok(clean)
}

// HTML parsing folds <Card> and <card> into the same name.
fn component(raw: &str) -> bool {
    let source = raw.trim_start();
    [
        "import ",
        "export ",
        "function ",
        "const ",
        "let ",
        "var ",
        "return ",
        "return(",
    ]
    .iter()
    .any(|start| source.starts_with(start))
        || source.contains("<>")
        || source.split('<').skip(1).any(|rest| {
            let tag = rest
                .split([' ', '\n', '\t', '\r', '/', '>'])
                .next()
                .unwrap_or("");
            let lower = tag.to_ascii_lowercase();
            tag.starts_with(|c: char| c.is_ascii_uppercase())
                && !html_tag(&lower)
                && !svg_tag(&lower)
                && !matches!(
                    lower.as_str(),
                    "html"
                        | "body"
                        | "head"
                        | "style"
                        | "script"
                        | "link"
                        | "title"
                        | "meta"
                        | "iframe"
                        | "form"
                        | "object"
                        | "embed"
                        | "picture"
                        | "source"
                )
        })
}

fn html_tag(tag: &str) -> bool {
    matches!(
        tag,
        "div"
            | "section"
            | "main"
            | "aside"
            | "article"
            | "header"
            | "footer"
            | "nav"
            | "address"
            | "h1"
            | "h2"
            | "h3"
            | "h4"
            | "h5"
            | "h6"
            | "p"
            | "blockquote"
            | "pre"
            | "code"
            | "kbd"
            | "span"
            | "a"
            | "b"
            | "strong"
            | "i"
            | "em"
            | "small"
            | "sub"
            | "sup"
            | "s"
            | "u"
            | "time"
            | "mark"
            | "del"
            | "ins"
            | "br"
            | "wbr"
            | "hr"
            | "ul"
            | "ol"
            | "li"
            | "dl"
            | "dt"
            | "dd"
            | "table"
            | "caption"
            | "thead"
            | "tbody"
            | "tfoot"
            | "tr"
            | "td"
            | "th"
            | "figure"
            | "figcaption"
            | "img"
            | "label"
            | "button"
            | "input"
            | "progress"
            | "meter"
    )
}

fn svg_tag(tag: &str) -> bool {
    matches!(
        tag,
        "svg"
            | "g"
            | "rect"
            | "circle"
            | "ellipse"
            | "path"
            | "line"
            | "polyline"
            | "polygon"
            | "text"
            | "tspan"
    )
}

impl Intake {
    fn visit(&mut self, node: NodeRef<'_, Node>, depth: usize, svg: bool) -> Result<(), String> {
        // The parser adds html and body around fragments.
        if depth > MAX_DEPTH + 2 && node.value().is_element() {
            return Err(
                "This HTML has more than 64 nested elements. Copy a smaller section.".into(),
            );
        }
        let mut close = None;
        let mut svg = svg;
        match node.value() {
            Node::Document => {}
            Node::Text(text) => {
                if text.contains('{') && text.contains('}') {
                    return Err(COMPONENT.into());
                }
                escape(&mut self.clean.html, text);
            }
            Node::Element(el) => {
                let tag = el.name();
                svg |= tag == "svg";
                let allowed = if svg { svg_tag(tag) } else { html_tag(tag) };
                if matches!(tag, "head" | "body" | "html") {
                    for (name, _) in el.attrs() {
                        self.omit(name);
                    }
                } else if tag == "style" && !svg {
                    if el.attr("media").is_some()
                        || el.attr("type").is_some_and(|t| t != "text/css")
                    {
                        note(
                            &mut self.clean.skipped,
                            "Conditional or non-CSS style block",
                        );
                    } else {
                        for child in node.children() {
                            if let Node::Text(text) = child.value() {
                                let sheet = self.styles(text, false)?;
                                self.clean.css.push_str(&sheet);
                                self.clean.css.push('\n');
                            }
                        }
                    }
                    return Ok(());
                } else if allowed {
                    if self.elements >= MAX_ELEMENTS || el.attrs().take(65).count() > 64 {
                        return Err(TOO_LARGE.into());
                    }
                    if el.attrs().any(|(name, value)| {
                        matches!(name, "classname" | "htmlfor" | "dangerouslysetinnerhtml")
                            || name.starts_with('{')
                            || value.trim_start().starts_with('{')
                    }) {
                        return Err(COMPONENT.into());
                    }
                    let mut image = None;
                    if tag == "img" {
                        image = el.attr("src").and_then(|src| self.raster(src));
                        if image.is_none() {
                            note(
                                &mut self.clean.blocked,
                                "External, invalid or oversized image",
                            );
                            return Ok(());
                        }
                    }
                    self.elements += 1;
                    self.clean.html.push('<');
                    self.clean.html.push_str(tag);
                    if let Some(data) = image {
                        self.clean.html.push_str(" src=\"");
                        self.clean.html.push_str(&data);
                        self.clean.html.push('"');
                    }
                    for (name, value) in el.attrs() {
                        if tag == "img" && name == "src" {
                            continue;
                        }
                        self.attribute(tag, name, value, svg)?;
                    }
                    self.clean.html.push('>');
                    if !matches!(tag, "img" | "input" | "hr" | "br" | "wbr") {
                        close = Some(tag);
                    }
                } else if matches!(tag, "form" | "picture") && !svg {
                    note(&mut self.clean.blocked, tag);
                } else {
                    note(&mut self.clean.blocked, tag);
                    return Ok(());
                }
            }
            _ => return Ok(()),
        }
        for child in node.children() {
            self.visit(child, depth + 1, svg)?;
        }
        if let Some(tag) = close {
            self.clean.html.push_str("</");
            self.clean.html.push_str(tag);
            self.clean.html.push('>');
        }
        if self.clean.html.len() > MAX_OUTPUT {
            return Err(TOO_LARGE.into());
        }
        Ok(())
    }

    fn omit(&mut self, name: &str) {
        if name.starts_with("on")
            || matches!(
                name,
                "src"
                    | "srcset"
                    | "href"
                    | "ping"
                    | "action"
                    | "formaction"
                    | "poster"
                    | "background"
                    | "srcdoc"
                    | "xlink:href"
            )
        {
            note(&mut self.clean.blocked, name);
        } else {
            note(&mut self.clean.skipped, name);
        }
    }

    fn attribute(&mut self, tag: &str, name: &str, value: &str, svg: bool) -> Result<(), String> {
        let owned;
        let value: &str = match name {
            "class" => {
                for class in value.split_ascii_whitespace() {
                    let grid = class.starts_with("grid-cols-[");
                    let limit = if grid { 4096 } else { 128 };
                    if class.len() > limit {
                        note(
                            &mut self.clean.skipped,
                            &format!("Class name over {limit} bytes"),
                        );
                        continue;
                    }
                    self.classes.insert(class.to_owned());
                    if self.classes.len() > 1024 {
                        return Err(TOO_LARGE.into());
                    }
                }
                value
            }
            "style" => {
                owned = self.styles(value, true)?;
                &owned
            }
            "id" | "title" | "lang" | "dir" | "hidden" | "role" | "aria-label" => value,
            "width" | "height" if !svg => value,
            "alt" if tag == "img" => value,
            "colspan" | "rowspan" if matches!(tag, "td" | "th") => value,
            "value" | "min" | "max" | "placeholder" | "checked" | "disabled" if !svg => value,
            "type"
                if tag == "input"
                    && matches!(value, "text" | "checkbox" | "radio" | "button" | "number") =>
            {
                value
            }
            "viewBox" | "preserveAspectRatio" | "d" | "points" if svg => value,
            "x" | "y" | "dx" | "dy" | "x1" | "x2" | "y1" | "y2" | "cx" | "cy" | "rx" | "ry"
            | "r" | "width" | "height" | "fill" | "stroke" | "stroke-width" | "stroke-linecap"
            | "stroke-linejoin" | "stroke-dasharray" | "stroke-dashoffset" | "stroke-opacity"
            | "fill-opacity" | "fill-rule" | "opacity" | "transform" | "color" | "font-size"
            | "text-anchor"
                if svg =>
            {
                let mut tokens = ParserInput::new(value);
                if safe_css(&mut Parser::new(&mut tokens), 0).is_err() {
                    note(&mut self.clean.blocked, name);
                    return Ok(());
                }
                value
            }
            _ => {
                self.omit(name);
                return Ok(());
            }
        };
        self.clean.html.push(' ');
        self.clean.html.push_str(name);
        self.clean.html.push_str("=\"");
        escape(&mut self.clean.html, value);
        self.clean.html.push('"');
        Ok(())
    }

    fn raster(&mut self, value: &str) -> Option<String> {
        let (header, bytes) = value.split_once(',')?;
        let format = match header {
            "data:image/png;base64" => ImageFormat::Png,
            "data:image/jpeg;base64" => ImageFormat::Jpeg,
            _ => return None,
        };
        self.images += 1;
        if self.images > 32 {
            return None;
        }
        let bytes = STANDARD.decode(bytes).ok()?;
        let mut reader = ImageReader::with_format(Cursor::new(bytes), format);
        let mut limits = Limits::default();
        limits.max_image_width = Some(4096);
        limits.max_image_height = Some(4096);
        limits.max_alloc = Some(64 * 1024 * 1024);
        reader.limits(limits);
        let decoder = reader.into_decoder().ok()?;
        let (w, h) = decoder.dimensions();
        let pixels = u64::from(w) * u64::from(h);
        if pixels == 0 || pixels > MAX_PIXELS - self.pixels {
            return None;
        }
        self.pixels += pixels;
        // Only pass the decoded frame on. Discard metadata, trailing data and animation.
        let image = DynamicImage::from_decoder(decoder).ok()?.into_rgba8();
        let mut png = Cursor::new(Vec::new());
        image.write_to(&mut png, ImageFormat::Png).ok()?;
        if png.position() > MAX_OUTPUT.saturating_sub(self.clean.html.len()) as u64 * 3 / 4 {
            return None;
        }
        Some(format!(
            "data:image/png;base64,{}",
            STANDARD.encode(png.into_inner())
        ))
    }

    fn styles(&mut self, source: &str, inline: bool) -> Result<String, String> {
        self.css_bytes += source.len();
        if self.css_bytes > MAX_CSS {
            return Err(TOO_LARGE.into());
        }
        let mut tokens = ParserInput::new(source);
        let input = &mut Parser::new(&mut tokens);
        let mut css = Css::default();
        let result = if inline {
            css.body(input)
        } else {
            let rules = StyleSheetParser::new(input, &mut css);
            let mut out = String::new();
            for rule in rules {
                match rule {
                    Ok(rule) => out.push_str(&rule),
                    Err(_) => note(&mut self.clean.skipped, "CSS rule"),
                }
            }
            out
        };
        if css.blocked {
            note(
                &mut self.clean.blocked,
                "CSS resource or unsupported function",
            );
        }
        if css.skipped {
            note(&mut self.clean.skipped, "CSS declaration or nested rule");
        }
        Ok(result)
    }
}

fn escape(out: &mut String, text: &str) {
    for ch in text.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            _ => out.push(ch),
        }
    }
}

fn note(list: &mut Vec<String>, name: &str) {
    if list.len() > 64 {
        return;
    }
    let item: String = name.chars().take(128).collect();
    if list.contains(&item) {
        return;
    }
    if list.len() < 64 {
        list.push(item);
    } else {
        list.push("Additional items omitted".into());
    }
}

#[derive(Default)]
struct Css {
    depth: usize,
    blocked: bool,
    skipped: bool,
}

impl Css {
    fn body(&mut self, input: &mut Parser<'_, '_>) -> String {
        let mut out = String::new();
        let mut skipped = false;
        for item in RuleBodyParser::new(input, self) {
            match item {
                Ok(css) => out.push_str(&css),
                Err(_) => skipped = true,
            }
        }
        self.skipped |= skipped;
        out
    }

    fn checked<'i>(&mut self, input: &mut Parser<'i, '_>) -> Result<&'i str, ParseError<'i, ()>> {
        let start = input.position();
        if safe_css(input, 0).is_err() || input.slice_from(start).contains('<') {
            self.blocked = true;
            return Err(input.new_custom_error(()));
        }
        Ok(input.slice_from(start))
    }
}

impl<'i> RuleBodyItemParser<'i, String, ()> for Css {
    fn parse_declarations(&self) -> bool {
        true
    }
    fn parse_qualified(&self) -> bool {
        self.depth > 0
    }
}

impl<'i> AtRuleParser<'i> for Css {
    type Prelude = ();
    type AtRule = String;
    type Error = ();

    fn parse_prelude<'t>(
        &mut self,
        name: CowRcStr<'i>,
        input: &mut Parser<'i, 't>,
    ) -> Result<(), ParseError<'i, ()>> {
        self.blocked |= matches!(
            name.to_ascii_lowercase().as_str(),
            "import" | "font-face" | "namespace"
        );
        Err(input.new_custom_error(()))
    }
}

impl<'i> QualifiedRuleParser<'i> for Css {
    type Prelude = &'i str;
    type QualifiedRule = String;
    type Error = ();

    fn parse_prelude<'t>(
        &mut self,
        input: &mut Parser<'i, 't>,
    ) -> Result<&'i str, ParseError<'i, ()>> {
        if self.depth >= 12 {
            return Err(input.new_custom_error(()));
        }
        self.checked(input)
    }

    fn parse_block<'t>(
        &mut self,
        selector: &'i str,
        _: &ParserState,
        input: &mut Parser<'i, 't>,
    ) -> Result<String, ParseError<'i, ()>> {
        self.depth += 1;
        let body = self.body(input);
        self.depth -= 1;
        Ok(format!("{selector}{{{body}}}\n"))
    }
}

impl<'i> DeclarationParser<'i> for Css {
    type Declaration = String;
    type Error = ();

    fn parse_value<'t>(
        &mut self,
        name: CowRcStr<'i>,
        input: &mut Parser<'i, 't>,
        _: &ParserState,
    ) -> Result<String, ParseError<'i, ()>> {
        if !name
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'_' | b'-'))
        {
            return Err(input.new_custom_error(()));
        }
        let value = self.checked(input)?;
        Ok(format!("{name}:{value};"))
    }
}

// Check decoded function names at every nesting level, including var() fallbacks
// and custom properties. Some image functions accept a bare string as a URL.
fn safe_css<'i>(input: &mut Parser<'i, '_>, depth: usize) -> Result<(), ParseError<'i, ()>> {
    if depth > 16 {
        return Err(input.new_custom_error(()));
    }
    loop {
        let start = input.position();
        let Ok(token) = input.next_including_whitespace_and_comments() else {
            return Ok(());
        };
        match token {
            // CSS accepts an unfinished string or comment at EOF. It must not swallow a
            // delimiter or change the meaning of the next style block when sheets are joined.
            Token::QuotedString(_) | Token::Comment(_) => {
                let raw = input.slice_from(start);
                let closed = if raw.starts_with("/*") {
                    raw.len() >= 4 && raw.ends_with("*/")
                } else {
                    raw.len() >= 2
                        && !raw.contains('\\')
                        && raw.as_bytes().first() == raw.as_bytes().last()
                };
                if !closed {
                    return Err(input.new_custom_error(()));
                }
                continue;
            }
            Token::Function(name)
                if matches!(
                    name.to_ascii_lowercase().as_str(),
                    "var"
                        | "calc"
                        | "min"
                        | "max"
                        | "clamp"
                        | "repeat"
                        | "minmax"
                        | "fit-content"
                        | "rgb"
                        | "rgba"
                        | "hsl"
                        | "hsla"
                        | "hwb"
                        | "oklab"
                        | "oklch"
                        | "lab"
                        | "lch"
                        | "color"
                        | "color-mix"
                        | "linear-gradient"
                        | "radial-gradient"
                        | "conic-gradient"
                        | "repeating-linear-gradient"
                        | "repeating-radial-gradient"
                        | "repeating-conic-gradient"
                        | "translate"
                        | "translatex"
                        | "translatey"
                        | "translate3d"
                        | "rotate"
                        | "scale"
                        | "scalex"
                        | "scaley"
                        | "matrix"
                        | "skew"
                        | "skewx"
                        | "skewy"
                        | "blur"
                        | "brightness"
                        | "contrast"
                        | "drop-shadow"
                        | "saturate"
                        | "opacity"
                        | "circle"
                        | "ellipse"
                        | "inset"
                        | "polygon"
                        | "path"
                        | "is"
                        | "where"
                        | "not"
                        | "nth-child"
                        | "nth-of-type"
                ) => {}
            Token::ParenthesisBlock | Token::SquareBracketBlock => {}
            Token::Function(_)
            | Token::UnquotedUrl(_)
            | Token::AtKeyword(_)
            | Token::Delim('@' | '\\')
            | Token::CurlyBracketBlock => return Err(input.new_custom_error(())),
            t if t.is_parse_error() => return Err(input.new_custom_error(())),
            _ => continue,
        }
        input.parse_nested_block(|inner| safe_css(inner, depth + 1))?;
    }
}
