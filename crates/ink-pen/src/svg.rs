//! Imports SVG as editable layers.
//!
//! `usvg` resolves styles, units, references and view boxes. Rectangles and ellipses stay shapes,
//! groups stay groups, and text stays text. Rectangular clips become clipping frames.

mod filter;
mod icons;
pub use icons::{IconFolder, icon_folder};
mod markup;
mod text;

use crate::report::Report;
use crate::{files, paint, place, stack};
use ink_model::*;
use kurbo::{Affine, BezPath, Shape as _};
use markup::{Element, Tag};
use std::collections::HashMap;
use std::path::Path;
use std::sync::{Arc, Mutex, PoisonError};
use usvg::tiny_skia_path::PathSegment;

const MAX_BYTES: usize = 32 * 1024 * 1024;
const MAX_LAYERS: usize = 50_000;
const MAX_DEPTH: usize = 80;

/// Reads SVG markup. `base` is the folder that linked images may come from.
pub fn import(
    text: &str,
    name: &str,
    base: Option<&Path>,
) -> Result<(Document, Vec<String>), String> {
    if text.len() > MAX_BYTES {
        return Err("The SVG is larger than 32 MB".into());
    }
    let mut report = Report::default();
    let (marked, elements) = markup::annotate(text, &mut report)?;
    let problems = Mutex::new(Vec::new());
    let tree = {
        let fonts = usvg::FontdbResolver::system();
        let load = |href: &str| match files::load_image(base, href) {
            Ok(asset) => {
                let data = Arc::new(asset.data.to_vec());
                Some(match asset.mime.as_str() {
                    mime if ink_model::is_video_mime(mime) => return None,
                    "image/jpeg" => usvg::ImageKind::JPEG(data),
                    "image/webp" => usvg::ImageKind::WEBP(data),
                    _ => usvg::ImageKind::PNG(data),
                })
            }
            Err(error) => {
                problems
                    .lock()
                    .unwrap_or_else(PoisonError::into_inner)
                    .push(error);
                None
            }
        };
        let resolvers = usvg::Resolvers {
            image_href: usvg::ImageHrefResolver {
                resolve_data: usvg::ImageHrefResolver::default_data_resolver(),
                resolve_string: Box::new(move |href, _, _| load(href)),
            },
            font: &fonts,
        };
        let options = usvg::Options {
            max_depth: 512,
            ..usvg::Options::default()
        };
        usvg::Tree::from_str(&marked, &options, &resolvers)
            .map_err(|error| format!("The SVG cannot be imported: {error}"))?
    };
    for problem in problems
        .into_inner()
        .unwrap_or_else(PoisonError::into_inner)
    {
        report.note(problem);
    }

    let mut layers = Layers {
        document: Document {
            name: name.to_owned(),
            ..Document::default()
        },
        report,
        elements,
        images: HashMap::new(),
        depth: 0,
    };
    let children = layers.group(tree.root(), affine(tree.root().transform()))?;
    if children.is_empty() {
        return Err("The SVG has nothing to import".into());
    }
    let size = tree.size();
    let root = layers.add(Node {
        name: name.to_owned(),
        kind: Kind::Frame,
        width: size.width(),
        height: size.height(),
        clip: true,
        children,
        ..Node::default()
    })?;
    layers.document.roots.push(root);
    layers
        .document
        .validate()
        .map_err(|error| format!("The SVG cannot be imported: {error}"))?;
    Ok((layers.document, layers.report.lines()))
}

struct Layers {
    document: Document,
    report: Report,
    elements: HashMap<String, Element>,
    /// Asset IDs by the address of the decoded bytes, which `usvg` shares between uses.
    images: HashMap<usize, Option<String>>,
    depth: usize,
}

/// How an element is mixed with what is behind it.
struct Finish {
    opacity: f32,
    blend: Blend,
    effects: Vec<Effect>,
}

impl Default for Finish {
    fn default() -> Self {
        Self {
            opacity: 1.,
            blend: Blend::Normal,
            effects: vec![],
        }
    }
}

impl Finish {
    fn is_plain(&self) -> bool {
        self.opacity >= 1. && self.blend == Blend::Normal && self.effects.is_empty()
    }
}

enum Shape {
    Rectangle(f64),
    Ellipse,
    Free,
}

fn affine(t: usvg::Transform) -> Affine {
    Affine::new([t.sx, t.ky, t.kx, t.sy, t.tx, t.ty].map(f64::from))
}

fn curves(path: &usvg::tiny_skia_path::Path) -> BezPath {
    let at = |p: usvg::tiny_skia_path::Point| (p.x as f64, p.y as f64);
    let mut out = BezPath::new();
    for segment in path.segments() {
        match segment {
            PathSegment::MoveTo(p) => out.move_to(at(p)),
            PathSegment::LineTo(p) => out.line_to(at(p)),
            PathSegment::QuadTo(a, p) => out.quad_to(at(a), at(p)),
            PathSegment::CubicTo(a, b, p) => out.curve_to(at(a), at(b), at(p)),
            PathSegment::Close => out.close_path(),
        }
    }
    out
}

impl Layers {
    fn add(&mut self, mut node: Node) -> Result<String, String> {
        if self.document.nodes.len() >= MAX_LAYERS {
            return Err(format!("The SVG has more than {MAX_LAYERS} layers"));
        }
        node.id = format!("svg-{}", uuid::Uuid::new_v4().simple());
        let id = node.id.clone();
        self.document.nodes.insert(id.clone(), node);
        Ok(id)
    }

    fn element(&self, id: &str) -> Option<&Element> {
        self.elements.get(id)
    }

    fn name(&self, id: &str, fallback: &str) -> String {
        self.element(id)
            .map_or_else(|| fallback.to_owned(), |element| element.name.clone())
    }

    /// Imports a group's children. `to` maps their coordinates into the layer that will hold them.
    fn group(&mut self, group: &usvg::Group, to: Affine) -> Result<Vec<String>, String> {
        if self.depth >= MAX_DEPTH {
            return Err("The SVG has too many nested groups".into());
        }
        self.depth += 1;
        let mut out = Vec::new();
        for node in group.children() {
            match node {
                usvg::Node::Group(group) => out.extend(self.wrapped(group, to)?),
                usvg::Node::Path(path) => out.push(self.path(path, to)?),
                usvg::Node::Image(image) => out.extend(self.image(image, to)?),
                usvg::Node::Text(text) => out.extend(self.text(text, to)?),
            }
        }
        self.depth -= 1;
        Ok(out)
    }

    fn wrapped(&mut self, group: &usvg::Group, to: Affine) -> Result<Vec<String>, String> {
        let to = to * affine(group.transform());
        let element = self.element(group.id());
        let is_group = element.is_some_and(|element| element.tag == Tag::Group);
        let name = self.name(group.id(), "Group");
        if group.mask().is_some() {
            self.report
                .add("Masks were left out, so hidden parts may show", &name);
        }
        let finish = self.finish(group, to, &name);

        if let Some(clip) = group.clip_path() {
            let mut frame = self.clip(clip, to, &name);
            let inside = place::space(&frame).inverse() * to;
            frame.children = self.group(group, inside)?;
            if frame.children.is_empty() {
                return Ok(vec![]);
            }
            frame.name = name;
            self.apply(&mut frame, finish);
            return Ok(vec![self.add(frame)?]);
        }

        let children = self.group(group, to)?;
        if !is_group && children.len() <= 1 {
            // Styles of a single shape reach us as a group around it.
            if let Some(mut node) = children
                .first()
                .and_then(|id| self.document.nodes.remove(id))
            {
                if !group.id().is_empty() {
                    node.name = name;
                }
                if node.opacity < 1. || !stack::effects(&node).is_empty() {
                    self.document.nodes.insert(node.id.clone(), node);
                    if finish.is_plain() {
                        return Ok(children);
                    }
                    return self.collect("Group".into(), children, finish);
                }
                self.apply(&mut node, finish);
                self.document.nodes.insert(node.id.clone(), node);
            }
            return Ok(children);
        }
        if children.is_empty() || !is_group && finish.is_plain() {
            return Ok(children);
        }
        self.collect(name, children, finish)
    }

    /// Puts layers in a group that fits them.
    fn collect(
        &mut self,
        name: String,
        children: Vec<String>,
        finish: Finish,
    ) -> Result<Vec<String>, String> {
        let nodes = &mut self.document.nodes;
        let mut low = [f32::INFINITY; 2];
        let mut high = [f32::NEG_INFINITY; 2];
        for node in children.iter().filter_map(|id| nodes.get(id)) {
            low = [low[0].min(node.x), low[1].min(node.y)];
            high = [
                high[0].max(node.x + node.width),
                high[1].max(node.y + node.height),
            ];
        }
        for id in &children {
            if let Some(node) = nodes.get_mut(id) {
                node.x -= low[0];
                node.y -= low[1];
            }
        }
        let mut group = Node {
            name,
            kind: Kind::Group,
            x: low[0],
            y: low[1],
            width: high[0] - low[0],
            height: high[1] - low[1],
            width_mode: Sizing::Fit,
            height_mode: Sizing::Fit,
            children,
            ..Node::default()
        };
        self.apply(&mut group, finish);
        Ok(vec![self.add(group)?])
    }

    fn finish(&mut self, group: &usvg::Group, to: Affine, name: &str) -> Finish {
        let blend = stack::blend(&group.blend_mode().to_string()).unwrap_or_else(|| {
            self.report.add("Blend mode became normal", name);
            Blend::Normal
        });
        let mut effects = Vec::new();
        for filter in group.filters() {
            match filter::effects(filter) {
                Some(list) => effects.extend(list),
                None => self
                    .report
                    .add("Filters other than shadows and blurs were left out", name),
            }
        }
        let scale = place::scale(to) as f32;
        let turn = |shadow: &mut ShadowEffect| {
            let [a, b, c, d, ..] = to.as_coeffs();
            let (x, y) = (shadow.x as f64, shadow.y as f64);
            shadow.x = place::tidy(a * x + c * y);
            shadow.y = place::tidy(b * x + d * y);
            shadow.blur *= scale;
        };
        for effect in &mut effects {
            match &mut effect.kind {
                EffectKind::DropShadow(shadow) | EffectKind::InnerShadow(shadow) => turn(shadow),
                EffectKind::LayerBlur(blur) | EffectKind::BackdropBlur(blur) => {
                    blur.scale(scale);
                }
                EffectKind::Glass(_) | EffectKind::Shader(_) => {}
            }
        }
        Finish {
            opacity: group.opacity().get(),
            blend,
            effects,
        }
    }

    fn apply(&mut self, node: &mut Node, finish: Finish) {
        node.opacity = finish.opacity;
        node.appearance.blend = finish.blend;
        stack::set_effects(node, finish.effects, &mut self.report);
    }

    /// A frame that clips like the path does, or like its bounds when a frame cannot.
    fn clip(&mut self, clip: &usvg::ClipPath, to: Affine, name: &str) -> Node {
        fn gather(group: &usvg::Group, to: Affine, out: &mut Vec<(String, BezPath, Affine)>) {
            for node in group.children() {
                match node {
                    usvg::Node::Group(group) => {
                        gather(group, to * affine(group.transform()), out);
                    }
                    usvg::Node::Path(path) => {
                        out.push((path.id().to_owned(), curves(path.data()), to));
                    }
                    usvg::Node::Text(text) => gather(text.flattened(), to, out),
                    usvg::Node::Image(_) => {}
                }
            }
        }
        let mut shapes = Vec::new();
        gather(clip.root(), to * affine(clip.transform()), &mut shapes);
        let mut frame = Node {
            kind: Kind::Frame,
            clip: true,
            ..Node::default()
        };
        let mut exact = clip.clip_path().is_none();
        match shapes.as_slice() {
            [(id, path, to)] if place::keeps_boxes(*to) => {
                place::place(&mut frame, *to, path.bounding_box());
                let scale = place::scale(*to);
                match self.shape(id, path) {
                    Shape::Rectangle(radius) => frame.radius = (radius * scale) as f32,
                    Shape::Ellipse => {
                        frame.radius = frame.width.min(frame.height) / 2.;
                        exact &= (frame.width - frame.height).abs() < 0.01;
                    }
                    Shape::Free => exact = false,
                }
            }
            _ => {
                exact = false;
                let bounds = shapes
                    .iter()
                    .map(|(_, path, to)| (*to * path.clone()).bounding_box())
                    .reduce(|a, b| a.union(b))
                    .unwrap_or_default();
                place::place(&mut frame, Affine::IDENTITY, bounds);
            }
        }
        if !exact {
            self.report
                .add("Clips with other shapes became rectangles", name);
        }
        frame
    }

    /// The simplest shape that draws the same outline as a source element.
    fn shape(&self, id: &str, path: &BezPath) -> Shape {
        let bounds = path.bounding_box();
        match self.element(id).map(|element| element.tag) {
            Some(Tag::Ellipse) => Shape::Ellipse,
            Some(Tag::Rectangle) => {
                let first = path.elements().first().and_then(kurbo::PathEl::end_point);
                let across = first.map_or(0., |point| point.x - bounds.x0);
                // The first side ends one radius before the corner, and the corner one below it.
                let down = match path.elements().get(2) {
                    Some(kurbo::PathEl::CurveTo(..)) => path
                        .elements()
                        .iter()
                        .skip(2)
                        .take_while(|el| matches!(el, kurbo::PathEl::CurveTo(..)))
                        .filter_map(kurbo::PathEl::end_point)
                        .last()
                        .map_or(0., |point| point.y - bounds.y0),
                    _ => 0.,
                };
                let limit = 1e-3 * bounds.width().max(bounds.height()).max(1.);
                if across.abs() <= limit {
                    Shape::Rectangle(0.)
                } else if (across - down).abs() <= limit {
                    Shape::Rectangle(across)
                } else {
                    Shape::Free
                }
            }
            _ => Shape::Free,
        }
    }

    fn path(&mut self, path: &usvg::Path, to: Affine) -> Result<String, String> {
        let name = self.name(path.id(), "Path");
        let shape = curves(path.data());
        let bounds = shape.bounding_box();
        let mut node = Node {
            name: name.clone(),
            visible: path.is_visible(),
            ..Node::default()
        };
        // Fractions of the finished layer's box, where paints are placed.
        let mut map = place::fractions(bounds);
        let boxed = place::keeps_boxes(to);
        let even = place::is_even(to);
        if boxed {
            place::place(&mut node, to, bounds);
        }
        match self.shape(path.id(), &shape) {
            Shape::Rectangle(radius) if boxed && (radius == 0. || even) => {
                node.kind = Kind::Rectangle;
                node.radius = (radius * place::scale(to)) as f32;
            }
            Shape::Ellipse if boxed => node.kind = Kind::Ellipse,
            _ => {
                node.kind = Kind::Path;
                if boxed && bounds.width() > 0. && bounds.height() > 0. {
                    node.path = ink_paths::from_bez(&shape);
                    node.view_box = Some(Rect {
                        x: bounds.x0 as f32,
                        y: bounds.y0 as f32,
                        width: bounds.width() as f32,
                        height: bounds.height() as f32,
                    });
                } else {
                    let moved = to * shape;
                    let bounds = moved.bounding_box();
                    place::place(&mut node, Affine::IDENTITY, bounds);
                    node.path = ink_paths::from_bez(
                        &(Affine::translate(-bounds.origin().to_vec2()) * moved),
                    );
                    map = place::fractions(bounds) * to;
                }
                node.even_odd = path
                    .fill()
                    .is_some_and(|fill| fill.rule() == usvg::FillRule::EvenOdd);
            }
        }
        if let Some(fill) = path.fill() {
            let paint = self.paint(fill.paint(), fill.opacity().get(), map, &name)?;
            stack::set_fills(&mut node, paint.into_iter().collect(), &mut self.report);
        }
        if let Some(stroke) = path.stroke() {
            self.stroke(&mut node, stroke, to, map)?;
            if path.fill().is_some() && path.paint_order() == usvg::PaintOrder::StrokeAndFill {
                self.report
                    .add("Strokes painted behind their fill moved in front", &name);
            }
        }
        self.add(node)
    }

    fn stroke(
        &mut self,
        node: &mut Node,
        stroke: &usvg::Stroke,
        to: Affine,
        map: Affine,
    ) -> Result<(), String> {
        let name = node.name.clone();
        let scale = place::scale(to) as f32;
        if !place::is_even(to) {
            self.report
                .add("Unevenly stretched strokes became even", &name);
        }
        let paint = self.paint(stroke.paint(), stroke.opacity().get(), map, &name)?;
        let paints = paint.into_iter().collect();
        stack::set_strokes(node, stroke.width().get() * scale, paints, &mut self.report);
        let style = &mut node.appearance.stroke;
        style.align = Some(StrokeAlign::Center);
        style.cap = match stroke.linecap() {
            usvg::LineCap::Butt => Cap::Butt,
            usvg::LineCap::Round => Cap::Round,
            usvg::LineCap::Square => Cap::Square,
        };
        style.join = match stroke.linejoin() {
            usvg::LineJoin::Round => Join::Round,
            usvg::LineJoin::Bevel => Join::Bevel,
            _ => Join::Miter,
        };
        style.miter = stroke.miterlimit().get().clamp(1., 1000.);
        if let Some(dashes) = stroke.dasharray() {
            if dashes.len() <= 32 {
                style.dashes = dashes.iter().map(|length| length * scale).collect();
                style.dash_offset = stroke.dashoffset() * scale;
            } else {
                self.report
                    .add("Dash patterns with over 32 lengths became solid", &name);
            }
        }
        Ok(())
    }

    /// `map` turns the element's own coordinates into fractions of the layer's box.
    fn paint(
        &mut self,
        paint: &usvg::Paint,
        opacity: f32,
        map: Affine,
        layer: &str,
    ) -> Result<Option<Paint>, String> {
        let mix = Mix {
            opacity,
            ..Mix::default()
        };
        let source = match paint {
            usvg::Paint::Color(color) => Source::Solid {
                color: hex(*color, 1.),
            },
            usvg::Paint::LinearGradient(gradient) => {
                let from = kurbo::Point::new(gradient.x1() as f64, gradient.y1() as f64);
                let to = kurbo::Point::new(gradient.x2() as f64, gradient.y2() as f64);
                let along = to - from;
                let side = from + kurbo::Vec2::new(-along.y, along.x);
                self.gradient(
                    GradientShape::Linear,
                    [from, to, side],
                    gradient,
                    map,
                    layer,
                )
            }
            usvg::Paint::RadialGradient(gradient) => {
                let center = kurbo::Point::new(gradient.cx() as f64, gradient.cy() as f64);
                let radius = gradient.r().get() as f64;
                let focus = kurbo::Point::new(gradient.fx() as f64, gradient.fy() as f64);
                if (focus - center).hypot() > 0.01 * radius || gradient.fr().get() > 0. {
                    self.report
                        .add("Off-center radial gradients became centered", layer);
                }
                let points = [
                    center,
                    center + kurbo::Vec2::new(radius, 0.),
                    center + kurbo::Vec2::new(0., radius),
                ];
                self.gradient(GradientShape::Radial, points, gradient, map, layer)
            }
            usvg::Paint::Pattern(pattern) => match self.picture(pattern, map)? {
                Some(source) => source,
                None => {
                    self.report.add("Pattern fills were left out", layer);
                    return Ok(None);
                }
            },
        };
        Ok(Some(Paint::new(source, mix)))
    }

    fn gradient(
        &mut self,
        shape: GradientShape,
        points: [kurbo::Point; 3],
        gradient: &usvg::BaseGradient,
        map: Affine,
        layer: &str,
    ) -> Source {
        let mut stops: Vec<Stop> = gradient
            .stops()
            .iter()
            .map(|stop| Stop {
                offset: stop.offset().get(),
                color: hex(stop.color(), stop.opacity().get()),
            })
            .collect();
        let style = repeats(gradient.spread_method(), &mut stops);
        let map = map * affine(gradient.transform());
        let [from, to, side] = points.map(|point| place::point(map * point));
        if [from, to, side]
            .iter()
            .any(|p| !(p.x.abs() <= 10_000. && p.y.abs() <= 10_000.))
        {
            self.report.add(
                "A gradient that could not be placed became one color",
                layer,
            );
            return Source::Solid {
                color: stops[0].color.clone(),
            };
        }
        Source::Gradient {
            shape,
            from,
            to,
            side,
            stops: paint::normalize(stops),
            style,
        }
    }

    /// A pattern that holds one picture, which is how design tools export image fills.
    fn picture(&mut self, pattern: &usvg::Pattern, map: Affine) -> Result<Option<Source>, String> {
        // The content of a pattern is measured from the corner of its tile.
        let tile = pattern.rect();
        let mut to = map
            * affine(pattern.transform())
            * Affine::translate((tile.x() as f64, tile.y() as f64));
        let mut group = pattern.root();
        let image = loop {
            to *= affine(group.transform());
            match group.children() {
                [usvg::Node::Group(inner)] => group = inner,
                [usvg::Node::Image(image)] => break image,
                _ => return Ok(None),
            }
        };
        let size = image.size();
        let to = to * Affine::scale_non_uniform(size.width() as f64, size.height() as f64);
        let [a, b, c, d, ..] = to.as_coeffs();
        let slant = b.abs().max(c.abs());
        if slant > 1e-3 * a.abs().max(d.abs()) || a <= 0. || d <= 0. {
            return Ok(None);
        }
        let Some(asset) = self.asset(image.kind()) else {
            return Ok(None);
        };
        let crop = to.inverse() * kurbo::Rect::new(0., 0., 1., 1.).to_path(1e-3);
        let crop = crop.bounding_box();
        let close = |value: f64, whole: f64| (value - whole).abs() < 2e-3;
        let whole = close(crop.x0, 0.) && close(crop.y0, 0.) && close(crop.x1, 1.);
        Ok(Some(Source::Image {
            asset,
            fit: ImageFit::Stretch,
            crop: (!whole || !close(crop.y1, 1.)).then(|| {
                ImageCrop::Rect(Rect {
                    x: crop.x0 as f32,
                    y: crop.y0 as f32,
                    width: crop.width() as f32,
                    height: crop.height() as f32,
                })
            }),
            link: None,
            poster: None,
        }))
    }

    fn asset(&mut self, kind: &usvg::ImageKind) -> Option<String> {
        let (data, mime) = match kind {
            usvg::ImageKind::JPEG(data) => (data, "image/jpeg"),
            usvg::ImageKind::PNG(data) => (data, "image/png"),
            usvg::ImageKind::WEBP(data) => (data, "image/webp"),
            usvg::ImageKind::GIF(_) => {
                self.report.note("GIF images were left out");
                return None;
            }
            usvg::ImageKind::SVG(_) => return None,
        };
        let key = Arc::as_ptr(data) as usize;
        if let Some(known) = self.images.get(&key) {
            return known.clone();
        }
        let id = if files::mime(data) == Some(mime) {
            let id = format!("image-{}", uuid::Uuid::new_v4().simple());
            self.document.assets.insert(
                id.clone(),
                Asset {
                    mime: mime.into(),
                    data: data.as_slice().into(),
                },
            );
            Some(id)
        } else {
            self.report.note("A damaged image was left out");
            None
        };
        self.images.insert(key, id.clone());
        id
    }

    fn image(&mut self, image: &usvg::Image, to: Affine) -> Result<Option<String>, String> {
        if let usvg::ImageKind::SVG(tree) = image.kind() {
            let children = self.group(tree.root(), to * affine(tree.root().transform()))?;
            if children.is_empty() {
                return Ok(None);
            }
            return Ok(self
                .collect("Image".into(), children, Finish::default())?
                .pop());
        }
        let Some(asset) = self.asset(image.kind()) else {
            return Ok(None);
        };
        let size = image.size();
        let mut node = Node {
            name: "Image".into(),
            visible: image.is_visible(),
            fill: Some(Fill::Image {
                asset,
                fit: ImageFit::Stretch,
            }),
            ..Node::default()
        };
        if !place::keeps_boxes(to) {
            self.report.add("Skewed images were straightened", "Image");
        }
        let bounds = kurbo::Rect::new(0., 0., size.width() as f64, size.height() as f64);
        place::place(&mut node, to, bounds);
        self.add(node).map(Some)
    }
}

/// SVG repeats the whole line and Ink what is between the outer stops, so those go to its ends.
fn repeats(method: usvg::SpreadMethod, stops: &mut Vec<Stop>) -> Option<GradientStyle> {
    let spread = match method {
        usvg::SpreadMethod::Pad => return None,
        usvg::SpreadMethod::Repeat => Spread::Repeat,
        usvg::SpreadMethod::Reflect => Spread::Mirror,
    };
    let end = |stop: Option<&Stop>, offset: f32| {
        let stop = stop.filter(|stop| stop.offset != offset)?;
        Some(Stop {
            offset,
            color: stop.color.clone(),
        })
    };
    let (first, last) = (end(stops.first(), 0.), end(stops.last(), 1.));
    if let Some(first) = first {
        stops.insert(0, first);
    }
    stops.extend(last);
    Some(GradientStyle {
        spread,
        ..GradientStyle::default()
    })
}

fn hex(color: usvg::Color, opacity: f32) -> String {
    paint::hex([
        color.red as f32,
        color.green as f32,
        color.blue as f32,
        opacity * 255.,
    ])
}
