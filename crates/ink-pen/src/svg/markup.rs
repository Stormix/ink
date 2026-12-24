//! Remembers what each SVG element was before `usvg` reduces it to paths.

use crate::report::Report;
use std::collections::HashMap;
use std::fmt::Write;
use usvg::roxmltree::{Document, Node, ParsingOptions};

const MAX_NODES: u32 = 500_000;
const MARK: &str = "ink-import-";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tag {
    Group,
    Rectangle,
    Ellipse,
    Path,
    Image,
    Text,
}

impl Tag {
    fn of(name: &str) -> Option<Self> {
        Some(match name {
            "g" | "use" | "svg" => Self::Group,
            "rect" => Self::Rectangle,
            "circle" | "ellipse" => Self::Ellipse,
            "path" | "line" | "polyline" | "polygon" => Self::Path,
            "image" => Self::Image,
            "text" => Self::Text,
            _ => return None,
        })
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Group => "Group",
            Self::Rectangle => "Rectangle",
            Self::Ellipse => "Ellipse",
            Self::Path => "Path",
            Self::Image => "Image",
            Self::Text => "Text",
        }
    }
}

pub struct Element {
    pub tag: Tag,
    pub name: String,
    pub link: Option<String>,
}

/// Gives every drawn element an ID, which `usvg` carries through, and lists them by it.
pub fn annotate(
    text: &str,
    report: &mut Report,
) -> Result<(String, HashMap<String, Element>), String> {
    let options = ParsingOptions {
        allow_dtd: true,
        nodes_limit: MAX_NODES,
        ..ParsingOptions::default()
    };
    let document = Document::parse_with_options(text, options)
        .map_err(|error| format!("The SVG cannot be read: {error}"))?;
    let mut elements = HashMap::new();
    let mut out = String::with_capacity(text.len() + text.len() / 8);
    let mut copied = 0;
    for node in document.descendants().filter(Node::is_element) {
        let kind = node.tag_name().name();
        match kind {
            "foreignObject" => report.note("Embedded HTML (foreignObject) was left out"),
            "script" => report.note("Scripts were left out"),
            _ if kind.starts_with("animate") || kind == "set" => {
                report.note("Animations were left out");
            }
            _ => {}
        }
        if node.attribute("display") == Some("none") {
            report.note("Elements with display: none were left out");
        }
        let Some(tag) = Tag::of(kind) else { continue };
        let id = match node.attribute("id").filter(|id| !id.is_empty()) {
            Some(id) => id.to_owned(),
            None => {
                let start = node.range().start;
                // Text that comes from an entity has no place of its own in the markup.
                let Some(rest) = text.get(start..).filter(|rest| rest.starts_with('<')) else {
                    continue;
                };
                if start < copied || node.has_attribute("id") {
                    continue;
                }
                let length = rest
                    .find(|c: char| c.is_whitespace() || matches!(c, '/' | '>'))
                    .unwrap_or(rest.len());
                let id = format!("{MARK}{}", elements.len());
                out.push_str(&text[copied..start + length]);
                let _ = write!(out, " id=\"{id}\"");
                copied = start + length;
                id
            }
        };
        let link = node
            .ancestors()
            .filter(|parent| parent.tag_name().name() == "a")
            .find_map(|parent| {
                parent
                    .attributes()
                    .find(|attribute| attribute.name() == "href")
            })
            .map(|attribute| attribute.value().to_owned());
        elements.entry(id).or_insert(Element {
            tag,
            name: name(node, tag),
            link,
        });
    }
    out.push_str(&text[copied..]);
    Ok((out, elements))
}

fn name(node: Node<'_, '_>, tag: Tag) -> String {
    let label = node
        .attributes()
        .find(|attribute| {
            attribute.name() == "label"
                && attribute
                    .namespace()
                    .is_some_and(|space| space.contains("inkscape"))
        })
        .map(|attribute| attribute.value());
    let title = || {
        node.children()
            .find(|child| child.tag_name().name() == "title")
            .and_then(|title| title.text())
    };
    let name = label
        .or_else(|| node.attribute("data-name"))
        .or_else(title)
        .or_else(|| node.attribute("id"))
        .map(str::trim)
        .filter(|name| !name.is_empty());
    match name {
        Some(name) => name.chars().take(200).collect(),
        None => tag.label().to_owned(),
    }
}
