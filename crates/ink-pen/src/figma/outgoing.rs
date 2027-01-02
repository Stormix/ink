//! Works out which edits made in Ink can go back to Figma.
//!
//! Only simple things go: words, plain colors, size, position, spacing, and new frames, shapes and
//! text. Everything else is listed for people to see, and stays as it is in Figma. That keeps this
//! small, because each thing that goes back has to keep up with Figma.

use super::full::{Full, Given, Same, alike};
use super::merge::{About, Clash, at, copy, members, near, part, subtree, value};
use super::tree::{Tree, same_size, same_space};
use crate::{paint, stack};
use ink_model::{
    Align, Blend, Direction, Document, Kind, Node, Paint, Sizing, Source, TextAlign, VerticalAlign,
};
use kurbo::Affine;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};

/// The part of an edit that makes a layer.
pub const NEW: &str = "new";
/// A new layer goes above the nearest of these that Figma has.
const NEIGHBORS: usize = 20;

#[derive(Debug, Default)]
pub struct Offer {
    pub edits: Vec<Edit>,
    pub stays: Vec<Stay>,
    /// The new layers of a page from Ink, to compare with what Figma makes of them.
    pub given: BTreeMap<String, Given>,
    /// The images in them, by Ink's ID.
    pub images: BTreeMap<String, Value>,
}

/// One thing for the plugin to do.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Edit {
    /// Ink's ID of the layer.
    pub id: String,
    /// Figma's ID of it, unless the layer is new.
    pub node: Option<String>,
    pub name: String,
    pub part: &'static str,
    pub value: Value,
}

/// Something that Figma doesn't get.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub struct Stay {
    /// The layer it is about.
    pub name: String,
    pub what: String,
}

/// An edit that Figma has now.
#[derive(Clone, Debug, Deserialize)]
pub struct Done {
    pub id: String,
    pub part: String,
}

/// The layers that Figma just sent.
pub struct Scope<'a> {
    /// Figma's IDs of them, by Ink's.
    pub layers: &'a BTreeMap<String, String>,
    /// Whether they are all of the page.
    pub is_whole: bool,
    /// Only for a page that began in Ink. Figma gets all of it then, not only simple layers.
    pub from_ink: Option<FromInk<'a>>,
}

pub struct FromInk<'a> {
    pub same: &'a Same,
    /// Layers that are something else in Figma, such as a drawing, by Ink's ID.
    pub kept: &'a BTreeMap<String, String>,
    /// The layers directly on the page that someone chose to send, or none for all of them.
    pub only: Option<&'a BTreeSet<String>>,
}

/// One page of a document the way it is drawn, so that variables and styles have their values.
fn drawn(document: &Document, page: &str) -> Result<Document, String> {
    let on_page = |id: &&String| {
        let node = document.nodes.get(*id);
        node.is_some_and(|node| node.page_id == page)
    };
    let roots: Vec<String> = document.roots.iter().filter(on_page).cloned().collect();
    let mut drawn = document.expanded_roots(roots)?;
    // Copies of a component are drawn like frames, but nothing in them is a layer of its own.
    for (id, node) in &mut drawn.nodes {
        let own = document.nodes.get(id);
        if own.is_some_and(|own| own.kind == Kind::Instance) {
            node.kind = Kind::Instance;
            node.children.clear();
        }
    }
    Ok(drawn)
}

/// Compares the page as Figma has it with the one in Ink. What someone still has to decide about
/// stays out of it.
pub fn offer(
    figma: &Document,
    ink: &Document,
    scope: &Scope,
    open: &[Clash],
) -> Result<Offer, String> {
    let page = figma.pages.first().ok_or("The Figma page is missing")?;
    let source = ink;
    let mut ink = drawn(source, &page.id)?;
    let full = match &scope.from_ink {
        Some(from) => {
            ink = alike(&ink, figma, from.same);
            Some(Full::new(source, &page.id)?)
        }
        None => None,
    };
    let mut work = Work {
        was: Tree::new(figma),
        now: Tree::new(&ink),
        scope,
        open: BTreeMap::new(),
        edits: vec![],
        stays: BTreeSet::new(),
        full,
    };
    for clash in open {
        let part = match &clash.about {
            About::Property { part, .. } => part.clone(),
            About::Parent => "position".into(),
            About::Order => "children".into(),
            About::Kind | About::DeletedInFigma | About::DeletedInInk => String::new(),
        };
        work.open.entry(&clash.id).or_default().insert(part);
    }
    for (id, node) in &figma.nodes {
        if scope.layers.contains_key(id) {
            work.known(node);
        }
    }
    work.new_in(None, &ink.roots);
    let (given, images) = work
        .full
        .map(|full| (full.given, full.images))
        .unwrap_or_default();
    Ok(Offer {
        edits: work.edits,
        stays: work.stays.into_iter().collect(),
        given,
        images,
    })
}

struct Work<'a> {
    was: Tree<'a>,
    now: Tree<'a>,
    scope: &'a Scope<'a>,
    /// The parts of each layer that wait for an answer. An empty one stands for all of them.
    open: BTreeMap<&'a str, BTreeSet<String>>,
    edits: Vec<Edit>,
    stays: BTreeSet<Stay>,
    full: Option<Full<'a>>,
}

impl<'a> Work<'a> {
    /// What a layer of Ink is in Figma, when that is something else.
    fn kept(&self, id: &str) -> Option<&'a str> {
        let from = self.scope.from_ink.as_ref()?;
        from.kept.get(id).map(String::as_str)
    }

    fn waits(&self, id: &str, part: &str) -> bool {
        let parts = self.open.get(id);
        parts.is_some_and(|parts| parts.contains(part) || parts.contains(""))
    }

    fn stay(&mut self, node: &Node, what: &str) {
        self.stays.insert(Stay {
            name: node.name.clone(),
            what: what.into(),
        });
    }

    fn edit(&mut self, node: &Node, part: &'static str, value: Value) {
        self.edits.push(Edit {
            id: node.id.clone(),
            node: self.scope.layers.get(&node.id).cloned(),
            name: node.name.clone(),
            part,
            value,
        });
    }

    /// Compares a layer that Figma has.
    fn known(&mut self, last: &'a Node) {
        let id = last.id.as_str();
        if self.waits(id, "") {
            return;
        }
        let Some(own) = self.now.node(id) else {
            let around = self.was.parent(id);
            if around.is_none_or(|parent| self.now.node(parent).is_some()) {
                self.stay(last, "deleted in Ink");
            }
            return;
        };
        if own.kind != last.kind {
            return self.stay(own, "another kind of layer in Ink");
        }
        match self.kept(id) {
            Some("DRAWING") => self.stay(own, "a drawing in Figma"),
            Some("COPY") => self.stay(own, "a copy without its component in Figma"),
            _ => {}
        }
        let mut changed = changes(last, own);
        changed.retain(|path| !self.waits(id, &part(path)));
        // Figma only knows left, which is where Ink's text starts.
        let is_left =
            |node: &Node| matches!(node.typography.align, TextAlign::Start | TextAlign::Left);
        if is_left(last) && is_left(own) {
            changed.remove("typography.align");
        }

        if changed.contains("text") {
            self.edit(own, "text", json!({ "was": last.text, "now": own.text }));
            // Styles move along with the words on both sides.
            changed
                .retain(|path| !path.starts_with("typography.spans") && path != "typography.lists");
        }
        let is_colored = |node: &Node| node.typography.spans.iter().any(|s| s.color.is_some());
        if take(&mut changed, "fill") {
            let [old, new] = [last, own].map(|node| stack::fills(node, node.width, node.height));
            if !same_paints(&old, &new) {
                match paints(&old, &new).filter(|_| !is_colored(last)) {
                    Some(value) => self.edit(own, "fill", value),
                    None => self.stay(own, "fill"),
                }
            }
        }
        if take(&mut changed, "stroke") {
            let [old, new] = [last, own].map(stack::strokes);
            let shape = |node: &Node| {
                let mut style = node.appearance.stroke.clone();
                (style.base, style.paints) = Default::default();
                (node.stroke.as_ref().map(|stroke| stroke.width), style)
            };
            if shape(last) != shape(own) {
                self.stay(own, "stroke");
            } else if !same_paints(&old, &new) {
                match paints(&old, &new) {
                    Some(value) => self.edit(own, "stroke", value),
                    None => self.stay(own, "stroke"),
                }
            }
        }
        self.spacing(last, own, &mut changed);
        self.size(last, own, &mut changed);
        self.position(own);
        for path in changed {
            if let Some(what) = label(&path, own) {
                self.stay(own, what);
            }
        }
        let shared = |list: &[String], other: &[String]| -> Vec<String> {
            let both = list.iter().filter(|id| other.contains(id));
            both.cloned().collect()
        };
        let (old, new) = (&last.children, &own.children);
        if shared(old, new) != shared(new, old) && !self.waits(id, "children") {
            self.stay(own, "order of its layers");
        }
    }

    fn spacing(&mut self, last: &Node, own: &Node, changed: &mut BTreeSet<String>) {
        let direction = own.layout.direction;
        if direction == Direction::Free || direction != last.layout.direction {
            return;
        }
        let mut value = serde_json::Map::new();
        let layout = &own.layout;
        let is_grid = direction == Direction::Grid;
        let (gap, lines) = (
            changed.remove("layout.gap"),
            changed.remove("layout.line_gap"),
        );
        if gap {
            value.insert("gap".into(), json!(layout.gap));
        }
        // Without a gap of their own, lines follow the other one.
        if is_grid && (gap || lines) {
            value.insert("lines".into(), json!(layout.line_gap.unwrap_or(layout.gap)));
        } else if lines && layout.wrap {
            value.insert("lines".into(), json!(layout.line_gap));
        }
        if changed.remove("layout.padding") {
            value.insert("padding".into(), json!(layout.padding));
        }
        if !value.is_empty() {
            self.edit(own, "spacing", Value::Object(value));
        }
    }

    fn size(&mut self, last: &Node, own: &Node, changed: &mut BTreeSet<String>) {
        let is_resized = [changed.remove("width"), changed.remove("height")];
        // A group is as big as what is in it, and other layers can follow their content or frame.
        let is_fixed = [own.width_mode, own.height_mode].map(|mode| mode == Sizing::Fixed);
        let sides = [own.width, own.height];
        let [width, height] = [0, 1].map(|i| (is_resized[i] && is_fixed[i]).then_some(sides[i]));
        if own.kind == Kind::Group || width.or(height).is_none() {
            return;
        }
        if own.kind == Kind::Path && is_stretched(last, own) {
            changed.remove("path");
            changed.remove("view_box");
        }
        self.edit(own, "size", json!({ "width": width, "height": height }));
    }

    fn position(&mut self, own: &Node) {
        let id = own.id.as_str();
        // Figma has groups wherever their layers are.
        if own.kind == Kind::Group {
            return;
        }
        if self.was.parent(id) != self.now.parent(id) {
            if !self.waits(id, "position") {
                self.stay(own, "moved to another frame");
            }
            return;
        }
        let mut at = Some(id);
        while let Some(id) = at {
            if self.waits(id, "position") || self.was.parent(id) != self.now.parent(id) {
                return;
            }
            at = self.now.group_around(id).map(|group| group.id.as_str());
        }
        if !self.was.is_moved(&self.now, id) {
            return;
        }
        let mut group = self.now.group_around(id);
        while let Some(around) = group {
            // Ink doesn't know where a layout put the group.
            if self.now.flows(&around.id) {
                return self.stay(own, "position in its group");
            }
            group = self.now.group_around(&around.id);
        }
        let space = self.now.space(id);
        let frame = self.frame_around(id);
        self.edit(
            own,
            "position",
            json!({ "in": frame, "transform": rows(space) }),
        );
    }

    /// Figma's ID of the frame that a layer has its coordinates in, or none on the page.
    fn frame_around(&self, id: &str) -> Option<&'a String> {
        let mut at = id;
        while let Some(group) = self.now.group_around(at) {
            at = &group.id;
        }
        self.scope.layers.get(self.now.parent(at)?)
    }

    /// Looks for layers that Figma has nothing of.
    fn new_in(&mut self, parent: Option<&'a str>, ids: &'a [String]) {
        let is_sent = match parent {
            None => self.scope.is_whole,
            Some(parent) => self.scope.layers.contains_key(parent),
        };
        for (index, id) in ids.iter().enumerate() {
            let Some(node) = self.now.node(id) else {
                continue;
            };
            if self.was.node(id).is_some() {
                if self.kept(id).is_none() {
                    self.new_in(Some(&node.id), &node.children);
                }
                continue;
            }
            let only = self.scope.from_ink.as_ref().and_then(|from| from.only);
            if parent.is_none() && only.is_some_and(|only| !only.contains(id)) {
                continue;
            }
            if !is_sent || self.waits(id, "") {
                continue;
            }
            // Its layers would be in Figma twice.
            if subtree(self.now.document, id)
                .iter()
                .any(|id| self.was.node(id).is_some())
            {
                self.stay(node, "new frame around other layers");
                continue;
            }
            let layer = match &mut self.full {
                Some(full) => full.layer(id, self.now.document),
                None => self.layer(node),
            };
            let Some(layer) = layer else {
                if self.full.is_some() {
                    self.stay(node, "nothing to show in Figma");
                }
                continue;
            };
            let below = ids[..index].iter().rev().take(NEIGHBORS);
            let below: Vec<&String> = below
                .map(|id| self.scope.layers.get(id).unwrap_or(id))
                .collect();
            let into = parent.and_then(|parent| self.scope.layers.get(parent));
            let mut value = json!({ "into": into, "in": self.frame_around(id), "above": below,
                "layer": layer });
            if self.full.is_some() {
                value["full"] = json!(true);
            }
            self.edit(node, NEW, value);
        }
    }

    /// A new layer with everything in it, or nothing when it is not a simple one.
    fn layer(&mut self, node: &'a Node) -> Option<Value> {
        let kind = match node.kind {
            Kind::Frame => "FRAME",
            Kind::Rectangle if node.shape.polygon.is_none() => "RECTANGLE",
            Kind::Ellipse => "ELLIPSE",
            Kind::Text => "TEXT",
            _ => {
                self.stay(node, "new layer of this kind");
                return None;
            }
        };
        let layout = &node.layout;
        let is_simple = layout.direction != Direction::Grid
            && layout.justify != Align::SpaceAround
            && node.shape.boolean.is_none()
            && node.shape.text_path.is_none();
        if !is_simple {
            self.stay(node, "new layer of this kind");
            return None;
        }
        let mut plain = Node::default();
        let fills = stack::fills(node, node.width, node.height);
        let kept: Vec<Value> = fills.iter().filter_map(solid).collect();
        if kept.len() == fills.len() {
            plain.fill.clone_from(&node.fill);
            plain.appearance.fill = node.appearance.fill;
            plain.appearance.fills.clone_from(&node.appearance.fills);
        }
        let text = (node.kind == Kind::Text).then(|| words(node));
        let is_frame = node.kind == Kind::Frame;
        let same = [
            "name",
            "visible",
            "x",
            "y",
            "width",
            "height",
            "rotation",
            "flip_x",
            "flip_y",
            "clip",
            "radius",
            "shape.corners",
            "layout.direction",
            "layout.gap",
            "layout.padding",
            "layout.justify",
            "layout.align",
            "layout.wrap",
            "layout.line_gap",
            "width_mode",
            "height_mode",
            "text",
            "font_family",
            "font_size",
            "font_weight",
            "typography.italic",
            "typography.align",
            "typography.vertical_align",
            "typography.line_height",
            "flow.absolute",
        ];
        for path in changes(&copy(&same, node, &plain), node) {
            if let Some(what) = label(&path, node) {
                self.stay(node, what);
            }
        }
        let children: Vec<Value> = if is_frame {
            let inside = node.children.iter().filter_map(|id| self.now.node(id));
            let inside: Vec<&Node> = inside.collect();
            inside
                .into_iter()
                .filter_map(|child| self.layer(child))
                .collect()
        } else {
            vec![]
        };
        let sizing = |mode| match mode {
            Sizing::Fixed => "FIXED",
            Sizing::Fit if node.kind == Kind::Text || layout.direction != Direction::Free => "HUG",
            Sizing::Fit => "FIXED",
            Sizing::Fill => "FILL",
        };
        Some(json!({
            "id": node.id,
            "type": kind,
            "name": node.name,
            "visible": node.visible,
            "clip": node.clip,
            "fills": kept,
            "corners": node.shape.corners.unwrap_or([node.radius; 4]),
            "width": node.width,
            "height": node.height,
            "transform": rows(self.now.space(&node.id)),
            "absolute": node.flow.absolute,
            "sizing": [sizing(node.width_mode), sizing(node.height_mode)],
            "layout": (is_frame && layout.direction != Direction::Free).then(|| json!({
                "mode": if layout.direction == Direction::Row { "HORIZONTAL" } else { "VERTICAL" },
                "gap": layout.gap,
                "lines": layout.line_gap,
                "wrap": layout.wrap,
                "padding": layout.padding,
                "justify": side(layout.justify),
                "align": side(layout.align),
                "strokes": node.flow.include_stroke,
            })),
            "text": text,
            "children": children,
        }))
    }
}

pub(super) fn side(align: Align) -> &'static str {
    match align {
        Align::Center => "CENTER",
        Align::End => "MAX",
        Align::SpaceBetween => "SPACE_BETWEEN",
        _ => "MIN",
    }
}

pub(super) fn words(node: &Node) -> Value {
    let kind = &node.typography;
    json!({
        "characters": node.text,
        "family": node.font_family,
        "weight": node.font_weight,
        "italic": kind.italic,
        "size": node.font_size,
        "lineHeight": kind.line_height,
        "align": match kind.align {
            TextAlign::Center => "CENTER",
            TextAlign::Right => "RIGHT",
            TextAlign::Justify => "JUSTIFIED",
            TextAlign::Start | TextAlign::Left => "LEFT",
        },
        "verticalAlign": match kind.vertical_align {
            VerticalAlign::Top => "TOP",
            VerticalAlign::Middle => "CENTER",
            VerticalAlign::Bottom => "BOTTOM",
        },
        "resize": match (node.width_mode, node.height_mode) {
            (Sizing::Fit, _) => "WIDTH_AND_HEIGHT",
            (_, Sizing::Fit) => "HEIGHT",
            _ => "NONE",
        },
    })
}

pub(super) fn rows(space: Affine) -> Value {
    let [a, b, c, d, x, y] = space.as_coeffs();
    json!([[a, c, x], [b, d, y]])
}

/// The properties that differ, without the ones that say nothing about how a layer looks.
pub(super) fn changes(last: &Node, own: &Node) -> BTreeSet<String> {
    fn visit(at: &str, a: &Value, b: &Value, deep: bool, out: &mut BTreeSet<String>) {
        if near(a, b) {
            return;
        }
        // Settings are left out while they have their usual value.
        let empty = serde_json::Map::new();
        let fields = |value: &Value| value.as_object().cloned().unwrap_or_else(|| empty.clone());
        if deep && (a.is_object() || b.is_object()) {
            let (a, b) = (fields(a), fields(b));
            for key in a.keys().chain(b.keys()).collect::<BTreeSet<_>>() {
                let none = &Value::Null;
                let (a, b) = (a.get(key).unwrap_or(none), b.get(key).unwrap_or(none));
                let path = if at.is_empty() {
                    key.clone()
                } else {
                    format!("{at}.{key}")
                };
                let is_section = at.is_empty()
                    && (key == "layout" || ink_model::SECTIONS.contains(&key.as_str()));
                visit(&path, a, b, is_section, out);
            }
        } else {
            out.insert(at.into());
        }
    }
    let mut out = BTreeSet::new();
    visit("", &value(last), &value(own), true, &mut out);
    out
}

/// Takes all paths of a part out of the list. Says whether there were any.
fn take(changed: &mut BTreeSet<String>, of: &str) -> bool {
    let count = changed.len();
    changed.retain(|path| part(path) != of);
    changed.len() != count
}

/// What a person calls a property that Figma doesn't get.
pub(super) fn label(path: &str, node: &Node) -> Option<&'static str> {
    let (section, _) = path.split_once('.').unwrap_or((path, ""));
    let is_type = section == "typography" || section == "text" || section.starts_with("font_");
    // Every layer has a font, but only text shows it.
    if is_type && node.kind != Kind::Text {
        return None;
    }
    Some(match path {
        "name" => "name",
        "opacity" => "opacity",
        "shadow" => "shadow",
        "visible" => "visibility",
        "locked" => "lock",
        "clip" => "clipping",
        "component" => "component",
        "fill" | "appearance.fill" | "appearance.fills" => "fill",
        "stroke" | "appearance.stroke" => "stroke",
        "appearance.shadow" => "shadow",
        "appearance.blend" => "blend mode",
        "radius" | "shape.corners" | "shape.smoothing" => "corner radius",
        "font_family" | "font_size" | "font_weight" => "font",
        "width_mode" | "height_mode" => "how it resizes",
        "path" | "even_odd" | "view_box" => "shape",
        "flow.width_fallback" | "flow.height_fallback" => return None,
        _ => match section {
            "typography" => "text style",
            "layout" | "flow" => "layout settings",
            "shape" => "shape",
            "appearance" => "effects",
            _ => return None,
        },
    })
}

// Paints

/// A plain color the way Figma has it, or nothing for any other paint.
pub(super) fn solid(paint: &Paint) -> Option<Value> {
    let Source::Solid { color } = &paint.source else {
        return None;
    };
    if paint.pattern.is_some() || paint.blend != Blend::Normal {
        return None;
    }
    // Figma keeps how see-through a paint is apart from its color.
    let [r, g, b, a] = paint::channels(&paint::color(color)?).map(|channel| channel / 255.);
    Some(json!({
        "color": { "r": r, "g": g, "b": b },
        "opacity": a * paint.opacity,
        "visible": paint.visible,
    }))
}

fn same_paint(a: &Paint, b: &Paint) -> bool {
    a == b || matches!((solid(a), solid(b)), (Some(a), Some(b)) if near(&a, &b))
}

fn same_paints(a: &[Paint], b: &[Paint]) -> bool {
    a.len() == b.len() && a.iter().zip(b).all(|(a, b)| same_paint(a, b))
}

/// Whether two layers have the same fills, however Ink writes them down.
pub(super) fn same_fills(a: &Node, b: &Node) -> bool {
    let [a, b] = [a, b].map(|node| stack::fills(node, node.width, node.height));
    same_paints(&a, &b)
}

/// A list of paints where Figma keeps its own ones and gets plain colors for the others.
fn paints(old: &[Paint], new: &[Paint]) -> Option<Value> {
    let paint = |(index, paint): (usize, &Paint)| {
        if old.get(index).is_some_and(|old| same_paint(old, paint)) {
            Some(json!({ "keep": index }))
        } else {
            solid(paint)
        }
    };
    let list: Option<Vec<Value>> = new.iter().enumerate().map(paint).collect();
    // The plugin checks that it looks at the same paints.
    Some(json!({ "count": old.len(), "paints": list? }))
}

/// Whether a path is the same one, pulled to its new size.
fn is_stretched(last: &Node, own: &Node) -> bool {
    let by = |old: f32, new: f32| {
        if old.abs() < 1e-3 {
            1.
        } else {
            f64::from(new / old)
        }
    };
    let scale = Affine::scale_non_uniform(by(last.width, own.width), by(last.height, own.height));
    let stretched = ink_paths::from_bez(&(scale * ink_paths::to_bez(&last.path)));
    let whole = Node {
        path: stretched,
        ..last.clone()
    };
    last.even_odd == own.even_odd && near(at(&value(&whole), "path"), at(&value(own), "path"))
}

// What Figma has once it took some edits

/// The page that the next one from Figma compares with. `last` is the one that the edits were
/// made for, and `after` came from Figma once they were done. Anything else that is different in
/// there is someone's work in Figma, which Ink still has to take in.
pub fn agree(last: &Document, after: &Document, done: &[Done]) -> Document {
    let mut out = last.clone();
    for Done { id, .. } in done.iter().filter(|done| done.part == NEW) {
        adopt(&mut out, after, id);
    }
    let mut placed = BTreeSet::new();
    for Done { id, part } in done {
        let paths: &[&str] = match part.as_str() {
            "text" => &["text", "typography.spans", "typography.lists"],
            "fill" => &["fill", "appearance.fill", "appearance.fills"],
            "stroke" => &["stroke", "appearance.stroke"],
            "spacing" => &["layout.gap", "layout.line_gap", "layout.padding"],
            "size" => &["width", "height", "path", "view_box"],
            "position" => &["x", "y", "rotation", "flip_x", "flip_y"],
            _ => continue,
        };
        if matches!(part.as_str(), "size" | "position" | "text") {
            placed.insert(id.as_str());
        }
        if let (Some(old), Some(new)) = (last.nodes.get(id), after.nodes.get(id)) {
            let node = out.nodes.entry(id.clone()).or_insert_with(|| old.clone());
            *node = copy(paths, new, node);
        }
    }

    // Figma works out the rest by itself, such as the size of a text or where the next layer goes.
    let new = Tree::new(after);
    for (id, node) in &after.nodes {
        let Some(own) = out.nodes.get_mut(id) else {
            continue;
        };
        if new.flows(id) {
            (own.x, own.y) = (node.x, node.y);
        }
        if node.width_mode != Sizing::Fixed && own.kind != Kind::Group {
            own.width = node.width;
        }
        if node.height_mode != Sizing::Fixed && own.kind != Kind::Group {
            own.height = node.height;
        }
    }
    for family in new.families() {
        let old = Tree::new(&out);
        let is_known = |node: &&Node| {
            node.kind == Kind::Group && old.node(&node.id).is_some()
                || placed.contains(node.id.as_str())
                || old.node(&node.id).is_some_and(|own| {
                    same_size(own, node) && same_space(old.space(&node.id), new.space(&node.id))
                })
        };
        if !family.iter().all(is_known) {
            continue;
        }
        for node in family {
            if let Some(own) = out.nodes.get_mut(&node.id) {
                *own = copy(
                    &["x", "y", "width", "height", "rotation", "flip_x", "flip_y"],
                    node,
                    own,
                );
            }
        }
    }
    out
}

/// Puts a layer of `from`, with everything in it, into the same place in `into`.
pub(super) fn adopt(into: &mut Document, from: &Document, id: &str) {
    if into.nodes.contains_key(id) || !from.nodes.contains_key(id) {
        return;
    }
    for id in subtree(from, id) {
        let known = from.nodes[id].children.iter();
        let known = known.filter(|child| !into.nodes.contains_key(*child));
        let node = Node {
            children: known.cloned().collect(),
            ..from.nodes[id].clone()
        };
        into.nodes.entry(id.into()).or_insert(node);
    }
    let around = from
        .nodes
        .values()
        .find(|node| node.children.iter().any(|child| child == id));
    let around = around.map(|node| node.id.clone());
    let siblings = members(from, &around);
    let at = siblings.iter().position(|child| child == id).unwrap_or(0);
    let list = match &around {
        None => &mut into.roots,
        Some(parent) => match into.nodes.get_mut(parent) {
            Some(parent) => &mut parent.children,
            None => return,
        },
    };
    let below = siblings[..at].iter().rev();
    let below = below
        .filter_map(|id| list.iter().position(|own| own == id))
        .next();
    list.insert(below.map_or(0, |below| below + 1), id.into());
}
