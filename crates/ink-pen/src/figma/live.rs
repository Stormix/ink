//! Converts the layers that the Ink plugin in Figma sends into a new document.
//!
//! The plugin in `apps/figma-plugin` reports what Figma's plugin API says about each layer, and
//! everything about Ink is decided here. Layer IDs come from Figma's own, so the same layer gets
//! the same ID in every sync.

use super::layers::{self, MAX_DEPTH, MAX_LAYERS};
use super::outgoing::{Done, Stay};
use crate::report::Report;
use crate::{files, paint, place, stack};
use base64::{Engine as _, engine::general_purpose::STANDARD};
use ink_model as ink;
use ink_model::{Document, Kind, Node, Page, Sizing};
use kurbo::{Affine, BezPath, Rect};
use serde::Deserialize;
use std::collections::{BTreeMap, BTreeSet};

/// Goes up when the plugin and Ink no longer understand each other.
pub const VERSION: u32 = 5;

#[derive(Deserialize)]
struct Payload {
    file: String,
    /// The plugin leaves a name of its own in the file, because Figma keeps the real one to itself.
    #[serde(rename = "fileId")]
    file_id: String,
    page: String,
    #[serde(rename = "pageId")]
    page_id: String,
    /// Ink's ID of a page that came from there.
    #[serde(default, rename = "pageInk")]
    page_ink: Option<String>,
    /// Every layer directly on the page, from back to front, when `layers` has only some of them.
    #[serde(default)]
    order: Option<Vec<Root>>,
    layers: Vec<Layer>,
    /// What the plugin made of the edits that Ink answered with, once it is done with them.
    #[serde(default)]
    settled: Option<Settled>,
    /// Only when the plugin keeps both sides the same by itself.
    #[serde(default)]
    live: Option<Auto>,
    /// Base64 by Figma's image hash.
    #[serde(default)]
    images: BTreeMap<String, String>,
    /// Ink's IDs of images that came from there, by Figma's hash.
    #[serde(default, rename = "imageNames")]
    image_names: BTreeMap<String, String>,
}

#[derive(Deserialize)]
struct Root {
    id: String,
    #[serde(default)]
    ink: Option<String>,
}

/// What a sync that nobody pressed a button for brings.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Auto {
    /// Everything that is kept the same.
    All,
    /// Only the frames that changed in Figma.
    Changed,
}

#[derive(Debug, Deserialize)]
pub struct Settled {
    pub done: Vec<Done>,
    /// What Figma refused.
    pub failed: Vec<Stay>,
}

/// A layer in the plugin API's own terms. What the API calls mixed is left out.
#[derive(Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
struct Layer {
    id: String,
    /// The ID that a layer from Ink has there.
    ink: Option<String>,
    /// Ink has another kind of layer for this, such as an instance or an icon.
    keeps: Option<String>,
    name: String,
    r#type: String,
    visible: Option<bool>,
    locked: bool,
    opacity: Option<f64>,
    blend_mode: Option<String>,
    is_mask: bool,
    mask_type: Option<String>,
    /// The first two rows of the matrix that maps the layer onto the page.
    absolute_transform: Matrix,
    width: f64,
    height: f64,
    children: Vec<Layer>,

    fills: Vec<Paint>,
    strokes: Vec<Paint>,
    stroke_weight: Option<f64>,
    /// Top, right, bottom, left.
    stroke_weights: Option<[f64; 4]>,
    stroke_align: Option<String>,
    stroke_cap: Option<String>,
    stroke_join: Option<String>,
    dash_pattern: Vec<f64>,
    effects: Vec<Effect>,
    /// Top left, top right, bottom right, bottom left.
    corner_radii: Option<[f64; 4]>,
    corner_radius: Option<f64>,
    corner_smoothing: Option<f64>,
    clips_content: bool,
    arc_data: Option<Arc>,
    point_count: Option<u32>,
    paths: Vec<Outline>,

    layout_mode: Option<String>,
    layout_wrap: Option<String>,
    item_spacing: Option<f64>,
    counter_axis_spacing: Option<f64>,
    padding: Option<[f64; 4]>,
    primary_axis_align_items: Option<String>,
    counter_axis_align_items: Option<String>,
    strokes_included_in_layout: bool,
    item_reverse_z_index: bool,
    grid: Option<Grid>,
    layout_sizing_horizontal: Option<String>,
    layout_sizing_vertical: Option<String>,
    layout_positioning: Option<String>,
    min_width: Option<f64>,
    max_width: Option<f64>,
    min_height: Option<f64>,
    max_height: Option<f64>,
    /// The row and column a layer in a grid starts in, then how many of each it covers.
    grid_place: Option<[u16; 4]>,

    text: Option<Text>,
}

type Matrix = [[f64; 3]; 2];

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Grid {
    row_gap: f64,
    column_gap: f64,
    /// Whether the columns share the width equally.
    even_columns: bool,
    columns: u16,
}

#[derive(Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
struct Paint {
    r#type: String,
    visible: Option<bool>,
    opacity: Option<f64>,
    blend_mode: Option<String>,
    color: Option<Color>,
    gradient_transform: Option<Matrix>,
    gradient_stops: Vec<Stop>,
    image_hash: Option<String>,
    scale_mode: Option<String>,
    image_transform: Option<Matrix>,
    rotation: Option<f64>,
    /// Whether the image has color adjustments.
    filtered: bool,
}

#[derive(Clone, Copy, Deserialize)]
struct Color {
    r: f64,
    g: f64,
    b: f64,
    #[serde(default = "opaque")]
    a: f64,
}

fn opaque() -> f64 {
    1.
}

#[derive(Deserialize)]
struct Stop {
    color: Color,
    position: f64,
}

#[derive(Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
struct Effect {
    r#type: String,
    visible: Option<bool>,
    blend_mode: Option<String>,
    color: Option<Color>,
    offset: Offset,
    radius: Option<f64>,
    spread: Option<f64>,
}

#[derive(Default, Deserialize)]
struct Offset {
    x: f64,
    y: f64,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Arc {
    starting_angle: f64,
    ending_angle: f64,
    inner_radius: f64,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Outline {
    winding_rule: String,
    data: String,
}

#[derive(Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
struct Text {
    segments: Vec<Segment>,
    align_horizontal: String,
    align_vertical: String,
    auto_resize: String,
    paragraph_spacing: Option<f64>,
    paragraph_indent: Option<f64>,
}

/// Neighboring characters that look alike.
#[derive(Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
struct Segment {
    characters: String,
    font_family: String,
    font_style: String,
    font_weight: Option<f64>,
    font_size: f64,
    line_height: Measure,
    letter_spacing: Measure,
    text_decoration: String,
    text_case: String,
    link: Option<String>,
    fills: Vec<Paint>,
    list: Option<String>,
    indentation: u8,
}

/// A length in pixels, a percentage or, without a value, whatever the font says.
#[derive(Clone, Copy, Default, Deserialize)]
#[serde(default)]
struct Measure {
    value: Option<f64>,
    percent: bool,
}

/// How one stretch of text looks in Ink.
#[derive(Clone, PartialEq)]
struct Look {
    family: String,
    weight: u16,
    italic: bool,
    size: f32,
    spacing: f32,
    underline: bool,
    strikethrough: bool,
    small_caps: bool,
}

/// What a layer needs to know about the one around it.
#[derive(Clone, Copy)]
struct Parent {
    /// Maps the Figma page into the parent.
    from_page: Affine,
    direction: ink::Direction,
    depth: usize,
}

/// A page as the plugin sent it.
#[derive(Debug)]
pub struct Sent {
    /// Has just this page.
    pub document: Document,
    pub notes: Vec<String>,
    /// The same for every sync from one Figma file.
    pub file: String,
    /// Every layer directly on the page, from back to front, when the document has only some of them.
    pub order: Option<Vec<String>>,
    /// Figma's IDs of the layers, by Ink's.
    pub origins: BTreeMap<String, String>,
    /// Whether the page began in Ink.
    pub is_from_ink: bool,
    /// Layers that Ink has as something else, and what they are in Figma.
    pub kept: BTreeMap<String, String>,
    pub settled: Option<Settled>,
    pub live: Option<Auto>,
}

/// Turns one sync into a document with the layers on a single page.
pub fn import(json: &[u8]) -> Result<Sent, String> {
    #[derive(Deserialize)]
    struct Head {
        version: u32,
    }
    let unreadable = |error| format!("The Figma plugin sent something Ink can’t read: {error}");
    let head: Head = serde_json::from_slice(json).map_err(unreadable)?;
    if head.version != VERSION {
        return Err("The Figma plugin and Ink are from different versions. Update both".into());
    }
    let mut payload: Payload = serde_json::from_slice(json).map_err(unreadable)?;
    // Ink names a file after it.
    let file = std::mem::take(&mut payload.file_id);
    if !is_file(&file) {
        return Err("The Figma plugin didn’t say which file this is".into());
    }
    let page_ink = payload.page_ink.take().filter(|id| is_id(id));
    // A page that Ink is about to fill starts without layers.
    if payload.layers.is_empty() && page_ink.is_none() {
        return Err("Select something in Figma first".into());
    }

    let mut live = Live {
        nodes: BTreeMap::new(),
        assets: BTreeMap::new(),
        sent: std::mem::take(&mut payload.images),
        image_names: std::mem::take(&mut payload.image_names),
        report: Report::default(),
        is_from_ink: page_ink.is_some(),
        names: names(&payload.layers),
    };
    let parent = Parent {
        from_page: Affine::IDENTITY,
        direction: ink::Direction::Free,
        depth: 0,
    };
    let roots = live.children(&payload.layers, parent)?;
    if roots.is_empty() && page_ink.is_none() {
        return Err("The Figma selection has nothing that Ink can draw".into());
    }
    let mut document = Document {
        name: title(&payload.file, "Figma design"),
        ..Document::default()
    };
    let is_from_ink = page_ink.is_some();
    let page = Page {
        id: page_ink.unwrap_or_else(|| node_id(&payload.page_id)),
        name: title(&payload.page, "Page 1"),
    };
    for id in &roots {
        if let Some(node) = live.nodes.get_mut(id) {
            node.page_id.clone_from(&page.id);
        }
    }
    document.pages = vec![page];
    let order = payload.order.map(|order| {
        let ids = order.iter().map(|root| match &root.ink {
            Some(ink) if !live.names.contains_key(&root.id) && is_id(ink) => ink.clone(),
            _ => live.name(&root.id),
        });
        ids.collect()
    });
    let mut origins = BTreeMap::new();
    let mut kept = BTreeMap::new();
    each(&payload.layers, &mut |layer| {
        let id = live.id(layer);
        if live.nodes.contains_key(&id) {
            if let Some(keeps) = layer.keeps.as_ref().filter(|_| is_from_ink) {
                kept.insert(id.clone(), keeps.clone());
            }
            origins.insert(id, layer.id.clone());
        }
    });
    document.roots = roots;
    document.nodes = live.nodes;
    document.assets = live.assets;
    let refused = |error| format!("The Figma layers cannot be imported: {error}");
    document.validate().map_err(refused)?;
    let expanded = document.expanded().map_err(refused)?;
    crate::fonts::report_missing(&document, &expanded, &mut live.report);
    Ok(Sent {
        document,
        notes: live.report.lines(),
        file,
        order,
        origins,
        is_from_ink,
        kept,
        settled: payload.settled,
        live: payload.live,
    })
}

/// Whether the plugin could have given a file this name.
pub fn is_file(id: &str) -> bool {
    (1..=128).contains(&id.len()) && id.bytes().all(|b| b.is_ascii_alphanumeric())
}

fn title(name: &str, usual: &str) -> String {
    let name: String = name.trim().chars().take(200).collect();
    if name.is_empty() { usual.into() } else { name }
}

fn each<'a>(layers: &'a [Layer], see: &mut impl FnMut(&'a Layer)) {
    for layer in layers {
        see(layer);
        each(&layer.children, see);
    }
}

fn is_id(id: &str) -> bool {
    !id.trim().is_empty() && id.len() <= 256 && !id.contains('/') && !id.contains(char::is_control)
}

/// Ink's IDs of all layers. A layer from Ink keeps its own, unless Figma has the original too.
fn names(layers: &[Layer]) -> BTreeMap<String, String> {
    let mut names = BTreeMap::new();
    each(layers, &mut |layer| {
        names.insert(layer.id.clone(), node_id(&layer.id));
    });
    let mut taken: BTreeSet<String> = names.values().cloned().collect();
    each(layers, &mut |layer| {
        if let Some(ink) = layer.ink.as_ref().filter(|ink| is_id(ink))
            && taken.insert(ink.clone())
        {
            names.insert(layer.id.clone(), ink.clone());
        }
    });
    names
}

struct Live {
    /// Ink's IDs by Figma's.
    names: BTreeMap<String, String>,
    nodes: BTreeMap<String, Node>,
    assets: BTreeMap<String, ink::Asset>,
    sent: BTreeMap<String, String>,
    image_names: BTreeMap<String, String>,
    report: Report,
    is_from_ink: bool,
}

impl Live {
    fn name(&self, figma: &str) -> String {
        let known = self.names.get(figma).cloned();
        known.unwrap_or_else(|| node_id(figma))
    }

    fn id(&self, layer: &Layer) -> String {
        self.name(&layer.id)
    }

    fn add(&mut self, id: String, mut node: Node) -> Result<String, String> {
        if self.nodes.len() >= MAX_LAYERS {
            return Err(format!(
                "The selection has more than {MAX_LAYERS} layers. Send fewer at a time"
            ));
        }
        node.id.clone_from(&id);
        if self.nodes.insert(id.clone(), node).is_some() {
            return Err("The Figma plugin sent the same layer twice".into());
        }
        Ok(id)
    }

    fn children(&mut self, list: &[Layer], parent: Parent) -> Result<Vec<String>, String> {
        if parent.depth > MAX_DEPTH {
            return Err("The Figma layers are nested too deeply".into());
        }
        let mut out = Vec::new();
        // A mask covers the layers above it, which move into a clipping frame.
        let mut masked: Option<(String, Node)> = None;
        for layer in list {
            if layer.is_mask && layer.visible != Some(false) {
                if let Some((id, frame)) = masked.take() {
                    out.push(self.add(id, frame)?);
                }
                masked = Some((self.id(layer), self.mask(layer, parent)));
                continue;
            }
            match &mut masked {
                Some((_, frame)) => {
                    let inside = Parent {
                        from_page: place::space(frame).inverse() * parent.from_page,
                        direction: ink::Direction::Free,
                        ..parent
                    };
                    frame.children.extend(self.layer(layer, inside)?);
                }
                None => out.extend(self.layer(layer, parent)?),
            }
        }
        if let Some((id, frame)) = masked {
            out.push(self.add(id, frame)?);
        }
        Ok(out)
    }

    fn mask(&mut self, layer: &Layer, parent: Parent) -> Node {
        let mut frame = Node {
            name: title(&layer.name, "Mask"),
            kind: Kind::Frame,
            clip: true,
            ..Node::default()
        };
        self.place(&mut frame, layer, parent.from_page);
        let boxed = match layer.r#type.as_str() {
            "RECTANGLE" | "FRAME" => {
                corners(&mut frame, layer);
                true
            }
            "ELLIPSE" => {
                frame.radius = frame.width.min(frame.height) / 2.;
                (frame.width - frame.height).abs() < 0.01
            }
            _ => false,
        };
        let solid = layer.mask_type.as_deref() == Some("VECTOR")
            || layer
                .fills
                .iter()
                .any(|paint| paint.r#type == "SOLID" && paint.opacity.unwrap_or(1.) >= 1.);
        if !boxed || !solid {
            self.report.add(
                "Masks with other shapes or see-through parts became rectangles",
                &frame.name,
            );
        }
        frame
    }

    fn place(&mut self, node: &mut Node, layer: &Layer, from_page: Affine) {
        let side = |side: f64| if side.is_finite() { side.max(0.) } else { 0. };
        let bounds = Rect::new(0., 0., side(layer.width), side(layer.height));
        let to = from_page * matrix(&layer.absolute_transform);
        if !place::keeps_boxes(to) || !to.is_finite() {
            self.report
                .add("Skewed layers were straightened", &node.name);
        }
        let to = if to.is_finite() { to } else { Affine::IDENTITY };
        place::place(node, to, bounds);
    }

    fn layer(&mut self, layer: &Layer, parent: Parent) -> Result<Option<String>, String> {
        if !self.is_from_ink || layer.keeps.is_none() {
            return self.convert(layer, parent);
        }
        // Ink has the real layer, so nothing is lost by what Figma shows for it.
        let before = self.report.clone();
        let made = self.convert(layer, parent);
        self.report = before;
        made
    }

    fn convert(&mut self, layer: &Layer, parent: Parent) -> Result<Option<String>, String> {
        let mut node = Node {
            name: layer.name.chars().take(1000).collect(),
            visible: layer.visible != Some(false),
            locked: layer.locked,
            opacity: share(layer.opacity),
            ..Node::default()
        };
        self.place(&mut node, layer, parent.from_page);
        node.appearance.blend = self.blend(layer.blend_mode.as_deref(), &node.name);

        let mut holds = false;
        match layer.r#type.as_str() {
            "GROUP" => {
                node.kind = Kind::Group;
                (node.width_mode, node.height_mode) = (Sizing::Fit, Sizing::Fit);
                holds = true;
            }
            "FRAME" | "COMPONENT" | "COMPONENT_SET" | "INSTANCE" | "SECTION" => {
                node.kind = Kind::Frame;
                node.clip = layer.clips_content;
                node.component = layer.r#type == "COMPONENT";
                if layer.r#type == "INSTANCE" {
                    self.report
                        .add("Component instances became plain frames", &node.name);
                }
                corners(&mut node, layer);
                self.layout(&mut node, layer);
                holds = true;
            }
            "RECTANGLE" => corners(&mut node, layer),
            "ELLIPSE" => {
                node.kind = Kind::Ellipse;
                node.shape.arc = layer.arc_data.as_ref().and_then(arc);
            }
            "POLYGON" => {
                let sides = layer.point_count.unwrap_or(3).clamp(3, 128);
                node.shape.polygon = Some(ink::Polygon { sides });
                node.radius = length(layer.corner_radius).max(0.);
            }
            "LINE" => {
                node.kind = Kind::Path;
                let mut line = BezPath::new();
                line.move_to((0., 0.));
                line.line_to((layer.width, 0.));
                node.path = ink_paths::from_bez(&line);
            }
            "VECTOR" | "STAR" | "BOOLEAN_OPERATION" => {
                node.kind = Kind::Path;
                if layer.r#type == "BOOLEAN_OPERATION" {
                    self.report
                        .add("Boolean groups became single editable paths", &node.name);
                }
                if !outline(&mut node, layer) {
                    self.report
                        .missing("Shapes without an outline were left out", &node.name);
                    return Ok(None);
                }
            }
            "TEXT" => self.text(&mut node, layer),
            "SLICE" => return Ok(None),
            other => {
                let kind = other.to_lowercase().replace('_', " ");
                self.report.missing(
                    format!("Figma’s {kind} layers are not supported and were left out"),
                    &node.name,
                );
                return Ok(None);
            }
        }

        if node.kind != Kind::Group {
            self.paints(&mut node, layer);
        }
        self.effects(&mut node, layer);
        self.sizing(&mut node, layer, parent.direction);

        if holds {
            let inside = Parent {
                from_page: place::space(&node).inverse() * parent.from_page,
                direction: node.layout.direction,
                depth: parent.depth + 1,
            };
            node.children = self.children(&layer.children, inside)?;
            if node.kind == Kind::Group {
                if node.children.is_empty() {
                    return Ok(None);
                }
                layers::fit(&mut self.nodes, &mut node);
            }
        }
        self.add(self.id(layer), node).map(Some)
    }

    fn blend(&mut self, mode: Option<&str>, layer: &str) -> ink::Blend {
        match mode {
            None | Some("NORMAL" | "PASS_THROUGH") => ink::Blend::Normal,
            Some(mode) => {
                stack::blend(&mode.to_lowercase().replace('_', "-")).unwrap_or_else(|| {
                    self.report
                        .add("An unknown blend mode became normal", layer);
                    ink::Blend::Normal
                })
            }
        }
    }

    fn layout(&mut self, node: &mut Node, layer: &Layer) {
        let direction = match layer.layout_mode.as_deref() {
            Some("HORIZONTAL") => ink::Direction::Row,
            Some("VERTICAL") => ink::Direction::Column,
            Some("GRID") => ink::Direction::Grid,
            _ => return,
        };
        let padding = layer
            .padding
            .unwrap_or_default()
            .map(|side| length(Some(side)).max(0.));
        if direction == ink::Direction::Grid {
            // Ink fills equal columns in layer order.
            let Some(grid) = layer
                .grid
                .as_ref()
                .filter(|grid| grid.even_columns && in_order(&layer.children, grid.columns))
            else {
                self.report.add(
                    "Grids with uneven columns or empty cells keep their positions only",
                    &node.name,
                );
                return;
            };
            node.layout = ink::Layout {
                direction,
                gap: length(Some(grid.column_gap)),
                line_gap: Some(length(Some(grid.row_gap))),
                columns: Some(grid.columns),
                padding,
                ..ink::Layout::default()
            };
            return;
        }
        let wrap = layer.layout_wrap.as_deref() == Some("WRAP");
        node.layout = ink::Layout {
            direction,
            gap: length(layer.item_spacing),
            padding,
            justify: match layer.primary_axis_align_items.as_deref() {
                Some("CENTER") => ink::Align::Center,
                Some("MAX") => ink::Align::End,
                Some("SPACE_BETWEEN") => ink::Align::SpaceBetween,
                _ => ink::Align::Start,
            },
            align: match layer.counter_axis_align_items.as_deref() {
                Some("CENTER") => ink::Align::Center,
                Some("MAX") => ink::Align::End,
                Some("BASELINE") => {
                    self.report
                        .add("Baseline alignment became top alignment", &node.name);
                    ink::Align::Start
                }
                _ => ink::Align::Start,
            },
            wrap,
            line_gap: layer
                .counter_axis_spacing
                .filter(|_| wrap)
                .map(|gap| length(Some(gap))),
            ..ink::Layout::default()
        };
        node.flow.include_stroke = layer.strokes_included_in_layout;
        if layer.item_reverse_z_index {
            self.report
                .add("The first layer no longer overlaps the next", &node.name);
        }
    }

    /// How the layer sizes itself and takes part in the layout around it.
    fn sizing(&mut self, node: &mut Node, layer: &Layer, around: ink::Direction) {
        let limit = |side: Option<f64>| side.map(|side| length(Some(side)).max(0.));
        node.flow.min_width = limit(layer.min_width);
        node.flow.max_width = limit(layer.max_width);
        node.flow.min_height = limit(layer.min_height);
        node.flow.max_height = limit(layer.max_height);
        if layer.layout_positioning.as_deref() == Some("ABSOLUTE") {
            node.flow.absolute = around != ink::Direction::Free;
        }
        // Text and groups decide on their own whether they fit their content.
        let own = matches!(node.kind, Kind::Text | Kind::Group);
        let arranges = node.layout.direction != ink::Direction::Free;
        let fills = around != ink::Direction::Free && !node.flow.absolute;
        let mode = |figma: Option<&str>, now: Sizing| match figma {
            Some("HUG") if arranges => Sizing::Fit,
            Some("FILL") if fills => Sizing::Fill,
            _ if own => now,
            _ => Sizing::Fixed,
        };
        node.width_mode = mode(layer.layout_sizing_horizontal.as_deref(), node.width_mode);
        node.height_mode = mode(layer.layout_sizing_vertical.as_deref(), node.height_mode);
        if around == ink::Direction::Grid
            && let Some([_, _, rows, columns]) = layer.grid_place
        {
            node.flow.row_span = rows.clamp(1, 100);
            node.flow.column_span = columns.clamp(1, 100);
        }
    }

    fn paints(&mut self, node: &mut Node, layer: &Layer) {
        // A line without an area never shows its fill.
        let open = node.kind == Kind::Path
            && layer.paths.iter().all(|path| path.winding_rule == "NONE")
            && node.path.contours.iter().all(|contour| !contour.closed);
        if node.kind != Kind::Text && !open {
            let fills = self.stack(&layer.fills, &node.name);
            stack::set_fills(node, fills, &mut self.report);
        }
        if layer.strokes.is_empty() {
            return;
        }
        let strokes = self.stack(&layer.strokes, &node.name);
        let sides = layer
            .stroke_weights
            .map(|sides| sides.map(|side| length(Some(side)).max(0.)))
            .filter(|sides| sides.iter().any(|side| *side != sides[0]));
        let width = sides.map_or(length(layer.stroke_weight), |sides| {
            sides.into_iter().fold(0., f32::max)
        });
        stack::set_strokes(node, width, strokes, &mut self.report);
        let style = &mut node.appearance.stroke;
        style.sides = sides;
        style.align = Some(match layer.stroke_align.as_deref() {
            Some("INSIDE") => ink::StrokeAlign::Inside,
            Some("OUTSIDE") => ink::StrokeAlign::Outside,
            _ => ink::StrokeAlign::Center,
        });
        style.cap = match layer.stroke_cap.as_deref() {
            None | Some("NONE") => ink::Cap::Butt,
            Some("ROUND") => ink::Cap::Round,
            Some("SQUARE") => ink::Cap::Square,
            Some(_) => {
                self.report
                    .add("Arrowheads became plain line ends", &node.name);
                ink::Cap::Butt
            }
        };
        style.join = match layer.stroke_join.as_deref() {
            Some("ROUND") => ink::Join::Round,
            Some("BEVEL") => ink::Join::Bevel,
            _ => ink::Join::Miter,
        };
        style.dashes = layer
            .dash_pattern
            .iter()
            .take(32)
            .map(|dash| length(Some(*dash)).max(0.))
            .collect();
    }

    fn stack(&mut self, paints: &[Paint], layer: &str) -> Vec<ink::Paint> {
        paints
            .iter()
            .filter_map(|paint| self.paint(paint, layer))
            .collect()
    }

    fn paint(&mut self, paint: &Paint, layer: &str) -> Option<ink::Paint> {
        let mix = ink::Mix {
            visible: paint.visible != Some(false),
            opacity: share(paint.opacity),
            blend: self.blend(paint.blend_mode.as_deref(), layer),
        };
        if paint.filtered {
            self.report
                .add("Image color adjustments were left out", layer);
        }
        let source = match paint.r#type.as_str() {
            "SOLID" => ink::Source::Solid {
                color: hex(paint.color?),
            },
            "GRADIENT_LINEAR" => self.gradient(paint, ink::GradientShape::Linear, layer)?,
            "GRADIENT_RADIAL" => self.gradient(paint, ink::GradientShape::Radial, layer)?,
            "GRADIENT_ANGULAR" => self.gradient(paint, ink::GradientShape::Angular, layer)?,
            "GRADIENT_DIAMOND" => {
                let mut source = self.gradient(paint, ink::GradientShape::Radial, layer)?;
                if let ink::Source::Gradient { style, .. } = &mut source {
                    style.get_or_insert_default().diamond = true;
                }
                source
            }
            "IMAGE" => self.picture(paint, layer)?,
            other => {
                let name = other.to_lowercase();
                self.report
                    .missing(format!("Unsupported {name} fills were left out"), layer);
                return None;
            }
        };
        Some(ink::Paint::new(source, mix))
    }

    fn gradient(
        &mut self,
        paint: &Paint,
        shape: ink::GradientShape,
        layer: &str,
    ) -> Option<ink::Source> {
        let stops: Vec<ink::Stop> = paint
            .gradient_stops
            .iter()
            .map(|stop| ink::Stop {
                offset: share(Some(stop.position)),
                color: hex(stop.color),
            })
            .collect();
        let first = stops.first()?.color.clone();
        let transform = paint
            .gradient_transform
            .as_ref()
            .map_or(Affine::IDENTITY, matrix);
        let source = layers::gradient(shape, transform, stops);
        if source.is_none() {
            self.report.add(
                "A gradient that could not be placed became one color",
                layer,
            );
        }
        Some(source.unwrap_or(ink::Source::Solid { color: first }))
    }

    fn picture(&mut self, paint: &Paint, layer: &str) -> Option<ink::Source> {
        let Some(hash) = paint.image_hash.as_deref() else {
            self.report
                .missing("Images that Figma did not include were left out", layer);
            return None;
        };
        let asset = self.asset(hash, layer)?;
        let mut crop = None;
        let fit = match paint.scale_mode.as_deref() {
            Some("FIT") => ink::ImageFit::Contain,
            Some("CROP") => {
                crop = paint
                    .image_transform
                    .as_ref()
                    .map(matrix)
                    .filter(|to| *to != Affine::IDENTITY)
                    .map(layers::crop);
                if crop.is_some_and(|part| !part.valid()) {
                    crop = None;
                    self.report.add("An invalid image crop was dropped", layer);
                }
                ink::ImageFit::Stretch
            }
            Some("TILE") => {
                self.report
                    .add("Tiled images now cover their layer once", layer);
                ink::ImageFit::Cover
            }
            _ => ink::ImageFit::Cover,
        };
        if paint.rotation.is_some_and(|turn| turn != 0.) {
            self.report.add("Turned image fills are upright", layer);
        }
        Some(ink::Source::Image {
            asset,
            fit,
            crop,
            link: None,
            poster: None,
        })
    }

    fn asset(&mut self, hash: &str, layer: &str) -> Option<String> {
        let id = match self.image_names.get(hash).filter(|id| is_id(id)) {
            Some(ink) => ink.clone(),
            None => format!("fig-image-{}", hash.replace('/', "_")),
        };
        if self.assets.contains_key(&id) {
            return Some(id);
        }
        let Some(bytes) = self
            .sent
            .get(hash)
            .and_then(|text| STANDARD.decode(text).ok())
        else {
            self.report
                .missing("Images that Figma did not include were left out", layer);
            return None;
        };
        let Some(mime) = files::mime(&bytes) else {
            self.report
                .missing("GIF and other unsupported images were left out", layer);
            return None;
        };
        let asset = ink::Asset {
            mime: mime.into(),
            data: bytes.into(),
        };
        self.assets.insert(id.clone(), asset);
        Some(id)
    }

    fn effects(&mut self, node: &mut Node, layer: &Layer) {
        let mut out = Vec::new();
        for effect in &layer.effects {
            let blend = self.blend(effect.blend_mode.as_deref(), &node.name);
            let shadow = || ink::ShadowEffect {
                x: length(Some(effect.offset.x)),
                y: length(Some(effect.offset.y)),
                blur: length(effect.radius).max(0.),
                spread: length(effect.spread),
                color: effect.color.map_or("#00000040".into(), hex),
                opacity: 1.,
                blend,
            };
            let blur = ink::BlurEffect::even(length(effect.radius).max(0.));
            let kind = match effect.r#type.as_str() {
                "DROP_SHADOW" => ink::EffectKind::DropShadow(shadow()),
                "INNER_SHADOW" => ink::EffectKind::InnerShadow(shadow()),
                "LAYER_BLUR" => ink::EffectKind::LayerBlur(blur),
                "BACKGROUND_BLUR" => ink::EffectKind::BackdropBlur(blur),
                other => {
                    let name = other.to_lowercase().replace('_', " ");
                    self.report.missing(
                        format!("Unsupported {name} effects were left out"),
                        &node.name,
                    );
                    continue;
                }
            };
            out.push(ink::Effect {
                visible: effect.visible != Some(false),
                kind,
            });
        }
        stack::set_effects(node, out, &mut self.report);
    }

    fn text(&mut self, node: &mut Node, layer: &Layer) {
        node.kind = Kind::Text;
        let empty = Text::default();
        let text = layer.text.as_ref().unwrap_or(&empty);
        match text.auto_resize.as_str() {
            "WIDTH_AND_HEIGHT" => {
                (node.width_mode, node.height_mode) = (Sizing::Fit, Sizing::Fit);
            }
            "HEIGHT" => node.height_mode = Sizing::Fit,
            _ => {}
        }
        node.typography.align = match text.align_horizontal.as_str() {
            "CENTER" => ink::TextAlign::Center,
            "RIGHT" => ink::TextAlign::Right,
            "JUSTIFIED" => ink::TextAlign::Justify,
            _ => ink::TextAlign::Left,
        };
        node.typography.vertical_align = match text.align_vertical.as_str() {
            "CENTER" => ink::VerticalAlign::Middle,
            "BOTTOM" => ink::VerticalAlign::Bottom,
            _ => ink::VerticalAlign::Top,
        };
        node.typography.paragraph_spacing = length(text.paragraph_spacing).clamp(0., 4096.);
        if text.paragraph_indent.is_some_and(|indent| indent != 0.) {
            self.report
                .add("Paragraph indents were left out", &node.name);
        }

        let Some(first) = text.segments.first() else {
            return;
        };
        let base = look(first);
        node.font_family.clone_from(&base.family);
        node.font_weight = base.weight;
        node.font_size = base.size;
        node.typography.italic = base.italic;
        node.typography.letter_spacing = base.spacing;
        node.typography.underline = base.underline;
        node.typography.strikethrough = base.strikethrough;
        node.typography.small_caps = base.small_caps;
        node.typography.line_height = line_height(first);
        node.typography.link = first.link.clone().filter(|link| {
            ink::is_link(link) && text.segments.iter().all(|s| s.link == first.link)
        });
        let fills = self.stack(&first.fills, &node.name);
        stack::set_fills(node, fills.clone(), &mut self.report);

        let mut at = 0;
        let mut lists = Lists::default();
        for segment in &text.segments {
            let characters = self.cased(segment, &node.name);
            node.text.push_str(&characters);
            let start = at;
            at += u32::try_from(characters.encode_utf16().count()).unwrap_or(u32::MAX);
            if start == at {
                continue;
            }
            lists.read(segment, start, at);
            if line_height(segment) != node.typography.line_height {
                self.report
                    .add("Text with several line heights uses the first", &node.name);
            }
            if segment.link != first.link {
                self.report
                    .add("Links on part of a text were left out", &node.name);
            }
            let look = look(segment);
            let paints = self.stack(&segment.fills, &node.name);
            let color = (paints != fills)
                .then(|| self.color(&paints, &node.name))
                .flatten();
            if look != base || color.is_some() {
                node.typography
                    .spans
                    .push(span(start, at, &base, look, color));
            }
        }
        node.typography.lists = lists.done;
    }

    /// The one color a stretch of text can have.
    fn color(&mut self, paints: &[ink::Paint], layer: &str) -> Option<String> {
        let mut shown = paints.iter().filter(|paint| paint.visible);
        if let (Some(paint), None) = (shown.next_back(), shown.next())
            && let ink::Source::Solid { color } = &paint.source
        {
            return Some(paint::faded(color, paint.opacity));
        }
        self.report.add(
            "Gradients and images on part of a text use the layer’s fill",
            layer,
        );
        None
    }

    fn cased(&mut self, segment: &Segment, layer: &str) -> String {
        // Figma separates lines within a paragraph with a character that fonts lack.
        let text = segment.characters.replace('\u{2028}', "\n");
        let cased = match segment.text_case.as_str() {
            "UPPER" => text.to_uppercase(),
            "LOWER" => text.to_lowercase(),
            "TITLE" => {
                self.report.add("Title case was left out", layer);
                return text;
            }
            _ => return text,
        };
        self.report
            .add("Letter case settings changed the text itself", layer);
        cased
    }
}

/// Finds lists in the segments of a text. A list continues after a deeper one inside it.
#[derive(Default)]
struct Lists {
    done: Vec<ink::TextList>,
    /// Where the lists around the current paragraph are in `done`, outermost first.
    open: Vec<usize>,
}

impl Lists {
    fn read(&mut self, segment: &Segment, start: u32, end: u32) {
        let marker = match segment.list.as_deref() {
            Some("ORDERED") => ink::ListMarker::Number,
            Some("UNORDERED") => ink::ListMarker::Bullet,
            _ => return self.open.clear(),
        };
        let level = segment.indentation.clamp(1, 9) - 1;
        while let Some(last) = self.open.last().map(|at| &self.done[*at])
            && (last.level > level || last.level == level && last.marker != marker)
        {
            self.open.pop();
        }
        if let Some(&at) = self.open.last()
            && self.done[at].level == level
        {
            self.done[at].end = Some(end);
            return;
        }
        self.open.push(self.done.len());
        self.done.push(ink::TextList {
            start,
            end: Some(end),
            marker,
            level,
            ..ink::TextList::default()
        });
    }
}

fn look(segment: &Segment) -> Look {
    let (weight, italic) = layers::face(&segment.font_style);
    let size = (segment.font_size as f32).clamp(0.1, 4096.);
    let spacing = segment.letter_spacing;
    let spacing_length = length(spacing.value);
    Look {
        family: if segment.font_family.trim().is_empty() {
            "Inter".into()
        } else {
            segment.font_family.clone()
        },
        weight: segment
            .font_weight
            .map_or(weight, |weight| weight.clamp(1., 1000.) as u16),
        italic,
        size,
        spacing: if spacing.percent {
            spacing_length / 100. * size
        } else {
            spacing_length
        }
        .clamp(-4096., 4096.),
        underline: segment.text_decoration == "UNDERLINE",
        strikethrough: segment.text_decoration == "STRIKETHROUGH",
        small_caps: segment.text_case.starts_with("SMALL_CAPS"),
    }
}

fn line_height(segment: &Segment) -> Option<f32> {
    let value = segment.line_height.value? as f32;
    let times = if segment.line_height.percent {
        value / 100.
    } else {
        value / (segment.font_size as f32).clamp(0.1, 4096.)
    };
    times.is_finite().then(|| times.clamp(0.1, 100.))
}

fn span(start: u32, end: u32, base: &Look, look: Look, color: Option<String>) -> ink::TextSpan {
    fn other<T: PartialEq>(base: &T, own: T) -> Option<T> {
        (*base != own).then_some(own)
    }
    ink::TextSpan {
        start,
        end,
        color,
        font_family: other(&base.family, look.family),
        font_size: other(&base.size, look.size),
        font_weight: other(&base.weight, look.weight),
        letter_spacing: other(&base.spacing, look.spacing),
        italic: other(&base.italic, look.italic),
        underline: other(&base.underline, look.underline),
        strikethrough: other(&base.strikethrough, look.strikethrough),
        small_caps: other(&base.small_caps, look.small_caps),
        ..ink::TextSpan::default()
    }
}

/// Figma's IDs look like `12:34`, or `I12:34;5:6` within an instance.
fn node_id(figma: &str) -> String {
    let id: String = figma
        .chars()
        .map(|c| match c {
            ':' => '-',
            ';' => '_',
            '/' => '|',
            c => c,
        })
        .collect();
    if id.len() <= 200 {
        return format!("fig-{id}");
    }
    // Deeply nested instances have IDs longer than Ink allows.
    let hash = id.bytes().fold(
        0x6c62_272e_07bb_0142_62b8_2175_6295_c58d_u128,
        |hash, byte| {
            (hash ^ u128::from(byte)).wrapping_mul(0x0000_0000_0100_0000_0000_0000_0000_013b)
        },
    );
    format!("fig-{hash:032x}")
}

fn matrix(rows: &Matrix) -> Affine {
    let [[a, c, x], [b, d, y]] = *rows;
    Affine::new([a, b, c, d, x, y])
}

fn hex(color: Color) -> String {
    paint::hex([color.r, color.g, color.b, color.a].map(|channel| (channel * 255.) as f32))
}

/// A share from 0 to 1, whole when it is missing.
fn share(value: Option<f64>) -> f32 {
    value
        .filter(|value| value.is_finite())
        .map_or(1., |value| value.clamp(0., 1.) as f32)
}

fn length(value: Option<f64>) -> f32 {
    value
        .map(|value| value as f32)
        .filter(|value| value.is_finite())
        .unwrap_or(0.)
}

fn corners(node: &mut Node, layer: &Layer) {
    let radii = layer
        .corner_radii
        .unwrap_or([layer.corner_radius.unwrap_or(0.); 4])
        .map(|radius| length(Some(radius)).max(0.));
    node.radius = radii[0];
    if radii.iter().any(|radius| *radius != radii[0]) {
        node.radius = 0.;
        node.shape.corners = Some(radii);
    }
    node.shape.smoothing = length(layer.corner_smoothing).clamp(0., 1.);
}

fn outline(node: &mut Node, layer: &Layer) -> bool {
    let mut whole = BezPath::new();
    for path in &layer.paths {
        if let Ok(path_data) = BezPath::from_svg(&path.data) {
            whole.extend(path_data);
            node.even_odd |= path.winding_rule == "EVENODD";
        }
    }
    node.path = ink_paths::from_bez(&whole);
    !whole.elements().is_empty()
}

/// Figma measures arcs in radians, clockwise from the right.
fn arc(data: &Arc) -> Option<ink::ArcShape> {
    let start = data.starting_angle.to_degrees() as f32;
    let sweep = (data.ending_angle - data.starting_angle).to_degrees() as f32;
    let sweep = sweep.clamp(-360., 360.);
    let inner = data.inner_radius.clamp(0., 1.) as f32;
    let shape = ink::ArcShape {
        start,
        sweep,
        inner,
    };
    (start.is_finite() && (sweep.abs() < 359.99 || inner > 0.)).then_some(shape)
}

/// Whether filling the grid in layer order puts every layer where Figma has it.
fn in_order(children: &[Layer], columns: u16) -> bool {
    if !(1..=ink::MAX_TRACKS).contains(&columns) {
        return false;
    }
    children
        .iter()
        .filter(|child| child.layout_positioning.as_deref() != Some("ABSOLUTE"))
        .enumerate()
        .all(|(index, child)| {
            child.grid_place.is_some_and(|[row, column, rows, across]| {
                rows == 1
                    && across == 1
                    && usize::from(row) * usize::from(columns) + usize::from(column) == index
            })
        })
}
