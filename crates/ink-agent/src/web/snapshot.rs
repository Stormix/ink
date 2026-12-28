//! The laid-out page as the browser reports it, including shadow trees and generated content.

use serde::Deserialize;
use serde_json::{Value, json};

use super::session::Area;

/// Computed styles to ask for. Lookups use these names.
const STYLES: &[&str] = &[
    "display",
    "visibility",
    "opacity",
    "overflow-x",
    "overflow-y",
    "transform",
    "rotate",
    "scale",
    "writing-mode",
    "clip-path",
    "mask-image",
    "filter",
    "backdrop-filter",
    "mix-blend-mode",
    "background-color",
    "background-image",
    "background-size",
    "background-position",
    "background-repeat",
    "background-clip",
    "box-shadow",
    "border-top-width",
    "border-right-width",
    "border-bottom-width",
    "border-left-width",
    "border-top-style",
    "border-right-style",
    "border-bottom-style",
    "border-left-style",
    "border-top-color",
    "border-right-color",
    "border-bottom-color",
    "border-left-color",
    "border-top-left-radius",
    "border-top-right-radius",
    "border-bottom-right-radius",
    "border-bottom-left-radius",
    "padding-top",
    "padding-right",
    "padding-bottom",
    "padding-left",
    "object-fit",
    "object-position",
    "color",
    "-webkit-text-fill-color",
    "font-family",
    "font-size",
    "font-weight",
    "font-style",
    "line-height",
    "letter-spacing",
    "text-align",
    "text-decoration-line",
    "text-shadow",
    "white-space-collapse",
    "direction",
    "position",
    "float",
    "vertical-align",
    "flex-direction",
    "flex-wrap",
    "justify-content",
    "align-items",
    "row-gap",
    "column-gap",
    "grid-template-columns",
    "grid-column-start",
    "grid-column-end",
    "grid-row-start",
    "grid-row-end",
    "min-width",
    "max-width",
    "min-height",
    "max-height",
];

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Raw {
    documents: Vec<RawDocument>,
    strings: Vec<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct RawDocument {
    nodes: RawNodes,
    layout: RawLayout,
    text_boxes: RawTextBoxes,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct RawNodes {
    parent_index: Vec<i64>,
    node_type: Vec<i64>,
    node_name: Vec<i64>,
    backend_node_id: Vec<i64>,
    attributes: Vec<Vec<i64>>,
    #[serde(default)]
    text_value: Rare,
    #[serde(default)]
    input_value: Rare,
    #[serde(default)]
    pseudo_type: Rare,
    #[serde(default, rename = "currentSourceURL")]
    current_source_url: Rare,
}

#[derive(Default, Deserialize)]
struct Rare {
    index: Vec<usize>,
    value: Vec<i64>,
}

impl Rare {
    fn get(&self, node: usize) -> Option<i64> {
        let at = self.index.iter().position(|index| *index == node)?;
        self.value.get(at).copied()
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct RawLayout {
    node_index: Vec<usize>,
    styles: Vec<Vec<i64>>,
    bounds: Vec<[f64; 4]>,
    text: Vec<i64>,
    paint_orders: Vec<i64>,
    offset_rects: Vec<Vec<f64>>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct RawTextBoxes {
    layout_index: Vec<usize>,
    bounds: Vec<[f64; 4]>,
    start: Vec<usize>,
    length: Vec<usize>,
}

/// One line of a text, in page coordinates.
pub struct TextLine {
    pub area: Area,
    pub text: String,
    /// The text ran on without a space or line break into this line.
    pub joined: bool,
    pub broken: bool,
}

/// A laid-out element, pseudo-element or text. Indices refer to other boxes.
pub struct LayoutBox {
    node: usize,
    pub parent: Option<usize>,
    /// In painting order.
    pub children: Vec<usize>,
    pub area: Area,
    /// Size before transforms, rounded to pixels.
    pub plain: Option<(f64, f64)>,
    pub text: bool,
    pub lines: Vec<TextLine>,
    /// White space after the last line was left out, as it is where a line wraps.
    pub trails: bool,
}

pub struct Snapshot {
    raw: RawDocument,
    strings: Vec<String>,
    pub boxes: Vec<LayoutBox>,
    /// Where each node is among the elements of the page, as `ink.styles()` names them.
    paths: Vec<Option<String>>,
}

pub fn request() -> Value {
    json!({ "computedStyles": STYLES, "includePaintOrder": true, "includeDOMRects": true })
}

impl Snapshot {
    /// `sharpness` is how many screen pixels the browser draws for one pixel of the page. Boxes
    /// come in screen pixels, while styles and everything else about the page count page pixels.
    pub fn read(value: Value, sharpness: f64) -> Option<Self> {
        let mut raw: Raw = serde_json::from_value(value).ok()?;
        if raw.documents.is_empty() {
            return None;
        }
        if sharpness > 0. && sharpness != 1. {
            let document = &mut raw.documents[0];
            let boxes = document.layout.bounds.iter_mut();
            for side in boxes.chain(&mut document.text_boxes.bounds).flatten() {
                *side /= sharpness;
            }
        }
        let mut snapshot = Self {
            raw: raw.documents.swap_remove(0),
            strings: raw.strings,
            boxes: Vec::new(),
            paths: Vec::new(),
        };
        snapshot.paths = snapshot.name_elements();
        snapshot.link()?;
        snapshot.split_lines();
        Some(snapshot)
    }

    fn link(&mut self) -> Option<()> {
        let layout = &self.raw.layout;
        let nodes = &self.raw.nodes;
        let mut first = vec![None; nodes.parent_index.len()];
        for (index, node) in layout.node_index.iter().enumerate() {
            let node = *node;
            let slot = *first.get(node)?;
            let has_text = !self.string(*layout.text.get(index)?).is_empty();
            // Generated content has a second entry of its own for its text.
            let parent = slot.or_else(|| {
                let mut at = nodes.parent_index[node];
                while let Ok(up) = usize::try_from(at) {
                    if let Some(found) = first[up] {
                        return Some(found);
                    }
                    at = nodes.parent_index[up];
                }
                None
            });
            first[node].get_or_insert(index);
            let [x, y, width, height] = *layout.bounds.get(index)?;
            let plain = match layout.offset_rects.get(index).map(Vec::as_slice) {
                Some([_, _, w, h]) if *w > 0. && *h > 0. => Some((*w, *h)),
                _ => None,
            };
            self.boxes.push(LayoutBox {
                node,
                parent,
                children: Vec::new(),
                area: Area {
                    x,
                    y,
                    width,
                    height,
                },
                plain,
                text: has_text || nodes.node_type.get(node) == Some(&3),
                lines: Vec::new(),
                trails: false,
            });
        }
        for index in 0..self.boxes.len() {
            if let Some(parent) = self.boxes[index].parent {
                self.boxes[parent].children.push(index);
            }
        }
        let orders = &self.raw.layout.paint_orders;
        for at in 0..self.boxes.len() {
            let mut children = std::mem::take(&mut self.boxes[at].children);
            children.sort_by_key(|child| orders.get(*child).copied().unwrap_or_default());
            self.boxes[at].children = children;
        }
        Some(())
    }

    /// Counts each element among its element siblings, down from the root. Generated content and
    /// shadow trees have no place in that count, so they have no name.
    fn name_elements(&self) -> Vec<Option<String>> {
        let nodes = &self.raw.nodes;
        let mut paths: Vec<Option<String>> = vec![None; nodes.parent_index.len()];
        let mut counts = vec![0_usize; paths.len()];
        for node in 0..paths.len() {
            let element = nodes.node_type.get(node) == Some(&1);
            if !element || nodes.pseudo_type.get(node).is_some() {
                continue;
            }
            let Ok(parent) = usize::try_from(nodes.parent_index[node]) else {
                continue;
            };
            let Some(count) = counts.get_mut(parent) else {
                continue;
            };
            let place = *count;
            *count += 1;
            paths[node] = match (&paths[parent], nodes.node_type.get(parent)) {
                (_, Some(9)) => Some(String::new()),
                (Some(above), _) if above.is_empty() => Some(place.to_string()),
                (Some(above), _) => Some(format!("{above}.{place}")),
                (None, _) => None,
            };
        }
        paths
    }

    fn split_lines(&mut self) {
        let mut text: (usize, Vec<u16>) = (usize::MAX, Vec::new());
        let mut end = 0;
        let space = |units: &[u16]| units.iter().any(|unit| matches!(*unit, 9 | 10 | 13 | 32));
        for index in 0..self.raw.text_boxes.layout_index.len() {
            let boxes = &self.raw.text_boxes;
            let at = boxes.layout_index[index];
            let (Some(start), Some(length), Some(bounds)) = (
                boxes.start.get(index).copied(),
                boxes.length.get(index).copied(),
                boxes.bounds.get(index).copied(),
            ) else {
                return;
            };
            if at >= self.boxes.len() {
                return;
            }
            if text.0 != at {
                if let Some(last) = self.boxes.get_mut(text.0) {
                    last.trails = space(text.1.get(end..).unwrap_or_default());
                }
                let string = self.raw.layout.text.get(at).copied().unwrap_or(-1);
                text = (at, self.string(string).encode_utf16().collect());
                end = 0;
            }
            let units = &text.1;
            let stop = (start + length).min(units.len());
            let start = start.min(stop);
            let gap = units.get(end..start).unwrap_or_default();
            let mut line = String::from_utf16_lossy(&units[start..stop]);
            if self.style(at, "white-space-collapse") == "collapse" {
                line = collapse(&line);
            }
            let line = TextLine {
                area: Area {
                    x: bounds[0],
                    y: bounds[1],
                    width: bounds[2],
                    height: bounds[3],
                },
                text: line.trim_end_matches(['\r', '\n']).to_owned(),
                joined: gap.is_empty(),
                broken: gap.contains(&u16::from(b'\n'))
                    && self.style(at, "white-space-collapse") != "collapse",
            };
            end = stop;
            self.boxes[at].lines.push(line);
        }
        if let Some(last) = self.boxes.get_mut(text.0) {
            last.trails = space(text.1.get(end..).unwrap_or_default());
        }
    }

    fn string(&self, index: i64) -> &str {
        usize::try_from(index)
            .ok()
            .and_then(|index| self.strings.get(index))
            .map_or("", String::as_str)
    }

    pub fn style(&self, at: usize, name: &str) -> &str {
        let column = STYLES.iter().position(|style| *style == name);
        debug_assert!(column.is_some(), "{name} is not captured");
        column
            .and_then(|column| self.raw.layout.styles.get(at)?.get(column))
            .map_or("", |index| self.string(*index))
    }

    /// Every distinct computed value, to find the colors in them.
    pub fn values(&self) -> impl Iterator<Item = &str> {
        let mut indices: Vec<_> = self.raw.layout.styles.iter().flatten().copied().collect();
        indices.sort_unstable();
        indices.dedup();
        indices.into_iter().map(|index| self.string(index))
    }

    /// The element's name in upper case, or as written for SVG.
    pub fn tag(&self, at: usize) -> &str {
        let name = self.raw.nodes.node_name.get(self.boxes[at].node);
        self.string(name.copied().unwrap_or(-1))
    }

    pub fn pseudo(&self, at: usize) -> Option<&str> {
        let kind = self.raw.nodes.pseudo_type.get(self.boxes[at].node)?;
        Some(self.string(kind))
    }

    pub fn attribute(&self, at: usize, name: &str) -> Option<&str> {
        self.raw
            .nodes
            .attributes
            .get(self.boxes[at].node)?
            .chunks_exact(2)
            .find(|pair| self.string(pair[0]) == name)
            .map(|pair| self.string(pair[1]))
    }

    /// What a form field contains.
    pub fn value(&self, at: usize) -> &str {
        let node = self.boxes[at].node;
        let nodes = &self.raw.nodes;
        let value = nodes
            .input_value
            .get(node)
            .or_else(|| nodes.text_value.get(node));
        self.string(value.unwrap_or(-1))
    }

    pub fn source(&self, at: usize) -> &str {
        let source = self.raw.nodes.current_source_url.get(self.boxes[at].node);
        self.string(source.unwrap_or(-1))
    }

    pub fn backend(&self, at: usize) -> i64 {
        let ids = &self.raw.nodes.backend_node_id;
        ids.get(self.boxes[at].node).copied().unwrap_or_default()
    }

    pub fn find(&self, backend: i64) -> Option<usize> {
        (0..self.boxes.len()).find(|at| self.backend(*at) == backend)
    }

    pub fn find_tag(&self, tag: &str) -> Option<usize> {
        (0..self.boxes.len()).find(|at| self.tag(*at) == tag)
    }

    /// The name `ink.styles()` gives this element, if it has one.
    pub fn path(&self, at: usize) -> Option<&str> {
        self.paths.get(self.boxes[at].node)?.as_deref()
    }

    /// The children as the page lists them, which is the order its text reads in.
    pub fn in_order(&self, at: usize) -> Vec<usize> {
        let mut children = self.boxes[at].children.clone();
        children.sort_unstable();
        children
    }

    pub fn ancestors(&self, at: usize) -> impl Iterator<Item = usize> + '_ {
        std::iter::successors(self.boxes[at].parent, |at| self.boxes[*at].parent)
    }
}

fn collapse(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        if !matches!(c, ' ' | '\t' | '\n' | '\r') {
            out.push(c);
        } else if !out.ends_with(' ') {
            out.push(' ');
        }
    }
    out
}
