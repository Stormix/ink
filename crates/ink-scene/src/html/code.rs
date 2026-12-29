//! HTML that is laid out the way the design is. Rows, columns and grids become flex and grid,
//! variables become custom properties, themes become attribute selectors and components become
//! classes. A stylesheet or Tailwind classes carry the styles.
//!
//! Only layers that Ink places by their own position are positioned in the page, and the report
//! names them. The same design always gives the same text, so a later export shows what changed.

mod emit;
mod roles;
mod rules;
mod sheet;
mod states;

use super::{Background, Page, color, corners, css_blend, fade_mask, list, rich};
use crate::{
    Item, Scene,
    export::{Selected, SvgOptions, label, selection},
    geometry, layout, paint,
    style::Shape,
    svg::{Pieces, Writer, drop_shadow, handles, image_source, inner_shadow, is_backdrop, n},
};
use ink_model::{
    Align, Blend, ColumnTrack, Direction, Document, EffectKind, GradientShape, ImageFit, Kind,
    Node, Paint, Sizing, Source, Stop, StrokeAlign, TextAlign, VariableKind, VerticalAlign,
    css::Named, is_unitless,
};
use rules::{Decl, Length, Rules, Tone};
use serde::Serialize;
use std::collections::{BTreeMap, HashMap};
use tiny_skia::Transform;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum CodeStyle {
    /// Classes with a stylesheet.
    #[default]
    Css,
    /// Tailwind 4 classes, with the variables in `@theme`.
    Tailwind,
}

#[derive(Clone, Copy, Debug)]
pub struct CodeOptions {
    pub style: CodeStyle,
    /// A page that opens in a browser, instead of a part to paste into one.
    pub page: bool,
    /// Writes the ID and name of every layer as `data-ink-id` and `data-ink-name`.
    pub layer_ids: bool,
    /// A top-level frame with a row, column or grid takes the width it is given, like a screen.
    pub fluid: bool,
}

impl Default for CodeOptions {
    fn default() -> Self {
        Self {
            style: CodeStyle::Css,
            page: true,
            layer_ids: false,
            fluid: true,
        }
    }
}

/// A layer the report says something about.
#[derive(Clone, Debug, Serialize)]
pub struct Noted {
    pub id: String,
    pub name: String,
    pub note: String,
}

/// A component that was written once.
#[derive(Clone, Debug, Serialize)]
pub struct Reused {
    pub id: String,
    pub name: String,
    pub class: String,
    pub instances: usize,
    /// Its variant under the pointer is `:hover`.
    pub hover: bool,
    /// Its variant while held down is `:active`.
    pub press: bool,
}

#[derive(Clone, Debug, Serialize)]
pub struct ThemeAxis {
    pub attribute: String,
    pub values: Vec<String>,
}

/// What the code keeps of the design and where it differs.
#[derive(Clone, Debug, Default, Serialize)]
pub struct CodeReport {
    /// Layers placed by their own position, because Ink places them that way.
    pub absolute: Vec<Noted>,
    /// Elements chosen without the layer saying what it is.
    pub guessed: Vec<Noted>,
    /// Layers that became an image or a drawing at the size they have in Ink.
    pub pictures: Vec<Noted>,
    pub components: Vec<Reused>,
    /// Variants for the pointer that could not be written as `:hover` or `:active`.
    pub states_left_out: Vec<Noted>,
    /// The attribute that switches each theme.
    pub themes: BTreeMap<String, ThemeAxis>,
    pub variables: usize,
}

#[derive(Clone, Debug)]
pub struct Code {
    pub markup: String,
    pub warnings: Vec<String>,
    pub report: CodeReport,
}

/// The part of a component that an element is.
struct Part {
    /// The expanded path of the instance.
    instance: String,
    component: String,
    /// The path below the instance. Empty for the instance itself.
    path: String,
}

enum Inside {
    Layers {
        under: String,
        layers: Vec<El>,
        over: String,
    },
    Text(String),
    Markup(String),
}

struct El {
    id: String,
    name: String,
    tag: &'static str,
    attributes: Vec<(String, String)>,
    rules: Vec<Decl>,
    inside: Inside,
    part: Option<Part>,
    /// Placed by its own position.
    floats: bool,
}

/// What decides where a layer goes.
#[derive(Clone, Copy)]
enum Place {
    Root,
    /// A row or column.
    Flow(usize),
    /// A grid.
    Cell(usize),
    /// The layer's own position. `inset` is the border of what it is in, which the page measures
    /// from and Ink does not.
    Free {
        at: [f32; 2],
        inset: [f32; 4],
    },
}

fn modes(node: &Node) -> [Sizing; 2] {
    [node.width_mode, node.height_mode]
}

fn arranges(node: &Node) -> bool {
    layout::container(node) && node.layout.direction != Direction::Free
}

fn grid_template(tracks: &[ColumnTrack]) -> String {
    // CSS leaves space unused when the fractions add up to less than one.
    let total: f32 = tracks
        .iter()
        .map(|track| match track {
            ColumnTrack::Px(_) => 0.,
            ColumnTrack::Fr(weight) => *weight,
        })
        .sum();
    tracks
        .iter()
        .map(|track| match track {
            ColumnTrack::Px(width) => format!("{width}px"),
            ColumnTrack::Fr(weight) => format!("minmax(0,{}fr)", weight / total.min(1.)),
        })
        .collect::<Vec<_>>()
        .join(" ")
}

fn noted(item: &Item, note: impl Into<String>) -> Noted {
    Noted {
        id: item.node.id.clone(),
        name: label(item).to_owned(),
        note: note.into(),
    }
}

/// Why a layer can only be a picture.
fn flat(scene: &Scene, item: &Item, effects: &[EffectKind]) -> Option<&'static str> {
    let node = &item.node;
    let finish = node.appearance.finish();
    if node.appearance.is_textured() {
        Some("noise or a rough edge")
    } else if item.has_edges() {
        Some("a glow, bevel or soft edge")
    } else if paint::is_directional(node, effects) {
        Some("a directional blur")
    } else if finish.adjust.is_some() || finish.dissolve.is_some() {
        Some("a colour adjustment or dissolve")
    } else if item.tilted.is_some() {
        Some("a tilt")
    } else if crate::masks::any(&scene.items, &item.children) {
        Some("a mask")
    } else {
        None
    }
}

/// The colour and opacity of paints that come to one plain colour.
fn solid(paints: &[Paint]) -> Option<(String, f32)> {
    match paints {
        [paint] if paint.blend == Blend::Normal && paint.pattern.is_none() => match &paint.source {
            Source::Solid { color } => Some((color.clone(), paint.opacity)),
            _ => None,
        },
        _ => None,
    }
}

/// A linear gradient with stops along the box, so it follows a box that changes size.
fn linear(item: &Item, handles: Transform, stops: &[Stop], opacity: f32) -> Option<String> {
    let (width, height) = (item.local.width, item.local.height);
    let along = (handles.sx, handles.ky);
    let across = (handles.kx, handles.sy);
    let (length, breadth) = (along.0.hypot(along.1), across.0.hypot(across.1));
    if length < 1e-3 || breadth < 1e-3 {
        return None;
    }
    if (along.0 * across.0 + along.1 * across.1).abs() >= 1e-3 * length * breadth {
        return None;
    }
    let unit = (along.0 / length, along.1 / length);
    let line = (width * unit.0).abs() + (height * unit.1).abs();
    if line < 1e-3 {
        return None;
    }
    let start =
        (handles.tx - width / 2.) * unit.0 + (handles.ty - height / 2.) * unit.1 + line / 2.;
    let stops: Vec<_> = stops
        .iter()
        .map(|stop| {
            let at = (start + stop.offset * length) / line * 100.;
            format!("{} {}%", color(&stop.color, opacity), n(at))
        })
        .collect();
    // CSS measures clockwise from the top.
    let angle = n(along.0.atan2(-along.1).to_degrees());
    Some(format!("linear-gradient({angle}deg,{})", stops.join(",")))
}

struct Builder<'a> {
    document: &'a Document,
    scene: &'a Scene,
    page: Page<'a>,
    options: CodeOptions,
    names: &'a Named,
    /// Sizes of the texts that read as headings, largest first.
    heads: Vec<f32>,
    report: CodeReport,
    /// Embedded images by asset, which several layers can share.
    sources: HashMap<String, Option<String>>,
}

impl<'a> Builder<'a> {
    fn new(
        document: &'a Document,
        scene: &'a Scene,
        area: ink_model::Rect,
        roots: &'a [usize],
        options: CodeOptions,
        names: &'a Named,
    ) -> Self {
        let mut svg = Writer::new(document, scene, area, roots, SvgOptions::default());
        // The usual name changes with every revision.
        let ids: Vec<&str> = roots
            .iter()
            .map(|index| scene.items[*index].node.id.as_str())
            .collect();
        svg.prefix = format!("ink-{:08x}", stable(&ids.join("\n")));
        Self {
            document,
            scene,
            page: Page {
                document,
                scene,
                svg,
                live: None,
            },
            options,
            names,
            heads: roles::heads(scene, roots),
            report: CodeReport::default(),
            sources: HashMap::new(),
        }
    }

    /// The component a layer belongs to: the closest instance at or above it.
    fn part(&self, id: &str) -> Option<Part> {
        let mut end = id.len();
        loop {
            let instance = &id[..end];
            let source = instance.rsplit('/').next()?;
            let stored = self.document.nodes.get(source);
            if let Some(node) = stored.filter(|node| node.kind == Kind::Instance)
                && let Some(component) = &node.master
            {
                return Some(Part {
                    instance: instance.into(),
                    component: component.clone(),
                    path: id[end..].into(),
                });
            }
            end = instance.rfind('/')?;
        }
    }

    /// The custom property behind one of a layer's properties.
    fn variable(&self, node: &Node, path: &str, kind: VariableKind) -> Option<String> {
        let name = node.design.bindings.get(path)?;
        let variable = self.document.design.variables.get(name)?;
        let (property, unitless) = self.names.properties.get(name)?;
        let fits = variable.kind == kind
            && (kind != VariableKind::Number || *unitless == is_unitless(path));
        fits.then(|| property.clone())
    }

    fn bound(&self, node: &Node, path: &str, value: f32) -> Length {
        match self.variable(node, path, VariableKind::Number) {
            Some(property) => Length::Var(property),
            None => Length::Px(value),
        }
    }

    fn tone(&self, node: &Node, path: &str, value: &str, opacity: f32) -> Tone {
        match self.variable(node, path, VariableKind::Color) {
            Some(property) => Tone::Var { property, opacity },
            None => Tone::Plain(color(value, opacity)),
        }
    }

    fn warn(&mut self, item: &Item, what: &str) {
        self.page.svg.warn(item, what);
    }

    fn layer(&mut self, index: usize, place: Place, control: bool) -> Option<El> {
        let scene = self.scene;
        let item = &scene.items[index];
        let node = &item.node;
        if !node.visible {
            return None;
        }
        let effects = item.effects();
        let mut el = El {
            id: node.id.clone(),
            name: label(item).to_owned(),
            tag: "div",
            attributes: Vec::new(),
            rules: Vec::new(),
            inside: Inside::Markup(String::new()),
            part: self.part(&node.id),
            floats: matches!(place, Place::Free { .. }),
        };
        if self.options.layer_ids {
            el.attributes.push(("data-ink-id".into(), node.id.clone()));
            el.attributes.push(("data-ink-name".into(), node.name.clone()));
        }
        if !matches!(place, Place::Root) {
            for (axis, value) in &node.design.theme {
                if let Some(attribute) = self.names.attributes.get(axis) {
                    el.attributes.push((attribute.clone(), value.clone()));
                }
            }
        }
        if let Some(why) = flat(scene, item, &effects) {
            self.picture(&mut el, index, place, why);
        } else if node.kind == Kind::Text {
            self.text(&mut el, index, place, control, &effects);
        } else if matches!(Shape::of(item), Some(Shape::Curves)) {
            self.drawing(&mut el, index, place, &effects);
        } else if layout::container(node) && self.is_artwork(index) {
            self.artwork(&mut el, index, place, &effects);
        } else {
            self.boxed(&mut el, index, place, control, &effects);
        }
        Some(el)
    }

    /// Makes an element what its layer is, and notes a guess.
    fn cast(&mut self, el: &mut El, item: &Item, role: roles::Role) {
        el.tag = role.tag;
        for (name, value) in role.attributes {
            el.attributes.push((name.into(), value));
        }
        if let Some(guess) = role.guess {
            self.report.guessed.push(noted(item, guess));
        }
    }

    /// Where the layer goes and how large it is. `own` tells which sides its content gives it.
    fn put(&mut self, item: &Item, place: Place, own: [bool; 2], anchors: bool) -> Rules {
        let scene = self.scene;
        let node = &item.node;
        let mut rules = Rules::default();
        let size = |rules: &mut Rules, builder: &Self, axis: usize| {
            let (property, prefix, path) = [("width", "w", "width"), ("height", "h", "height")][axis];
            let resolved = [item.local.width, item.local.height][axis];
            match modes(node)[axis] {
                Sizing::Fixed => {
                    let stored = [node.width, node.height][axis];
                    rules.length(property, prefix, &builder.bound(node, path, stored));
                }
                Sizing::Fit if own[axis] => {}
                Sizing::Fit | Sizing::Fill => rules.length(property, prefix, &Length::Px(resolved)),
            }
        };
        if anchors && !matches!(place, Place::Free { .. }) {
            rules.key("position", "relative", "relative");
        }
        match place {
            Place::Root => {
                let fluid = self.options.fluid
                    && item.parent_index.is_none()
                    && node.kind == Kind::Frame
                    && arranges(node)
                    && node.width_mode == Sizing::Fixed;
                if fluid {
                    rules.key("width", "100%", "w-full");
                } else {
                    size(&mut rules, self, 0);
                }
                size(&mut rules, self, 1);
            }
            Place::Flow(parent) => {
                let around = &scene.items[parent].node;
                let main = usize::from(around.layout.direction == Direction::Column);
                let definite =
                    modes(around)[main] != Sizing::Fit || around.flow.is_limited(main);
                for axis in 0..2 {
                    match (modes(node)[axis], axis == main) {
                        (Sizing::Fill, true) if definite => {
                            rules.key("flex", "1 1 0px", "flex-[1_1_0px]");
                            if node.flow.limits(axis)[0].is_none() {
                                let (property, class) =
                                    [("min-width", "min-w-0"), ("min-height", "min-h-0")][axis];
                                rules.key(property, "0", class);
                            }
                        }
                        // With nothing to fill, a layout keeps its own size and the rest fits.
                        (Sizing::Fill, true) if !arranges(node) && own[axis] => {}
                        (Sizing::Fill, false) => rules.key("align-self", "stretch", "self-stretch"),
                        _ => size(&mut rules, self, axis),
                    }
                }
                if !rules.has("flex") {
                    rules.key("flex-shrink", "0", "shrink-0");
                }
            }
            Place::Cell(parent) => {
                let around = &scene.items[parent].node;
                for axis in 0..2 {
                    match (modes(node)[axis], axis) {
                        (Sizing::Fill, 0) => {
                            rules.key("justify-self", "stretch", "justify-self-stretch");
                            if node.flow.min_width.is_none() {
                                rules.key("min-width", "0", "min-w-0");
                            }
                        }
                        (Sizing::Fill, _) => rules.key("align-self", "stretch", "self-stretch"),
                        _ => size(&mut rules, self, axis),
                    }
                }
                let across = node.flow.column_span;
                let fixed = match &around.layout.tracks {
                    Some(tracks) => Some(tracks.len()),
                    None if around.layout.min_column.is_none() => {
                        around.layout.columns.map(usize::from)
                    }
                    None => None,
                };
                if across > 1 && fixed.is_some_and(|columns| usize::from(across) >= columns) {
                    rules.key("grid-column", "1 / -1", "col-span-full");
                } else if across > 1 {
                    let class = format!("col-span-{across}");
                    rules.named("grid-column", format!("span {across} / span {across}"), class);
                    if around.layout.min_column.is_some() {
                        self.warn(
                            item,
                            "spans several columns, which adds columns when the grid has fewer",
                        );
                    }
                }
                let down = node.flow.row_span;
                if down > 1 {
                    let class = format!("row-span-{down}");
                    rules.named("grid-row", format!("span {down} / span {down}"), class);
                }
            }
            Place::Free { at, inset } => {
                rules.key("position", "absolute", "absolute");
                rules.length("left", "left", &Length::Px(at[0] - inset[3]));
                rules.length("top", "top", &Length::Px(at[1] - inset[0]));
                let filled = item.parent_index.is_some();
                for axis in 0..2 {
                    if modes(node)[axis] == Sizing::Fill && filled {
                        let (property, far) = [("right", inset[1]), ("bottom", inset[2])][axis];
                        rules.length(property, property, &Length::Px(-far));
                    } else {
                        size(&mut rules, self, axis);
                    }
                }
            }
        }
        for (property, prefix, path, limit) in [
            ("min-width", "min-w", "flow.min_width", node.flow.min_width),
            ("max-width", "max-w", "flow.max_width", node.flow.max_width),
            ("min-height", "min-h", "flow.min_height", node.flow.min_height),
            ("max-height", "max-h", "flow.max_height", node.flow.max_height),
        ] {
            if let Some(limit) = limit {
                rules.length(property, prefix, &self.bound(node, path, limit));
            }
        }
        let flips = match (node.flip_x, node.flip_y) {
            (false, false) => "",
            (true, false) => " scale(-1,1)",
            (false, true) => " scale(1,-1)",
            (true, true) => " scale(-1,-1)",
        };
        if node.rotation != 0. || !flips.is_empty() {
            let turn = if node.rotation == 0. {
                String::new()
            } else {
                format!("rotate({}deg)", n(node.rotation))
            };
            rules.raw("transform", format!("{turn}{flips}").trim().into());
        }
        rules
    }

    /// How a row, column or grid places what is in it. `border` is the stroke that the page
    /// counts as part of the box.
    fn arrange(&mut self, item: &Item, border: [f32; 4]) -> Rules {
        let scene = self.scene;
        let node = &item.node;
        let layout = &node.layout;
        let mut rules = Rules::default();
        let shown = || {
            let children = item.children.iter().map(|child| &scene.items[*child].node);
            children.filter(|child| child.visible && !child.flow.absolute)
        };
        let gap = self.bound(node, "layout.gap", layout.gap);
        let line_gap = match layout.line_gap {
            Some(line) => self.bound(node, "layout.line_gap", line),
            None => gap.clone(),
        };
        let gaps = |rules: &mut Rules, columns: &Length, rows: &Length| {
            let negative = |length: &Length| matches!(length, Length::Px(value) if *value < 0.);
            if negative(columns) || negative(rows) {
                return true;
            }
            let none = |length: &Length| matches!(length, Length::Px(value) if *value == 0.);
            if columns == rows {
                if !none(columns) {
                    rules.length("gap", "gap", columns);
                }
            } else {
                rules.length("column-gap", "gap-x", columns);
                rules.length("row-gap", "gap-y", rows);
            }
            false
        };
        let direction = layout.direction;
        let overlap;
        if direction == Direction::Grid {
            rules.key("display", "grid", "grid");
            let fits = node.width_mode == Sizing::Fit && !node.flow.is_limited(0);
            let least = layout
                .min_column
                .map(|least| self.bound(node, "layout.min_column", least).css());
            let (template, class) = match (layout.tracks.as_deref(), layout.columns, least) {
                (Some(tracks), _, _) => (grid_template(tracks), None),
                (None, count, None) => {
                    let count = count.unwrap_or(1);
                    (
                        format!("repeat({count},minmax(0,1fr))"),
                        Some(format!("grid-cols-{count}")),
                    )
                }
                (None, count, Some(least)) if fits => {
                    let spans = shown().map(|child| usize::from(child.flow.column_span));
                    let count = count.map_or_else(|| spans.sum::<usize>(), usize::from);
                    let count = count.clamp(1, usize::from(ink_model::MAX_TRACKS));
                    (format!("repeat({count},minmax({least},1fr))"), None)
                }
                (None, None, Some(least)) => (
                    format!("repeat(auto-fill,minmax(min({least},100%),1fr))"),
                    None,
                ),
                (None, Some(count), Some(least)) => {
                    let between = match (&gap, count) {
                        (_, 1) => String::new(),
                        (Length::Px(gap), _) => {
                            format!(" - {}px", n(gap * f32::from(count - 1)))
                        }
                        (gap, _) => format!(" - {} * {}", count - 1, gap.css()),
                    };
                    (
                        format!(
                            "repeat(auto-fill,minmax(min(100%,max({least},(100%{between}) / \
                             {count})),1fr))"
                        ),
                        None,
                    )
                }
            };
            let class = class
                .unwrap_or_else(|| format!("grid-cols-[{}]", rules::spaced(&template)));
            rules.named("grid-template-columns", template, class);
            overlap = gaps(&mut rules, &gap, &line_gap);
            let (value, class) = match layout.justify {
                Align::Center => ("center", "justify-items-center"),
                Align::End => ("end", "justify-items-end"),
                _ => ("start", "justify-items-start"),
            };
            rules.key("justify-items", value, class);
            let (value, class) = match layout.align {
                Align::Center => ("center", "items-center"),
                Align::End => ("end", "items-end"),
                _ => ("start", "items-start"),
            };
            rules.key("align-items", value, class);
            // Rows only share what is left when a layer fills down.
            if node.height_mode != Sizing::Fit && !shown().any(|c| c.height_mode == Sizing::Fill)
            {
                rules.key("align-content", "start", "content-start");
            }
        } else {
            let main = usize::from(direction == Direction::Column);
            rules.key("display", "flex", "flex");
            if main == 1 {
                rules.key("flex-direction", "column", "flex-col");
            }
            // A row that fits its content has room for everything on one line.
            let wraps = layout.wrap
                && (modes(node)[main] != Sizing::Fit || node.flow.limits(main)[1].is_some());
            if wraps {
                rules.key("flex-wrap", "wrap", "flex-wrap");
                overlap = if main == 0 {
                    gaps(&mut rules, &gap, &line_gap)
                } else {
                    gaps(&mut rules, &line_gap, &gap)
                };
            } else {
                overlap = gaps(&mut rules, &gap, &gap);
            }
            match layout.justify {
                Align::Start => {}
                Align::Center => rules.key("justify-content", "center", "justify-center"),
                Align::End => rules.key("justify-content", "flex-end", "justify-end"),
                Align::SpaceBetween => {
                    rules.key("justify-content", "space-between", "justify-between");
                }
                Align::SpaceAround => {
                    rules.key("justify-content", "space-around", "justify-around");
                }
            }
            let (value, class) = match layout.align {
                Align::Center => ("center", "items-center"),
                Align::End => ("flex-end", "items-end"),
                _ => ("flex-start", "items-start"),
            };
            rules.key("align-items", value, class);
            if wraps {
                let fills = shown().any(|child| modes(child)[1 - main] == Sizing::Fill);
                let (value, class) = match layout.align {
                    _ if fills => ("stretch", "content-stretch"),
                    Align::Start => ("flex-start", "content-start"),
                    Align::Center => ("center", "content-center"),
                    Align::End => ("flex-end", "content-end"),
                    Align::SpaceBetween => ("space-between", "content-between"),
                    Align::SpaceAround => ("space-around", "content-around"),
                };
                rules.key("align-content", value, class);
            }
        }
        if overlap {
            self.warn(item, "a negative gap was left out");
        }

        // Ink measures padding from the edge of the box, and the page from inside the border.
        let inside = if node.flow.include_stroke { [0.; 4] } else { border };
        let whole = self.variable(node, "layout.padding", VariableKind::Number);
        let sides: Vec<Length> = (0..4)
            .map(|side| {
                let own = match &whole {
                    Some(property) => Length::Var(property.clone()),
                    None => self.bound(node, &format!("layout.padding.{side}"), layout.padding[side]),
                };
                own.less(inside[side])
            })
            .collect();
        let none = |length: &Length| matches!(length, Length::Px(value) if value.abs() < 5e-4);
        if sides.iter().all(|side| *side == sides[0]) {
            if !none(&sides[0]) {
                rules.length("padding", "p", &sides[0]);
            }
        } else {
            let pairs = [
                (0, 2, "padding-block", "py", ["padding-top", "padding-bottom"], ["pt", "pb"]),
                (3, 1, "padding-inline", "px", ["padding-left", "padding-right"], ["pl", "pr"]),
            ];
            for (start, end, both, prefix, each, prefixes) in pairs {
                if sides[start] == sides[end] {
                    if !none(&sides[start]) {
                        rules.length(both, prefix, &sides[start]);
                    }
                    continue;
                }
                for (side, (property, prefix)) in [start, end].into_iter().zip(each.into_iter().zip(prefixes)) {
                    if !none(&sides[side]) {
                        rules.length(property, prefix, &sides[side]);
                    }
                }
            }
        }
        rules
    }

    fn backdrop(&mut self, item: &Item, paint: &Paint) -> Option<Background> {
        let full = |image| Background {
            image,
            size: "100% 100%".into(),
            at: "0 0".into(),
        };
        match &paint.source {
            Source::Gradient {
                shape: GradientShape::Linear,
                from,
                to,
                side,
                stops,
                ..
            } if paint.source.gradient_style().is_none() => {
                let handles = handles(item, [*from, *to, *side]);
                linear(item, handles, stops, paint.opacity).map(full)
            }
            source @ Source::Image { .. } if paint.opacity >= 1. => {
                let (asset, _, fit, crop) = crate::image::placement(&self.scene.images, source)?;
                if crop.is_some() {
                    return self.page.background(item, paint);
                }
                let (document, scene) = (self.document, self.scene);
                let known = self.sources.entry(asset.to_owned());
                let source = known.or_insert_with(|| image_source(document, scene, asset));
                let source = source.as_ref()?;
                let (size, at) = match fit {
                    ImageFit::Cover => ("cover", "center"),
                    ImageFit::Contain => ("contain", "center"),
                    ImageFit::Stretch => ("100% 100%", "0 0"),
                };
                Some(Background {
                    image: format!("url({source})"),
                    size: size.into(),
                    at: at.into(),
                })
            }
            _ => self.page.background(item, paint),
        }
    }

    /// Corners, fills and shadows of a box. `None` when CSS has no way to say them.
    fn paint(&mut self, item: &Item, shape: Shape, effects: &[EffectKind]) -> Option<Rules> {
        let node = &item.node;
        let mut rules = Rules::default();
        match shape {
            Shape::Box(_, radii) => {
                if radii.is_smooth() {
                    self.warn(item, "smooth corners became round ones");
                }
                let fitted = geometry::corner(item.frame(), radii).0;
                let even = fitted.iter().all(|radius| (radius - fitted[0]).abs() < 1e-4);
                let short = item.local.width.min(item.local.height);
                if fitted.iter().any(|radius| *radius > 0.) {
                    let bound = self.variable(node, "radius", VariableKind::Number);
                    if let Some(property) = bound.filter(|_| even) {
                        rules.length("border-radius", "rounded", &Length::Var(property));
                    } else if even && node.radius * 2. >= short - 0.01 && short > 0. {
                        rules.key("border-radius", "9999px", "rounded-full");
                    } else if even {
                        let radius = format!("{}px", n(fitted[0]));
                        rules.named("border-radius", radius.clone(), format!("rounded-[{radius}]"));
                    } else {
                        let all = corners(geometry::Radii::from(fitted));
                        let class = format!("rounded-[{}]", rules::spaced(&all));
                        rules.named("border-radius", all, class);
                    }
                }
            }
            Shape::Ellipse(_) => rules.key("border-radius", "50%", "rounded-[50%]"),
            Shape::Curves | Shape::Glyphs => return None,
        }
        let fills = node.fills(item.local.width, item.local.height);
        if fills
            .iter()
            .any(|paint| paint.blend != Blend::Normal || paint.pattern.is_some())
        {
            return None;
        }
        // The first fill is the layer's own one, which a variable can drive.
        let own = node.fill.is_some() && node.appearance.fill.visible && node.appearance.fill.opacity > 0.;
        let mut layers = Vec::new();
        for (index, paint) in fills.iter().enumerate() {
            match &paint.source {
                Source::Solid { color: value } if index == 0 => {
                    let tone = if own {
                        self.tone(node, "fill", value, paint.opacity)
                    } else {
                        Tone::Plain(color(value, paint.opacity))
                    };
                    rules.tone("background-color", "bg", &tone);
                }
                _ => layers.push(self.backdrop(item, paint)?),
            }
        }
        if !layers.is_empty() {
            // CSS lists the top layer first.
            layers.reverse();
            let embedded = layers.iter().any(|layer| layer.image.starts_with("url("));
            let mut put = |property: &str, value: String| {
                if embedded {
                    rules.inline(property, value);
                } else {
                    rules.raw(property, value);
                }
            };
            put("background-image", list(&layers, |layer| &layer.image));
            put("background-size", list(&layers, |layer| &layer.size));
            put("background-position", list(&layers, |layer| &layer.at));
            put("background-repeat", "no-repeat".into());
        }
        let mut shadows = Vec::new();
        let cast = paint::shadow_shape(item);
        let behind = effects.iter().any(is_backdrop);
        let stored = node.shadow.is_some() && node.appearance.shadow.visible;
        for (index, effect) in effects.iter().enumerate() {
            let drop = drop_shadow(effect).zip(cast);
            let (inset, shadow, strength, grow) = match (drop, inner_shadow(effect)) {
                (Some((shadow, (strength, grow))), _) => ("", shadow, strength, grow),
                (None, Some(shadow)) => ("inset ", shadow, 1., 0.),
                (None, None) => continue,
            };
            // CSS never draws a shadow under its box, which shows through a sheer fill.
            if shadow.blend != Blend::Normal || (strength < 1. && !behind) {
                return None;
            }
            let tone = if index == 0 && stored && drop.is_some() {
                self.tone(node, "shadow.color", &shadow.color, shadow.opacity * strength)
            } else {
                Tone::Plain(color(&shadow.color, shadow.opacity * strength))
            };
            shadows.push(format!(
                "{inset}{}px {}px {}px {}px {}",
                n(shadow.x),
                n(shadow.y),
                n(shadow.blur),
                n(shadow.spread + grow),
                tone.css(),
            ));
        }
        if !shadows.is_empty() {
            shadows.reverse();
            let all = shadows.join(",");
            let class = format!("shadow-[{}]", rules::spaced(&all));
            rules.named("box-shadow", all, class);
        }
        Some(rules)
    }

    /// The stroke of a box. Returns the widths of a border, which takes room in the page.
    fn stroke(
        &mut self,
        rules: &mut Rules,
        over: &mut String,
        item: &Item,
        shape: Shape,
        lays_out: bool,
    ) -> [f32; 4] {
        let node = &item.node;
        let Some(strokes) = node.stroke_style() else {
            return [0.; 4];
        };
        let plain = solid(&strokes.paints);
        let boxy = match shape {
            Shape::Box(_, radii) => !radii.is_smooth(),
            Shape::Ellipse(_) => true,
            Shape::Curves | Shape::Glyphs => false,
        };
        let solid = strokes.dashes.is_empty() && strokes.art.is_empty();
        if let Some((value, opacity)) = plain.filter(|_| boxy && solid) {
            let tone = self.tone(node, "stroke.color", &value, opacity);
            let widths = strokes.widths;
            // Padding has to leave room for a border, or the content would move.
            let room = !lays_out
                || node.flow.include_stroke
                || (0..4).all(|side| node.layout.padding[side] >= widths[side]);
            if strokes.align == StrokeAlign::Inside && room {
                match strokes.uniform() {
                    Some(width) => {
                        let width = self.bound(node, "stroke.width", width);
                        let class = match &width {
                            Length::Px(width) if (*width - 1.).abs() < 1e-3 => "border".into(),
                            Length::Px(width) if (width - width.round()).abs() < 1e-3 => {
                                format!("border-{}", width.round())
                            }
                            Length::Px(width) => format!("border-[{}px]", n(*width)),
                            other => format!("border-[length:{}]", other.css()),
                        };
                        rules.named("border-width", width.css(), class);
                    }
                    None => rules.raw(
                        "border-width",
                        widths.map(|width| format!("{}px", n(width))).join(" "),
                    ),
                }
                rules.key("border-style", "solid", "border-solid");
                rules.tone("border-color", "border", &tone);
                return widths;
            }
            if let Some(width) = strokes.uniform() {
                let offset = match strokes.align {
                    StrokeAlign::Inside => -width,
                    StrokeAlign::Center => -width / 2.,
                    StrokeAlign::Outside => 0.,
                };
                rules.raw("outline", format!("{}px solid {}", n(width), tone.css()));
                if offset != 0. {
                    rules.raw("outline-offset", format!("{}px", n(offset)));
                }
                return [0.; 4];
            }
        }
        self.page.stroke(over, item);
        if !over.is_empty() {
            self.warn(item, "its stroke is drawn over it at the size it has in Ink");
        }
        [0.; 4]
    }

    /// Opacity, blending, blurs and clipping.
    fn finish(&mut self, rules: &mut Rules, item: &Item, effects: &[EffectKind]) {
        let node = &item.node;
        if let Some(fade) = &node.appearance.finish().fade {
            rules.parse(&fade_mask(fade));
        }
        if let Some(property) = self.variable(node, "opacity", VariableKind::Number) {
            rules.raw("opacity", format!("var({property})"));
        } else if node.opacity < 1. {
            let percent = node.opacity * 100.;
            let class = if (percent - percent.round()).abs() < 1e-3 {
                format!("opacity-{}", percent.round())
            } else {
                format!("opacity-[{}]", n(node.opacity))
            };
            rules.named("opacity", n(node.opacity).to_string(), class);
        }
        if node.appearance.blend != Blend::Normal {
            rules.raw("mix-blend-mode", css_blend(node.appearance.blend).into());
        }
        rules.parse(&self.page.filters(item, effects));
        let mut radius = 0_f32;
        for effect in effects {
            match effect {
                EffectKind::BackdropBlur(blur) if blur.ramp().is_none() => {
                    radius += blur.radius * blur.radius;
                }
                EffectKind::BackdropBlur(_) | EffectKind::Glass(_) => {
                    self.warn(item, "glass and blurs that change across the layer were left out");
                }
                _ => {}
            }
        }
        if radius > 0. {
            let blur = format!("blur({}px)", n(radius.sqrt() / 2.));
            rules.raw("-webkit-backdrop-filter", blur.clone());
            rules.raw("backdrop-filter", blur);
        }
        if node.clip && node.kind == Kind::Frame {
            rules.key("overflow", "hidden", "overflow-hidden");
        }
    }

    fn boxed(
        &mut self,
        el: &mut El,
        index: usize,
        place: Place,
        control: bool,
        effects: &[EffectKind],
    ) {
        let scene = self.scene;
        let item = &scene.items[index];
        let node = &item.node;
        let lays_out = arranges(node);
        let component = el.part.as_ref().filter(|part| part.path.is_empty());
        let component = component.and_then(|part| self.document.nodes.get(&part.component));
        let role = roles::container(
            self.document,
            item,
            component.map(|node| node.name.as_str()),
            control,
        );
        self.cast(el, item, role);
        let control = control || matches!(el.tag, "button" | "a");

        let mut look = Rules::default();
        let (mut under, mut over) = (String::new(), String::new());
        let mut border = [0.; 4];
        if let Some(shape) = Shape::of(item) {
            match self.paint(item, shape, effects) {
                Some(rules) => look = rules,
                None => {
                    let mut drawing = Pieces::default();
                    self.page.svg.shape_shadows(&mut drawing, item, effects);
                    self.page.svg.fills(&mut drawing, item, effects);
                    under = self.page.inline(item, &drawing.finish());
                    if !under.is_empty() {
                        self.warn(item, "its fill is drawn at the size it has in Ink");
                    }
                }
            }
            border = self.stroke(&mut look, &mut over, item, shape, lays_out);
        }
        self.finish(&mut look, item, effects);
        let inner = if lays_out {
            self.arrange(item, border)
        } else {
            Rules::default()
        };

        let grid = node.layout.direction == Direction::Grid;
        let mut layers = Vec::new();
        for child in &item.children {
            let inside = &scene.items[*child];
            let floats = !lays_out || inside.node.flow.absolute;
            let spot = if floats {
                Place::Free {
                    at: [inside.local.x, inside.local.y],
                    inset: border,
                }
            } else if grid {
                Place::Cell(index)
            } else {
                Place::Flow(index)
            };
            let Some(layer) = self.layer(*child, spot, control) else {
                continue;
            };
            if floats {
                let why = if lays_out {
                    ABSOLUTE.to_owned()
                } else {
                    format!("{} places its layers freely", label(item))
                };
                self.report.absolute.push(noted(inside, why));
            }
            layers.push(layer);
        }
        // The page draws positioned layers over the others, and Ink draws in layer order.
        let mut above = false;
        for layer in &mut layers {
            if layer.floats {
                above = true;
            } else if above && !layer.rules.iter().any(|decl| decl.property == "position") {
                let mut rules = Rules::default();
                rules.key("position", "relative", "relative");
                layer.rules.insert(0, rules.0.remove(0));
            }
        }
        let anchors =
            layers.iter().any(|layer| layer.floats) || !under.is_empty() || !over.is_empty();
        // A frame that fits layers it places freely has no size in the page without one.
        let mut rules = self.put(item, place, [lays_out; 2], anchors);
        rules.extend(inner);
        rules.extend(look);
        el.rules = rules.0;
        el.inside = Inside::Layers {
            under,
            layers,
            over,
        };
    }

    fn text(
        &mut self,
        el: &mut El,
        index: usize,
        place: Place,
        control: bool,
        effects: &[EffectKind],
    ) {
        let scene = self.scene;
        let item = &scene.items[index];
        let node = &item.node;
        let fills = node.fills(item.local.width, item.local.height);
        let flat = solid(&fills);
        let plain = |shadow: &ink_model::ShadowEffect| {
            shadow.blend == Blend::Normal && shadow.spread == 0.
        };
        let decorated = node.stroke_style().is_some()
            || effects.iter().any(|effect| inner_shadow(effect).is_some())
            || !effects.iter().filter_map(drop_shadow).all(plain);
        let live = item.text.is_some()
            && node.text_path().is_none()
            && !decorated
            && rich::is_live(item, effects);
        let Some((value, opacity)) = flat.filter(|_| live) else {
            self.warn(
                item,
                "text became outlines to keep its fill, stroke, effects, list or path",
            );
            return self.drawing(el, index, place, effects);
        };
        let role = roles::text(item, &self.heads, control);
        self.cast(el, item, role);

        let kind = &node.typography;
        let style = node.text_style();
        let mut look = Rules::default();
        match self.variable(node, "font_family", VariableKind::Text) {
            Some(property) => look.raw("font-family", format!("var({property}),sans-serif")),
            None => look.raw("font-family", rich::families(&node.font_family)),
        }
        match self.bound(node, "font_size", node.font_size) {
            Length::Px(size) => {
                let size = format!("{}px", n(size));
                look.named("font-size", size.clone(), format!("text-[{size}]"));
            }
            other => look.raw("font-size", other.css()),
        }
        match self.variable(node, "font_weight", VariableKind::Number) {
            Some(property) => look.raw("font-weight", format!("var({property})")),
            None => {
                let class = match node.font_weight {
                    100 => "font-thin".into(),
                    200 => "font-extralight".into(),
                    300 => "font-light".into(),
                    400 => "font-normal".into(),
                    500 => "font-medium".into(),
                    600 => "font-semibold".into(),
                    700 => "font-bold".into(),
                    800 => "font-extrabold".into(),
                    900 => "font-black".into(),
                    weight => format!("font-[{weight}]"),
                };
                look.named("font-weight", node.font_weight.to_string(), class);
            }
        }
        let lines = item.text.as_ref().map(|block| block.lines.as_slice());
        let measured = lines.and_then(|lines| {
            let (first, last) = (lines.first()?, lines.last()?);
            Some((last.bottom - first.top) / lines.len() as f32 / node.font_size)
        });
        let bound = self.variable(node, "typography.line_height", VariableKind::Number);
        if let Some(property) = bound {
            look.raw("line-height", format!("var({property})"));
        } else if let Some(height) = kind.line_height.or(measured).filter(|height| height.is_finite())
        {
            // Three places are less than a hundredth of a pixel at any size in use.
            let height = (f64::from(height) * 1000.).round() / 1000.;
            look.named("line-height", height.to_string(), format!("leading-[{height}]"));
        }
        match self.bound(node, "typography.letter_spacing", kind.letter_spacing) {
            Length::Px(0.) => {}
            Length::Px(space) => {
                let space = format!("{}px", n(space));
                look.named("letter-spacing", space.clone(), format!("tracking-[{space}]"));
            }
            other => look.raw("letter-spacing", other.css()),
        }
        look.tone("color", "text", &self.tone(node, "fill", &value, opacity));
        match kind.align {
            TextAlign::Start => {}
            TextAlign::Left => look.key("text-align", "left", "text-left"),
            TextAlign::Center => look.key("text-align", "center", "text-center"),
            TextAlign::Right => look.key("text-align", "right", "text-right"),
            TextAlign::Justify => look.key("text-align", "justify", "text-justify"),
        }
        if kind.italic {
            look.key("font-style", "italic", "italic");
        }
        match rich::decoration(&style) {
            "none" => {}
            "underline" => look.key("text-decoration-line", "underline", "underline"),
            "line-through" => look.key("text-decoration-line", "line-through", "line-through"),
            both => look.raw("text-decoration-line", both.into()),
        }
        look.parse(&rich::opentype(&style));
        if let Some((strength, _)) = paint::shadow_shape(item) {
            let shadows: Vec<_> = effects
                .iter()
                .rev()
                .filter_map(drop_shadow)
                .map(|shadow| {
                    format!(
                        "{}px {}px {}px {}",
                        n(shadow.x),
                        n(shadow.y),
                        n(shadow.blur),
                        color(&shadow.color, shadow.opacity * strength)
                    )
                })
                .collect();
            if !shadows.is_empty() {
                look.raw("text-shadow", shadows.join(","));
            }
        }
        if node.hugs_text() {
            if node.text.contains('\n') {
                look.key("white-space", "pre", "whitespace-pre");
            } else {
                look.key("white-space", "nowrap", "whitespace-nowrap");
            }
        } else {
            look.key("white-space", "pre-wrap", "whitespace-pre-wrap");
        }
        if kind.paragraph_spacing != 0. {
            self.warn(item, "the space between its paragraphs was left out");
        }
        let content = rich::line(&node.segments(), &style, 0, &node.text);
        let down = match kind.vertical_align {
            VerticalAlign::Top => None,
            VerticalAlign::Middle => Some(("center", "justify-center")),
            VerticalAlign::Bottom => Some(("flex-end", "justify-end")),
        };
        if let Some((value, class)) = down.filter(|_| node.height_mode != Sizing::Fit) {
            if content.contains('<') {
                self.warn(item, "text with several styles starts at the top of its box");
            } else {
                look.key("display", "flex", "flex");
                look.key("flex-direction", "column", "flex-col");
                look.key("justify-content", value, class);
            }
        }
        self.finish(&mut look, item, effects);
        let own = [
            node.width_mode == Sizing::Fit,
            node.height_mode == Sizing::Fit,
        ];
        let mut rules = self.put(item, place, own, false);
        rules.extend(look);
        el.rules = rules.0;
        el.inside = Inside::Text(content);
    }

    /// A path, a shape made of others or text as outlines: an SVG of the layer's size.
    fn drawing(&mut self, el: &mut El, index: usize, place: Place, effects: &[EffectKind]) {
        let scene = self.scene;
        let item = &scene.items[index];
        let mut drawing = Pieces::default();
        self.page.svg.shape_shadows(&mut drawing, item, effects);
        self.page.svg.fills(&mut drawing, item, effects);
        self.page.svg.strokes(&mut drawing, item);
        let drawing = drawing.finish();
        let defs = self.page.svg.take_defs();
        self.vector(el, item, place, effects, format!("{defs}{drawing}"), false);
    }

    fn vector(
        &mut self,
        el: &mut El,
        item: &Item,
        place: Place,
        effects: &[EffectKind],
        markup: String,
        clips: bool,
    ) {
        el.tag = "svg";
        let (width, height) = (item.local.width.max(1.), item.local.height.max(1.));
        let view = format!("0 0 {} {}", n(width), n(height));
        el.attributes.push(("viewBox".into(), view));
        el.attributes.push(("fill".into(), "none".into()));
        let mut look = Rules::default();
        if !clips {
            look.key("overflow", "visible", "overflow-visible");
        }
        self.finish(&mut look, item, effects);
        let mut rules = self.put(item, place, [false; 2], false);
        rules.extend(look);
        el.rules = rules.0;
        el.inside = Inside::Markup(markup);
    }

    /// Whether a frame or group is a drawing: shapes placed freely, with a curve among them and
    /// nothing a page lays out.
    fn is_artwork(&self, index: usize) -> bool {
        let mut curves = 0;
        self.is_drawn(index, &mut curves, true) && curves > 0
    }

    fn is_drawn(&self, index: usize, curves: &mut usize, top: bool) -> bool {
        let item = &self.scene.items[index];
        let node = &item.node;
        if !node.visible {
            return true;
        }
        let effects = item.effects();
        let simple = node.kind != Kind::Text
            && flat(self.scene, item, &effects).is_none()
            && effects.iter().all(|effect| drop_shadow(effect).is_some())
            && node.appearance.finish().is_empty()
            && (top || node.appearance.blend == Blend::Normal && !node.clip)
            && !arranges(node)
            && node.design.theme.is_empty();
        if !simple {
            return false;
        }
        if matches!(Shape::of(item), Some(Shape::Curves)) {
            *curves += 1;
        }
        let mut children = item.children.iter();
        children.all(|child| self.is_drawn(*child, curves, false))
    }

    fn artwork(&mut self, el: &mut El, index: usize, place: Place, effects: &[EffectKind]) {
        let scene = self.scene;
        let item = &scene.items[index];
        let mut markup = String::new();
        self.draw(&mut markup, index, None);
        let defs = self.page.svg.take_defs();
        let clips = item.node.clip;
        // The frame's own shadow is part of the drawing.
        let rest: Vec<_> = match Shape::of(item) {
            Some(_) => effects
                .iter()
                .filter(|effect| drop_shadow(effect).is_none())
                .cloned()
                .collect(),
            None => effects.to_vec(),
        };
        self.vector(el, item, place, &rest, format!("{defs}{markup}"), clips);
    }

    fn draw(&mut self, out: &mut String, index: usize, place: Option<Transform>) {
        let scene = self.scene;
        let item = &scene.items[index];
        if !item.node.visible {
            return;
        }
        let effects = item.effects();
        if let Some(place) = place {
            let opacity = match item.node.opacity {
                opacity if opacity < 1. => format!(" opacity=\"{}\"", n(opacity)),
                _ => String::new(),
            };
            let [a, b, c, d] = [place.sx, place.ky, place.kx, place.sy]
                .map(|value| (f64::from(value) * 1e6).round() / 1e6 + 0.);
            out.push_str(&format!(
                "<g transform=\"matrix({a},{b},{c},{d},{},{})\"{opacity}>",
                n(place.tx),
                n(place.ty)
            ));
        }
        let shaped = Shape::of(item).is_some();
        if shaped {
            let mut drawing = Pieces::default();
            self.page.svg.shape_shadows(&mut drawing, item, &effects);
            self.page.svg.fills(&mut drawing, item, &effects);
            out.push_str(&drawing.finish());
        }
        for child in &item.children {
            self.draw(out, *child, Some(scene.items[*child].placement()));
        }
        if shaped {
            let mut drawing = Pieces::default();
            self.page.svg.strokes(&mut drawing, item);
            out.push_str(&drawing.finish());
        }
        if place.is_some() {
            out.push_str("</g>");
        }
    }

    /// The layer and everything in it as one image, for looks a page has no way to make.
    fn picture(&mut self, el: &mut El, index: usize, place: Place, why: &str) {
        let scene = self.scene;
        let item = &scene.items[index];
        let image = self.page.svg.flattened(index).unwrap_or_default();
        let drawing = self.page.inline(item, &image);
        let note = format!("became an image because of {why}");
        self.warn(item, &note);
        self.report.pictures.push(noted(item, note));
        let mut rules = self.put(item, place, [false; 2], true);
        if item.node.appearance.blend != Blend::Normal {
            rules.raw("mix-blend-mode", css_blend(item.node.appearance.blend).into());
        }
        el.rules = rules.0;
        el.inside = Inside::Markup(drawing);
    }
}

/// A number for a name that stays the same from one run and version of Ink to the next.
fn stable(text: &str) -> u32 {
    text.bytes()
        .fold(0x811c_9dc5_u32, |hash, byte| (hash ^ u32::from(byte)).wrapping_mul(0x0100_0193))
}

/// Writes layers as HTML with real layout. `document` is the whole design, so components on
/// other pages are found, and `scene` has the page the layers are on.
pub fn code(
    document: &Document,
    scene: &Scene,
    ids: &[&str],
    options: CodeOptions,
) -> Result<Code, String> {
    let Selected {
        area,
        roots,
        mut warnings,
    } = selection(scene, ids)?;
    if scene.space_of(&roots).is_some() {
        warnings.push(crate::color_space::BECAME_SRGB.into());
    }
    if scene.peak(&roots) > 0. {
        warnings.push(crate::headroom::ONLY_JPEG.into());
    }
    let scene = &*scene.in_srgb();
    let names = ink_model::css::named(document);
    let mut builder = Builder::new(document, scene, area, &roots, options, &names);
    let single = roots.len() == 1;
    let layers = crate::with_stack(scene.depth, || {
        let mut layers = Vec::new();
        for index in &roots {
            let item = &scene.items[*index];
            let place = if single {
                Place::Root
            } else {
                Place::Free {
                    at: [item.bounds.x - area.x, item.bounds.y - area.y],
                    inset: [0.; 4],
                }
            };
            if let Some(mut layer) = builder.layer(*index, place, false) {
                states::hold(&mut builder, *index, &mut layer);
                layers.push(layer);
            }
        }
        layers
    });
    let Builder {
        page, mut report, ..
    } = builder;
    warnings.extend(page.svg.warnings);

    let system = &document.design;
    report.variables = system.variables.len();
    for (axis, values) in &system.themes {
        if let Some(attribute) = names.attributes.get(axis) {
            let entry = ThemeAxis {
                attribute: attribute.clone(),
                values: values.clone(),
            };
            report.themes.insert(axis.clone(), entry);
        }
    }
    let first = &scene.items[roots[0]];
    let title = if single {
        label(first).to_owned()
    } else {
        document.name.clone()
    };
    // What the layers are drawn in, as far as the design says.
    let theme = document.theme_at(first.node.id.split('/').next().unwrap_or_default());
    let theme: Vec<(String, String, bool)> = theme
        .into_iter()
        .filter_map(|(axis, value)| {
            let first = system.themes.get(&axis)?.first() == Some(&value);
            Some((names.attributes.get(&axis)?.clone(), value, first))
        })
        .collect();
    let sheet = emit::Sheet {
        variables: sheet::variables(document, &names),
        tailwind: sheet::tailwind_theme(document, &names),
        theme,
        title: title.clone(),
    };
    // Several layers keep their places in a box around all of them.
    let layers = if single {
        layers
    } else {
        let mut rules = Rules::default();
        rules.key("position", "relative", "relative");
        rules.length("width", "w", &Length::Px(area.width));
        rules.length("height", "h", &Length::Px(area.height));
        vec![El {
            id: String::new(),
            name: title,
            tag: "div",
            attributes: Vec::new(),
            rules: rules.0,
            inside: Inside::Layers {
                under: String::new(),
                layers,
                over: String::new(),
            },
            part: None,
            floats: false,
        }]
    };
    let markup = emit::write(document, layers, &sheet, options, &mut report);

    let listed = |layers: &[Noted]| {
        let names: Vec<_> = layers.iter().take(4).map(|layer| layer.name.as_str()).collect();
        let more = match layers.len().saturating_sub(4) {
            0 => String::new(),
            more => format!(" and {more} more"),
        };
        format!("{}{more}", names.join(", "))
    };
    let (own, free): (Vec<_>, Vec<_>) = report
        .absolute
        .iter()
        .cloned()
        .partition(|layer| layer.note == ABSOLUTE);
    if !own.is_empty() {
        warnings.push(format!(
            "{}, because Ink places {} that way: {}",
            placed(own.len()),
            if own.len() == 1 { "it" } else { "them" },
            listed(&own)
        ));
    }
    if !free.is_empty() {
        warnings.push(format!(
            "{}, because the frame around {} places its layers freely",
            placed(free.len()),
            if free.len() == 1 { "it" } else { "them" },
        ));
    }
    // Instances of one component say the same thing.
    let mut said: Vec<(String, usize)> = Vec::new();
    let mut places: HashMap<String, usize> = HashMap::new();
    for note in report.guessed.iter().chain(&report.states_left_out) {
        let line = format!("{}: {}", note.name, note.note);
        match places.get(&line) {
            Some(place) => said[*place].1 += 1,
            None => {
                places.insert(line.clone(), said.len());
                said.push((line, 1));
            }
        }
    }
    for (line, times) in said {
        warnings.push(match times {
            1 => line,
            times => format!("{line}, in {times} layers"),
        });
    }
    Ok(Code {
        markup,
        warnings,
        report,
    })
}

/// What the report calls a layer that is absolute in a row, column or grid.
const ABSOLUTE: &str = "absolute in Ink";

fn placed(layers: usize) -> String {
    if layers == 1 {
        "1 layer has a position of its own".into()
    } else {
        format!("{layers} layers have positions of their own")
    }
}
