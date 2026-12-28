//! Reads one Pen layer's own properties into an Ink layer.

use super::{Images, Place, corner_offset};
use crate::icons::{self, Drawn};
use crate::report::Report;
use crate::source::{Object, Theme, Variables, label, text};
use crate::{paint, place, shader_variables, stack};
use ink_model::*;
use serde_json::Value;
use std::collections::BTreeSet;

/// The largest length and coordinate that Ink accepts.
const LARGEST: f32 = 10_000_000.;

/// Pen's `Paint` and the variables inside it, by path within Ink's paint.
type Bound = (Paint, Vec<(String, String)>);

/// Reads one layer's properties and reports the ones nothing asked for.
pub struct Reader<'a, 'f> {
    pub props: &'a Object,
    pub theme: &'a Theme,
    pub variables: &'a Variables,
    /// Holds only the variables that layers can stay bound to.
    pub system: &'a DesignSystem,
    pub images: &'a mut Images<'f>,
    pub report: &'a mut Report,
    pub layer: String,
    pub used: BTreeSet<&'a str>,
    /// Minor part of the file's schema version.
    pub schema: u32,
    node: Node,
}

impl<'a, 'f> Reader<'a, 'f> {
    pub fn new(
        props: &'a Object,
        theme: &'a Theme,
        variables: &'a Variables,
        system: &'a DesignSystem,
        images: &'a mut Images<'f>,
        report: &'a mut Report,
        schema: u32,
    ) -> Self {
        Self {
            props,
            theme,
            variables,
            system,
            images,
            report,
            layer: label(props),
            used: BTreeSet::from([
                "type",
                "id",
                "name",
                "reusable",
                "theme",
                "children",
                "descendants",
                "ref",
                "variant",
            ]),
            schema,
            node: Node::default(),
        }
    }

    /// Converts the layer. Turned and flipped layers keep Pen's corner position.
    pub fn read(mut self, place: &Place) -> Result<Node, String> {
        let kind = text(self.props, "type").to_owned();
        self.node = Node {
            name: self.layer.clone(),
            x: self.number("x").unwrap_or(0.),
            y: self.number("y").unwrap_or(0.),
            rotation: clockwise(self.number("rotation").unwrap_or(0.)),
            flip_x: self.flag("flipX") == Some(true),
            flip_y: self.flag("flipY") == Some(true),
            opacity: self.share("opacity").unwrap_or(1.),
            ..Node::default()
        };
        self.node.visible = self.bound_flag("enabled", "visible").unwrap_or(true);
        let absolute = self.string("layoutPosition").as_deref() == Some("absolute");
        self.node.flow.absolute = absolute && place.flex;
        self.own_theme();
        self.slot();

        let fallback = if kind == "frame" {
            Sizing::Fit
        } else {
            Sizing::Fixed
        };
        let flex = place.flex && !absolute;
        let natural = if kind == "icon" { 24. } else { 0. };
        let width = self.size("width", fallback, flex);
        let height = self.size("height", fallback, flex);
        let node = &mut self.node;
        (node.width_mode, node.width) = (width.0, width.1.unwrap_or(natural));
        (node.height_mode, node.height) = (height.0, height.1.unwrap_or(natural));
        if width.0 != Sizing::Fixed {
            node.flow.width_fallback = width.1;
        }
        if height.0 != Sizing::Fixed {
            node.flow.height_fallback = height.1;
        }

        let mut painted = true;
        match kind.as_str() {
            "frame" => {
                self.node.kind = Kind::Frame;
                self.node.clip = self.bound_flag("clip", "clip").unwrap_or(false);
                self.layout();
                self.free_size();
                self.corners();
            }
            "group" => {
                self.node.kind = Kind::Group;
                (self.node.width_mode, self.node.height_mode) = (Sizing::Fit, Sizing::Fit);
                if self.props.get("fill").is_some_and(paint::has_shader) {
                    self.fills();
                }
                painted = false;
            }
            "rectangle" => self.corners(),
            "ellipse" => self.ellipse(),
            "polygon" => {
                let sides = self.number("polygonCount").unwrap_or(3.).round();
                let limits = Polygon::MIN as f32..=Polygon::MAX as f32;
                if !limits.contains(&sides) {
                    self.lose("Polygon side counts were limited to 3–128");
                }
                self.node.shape.polygon = Some(Polygon {
                    sides: sides.clamp(*limits.start(), *limits.end()) as u32,
                });
                self.node.radius = self
                    .bound_number("cornerRadius", "radius")
                    .unwrap_or(0.)
                    .max(0.);
            }
            "path" => self.path(width.1, height.1),
            "text" => self.text(),
            "note" => {
                self.node.kind = Kind::Frame;
                let (content, spans) = self.content();
                self.node.text = content;
                self.node.typography.spans = spans;
                let color = self.color("color").unwrap_or_else(|| "#FEE484".into());
                self.node.fill = Some(Fill::Solid { color });
                self.node.clip = true;
                self.node.shape.note = Some(Note::default());
                painted = false;
            }
            "icon" => {
                self.icon();
                painted = false;
            }
            "ref" => {
                self.node.kind = Kind::Frame;
                let message = format!(
                    "The component {} is not in this file, so its instances became empty frames",
                    text(self.props, "ref")
                );
                self.report.missing(message, &self.layer);
            }
            "script" => {
                self.script();
                painted = false;
            }
            "browser" => {
                self.browser();
                self.strokes();
                painted = false;
            }
            "connection" => {
                // The line is drawn once every layer has its place.
                self.node.kind = Kind::Path;
                self.used.extend(["source", "target"]);
            }
            other => {
                self.node.kind = Kind::Frame;
                self.lose(&format!("Unknown layer type {other} became an empty frame"));
            }
        }
        if painted {
            self.fills();
            self.strokes();
        }
        self.effects();
        self.finish();
        Ok(self.node)
    }

    fn lose(&mut self, message: &str) {
        self.report.add(message, &self.layer);
    }

    // Values

    fn resolve(&self, value: &Value) -> Value {
        value
            .as_str()
            .and_then(|text| self.variables.resolve(text, self.theme))
            .unwrap_or_else(|| value.clone())
    }

    fn raw(&mut self, key: &'static str) -> Option<Value> {
        self.used.insert(key);
        self.props.get(key).cloned()
    }

    /// A value that Ink cannot keep bound to a variable.
    fn get(&mut self, key: &'static str) -> Option<Value> {
        let value = self.raw(key)?;
        Some(self.fixed(&value, key))
    }

    fn fixed(&mut self, value: &Value, key: &str) -> Value {
        if self.variables.name(value).is_some() {
            self.lose(&format!("Variables for {key} became fixed values"));
        }
        self.resolve(value)
    }

    /// The variable behind a value, when a property of this kind can stay bound to it.
    fn variable(&self, value: &Value, kind: VariableKind) -> Option<String> {
        let name = self.variables.name(value)?;
        let variable = self.system.variables.get(name)?;
        (variable.kind == kind).then(|| name.to_owned())
    }

    /// Resolves a value that a property can be bound to. The variable comes back with the value it
    /// has by default, since the binding supplies the themed one.
    fn part_of(&mut self, value: &Value, key: &str, kind: VariableKind) -> (Value, Option<String>) {
        match self.variable(value, kind) {
            Some(name) => {
                let reference = format!("${name}");
                let value = self
                    .variables
                    .resolve(&reference, self.variables.defaults());
                (value.unwrap_or_default(), Some(name))
            }
            None => (self.fixed(value, key), None),
        }
    }

    fn bind(&mut self, path: impl Into<String>, name: Option<String>) {
        if let Some(name) = name {
            self.node.design.bindings.insert(path.into(), name);
        }
    }

    fn as_number(&mut self, value: &Value, key: &str) -> Option<f32> {
        let number = value
            .as_f64()
            .map(|number| number as f32)
            .filter(|number| number.is_finite());
        if number.is_none() && !value.is_null() {
            self.lose(&format!("Value of {key} could not be read"));
        }
        if number.is_some_and(|number| number.abs() > LARGEST) {
            self.lose(&format!("Value of {key} was too large and got limited"));
        }
        number.map(|number| number.clamp(-LARGEST, LARGEST))
    }

    fn number(&mut self, key: &'static str) -> Option<f32> {
        let value = self.get(key)?;
        self.as_number(&value, key)
    }

    fn bound_number(&mut self, key: &'static str, path: &str) -> Option<f32> {
        let value = self.raw(key)?;
        let (value, name) = self.part_of(&value, key, VariableKind::Number);
        let number = self.as_number(&value, key)?;
        self.bind(path, name);
        Some(number)
    }

    /// A ratio, which Pen writes as a percentage when it comes from a variable.
    fn as_share(&mut self, value: &Value, key: &str) -> Option<f32> {
        let percent = self.variables.name(value).is_some();
        let value = self.fixed(value, key);
        let number = self.as_number(&value, key)?;
        Some((if percent { number / 100. } else { number }).clamp(0., 1.))
    }

    fn share(&mut self, key: &'static str) -> Option<f32> {
        let value = self.raw(key)?;
        self.as_share(&value, key)
    }

    fn flag(&mut self, key: &'static str) -> Option<bool> {
        self.get(key)?.as_bool()
    }

    fn bound_flag(&mut self, key: &'static str, path: &str) -> Option<bool> {
        let value = self.raw(key)?;
        let (value, name) = self.part_of(&value, key, VariableKind::Boolean);
        let flag = value.as_bool()?;
        self.bind(path, name);
        Some(flag)
    }

    fn string(&mut self, key: &'static str) -> Option<String> {
        match self.get(key)? {
            Value::String(text) => Some(text),
            Value::Number(number) => Some(number.to_string()),
            _ => None,
        }
    }

    /// Text that is never a variable reference.
    fn literal(&mut self, key: &'static str) -> String {
        match self.raw(key) {
            Some(Value::String(text)) => text,
            _ => String::new(),
        }
    }

    fn as_color(&mut self, value: &Value) -> Option<(String, Option<String>)> {
        let (value, name) = self.part_of(value, "color", VariableKind::Color);
        let color = value.as_str().and_then(paint::color);
        if color.is_none() {
            self.lose("A color could not be read");
        }
        Some((color?, name))
    }

    fn color(&mut self, key: &'static str) -> Option<String> {
        let value = self.get(key)?;
        self.as_color(&value).map(|(color, _)| color)
    }

    fn part(&mut self, value: &Value, key: &str) -> Option<f32> {
        let part = self.fixed(value.get(key)?, key);
        self.as_number(&part, key)
    }

    // Design system

    fn own_theme(&mut self) {
        let theme = self.props.get("theme").and_then(Value::as_object);
        for (axis, value) in theme.into_iter().flatten() {
            let value = value.as_str().unwrap_or_default();
            let known = self
                .system
                .themes
                .get(axis)
                .is_some_and(|values| values.iter().any(|known| known == value));
            if known {
                self.node
                    .design
                    .theme
                    .insert(axis.clone(), value.to_owned());
            } else {
                self.lose("Theme choices that do not exist were left out");
            }
        }
    }

    fn slot(&mut self) {
        if let Some(Value::Array(list)) = self.raw("slot") {
            self.node.design.slot = Some(ComponentSlot {
                name: self.layer.clone(),
                suggestions: list
                    .iter()
                    .filter_map(|id| id.as_str().map(str::to_owned))
                    .collect(),
            });
        }
    }

    // Shape

    fn size(&mut self, key: &'static str, missing: Sizing, flex: bool) -> (Sizing, Option<f32>) {
        let Some(value) = self.get(key) else {
            return (missing, None);
        };
        let Some(text) = value.as_str() else {
            return (
                Sizing::Fixed,
                self.as_number(&value, key).map(|size| size.max(0.)),
            );
        };
        let (mode, rest) = text.split_once('(').unwrap_or((text, ""));
        let fallback = rest.trim_end_matches(')').trim().parse::<f32>().ok();
        let fallback = fallback.filter(|size| size.is_finite() && *size >= 0.);
        match mode.trim() {
            "fit_content" => (Sizing::Fit, fallback),
            // Pen ignores fill outside a row or column and uses the fallback size, or none.
            "fill_container" if !flex => (Sizing::Fixed, fallback.or(Some(0.))),
            "fill_container" => (Sizing::Fill, fallback),
            _ => {
                self.lose(&format!("Value of {key} could not be read"));
                (missing, None)
            }
        }
    }

    /// Layers in a frame without a layout never give it a size in Pen.
    fn free_size(&mut self) {
        let node = &mut self.node;
        if node.layout.direction != Direction::Free {
            return;
        }
        let flow = &mut node.flow;
        for (mode, size, fallback) in [
            (
                &mut node.width_mode,
                &mut node.width,
                &mut flow.width_fallback,
            ),
            (
                &mut node.height_mode,
                &mut node.height,
                &mut flow.height_fallback,
            ),
        ] {
            if *mode == Sizing::Fit {
                *mode = Sizing::Fixed;
                *size = fallback.take().unwrap_or(0.);
            }
        }
    }

    fn corners(&mut self) {
        let Some(value) = self.raw("cornerRadius") else {
            return;
        };
        let Some(corners) = value.as_array() else {
            self.node.radius = self
                .bound_number("cornerRadius", "radius")
                .unwrap_or(0.)
                .max(0.);
            return;
        };
        let mut radii = [0.; 4];
        let mut names = Vec::new();
        for (index, corner) in corners.iter().take(4).enumerate() {
            let (value, name) = self.part_of(corner, "cornerRadius", VariableKind::Number);
            radii[index] = self.as_number(&value, "cornerRadius").unwrap_or(0.).max(0.);
            names.extend(name.map(|name| (index, name)));
        }
        if names.is_empty() && radii.iter().all(|radius| *radius == radii[0]) {
            self.node.radius = radii[0];
            return;
        }
        self.node.shape.corners = Some(radii);
        for (index, name) in names {
            self.bind(format!("shape.corners.{index}"), Some(name));
        }
    }

    fn ellipse(&mut self) {
        self.node.kind = Kind::Ellipse;
        let inner = self.share("innerRadius").unwrap_or(0.);
        let start = self.number("startAngle").unwrap_or(0.);
        let sweep = self.number("sweepAngle").unwrap_or(360.).clamp(-360., 360.);
        if inner > 0. || sweep.abs() < 360. {
            // Pen measures counterclockwise.
            self.node.shape.arc = Some(ArcShape {
                start: -start + 0.,
                sweep: -sweep + 0.,
                inner,
            });
        }
    }

    fn layout(&mut self) {
        self.node.layout.direction = match self.string("layout").as_deref() {
            Some("none") => Direction::Free,
            Some("vertical") => Direction::Column,
            _ => Direction::Row,
        };
        self.node.layout.gap = self.bound_number("gap", "layout.gap").unwrap_or(0.);
        let mut padding = [0.; 4];
        match self.raw("padding") {
            Some(Value::Array(sides)) => {
                let map: &[usize] = match sides.len() {
                    2 => &[0, 1, 0, 1],
                    4 => &[0, 1, 2, 3],
                    _ => &[],
                };
                for (side, from) in map.iter().enumerate() {
                    let (value, name) =
                        self.part_of(&sides[*from], "padding", VariableKind::Number);
                    padding[side] = self.as_number(&value, "padding").unwrap_or(0.);
                    self.bind(format!("layout.padding.{side}"), name);
                }
            }
            Some(_) => {
                padding = [self.bound_number("padding", "layout.padding").unwrap_or(0.); 4];
            }
            None => {}
        }
        if padding.iter().any(|side| *side < 0.) {
            self.lose("Negative padding became zero");
        }
        self.node.layout.padding = padding.map(|side: f32| side.max(0.));
        let mut align = |key| match self.string(key).as_deref() {
            Some("center") => Align::Center,
            Some("end") => Align::End,
            Some("space_between") => Align::SpaceBetween,
            Some("space_around") => Align::SpaceAround,
            _ => Align::Start,
        };
        let (justify, across) = (align("justifyContent"), align("alignItems"));
        (self.node.layout.justify, self.node.layout.align) = (justify, across);
        self.node.flow.include_stroke = self.flag("layoutIncludeStroke") == Some(true);
    }

    fn path(&mut self, width: Option<f32>, height: Option<f32>) {
        self.node.kind = Kind::Path;
        let geometry = self.literal("geometry");
        let path = ink_paths::parse(&geometry).unwrap_or_else(|error| {
            let message = format!("The outline could not be read ({error}), so the path is empty");
            self.report.missing(message, &self.layer);
            PathData::default()
        });
        let bounds = ink_paths::bounds(&path).unwrap_or_default();
        let view = self.get("viewBox").and_then(|value| {
            let numbers: Vec<f32> = value
                .as_array()?
                .iter()
                .filter_map(|n| n.as_f64().map(|n| n as f32))
                .collect();
            let [x, y, width, height] = <[f32; 4]>::try_from(numbers).ok()?;
            Some(Rect {
                x,
                y,
                width,
                height,
            })
        });
        let view = view.unwrap_or(bounds);
        let node = &mut self.node;
        node.width = width.unwrap_or(view.width).max(0.);
        node.height = height.unwrap_or(view.height).max(0.);
        node.path = path;
        if view.width > 0. && view.height > 0. {
            node.view_box = Some(view);
        } else {
            // A line has no area to stretch, so its curves are moved instead.
            let ratio = |size: f32, view: f32| if view > 0. { size / view } else { 1. };
            let (x, y) = (
                ratio(node.width, view.width),
                ratio(node.height, view.height),
            );
            ink_paths::translate(&mut node.path, -view.x, -view.y);
            ink_paths::scale(&mut node.path, x, y);
        }
        self.node.even_odd = self.string("fillRule").as_deref() == Some("evenodd");
        if (self.node.width_mode, self.node.height_mode) != (Sizing::Fixed, Sizing::Fixed) {
            self.lose("Path with automatic size keeps its last known shape");
        }
    }

    fn icon(&mut self) {
        let library = self
            .string("library")
            .unwrap_or_else(|| icons::MATERIAL.into());
        let name = self.string("icon").unwrap_or_default();
        let weight = if library == icons::MATERIAL {
            self.number("weight")
                .map(|value| value.round().clamp(100., 700.) as u16)
        } else {
            self.used.insert("weight");
            None
        };
        let mut paints = self.stack_of("fill");
        let shader_stack = paints
            .iter()
            .any(|(paint, _)| matches!(paint.source, Source::Shader { .. }))
            .then(|| std::mem::take(&mut paints));
        paints.retain(|(paint, _)| paint.visible);
        if paints.len() > 1 {
            self.lose("Icons keep only their top color");
        }
        let mut variable = None;
        let color = paints.pop().and_then(|(paint, names)| match paint.source {
            Source::Solid { color } => {
                let own = names.into_iter().find(|(path, _)| path == "source.color");
                variable = own.map(|(_, name)| name);
                Some(color)
            }
            source => {
                self.lose("Icons with a gradient or image took a single color");
                Some(source.stops()?.first()?.color.clone())
            }
        });
        let side = self.node.width.min(self.node.height);
        let shown = color.clone().unwrap_or_else(|| "#000000".into());
        match icons::draw(&library, &name, weight, side, &shown) {
            Ok((drawn, quality)) => {
                match quality {
                    Drawn::Exact => {}
                    Drawn::Similar => {
                        self.lose("Feather icons were drawn with their Lucide version")
                    }
                    Drawn::Missing => {
                        let message = format!(
                            "Ink does not have these {library} icons, so a crossed box stands in. \
                             Select one and choose Change icon"
                        );
                        let layer = if self.layer == name || name.is_empty() {
                            self.layer.clone()
                        } else {
                            format!("{} ({name})", self.layer)
                        };
                        self.report.missing(message, &layer);
                    }
                }
                // Pen centers the square icon in its box.
                let own = std::mem::take(&mut self.node);
                let offset = |outer: f32, inner: f32| (outer - inner) / 2.;
                self.node = Node {
                    name: own.name,
                    x: own.x + offset(own.width, side) + drawn.x,
                    y: own.y + offset(own.height, side) + drawn.y,
                    rotation: own.rotation,
                    flip_x: own.flip_x,
                    flip_y: own.flip_y,
                    opacity: own.opacity,
                    visible: own.visible,
                    design: own.design,
                    flow: Flow {
                        absolute: own.flow.absolute,
                        ..Flow::default()
                    },
                    ..drawn
                };
                if let Some(paints) = shader_stack {
                    if let Some(stroke) = &self.node.stroke {
                        let width = stroke.width;
                        let (paints, names) = paints.into_iter().unzip();
                        stack::set_strokes(&mut self.node, width, paints, self.report);
                        self.bind_strokes(names);
                    } else {
                        self.set_fills(paints);
                    }
                    return;
                }
                let place = if self.node.stroke.is_some() {
                    "stroke.color"
                } else {
                    "fill"
                };
                self.bind(place, variable);
                if color.is_none() {
                    self.node.fill = None;
                    self.node.stroke = None;
                }
            }
            Err(error) => {
                self.node.kind = Kind::Frame;
                self.lose(&format!("An icon could not be drawn: {error}"));
                if let Some(paints) = shader_stack {
                    self.set_fills(paints);
                }
            }
        }
    }

    fn text(&mut self) {
        self.node.kind = Kind::Text;
        let (content, spans) = self.content();
        self.node.text = content;
        let usual = if self.schema >= 28 { 14. } else { 16. };
        self.node.font_size = self
            .bound_number("fontSize", "font_size")
            .unwrap_or(usual)
            .clamp(0.1, 4096.);
        self.node.font_family = match self.raw("fontFamily") {
            Some(value) => {
                let (value, name) = self.part_of(&value, "fontFamily", VariableKind::Text);
                self.bind("font_family", name);
                value.as_str().unwrap_or("Inter").to_owned()
            }
            None => "Inter".into(),
        };
        self.node.font_weight = match self.string("fontWeight").as_deref() {
            None | Some("normal") => 400,
            Some("bold") => 700,
            Some(weight) => weight
                .parse::<u16>()
                .map_or(400, |weight| weight.clamp(1, 1000)),
        };
        match self.string("textGrowth").as_deref() {
            Some("fixed-width-height") => {}
            Some("fixed-width") => self.node.height_mode = Sizing::Fit,
            _ => (self.node.width_mode, self.node.height_mode) = (Sizing::Fit, Sizing::Fit),
        }
        let space = self
            .bound_number("letterSpacing", "typography.letter_spacing")
            .unwrap_or(0.)
            .clamp(-4096., 4096.);
        let line = self
            .bound_number("lineHeight", "typography.line_height")
            .filter(|height| *height > 0.)
            .map(|height| height.clamp(0.1, 100.));
        if line.is_none() {
            // Zero stands for the font's own height, which has no number to bind.
            let bindings = &mut self.node.design.bindings;
            if bindings.remove("typography.line_height").is_some() {
                self.lose("Variables for lineHeight became fixed values");
            }
        }
        let italic = self.string("fontStyle").as_deref() == Some("italic");
        let align = match self.string("textAlign").as_deref() {
            Some("center") => TextAlign::Center,
            Some("right") => TextAlign::Right,
            Some("justify") => TextAlign::Justify,
            _ => TextAlign::Left,
        };
        let vertical_align = match self.string("textAlignVertical").as_deref() {
            Some("middle") => VerticalAlign::Middle,
            Some("bottom") => VerticalAlign::Bottom,
            _ => VerticalAlign::Top,
        };
        let underline = self
            .bound_flag("underline", "typography.underline")
            .unwrap_or(false);
        let strikethrough = self
            .bound_flag("strikethrough", "typography.strikethrough")
            .unwrap_or(false);
        let link = self.string("href").filter(|link| !link.is_empty());
        if link.as_ref().is_some_and(|link| !is_link(link)) {
            self.lose("A link that is not a web or mail address was left out");
        }
        self.node.typography = Typography {
            line_height: line,
            letter_spacing: space,
            align,
            vertical_align,
            italic,
            underline,
            strikethrough,
            link: link.filter(|link| is_link(link)),
            spans,
            ..Typography::default()
        };
    }

    /// The text, and the parts of it that are set differently from the layer.
    fn content(&mut self) -> (String, Vec<TextSpan>) {
        match self.raw("content") {
            // Older schemas could bind the text to a variable, which is plain text since 2.28.
            Some(value) if self.schema < 28 && self.variables.name(&value).is_some() => {
                let (value, name) = self.part_of(&value, "content", VariableKind::Text);
                self.bind("text", name);
                (value.as_str().unwrap_or_default().to_owned(), Vec::new())
            }
            Some(Value::String(text)) => (text, Vec::new()),
            Some(Value::Array(runs)) => self.runs(&runs),
            _ => Default::default(),
        }
    }

    fn runs(&mut self, runs: &[Value]) -> (String, Vec<TextSpan>) {
        const MOST: usize = 1024;
        let mut content = String::new();
        let mut spans = Vec::new();
        let (mut end, mut layer_only, mut crowded) = (0, false, false);
        for run in runs.iter().filter_map(Value::as_object) {
            let part = text(run, "content");
            let start = end;
            end += part.encode_utf16().count() as u32;
            content.push_str(part);
            let plain = TextSpan {
                start,
                end,
                ..TextSpan::default()
            };
            let mut span = plain.clone();
            for (key, value) in run {
                let value = self.fixed(value, key);
                match key.as_str() {
                    "content" => {}
                    "fontFamily" => {
                        let family = value.as_str().map(str::trim);
                        let family = family.filter(|name| !name.is_empty() && name.len() <= 4096);
                        span.font_family = family.map(str::to_owned);
                    }
                    "fontSize" => {
                        let size = self.as_number(&value, key);
                        span.font_size = size.map(|size| size.clamp(0.1, 4096.));
                    }
                    "fontWeight" => span.font_weight = weight(&value),
                    "letterSpacing" => {
                        let space = self.as_number(&value, key);
                        span.letter_spacing = space.map(|space| space.clamp(-4096., 4096.));
                    }
                    "fontStyle" => span.italic = value.as_str().map(|style| style == "italic"),
                    "underline" => span.underline = value.as_bool(),
                    "strikethrough" => span.strikethrough = value.as_bool(),
                    _ => layer_only = true,
                }
            }
            if start < end && span != plain {
                if spans.len() < MOST {
                    spans.push(span);
                } else {
                    crowded = true;
                }
            }
        }
        if layer_only {
            self.lose("Links, line heights and alignment on part of a text took the layer's");
        }
        if crowded {
            self.lose("A text keeps the first 1,024 parts with a style of their own");
        }
        (content, spans)
    }

    /// A frame that keeps a Pen script and its inputs. Pen draws its layers from the script each
    /// time, so the file has none.
    fn script(&mut self) {
        self.node.kind = Kind::Frame;
        self.node.clip = self.bound_flag("clip", "clip").unwrap_or(false);
        let place = self.literal("scriptUri");
        let mut inputs = std::collections::BTreeMap::new();
        if let Some(Value::Object(given)) = self.raw("inputs") {
            for (name, value) in &given {
                let value = self.fixed(value, "inputs");
                if !value.is_array() && !value.is_object() {
                    inputs.insert(name.clone(), value);
                }
            }
        }
        let source = match self.images.script(&place) {
            Ok(source) => source,
            Err(reason) => {
                let message = format!(
                    "A Pen script was not read, so its frame is empty and has no script. {reason}"
                );
                let layer = format!("{} ({place})", self.layer);
                self.report.missing(message, &layer);
                return;
            }
        };
        let file = place.rsplit(['/', '\\']).next().unwrap_or_default();
        let mut script = Generated {
            name: file.chars().take(64).collect(),
            source,
            inputs,
        };
        if script.validate().is_err() {
            script.inputs.clear();
            self.lose("A script's inputs were too many or too long and were left out");
        }
        self.node.script = Some(script);
        self.report.missing(
            "Ink cannot run Pen scripts. These frames are empty and keep the script and inputs, \
             which a copy saved for Pen gets back",
            &self.layer,
        );
    }

    /// A frame that stands in for a live page.
    fn browser(&mut self) {
        self.node.kind = Kind::Frame;
        self.node.clip = true;
        if self.props.contains_key("cornerRadius") {
            self.corners();
        } else {
            self.node.radius = 16.;
        }
        let url = self.literal("url");
        let mut details = vec![if url.is_empty() {
            "no address".to_owned()
        } else {
            url.clone()
        }];
        let device = self.literal("deviceId");
        if !device.is_empty() {
            details.push(device);
        }
        let zoom = self.number("zoom").unwrap_or(1.);
        if zoom != 1. {
            details.push(format!("zoom {zoom}"));
        }
        let scroll =
            [self.number("scrollX"), self.number("scrollY")].map(Option::unwrap_or_default);
        if scroll != [0.; 2] {
            details.push(format!("scrolled to {}, {}", scroll[0], scroll[1]));
        }
        // The address moves into a text layer when the frame is built.
        self.node.text = url;
        self.node.fill = Some(Fill::Solid {
            color: "#F4F4F5".into(),
        });
        self.report.missing(
            "Ink keeps no live page in a design, so browser layers became frames with their \
             address. Select one and choose Open browser beside frame",
            &format!("{} ({})", self.layer, details.join(", ")),
        );
    }

    // Paint

    fn entries(&mut self, key: &'static str) -> Vec<Value> {
        match self.raw(key) {
            None | Some(Value::Null) => vec![],
            Some(Value::Array(list)) => list,
            Some(value) => vec![value],
        }
    }

    fn stack_of(&mut self, key: &'static str) -> Vec<Bound> {
        let list = self.entries(key);
        list.iter().filter_map(|value| self.paint(value)).collect()
    }

    /// Binds the variables of a paint stack. `first` maps a path in the bottom paint to where Ink
    /// keeps it, when that is not in the list itself.
    fn bind_stack(
        &mut self,
        names: Vec<Vec<(String, String)>>,
        list: &str,
        first: Option<&dyn Fn(&str) -> Option<String>>,
    ) {
        let skipped = usize::from(first.is_some());
        for (index, names) in names.into_iter().enumerate() {
            for (path, name) in names {
                let place = match first.filter(|_| index == 0) {
                    Some(first) => first(&path),
                    None => Some(format!("{list}.{}.{path}", index - skipped)),
                };
                match place {
                    Some(place) => self.bind(place, Some(name)),
                    None => self.lose("Some variables in paints became fixed values"),
                }
            }
        }
    }

    fn fills(&mut self) {
        let paints = self.stack_of("fill");
        self.set_fills(paints);
    }

    fn set_fills(&mut self, paints: Vec<Bound>) {
        let (paints, names) = paints.into_iter().unzip();
        stack::set_fills(&mut self.node, paints, self.report);
        let first = |path: &str| match path {
            "source.color" => Some("fill".to_owned()),
            "visible" => Some("appearance.fill.visible".to_owned()),
            _ => None,
        };
        let first: Option<&dyn Fn(&str) -> Option<String>> = match self.node.fill {
            Some(_) => Some(&first),
            None => None,
        };
        self.bind_stack(names, "appearance.fills", first);
    }

    fn strokes(&mut self) {
        let (paints, names): (Vec<_>, Vec<_>) = self.stack_of("stroke").into_iter().unzip();
        let mut sides = None;
        let mut bound = Vec::new();
        let width = match self.raw("strokeWidth") {
            Some(Value::Object(own)) => {
                let mut widths = [0.; 4];
                for (index, side) in ["top", "right", "bottom", "left"].into_iter().enumerate() {
                    if let Some(value) = own.get(side) {
                        let (value, name) =
                            self.part_of(value, "strokeWidth", VariableKind::Number);
                        widths[index] = self.as_number(&value, "strokeWidth").unwrap_or(0.).max(0.);
                        bound.extend(
                            name.map(|name| (format!("appearance.stroke.sides.{index}"), name)),
                        );
                    }
                }
                sides = Some(widths);
                widths.into_iter().fold(0., f32::max)
            }
            Some(value) => {
                let (value, name) = self.part_of(&value, "strokeWidth", VariableKind::Number);
                bound.extend(name.map(|name| ("stroke.width".to_owned(), name)));
                self.as_number(&value, "strokeWidth").unwrap_or(0.)
            }
            None if self.schema >= 28 => 0.,
            None => 1.,
        };
        let cap = self.string("strokeLinecap");
        let join = self.string("strokeLinejoin");
        let align = self.string("strokeAlignment");
        let dashes = self.get("strokeDash");
        stack::set_strokes(&mut self.node, width, paints, self.report);
        if self.node.stroke.is_none() {
            return;
        }
        for (path, name) in bound {
            self.bind(path, Some(name));
        }
        let boxed = matches!(self.node.kind, Kind::Frame | Kind::Rectangle)
            && self.node.shape.polygon.is_none();
        let style = &mut self.node.appearance.stroke;
        style.sides = sides.filter(|_| boxed);
        style.cap = match cap.as_deref() {
            Some("round") => Cap::Round,
            Some("square") => Cap::Square,
            _ => Cap::Butt,
        };
        style.join = match join.as_deref() {
            Some("round") => Join::Round,
            Some("bevel") => Join::Bevel,
            _ => Join::Miter,
        };
        style.align = Some(match align.as_deref() {
            Some("inner") => StrokeAlign::Inside,
            Some("outer") => StrokeAlign::Outside,
            _ => StrokeAlign::Center,
        });
        style.dashes = dashes
            .as_ref()
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(Value::as_f64)
            .map(|dash| dash.max(0.) as f32)
            .take(32)
            .collect();
        self.bind_strokes(names);
    }

    fn bind_strokes(&mut self, names: Vec<Vec<(String, String)>>) {
        let own = self.node.appearance.stroke.base.visible;
        let first = |path: &str| match path {
            "source.color" => Some("stroke.color".to_owned()),
            "visible" => Some("appearance.stroke.base.visible".to_owned()),
            _ => None,
        };
        let first: Option<&dyn Fn(&str) -> Option<String>> = if own { Some(&first) } else { None };
        self.bind_stack(names, "appearance.stroke.paints", first);
    }

    fn blend(&mut self, value: &Value) -> Blend {
        let Some(mode) = value.get("blendMode").and_then(Value::as_str) else {
            return Blend::Normal;
        };
        paint::blend_from_pen(mode).unwrap_or_else(|| {
            self.lose("An unknown blend mode became normal");
            Blend::Normal
        })
    }

    fn enabled(&mut self, value: &Value) -> (bool, Option<String>) {
        match value.get("enabled") {
            None => (true, None),
            Some(flag) => {
                let (flag, name) = self.part_of(flag, "enabled", VariableKind::Boolean);
                (flag.as_bool().unwrap_or(true), name)
            }
        }
    }

    fn mix(&mut self, value: &Value, visible: bool) -> Mix {
        Mix {
            visible,
            opacity: value
                .get("opacity")
                .and_then(|opacity| self.as_share(opacity, "opacity"))
                .unwrap_or(1.),
            blend: self.blend(value),
        }
    }

    fn shader_image(&mut self, image: &Value, purpose: &str) -> Option<String> {
        let url = paint::shader_image_url(image)?;
        match self.images.load(url) {
            Ok(image) if image.problem.is_none() && !self.images.is_video(&image.asset) => {
                Some(image.asset)
            }
            _ => {
                self.report
                    .missing(format!("Could not load {purpose}"), &self.layer);
                None
            }
        }
    }

    fn shader(&mut self, value: &Value) -> Shader {
        let mut shader = Shader::from_pen(value.clone());
        if let Some(url) = value.get("url").and_then(Value::as_str) {
            match self.images.shader(url) {
                Ok(code) => shader.linked_code = Some(code),
                Err(reason) => self
                    .report
                    .missing(reason, &format!("{} ({url})", self.layer)),
            }
        }
        if paint::shader_image_url(&value["fallback"]).is_some() {
            shader.fallback = self.shader_image(&value["fallback"], "shader fallback image");
        } else if shader.linked_code.is_none() && value.get("code").is_none() {
            self.report.add(
                "Shader has no still image to show if rendering fails",
                &self.layer,
            );
        }
        if paint::alpha_mask(value) {
            shader.mask = self.shader_image(&value["mask"], "shader alpha mask");
        }
        if let Some(images) = value.get("images").and_then(Value::as_array) {
            for image in images.iter().take(MAX_SHADER_IMAGES) {
                shader
                    .images
                    .push(self.shader_image(image, "shader input image"));
            }
            if images.len() > MAX_SHADER_IMAGES {
                self.report.add(
                    format!("Only the first {MAX_SHADER_IMAGES} shader images can be used in Ink"),
                    &self.layer,
                );
            }
        } else if let Some(uniforms) = value.get("uniforms").and_then(Value::as_object) {
            for (name, image) in uniforms {
                if !image.as_str().is_some_and(has_known_format) {
                    continue;
                }
                if shader.images.len() == MAX_SHADER_IMAGES {
                    self.report.add(
                        "Only the first four image uniforms can be used in Ink",
                        &self.layer,
                    );
                    break;
                }
                shader.image_uniforms.push(name.clone());
                shader
                    .images
                    .push(self.shader_image(image, "shader input image"));
            }
        }
        if shader.linked_code.is_some() && !ink_scene::can_preview_shader(&shader) {
            self.report.add(
                "Linked shader kept without a live preview",
                value["url"].as_str().unwrap_or(&self.layer),
            );
        }
        shader
    }

    /// Binds the settings that name a variable, by path within the shader. Any other reference
    /// stays in the shader as it was written, so that saving for Pen returns it.
    fn shader_names(&mut self, shader: &mut Shader) -> Vec<(String, String)> {
        let mut names = Vec::new();
        for (setting, kind) in shader_variables::accepted(shader) {
            let Some(reference) = shader_variables::raw(shader.pen_ref(), &setting).cloned() else {
                continue;
            };
            let Some(name) = self.variable(&reference, kind) else {
                continue;
            };
            let defaults = self.variables.defaults();
            let value = reference
                .as_str()
                .and_then(|text| self.variables.resolve(text, defaults));
            if value.is_some_and(|value| shader.set_uniform(&setting, value)) {
                names.push((format!("pen.uniforms.{setting}"), name));
            }
        }
        let left = shader.pen_ref()["uniforms"].as_object();
        let left = left.into_iter().flatten().any(|(_, value)| {
            let value = value.get("value").unwrap_or(value);
            value.as_str().is_some_and(|text| text.starts_with('$'))
        });
        if left {
            self.lose("Some shader settings name variables that Ink cannot use there");
        }
        names
    }

    fn paint(&mut self, value: &Value) -> Option<Bound> {
        let mut names = Vec::new();
        let Some(object) = value.as_object() else {
            let (color, name) = self.as_color(value)?;
            names.extend(name.map(|name| ("source.color".to_owned(), name)));
            return Some((stack::solid(color), names));
        };
        let (visible, name) = self.enabled(value);
        names.extend(name.map(|name| ("visible".to_owned(), name)));
        let mix = self.mix(value, visible);
        let source = match text(object, "type") {
            "color" => {
                let (color, name) = self.as_color(object.get("color")?)?;
                names.extend(name.map(|name| ("source.color".to_owned(), name)));
                Source::Solid { color }
            }
            "gradient" => self.gradient(value, &mut names)?,
            // The published schema has no video fills. Files that use them follow image fills.
            "image" | "video" => self.image(object)?,
            "shader" => {
                let mut shader = self.shader(value);
                let own = self.shader_names(&mut shader).into_iter();
                names.extend(own.map(|(path, name)| (format!("source.shader.{path}"), name)));
                Source::Shader { shader }
            }
            "mesh_gradient" => Source::Mesh {
                mesh: self.mesh(value, &mut names)?,
            },
            kind => {
                let message = format!("Ink cannot draw {kind} fills, so they were left out");
                self.report.missing(message, &self.layer);
                return None;
            }
        };
        Some((Paint::new(source, mix), names))
    }

    fn image(&mut self, object: &Object) -> Option<Source> {
        let fit = match text(object, "mode") {
            "contain" => ImageFit::Contain,
            "stretch" => ImageFit::Stretch,
            _ => ImageFit::Cover,
        };
        let url = text(object, "url");
        if url.is_empty() {
            self.lose("Image fill has no file");
            return None;
        }
        let mut crop = None;
        if let Some(transform) = object.get("transform").filter(|value| !value.is_null()) {
            let matrix = serde_json::from_value::<[f32; 6]>(transform.clone());
            let candidate = match matrix {
                Ok([a, 0., 0., d, x, y]) if a > 0. && d > 0. => Some(ImageCrop::Rect(Rect {
                    x: -x / a + 0.,
                    y: -y / d + 0.,
                    width: 1. / a,
                    height: 1. / d,
                })),
                Ok(values) => Some(ImageCrop::Transform(values)),
                Err(_) => None,
            };
            match candidate {
                Some(part) if part.valid() => {
                    crop = (part.matrix() != [1., 0., 0., 1., 0., 0.]).then_some(part);
                }
                _ => self.lose("Invalid image crop was dropped"),
            }
        }
        match self.images.load(url) {
            Ok(image) => {
                if let Some(problem) = image.problem {
                    if matches!(image.link, Some(Link::Web { .. })) {
                        self.report
                            .missing("Web images required permission at import", &self.layer);
                    } else {
                        let remedy = if has_known_format(url) || has_video_format(url) {
                            "Put it in the folder of the file and import again, or replace it"
                        } else {
                            "Convert it to PNG and replace the image"
                        };
                        self.report.missing(
                            format!("{problem}, so a placeholder stands in. {remedy}"),
                            &format!("{} ({url})", self.layer),
                        );
                    }
                }
                let poster = self.images.is_video(&image.asset).then(|| {
                    let poster = object.get("poster").filter(|poster| !poster.is_null());
                    poster
                        .and_then(|poster| self.shader_image(poster, "video poster"))
                        .unwrap_or_else(|| self.images.stand_in(&image.asset))
                });
                Some(Source::Image {
                    asset: image.asset,
                    fit,
                    crop,
                    link: image.link,
                    poster,
                })
            }
            Err(problem) => {
                self.report
                    .missing(format!("{problem}, so the fill was left out"), &self.layer);
                None
            }
        }
    }

    fn gradient(&mut self, value: &Value, names: &mut Vec<(String, String)>) -> Option<Source> {
        let list = value.get("colors").and_then(Value::as_array);
        let mut stops = Vec::new();
        let mut bound = Vec::new();
        for (index, stop) in list.into_iter().flatten().enumerate() {
            let (color, name) = self.as_color(stop.get("color")?)?;
            bound.extend(name.map(|name| (index, name)));
            let offset = self.part(stop, "position").unwrap_or(0.);
            stops.push(Stop { offset, color });
        }
        if stops.is_empty() {
            self.lose("Gradient without colors was dropped");
            return None;
        }
        let kind = value.get("gradientType").and_then(Value::as_str);
        let shape = match kind.unwrap_or("linear") {
            "radial" => GradientShape::Radial,
            "angular" => GradientShape::Angular,
            _ => GradientShape::Linear,
        };
        let center = value.get("center").cloned().unwrap_or_default();
        let center = Point {
            x: self.part(&center, "x").unwrap_or(0.5),
            y: self.part(&center, "y").unwrap_or(0.5),
        };
        let size = value.get("size").cloned().unwrap_or_default();
        let width = self.part(&size, "width").unwrap_or(1.).max(0.001);
        let height = self.part(&size, "height").unwrap_or(1.).max(0.001);
        let rotation = self.part(value, "rotation").unwrap_or(0.);
        let [from, to, side] = paint::handles(shape, center, [width, height], rotation);

        let given = stops.clone();
        let stops = paint::normalize(stops);
        if stops == given {
            names.extend(
                bound
                    .into_iter()
                    .map(|(index, name)| (format!("source.stops.{index}.color"), name)),
            );
        } else if !bound.is_empty() {
            self.lose("Some variables in paints became fixed values");
        }
        Some(Source::Gradient {
            shape,
            from,
            to,
            side,
            stops,
            style: None,
        })
    }

    fn mesh(&mut self, value: &Value, names: &mut Vec<(String, String)>) -> Option<Mesh> {
        let count = |key: &str| value.get(key).and_then(Value::as_u64).unwrap_or(0);
        // Pen counts vertices and Ink the patches between them.
        let sides = 2..=u64::from(MAX_MESH_SIDE) + 1;
        let (columns, rows) = (count("columns"), count("rows"));
        let colors = value.get("colors").and_then(Value::as_array)?;
        if !sides.contains(&columns)
            || !sides.contains(&rows)
            || colors.len() as u64 != columns * rows
        {
            self.lose("A mesh gradient with an unusual grid was dropped");
            return None;
        }
        let mut mesh = Mesh::even(columns as u32 - 1, rows as u32 - 1, |_, _| "#000000".into());
        let points = value.get("points").and_then(Value::as_array);
        for (index, color) in colors.iter().enumerate() {
            let (color, name) = self.as_color(color)?;
            names.extend(name.map(|name| (format!("source.mesh.points.{index}.color"), name)));
            let target = &mut mesh.points[index];
            target.color = color;
            let Some(point) = points.and_then(|points| points.get(index)) else {
                continue;
            };
            let pair = |value: &Value| -> Option<Point> {
                Some(Point {
                    x: value.get(0)?.as_f64()? as f32,
                    y: value.get(1)?.as_f64()? as f32,
                })
            };
            let position = pair(point.get("position").unwrap_or(point));
            target.position = position.unwrap_or(target.position);
            let origin = target.position;
            let handle = |key: &str| {
                let offset = pair(point.get(key)?)?;
                Some(Point {
                    x: origin.x + offset.x,
                    y: origin.y + offset.y,
                })
            };
            target.left = handle("leftHandle");
            target.right = handle("rightHandle");
            target.up = handle("topHandle");
            target.down = handle("bottomHandle");
        }
        Some(mesh)
    }

    fn effects(&mut self) {
        let mut out: Vec<Effect> = Vec::new();
        let mut names: Vec<Vec<(String, String)>> = Vec::new();
        for value in self.entries("effect") {
            let (visible, on) = self.enabled(&value);
            let mut own: Vec<(String, String)> = Vec::new();
            own.extend(on.map(|name| ("visible".to_owned(), name)));
            let mut bound =
                |this: &mut Self, value: &Value, key: &str, path: &str| -> Option<f32> {
                    let (value, name) = this.part_of(value.get(key)?, key, VariableKind::Number);
                    own.extend(name.map(|name| (format!("kind.{path}"), name)));
                    this.as_number(&value, key)
                };
            let kind = match value
                .get("type")
                .and_then(Value::as_str)
                .unwrap_or("unknown")
            {
                "shader" => {
                    let mut shader = self.shader(&value);
                    let links = self.shader_names(&mut shader).into_iter();
                    own.extend(links.map(|(path, name)| (format!("kind.{path}"), name)));
                    let mix = self.mix(&value, visible);
                    shader.opacity = mix.opacity;
                    shader.blend = mix.blend;
                    EffectKind::Shader(shader)
                }
                "shadow" => {
                    let offset = value.get("offset").cloned().unwrap_or_default();
                    let usual = if self.schema >= 28 {
                        "#000000"
                    } else {
                        "#00000040"
                    };
                    let mut shadow = ShadowEffect {
                        x: bound(self, &offset, "x", "x").unwrap_or(0.),
                        y: bound(self, &offset, "y", "y").unwrap_or(0.),
                        blur: bound(self, &value, "blur", "blur").unwrap_or(0.).max(0.),
                        spread: bound(self, &value, "spread", "spread").unwrap_or(0.),
                        color: usual.into(),
                        opacity: 1.,
                        blend: self.blend(&value),
                    };
                    if let Some((color, name)) =
                        value.get("color").and_then(|color| self.as_color(color))
                    {
                        shadow.color = color;
                        own.extend(name.map(|name| ("kind.color".to_owned(), name)));
                    }
                    if value.get("shadowType").and_then(Value::as_str) == Some("inner") {
                        EffectKind::InnerShadow(shadow)
                    } else {
                        EffectKind::DropShadow(shadow)
                    }
                }
                kind @ ("blur" | "background_blur") => {
                    let radius = bound(self, &value, "radius", "radius")
                        .unwrap_or(0.)
                        .max(0.);
                    let blur = BlurEffect::even(radius);
                    if kind == "blur" {
                        EffectKind::LayerBlur(blur)
                    } else {
                        EffectKind::BackdropBlur(blur)
                    }
                }
                "glass" => {
                    let depth = bound(self, &value, "depth", "depth").unwrap_or(0.).max(0.);
                    let frost = bound(self, &value, "blur", "frost").unwrap_or(0.).max(0.);
                    let bend = self.part(&value, "refraction").unwrap_or(0.);
                    let tint = value.get("tint").and_then(|tint| self.as_color(tint));
                    let (tint, name) = tint.unwrap_or_else(|| ("#00000000".into(), None));
                    own.extend(name.map(|name| ("kind.tint".to_owned(), name)));
                    self.lose("Glass bends its backdrop by a share of its depth, not in pixels");
                    EffectKind::Glass(Glass {
                        tint,
                        depth,
                        refraction: if depth > 0. {
                            (bend / depth).clamp(0., 1.)
                        } else {
                            0.
                        },
                        frost,
                        ..Glass::default()
                    })
                }
                kind => {
                    let message = format!("Ink cannot draw {kind} effects, so they were left out");
                    self.report.missing(message, &self.layer);
                    continue;
                }
            };
            out.push(Effect { visible, kind });
            names.push(own);
        }
        stack::set_effects(&mut self.node, out, self.report);
        let first = |path: &str| match path {
            "visible" => Some("appearance.shadow.visible".to_owned()),
            path => path
                .strip_prefix("kind.")
                .map(|path| format!("shadow.{path}")),
        };
        let first: Option<&dyn Fn(&str) -> Option<String>> = match self.node.shadow {
            Some(_) => Some(&first),
            None => None,
        };
        self.bind_stack(names, "appearance.effects", first);
    }

    fn finish(&mut self) {
        let plain = |value: &Value| {
            matches!(value, Value::Null | Value::Bool(false))
                || value.as_array().is_some_and(Vec::is_empty)
        };
        let left: Vec<&String> = self
            .props
            .iter()
            .filter(|(key, value)| !self.used.contains(key.as_str()) && !plain(value))
            .map(|(key, _)| key)
            .collect();
        for key in left {
            self.lose(&format!("Unsupported property {key} was dropped"));
        }
        self.node.x = place::tidy(self.node.x as f64);
        self.node.y = place::tidy(self.node.y as f64);
    }
}

/// Pen writes a weight as "100" to "900", "normal" or "bold".
fn weight(value: &Value) -> Option<u16> {
    match value {
        Value::String(name) => match name.as_str() {
            "normal" => Some(400),
            "bold" => Some(700),
            number => number.parse::<u16>().ok(),
        },
        Value::Number(number) => number
            .as_u64()
            .and_then(|number| u16::try_from(number).ok()),
        _ => None,
    }
    .map(|weight| weight.clamp(1, 1000))
}

fn has_known_format(url: &str) -> bool {
    let (_, extension) = url.rsplit_once('.').unwrap_or_default();
    ["png", "jpg", "jpeg", "webp"]
        .iter()
        .any(|known| extension.eq_ignore_ascii_case(known))
}

fn has_video_format(url: &str) -> bool {
    let (_, extension) = url.rsplit_once('.').unwrap_or_default();
    ["mp4", "m4v", "mov", "webm"]
        .iter()
        .any(|known| extension.eq_ignore_ascii_case(known))
}

/// Pen's counterclockwise degrees as Ink's clockwise ones, from -180 up to 180.
fn clockwise(degrees: f32) -> f32 {
    let turn = (-degrees).rem_euclid(360.);
    if turn > 180. { turn - 360. } else { turn }
}

/// Moves a layer from Pen's corner pivot to Ink's center pivot.
pub fn pivot(node: &mut Node) {
    let offset = corner_offset(node);
    node.x -= offset.x;
    node.y -= offset.y;
}
