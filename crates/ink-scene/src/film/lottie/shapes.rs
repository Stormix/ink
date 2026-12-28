//! What a layer paints by itself, in Lottie's shapes.
//!
//! Numbers are kept apart from the shapes they belong to. When a layer has the same shapes on every
//! frame, each number becomes a property that can move.

use super::keys::{Form, Guide, Samples, fixed, property};
use crate::{
    Item, Scene, geometry, light, masks, paint,
    style::{self, Shape},
    svg::{self, Line, native_line},
};
use ink_model::{Blend, Cap, Drawn, EffectKind, GradientShape, Join, Paint, Source};
use serde_json::{Value, json};
use std::sync::Arc;
use tiny_skia::{FillRule, Path, PathSegment, Transform};

/// How much of a layer Lottie can describe, from all of it to nothing around it either.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Need {
    Shapes,
    /// A picture of what the layer paints itself, under its children.
    Own,
    /// A picture of the layer with everything in it.
    Whole,
    /// It mixes with what is behind it, so everything becomes one picture.
    Page,
}

pub fn need(scene: &Scene, item: &Item) -> Need {
    let node = &item.node;
    let look = &node.appearance;
    let effects = item.effects();
    let mut glows = look.outer_glow.iter().chain(&look.inner_glow);
    if paint::is_frosted(node)
        || scene.shaders.samples_canvas(item)
        || svg::linear_blend(item)
        || glows.any(|glow| glow.shows() && glow.blend != Blend::Normal)
        || reaches_through(item, &effects)
    {
        return Need::Page;
    }
    let is_shadow = |effect: &EffectKind| {
        matches!(
            effect,
            EffectKind::DropShadow(_) | EffectKind::InnerShadow(_)
        )
    };
    let casts = effects
        .iter()
        .any(|e| matches!(e, EffectKind::DropShadow(_)));
    if !look.finish().is_empty()
        || look.is_textured()
        || item.has_edges()
        || paint::has_motion(node)
        || item.is_tilted()
        || masks::any(&scene.items, &item.children)
        || !effects.iter().all(is_shadow)
        || casts && paint::shadow_shape(item).is_none()
        || !effects.is_empty() && Shape::of(item).is_none()
    {
        return Need::Whole;
    }
    if effects.is_empty() && recipe(item).is_some() {
        return Need::Shapes;
    }
    // The stroke of a clipping frame goes over its children, and a picture has it under them.
    let is_split = node.clip && !item.children.is_empty() && node.stroke_style().is_some();
    if is_split { Need::Whole } else { Need::Own }
}

/// Whether one of the layer's paints blends with more than the layer's own fill.
fn reaches_through(item: &Item, effects: &[EffectKind]) -> bool {
    let fills = item.node.fills(item.local.width, item.local.height);
    let is_solid = fills.first().is_some_and(|paint| {
        let covers = matches!(&paint.source, Source::Solid { color } if color.len() == 7);
        covers && paint.opacity >= 1. && paint.blend == Blend::Normal
    });
    let strokes = item
        .node
        .stroke_style()
        .map_or(vec![], |stroke| stroke.paints);
    let above = fills.iter().any(|paint| paint.blend != Blend::Normal) && !is_solid;
    above
        || strokes.iter().any(|paint| paint.blend != Blend::Normal)
        || effects.iter().any(|effect| match effect {
            EffectKind::DropShadow(shadow) => shadow.blend != Blend::Normal,
            EffectKind::InnerShadow(shadow) => shadow.blend != Blend::Normal && !is_solid,
            EffectKind::Shader(shader) => shader.blend != Blend::Normal,
            _ => false,
        })
}

/// Whether what a layer paints itself plays without a track.
pub fn plays(scene: &Scene, item: &Item) -> bool {
    scene.shaders.moves(item)
        || light::sweeps(scene, item)
        || item
            .node
            .images()
            .any(|id| scene.videos.iter().any(|video| video == id))
}

/// Shapes with places for their numbers.
#[derive(Default)]
pub struct Recipe {
    /// Each paint of the fill and of the stroke, bottom first.
    pub fills: Vec<Value>,
    pub strokes: Vec<Value>,
    slots: Vec<(Form, Arc<[f32]>)>,
}

impl Recipe {
    /// Takes the numbers out, for `Shapes::add`.
    pub fn numbers(self) -> Vec<Arc<[f32]>> {
        self.slots.into_iter().map(|(_, values)| values).collect()
    }

    pub fn count(&self) -> usize {
        self.slots.iter().map(|(_, values)| values.len()).sum()
    }

    /// Whether another moment has the same shapes with other numbers.
    pub fn matches(&self, other: &Self) -> bool {
        self.fills == other.fills
            && self.strokes == other.strokes
            && self.slots.len() == other.slots.len()
            && self
                .slots
                .iter()
                .zip(&other.slots)
                .all(|(a, b)| a.1.len() == b.1.len())
    }

    fn slot(&mut self, form: Form, values: Vec<f32>) -> Value {
        self.slots.push((form, values.into()));
        json!({ "slot": self.slots.len() - 1 })
    }

    fn one(&mut self, value: f32) -> Value {
        self.slot(Form::Numbers, vec![value])
    }
}

/// The shapes of a layer over an export.
pub struct Shapes {
    recipe: Recipe,
    samples: Vec<Samples>,
    frames: u32,
}

impl Shapes {
    pub fn new(recipe: Recipe) -> Self {
        let samples = vec![Vec::new(); recipe.slots.len()];
        Self {
            recipe,
            samples,
            frames: 0,
        }
    }

    pub fn matches(&self, other: &Recipe) -> bool {
        self.recipe.matches(other)
    }

    /// Adds the numbers of the next frame. Equal ones share their memory.
    pub fn add(&mut self, numbers: Vec<Arc<[f32]>>) {
        self.frames += 1;
        for (all, now) in self.samples.iter_mut().zip(numbers) {
            let same = all.last().filter(|last| **last == now).cloned();
            all.push(same.unwrap_or(now));
        }
    }

    /// How many frames were added.
    pub fn frames(&self) -> u32 {
        self.frames
    }

    /// Fills and strokes in Lottie's order, which has the front first.
    pub fn write(self, guides: &[Guide]) -> [Vec<Value>; 2] {
        let slots = self.recipe.slots.iter().zip(&self.samples);
        let written: Vec<_> = slots
            .map(|((form, values), samples)| {
                let still = vec![values.clone()];
                let samples = if samples.is_empty() { &still } else { samples };
                property(samples, guides, *form).0
            })
            .collect();
        [self.recipe.fills, self.recipe.strokes].map(|groups| {
            let mut groups = groups;
            groups.iter_mut().for_each(|group| place(group, &written));
            groups.reverse();
            groups
        })
    }
}

fn place(value: &mut Value, written: &[Value]) {
    if let Some(index) = value.get("slot").and_then(Value::as_u64) {
        *value = written[index as usize].clone();
        return;
    }
    match value {
        Value::Array(all) => all.iter_mut().for_each(|value| place(value, written)),
        Value::Object(all) => all.values_mut().for_each(|value| place(value, written)),
        _ => {}
    }
}

/// `None` when the layer paints something that Lottie has no shape for.
pub fn recipe(item: &Item) -> Option<Recipe> {
    let mut out = Recipe::default();
    let node = &item.node;
    let Some(shape) = Shape::of(item) else {
        return paint::group_shaders(node).next().is_none().then_some(out);
    };
    let fills = node.fills(item.local.width, item.local.height);
    if !fills.is_empty()
        && let Some((path, rule)) = style::filled(item, shape)
    {
        for paint in &fills {
            let group = out.filled(item, paint, Outline::Shape(shape, &path), rule)?;
            out.fills.push(group);
        }
    }
    for (path, paint) in style::tints(item) {
        let group = out.filled(item, &paint, Outline::Path(path), FillRule::Winding)?;
        out.fills.push(group);
    }
    let Some(strokes) = node.stroke_style() else {
        return Some(out);
    };
    let line = native_line(shape, &strokes);
    for paint in &strokes.paints {
        let is_round = ramp(item, &paint.source).is_none_or(|ramp| ramp.is_even());
        let group = match &line {
            Some(Line::Along(along)) if is_round => {
                let (path, _) = style::outline(item, *along)?;
                // Rectangles and ellipses may start their dashes elsewhere than paths do.
                let mut parts = if strokes.dashes.is_empty() && item.drawn.is_none() {
                    out.outline(Outline::Shape(*along, &path))
                } else {
                    out.outline(Outline::Path(&path))
                };
                if let Some(Drawn { start, end }) = item.drawn {
                    parts.push(json!({
                        "ty": "tm",
                        "s": out.one(start * 100.),
                        "e": out.one(end.max(start) * 100.),
                        "o": fixed(0),
                        "m": 1,
                    }));
                }
                let mut ink = out.ink(item, paint, true)?;
                ink["w"] = out.one(strokes.widest());
                ink["lc"] = json!(match strokes.cap {
                    Cap::Butt => 1,
                    Cap::Round => 2,
                    Cap::Square => 3,
                });
                ink["lj"] = json!(match strokes.join {
                    Join::Miter => 1,
                    Join::Round => 2,
                    Join::Bevel => 3,
                });
                ink["ml"] = json!(strokes.miter);
                if !strokes.dashes.is_empty() {
                    // An odd list repeats to come out even, as it does in SVG.
                    let twice = 1 + strokes.dashes.len() % 2;
                    let mut dashes = Vec::new();
                    for (index, length) in strokes.dashes.repeat(twice).iter().enumerate() {
                        let name = if index % 2 == 0 { "d" } else { "g" };
                        dashes.push(json!({ "n": name, "v": out.one(*length) }));
                    }
                    let offset = out.one(strokes.dash_offset);
                    dashes.push(json!({ "n": "o", "v": offset }));
                    ink["d"] = json!(dashes);
                }
                parts.push(ink);
                group(parts, None)
            }
            Some(Line::Whole) if item.part_drawn().is_none() => {
                let (path, rule) = style::outline(item, shape)?;
                out.filled(item, paint, Outline::Shape(shape, &path), rule)?
            }
            _ => {
                let traced = paint::stroke_outline(item, &strokes)?;
                if traced.clip.is_some() {
                    return None;
                }
                out.filled(item, paint, Outline::Path(&traced.path), traced.rule)?
            }
        };
        out.strokes.push(group);
    }
    Some(out)
}

enum Outline<'a> {
    /// A shape that Lottie may have a name for, and its path if it hasn't.
    Shape(Shape, &'a Path),
    Path(&'a Path),
}

/// A gradient as a map from its own space, where it runs from (0, 0) to (1, 0).
struct Ramp {
    shape: GradientShape,
    map: Transform,
}

impl Ramp {
    /// Whether a radial gradient is a circle.
    fn is_even(&self) -> bool {
        let (along, across) = self.sides();
        self.shape == GradientShape::Linear || (along - across).abs() <= along * 1e-3
    }

    fn sides(&self) -> (f32, f32) {
        let t = self.map;
        (t.sx.hypot(t.ky), t.kx.hypot(t.sy))
    }

    /// Lottie turns and stretches an ellipse, but can't slant one.
    fn is_slanted(&self) -> bool {
        let t = self.map;
        let (along, across) = self.sides();
        (t.sx * t.kx + t.ky * t.sy).abs() > along * across * 1e-3
    }
}

fn ramp(item: &Item, source: &Source) -> Option<Ramp> {
    match source {
        Source::Gradient {
            shape,
            from,
            to,
            side,
            ..
        } => Some(Ramp {
            shape: *shape,
            map: svg::handles(item, [*from, *to, *side]),
        }),
        _ => None,
    }
}

/// Lottie draws a stretched radial gradient as a circle this large in a stretched group.
const ROUND: f32 = 100.;

impl Recipe {
    fn filled(
        &mut self,
        item: &Item,
        paint: &Paint,
        outline: Outline,
        rule: FillRule,
    ) -> Option<Value> {
        let rule = if rule == FillRule::EvenOdd { 2 } else { 1 };
        let stretched = ramp(item, &paint.source).filter(|ramp| {
            ramp.shape == GradientShape::Radial && !ramp.is_even() && ramp.map.invert().is_some()
        });
        if let Some(ramp) = stretched {
            if ramp.is_slanted() {
                return None;
            }
            let (Outline::Shape(_, path) | Outline::Path(path)) = outline;
            let into = ramp.map.invert()?.post_scale(ROUND, ROUND);
            let path = path.clone().transform(into)?;
            let mut parts = self.outline(Outline::Path(&path));
            let mut ink = self.ink(item, paint, false)?;
            ink["s"] = fixed(json!([0, 0]));
            ink["e"] = fixed(json!([ROUND, 0]));
            ink["r"] = json!(rule);
            parts.push(ink);
            let (along, across) = ramp.sides();
            let t = ramp.map;
            let across = if geometry::is_mirrored(t) {
                -across
            } else {
                across
            };
            let turn = t.ky.atan2(t.sx).to_degrees();
            let place = [
                self.slot(Form::Numbers, vec![t.tx, t.ty]),
                self.slot(Form::Numbers, vec![along, across]),
                self.one(turn),
            ];
            return Some(group(parts, Some(place)));
        }
        let mut parts = self.outline(outline);
        let mut ink = self.ink(item, paint, false)?;
        ink["r"] = json!(rule);
        parts.push(ink);
        Some(group(parts, None))
    }

    fn outline(&mut self, outline: Outline) -> Vec<Value> {
        let (shape, path) = match outline {
            Outline::Shape(shape, path) => (Some(shape), path),
            Outline::Path(path) => (None, path),
        };
        let (kind, rect, radius) = match shape {
            Some(Shape::Box(rect, radii)) => match geometry::corner(rect, radii).uniform() {
                Some(radius) => ("rc", rect, Some(radius)),
                None => return self.contours(path),
            },
            Some(Shape::Ellipse(rect)) => ("el", rect, None),
            _ => return self.contours(path),
        };
        let middle = vec![rect.x + rect.width / 2., rect.y + rect.height / 2.];
        let mut out = json!({
            "ty": kind,
            "d": 1,
            "p": self.slot(Form::Numbers, middle),
            "s": self.slot(Form::Numbers, vec![rect.width, rect.height]),
        });
        if let Some(radius) = radius {
            out["r"] = self.one(radius);
        }
        vec![out]
    }

    fn contours(&mut self, path: &Path) -> Vec<Value> {
        let contours = contours(path).into_iter();
        contours
            .map(|(values, closed)| {
                let path = self.slot(Form::Path { closed }, values);
                json!({ "ty": "sh", "ks": path })
            })
            .collect()
    }

    /// The color or gradient of a fill or stroke, with its strength.
    fn ink(&mut self, item: &Item, paint: &Paint, is_stroke: bool) -> Option<Value> {
        if paint.pattern.is_some() {
            return None;
        }
        let flat = |out: &mut Self, color: &str| {
            let color = style::color(color);
            let rgb = vec![color.red(), color.green(), color.blue()];
            json!({
                "ty": if is_stroke { "st" } else { "fl" },
                "c": out.slot(Form::Color, rgb),
                "o": out.one(color.alpha() * paint.opacity * 100.),
            })
        };
        let (stops, plain) = match &paint.source {
            Source::Solid { color } => return Some(flat(self, color)),
            Source::Gradient { stops, style, .. } => {
                (stops, style.as_ref().is_none_or(|style| style.is_plain()))
            }
            _ => return None,
        };
        let ramp = ramp(item, &paint.source)?;
        if !plain || ramp.shape == GradientShape::Angular {
            return None;
        }
        if ramp.map.invert().is_none() {
            // A gradient squeezed to nothing shows its final color.
            return Some(flat(self, &stops.last()?.color));
        }
        let t = ramp.map;
        let mut end = [t.sx, t.ky];
        if ramp.shape == GradientShape::Linear {
            // Its bands follow `side`, and Lottie's are always square to the line.
            let across = [-t.sy, t.kx];
            let length = across[0] * across[0] + across[1] * across[1];
            let share = (end[0] * across[0] + end[1] * across[1]) / length;
            end = across.map(|side| side * share);
        }
        let mut colors = Vec::with_capacity(stops.len() * 6);
        let mut alphas = Vec::with_capacity(stops.len() * 2);
        for stop in stops {
            let color = style::color(&stop.color);
            colors.extend([stop.offset, color.red(), color.green(), color.blue()]);
            alphas.extend([stop.offset, color.alpha()]);
        }
        colors.append(&mut alphas);
        Some(json!({
            "ty": if is_stroke { "gs" } else { "gf" },
            "t": if ramp.shape == GradientShape::Linear { 1 } else { 2 },
            "s": self.slot(Form::Numbers, vec![t.tx, t.ty]),
            "e": self.slot(Form::Numbers, vec![t.tx + end[0], t.ty + end[1]]),
            "g": { "p": stops.len(), "k": self.slot(Form::Ramp, colors) },
            "o": self.one(paint.opacity * 100.),
        }))
    }
}

fn group(mut parts: Vec<Value>, place: Option<[Value; 3]>) -> Value {
    let [at, scale, turn] =
        place.unwrap_or_else(|| [json!([0, 0]), json!([100, 100]), json!(0)].map(fixed));
    parts.push(json!({
        "ty": "tr", "a": fixed(json!([0, 0])), "p": at, "s": scale, "r": turn,
        "o": fixed(100), "sk": fixed(0), "sa": fixed(0),
    }));
    json!({ "ty": "gr", "it": parts })
}

/// Each contour as anchors with the handles before and after them, relative to the anchor.
fn contours(path: &Path) -> Vec<(Vec<f32>, bool)> {
    type Point = [f32; 2];
    /// The handle before an anchor, the one after it, and the anchor.
    type Anchor = [Point; 3];
    fn finish(anchors: &mut Vec<Anchor>, closed: bool, out: &mut Vec<(Vec<f32>, bool)>) {
        let mut anchors = std::mem::take(anchors);
        if anchors.len() < 2 {
            return;
        }
        let (first, last) = (anchors[0], anchors[anchors.len() - 1]);
        let near = |a: Point, b: Point| (a[0] - b[0]).abs() + (a[1] - b[1]).abs() < 1e-3;
        // A curve that comes back to its start ends in an anchor of its own.
        if closed && anchors.len() > 2 && near(first[2], last[2]) {
            anchors.pop();
            anchors[0][0] = last[0];
        }
        let values = anchors.iter().flat_map(|[before, after, at]| {
            let from = |handle: &Point| [handle[0] - at[0], handle[1] - at[1]];
            let ([a, b], [c, d]) = (from(before), from(after));
            [a, b, c, d, at[0], at[1]]
        });
        out.push((values.collect(), closed));
    }
    let mut out = Vec::new();
    let mut anchors: Vec<Anchor> = Vec::new();
    let point = |p: tiny_skia::Point| [p.x, p.y];
    for segment in path.segments() {
        match segment {
            PathSegment::MoveTo(at) => {
                finish(&mut anchors, false, &mut out);
                anchors.push([point(at); 3]);
            }
            PathSegment::LineTo(at) => anchors.push([point(at); 3]),
            PathSegment::QuadTo(handle, at) => {
                let (handle, at) = (point(handle), point(at));
                let from = anchors.last().map_or(at, |anchor| anchor[2]);
                let toward = |end: Point| {
                    [0, 1].map(|axis| end[axis] + (handle[axis] - end[axis]) * 2. / 3.)
                };
                if let Some(last) = anchors.last_mut() {
                    last[1] = toward(from);
                }
                anchors.push([toward(at), at, at]);
            }
            PathSegment::CubicTo(a, b, at) => {
                if let Some(last) = anchors.last_mut() {
                    last[1] = point(a);
                }
                anchors.push([point(b), point(at), point(at)]);
            }
            PathSegment::Close => finish(&mut anchors, true, &mut out),
        }
    }
    finish(&mut anchors, false, &mut out);
    out
}

/// The rounded box a frame clips to, for a mask.
pub fn frame_mask(item: &Item) -> Option<Value> {
    let (path, _) = style::outline(item, Shape::frame(item))?;
    let (values, closed) = contours(&path).into_iter().next()?;
    let path = property(&vec![values.into()], &[], Form::Path { closed }).0;
    Some(json!([{ "inv": false, "mode": "a", "pt": path, "o": fixed(100), "x": fixed(0) }]))
}

/// Whether the clip of a frame can hide something of what is in it.
pub fn clips(item: &Item) -> bool {
    item.node.clip && !item.children.is_empty()
}

/// The number Lottie gives a blend mode.
pub fn blend(blend: Blend) -> u8 {
    match blend {
        Blend::Multiply => 1,
        Blend::Screen => 2,
        Blend::Overlay => 3,
        Blend::Darken => 4,
        Blend::Lighten => 5,
        Blend::ColorDodge => 6,
        Blend::ColorBurn => 7,
        Blend::HardLight => 8,
        Blend::SoftLight => 9,
        Blend::Difference => 10,
        Blend::Exclusion => 11,
        Blend::Hue => 12,
        Blend::Saturation => 13,
        Blend::Color => 14,
        Blend::Luminosity => 15,
        _ => 0,
    }
}
