//! What a layer looks like between two others.

use super::blurs;
use super::edges;
use super::gradient;
use crate::{Images, Item, geometry, style};
use ink_model::{
    Appearance, ArcShape, Bevel, Effect, EffectKind, Finish, Glass, ImageCrop, ImageFit, Kind, Mix,
    Node, Paint, Pattern, Point, Rect, ShadowEffect, ShapeStyle, Sizing, Source, Stop, Stroke, StrokeAlign,
    StrokeStyle, Typography,
};

pub(super) fn number(from: f32, to: f32, at: f32) -> f32 {
    from + (to - from) * at
}

pub(super) fn numbers<const N: usize>(from: [f32; N], to: [f32; N], at: f32) -> [f32; N] {
    std::array::from_fn(|index| number(from[index], to[index], at))
}

/// The same colors that keyframes pass through.
pub(super) fn color(from: &str, to: &str, at: f32) -> String {
    ink_model::mix_color(from, to, at)
}

pub(super) fn point(from: Point, to: Point, at: f32) -> Point {
    Point {
        x: number(from.x, to.x, at),
        y: number(from.y, to.y, at),
    }
}

fn source(from: &Source, to: &Source, at: f32) -> Source {
    match (from, to) {
        (Source::Solid { color: from }, Source::Solid { color: to }) => Source::Solid {
            color: color(from, to, at),
        },
        (
            Source::Gradient {
                from: from_start,
                to: from_end,
                side: from_side,
                stops: from_stops,
                style: from_style,
                ..
            },
            Source::Gradient {
                shape,
                from,
                to,
                side,
                stops,
                style,
            },
        ) => Source::Gradient {
            shape: *shape,
            from: point(*from_start, *from, at),
            to: point(*from_end, *to, at),
            side: point(*from_side, *side, at),
            stops: from_stops
                .iter()
                .zip(stops)
                .map(|(from, to)| Stop {
                    offset: number(from.offset, to.offset, at),
                    color: color(&from.color, &to.color, at),
                })
                .collect(),
            style: gradient::style(from_style.as_ref(), style.as_ref(), at),
        },
        (
            Source::Image {
                crop: Some(ImageCrop::Rect(first)),
                ..
            },
            Source::Image {
                asset,
                fit,
                crop: Some(ImageCrop::Rect(last)),
                poster,
                ..
            },
        ) => Source::Image {
            asset: asset.clone(),
            fit: *fit,
            crop: Some(ImageCrop::Rect(Rect {
                x: number(first.x, last.x, at),
                y: number(first.y, last.y, at),
                width: number(first.width, last.width, at),
                height: number(first.height, last.height, at),
            })),
            link: None,
            poster: poster.clone(),
        },
        _ => to.clone(),
    }
}

fn pattern(from: &Paint, to: &Paint, at: f32) -> Option<Pattern> {
    let (from, to) = (from.pattern.as_ref()?, to.pattern.as_ref()?);
    Some(Pattern {
        spacing: point(from.spacing, to.spacing, at),
        offset: point(from.offset, to.offset, at),
        scale: number(from.scale, to.scale, at),
        ..to.clone()
    })
}

/// Whether there is anything between two paints.
fn blends(from: &Paint, to: &Paint) -> bool {
    let kind = |paint: &Paint| {
        let pattern = paint.pattern.as_ref();
        pattern.map(|pattern| (pattern.layer.clone(), pattern.tiling))
    };
    from.blend == to.blend
        && kind(from) == kind(to)
        && match (&from.source, &to.source) {
            (Source::Solid { .. }, Source::Solid { .. }) => true,
            (Source::Shader { shader: from }, Source::Shader { shader: to }) => {
                from.fallback == to.fallback
            }
            (
                Source::Gradient {
                    shape: from,
                    stops: first,
                    style: old,
                    ..
                },
                Source::Gradient {
                    shape,
                    stops,
                    style,
                    ..
                },
            ) => {
                from == shape
                    && first.len() == stops.len()
                    && gradient::blends(old.as_ref(), style.as_ref())
            }
            (
                Source::Image {
                    asset: from,
                    fit: first,
                    crop,
                    ..
                },
                Source::Image {
                    asset,
                    fit,
                    crop: last,
                    ..
                },
            ) => {
                from == asset
                    && first == fit
                    && (crop == last
                        || matches!(
                            (crop, last),
                            (Some(ImageCrop::Rect(_)), Some(ImageCrop::Rect(_)))
                        ))
            }
            (from, to) => from == to,
        }
}

fn clear(paint: &Paint) -> Paint {
    Paint {
        opacity: 0.,
        ..paint.clone()
    }
}

/// Whether nothing shows through a paint where it is.
fn is_opaque(paint: &Paint, images: &Images) -> bool {
    let is_solid = |color: &str| style::color(color).alpha() >= 1.;
    paint.opacity >= 1.
        && paint.blend == Default::default()
        && paint.pattern.is_none()
        && match &paint.source {
            Source::Solid { color } => is_solid(color),
            Source::Gradient { stops, .. } => stops.iter().all(|stop| is_solid(&stop.color)),
            Source::Mesh { .. } => false,
            Source::Shader { .. } | Source::Model { .. } => false,
            source @ Source::Image { .. } => {
                crate::image::placement(images, source).is_some_and(|(_, image, fit, crop)| {
                    fit != ImageFit::Contain && crop.is_none() && image.is_opaque()
                })
            }
        }
}

/// Both lists with the same number of paints, each of which can become the one at its place in
/// the other. When they can't, the old ones fade out over the new ones.
fn paints(from: &mut Vec<Paint>, to: &mut Vec<Paint>, images: &Images) {
    if from.iter().zip(&*to).all(|(from, to)| blends(from, to)) {
        let shared = from.len().min(to.len());
        let (gone, new): (Vec<_>, Vec<_>) = (
            from[shared..].iter().map(clear).collect(),
            to[shared..].iter().map(clear).collect(),
        );
        from.extend(new);
        to.extend(gone);
        return;
    }
    let is_covered = from.iter().any(|paint| is_opaque(paint, images));
    let start = |paint: &Paint| {
        if is_covered {
            paint.clone()
        } else {
            clear(paint)
        }
    };
    let first = to.iter().map(start).chain(from.iter().cloned()).collect();
    let gone: Vec<_> = from.iter().map(clear).collect();
    *from = first;
    to.extend(gone);
}

/// An effect of the same kind that does nothing.
fn idle(kind: &EffectKind) -> EffectKind {
    let clear = |shadow: &ShadowEffect| ShadowEffect {
        opacity: 0.,
        ..shadow.clone()
    };
    match kind {
        EffectKind::DropShadow(shadow) => EffectKind::DropShadow(clear(shadow)),
        EffectKind::InnerShadow(shadow) => EffectKind::InnerShadow(clear(shadow)),
        EffectKind::LayerBlur(blur) => EffectKind::LayerBlur(blurs::idle(blur)),
        EffectKind::BackdropBlur(blur) => EffectKind::BackdropBlur(blurs::idle(blur)),
        EffectKind::Shader(shader) => {
            let mut shader = shader.clone();
            shader.opacity = 0.;
            EffectKind::Shader(shader)
        }
        EffectKind::Glass(glass) => EffectKind::Glass(Glass {
            tint: format!("{}00", glass.tint.get(..7).unwrap_or("#FFFFFF")),
            refraction: 0.,
            frost: 0.,
            light: 0.,
            ..glass.clone()
        }),
    }
}

fn is_alike(from: &EffectKind, to: &EffectKind) -> bool {
    match (from, to) {
        (EffectKind::DropShadow(from), EffectKind::DropShadow(to))
        | (EffectKind::InnerShadow(from), EffectKind::InnerShadow(to)) => from.blend == to.blend,
        (EffectKind::Shader(from), EffectKind::Shader(to)) => {
            from.blend == to.blend && from.fallback == to.fallback
        }
        _ => std::mem::discriminant(from) == std::mem::discriminant(to),
    }
}

/// `paints` for effects, which can always come out of nothing.
fn effects(from: &mut Vec<Effect>, to: &mut Vec<Effect>) {
    let idle = |effect: &Effect| Effect {
        visible: true,
        kind: idle(&effect.kind),
    };
    let alike = from.iter().zip(&*to);
    let alike = alike.take_while(|(from, to)| is_alike(&from.kind, &to.kind));
    let shared = alike.count();
    let gone = from.split_off(shared);
    let new = to.split_off(shared);
    from.extend(new.iter().map(idle));
    from.extend(gone.iter().cloned());
    to.extend(new);
    to.extend(gone.iter().map(idle));
}

fn shadow(from: &ShadowEffect, to: &ShadowEffect, at: f32) -> ShadowEffect {
    ShadowEffect {
        x: number(from.x, to.x, at),
        y: number(from.y, to.y, at),
        blur: number(from.blur, to.blur, at),
        spread: number(from.spread, to.spread, at),
        color: color(&from.color, &to.color, at),
        opacity: number(from.opacity, to.opacity, at),
        blend: to.blend,
    }
}

fn effect(from: &EffectKind, to: &EffectKind, at: f32) -> EffectKind {
    match (from, to) {
        (EffectKind::DropShadow(from), EffectKind::DropShadow(to)) => {
            EffectKind::DropShadow(shadow(from, to, at))
        }
        (EffectKind::InnerShadow(from), EffectKind::InnerShadow(to)) => {
            EffectKind::InnerShadow(shadow(from, to, at))
        }
        (EffectKind::LayerBlur(from), EffectKind::LayerBlur(to)) => {
            EffectKind::LayerBlur(blurs::blur(from, to, at))
        }
        (EffectKind::BackdropBlur(from), EffectKind::BackdropBlur(to)) => {
            EffectKind::BackdropBlur(blurs::blur(from, to, at))
        }
        (EffectKind::Shader(from), EffectKind::Shader(to)) => {
            let mut shader = to.clone();
            shader.opacity = number(from.opacity, to.opacity, at);
            EffectKind::Shader(shader)
        }
        (EffectKind::Glass(from), EffectKind::Glass(to)) => EffectKind::Glass(Glass {
            tint: color(&from.tint, &to.tint, at),
            depth: number(from.depth, to.depth, at),
            refraction: number(from.refraction, to.refraction, at),
            frost: number(from.frost, to.frost, at),
            light: number(from.light, to.light, at),
            angle: number(from.angle, to.angle, at),
            color_split: number(from.color_split, to.color_split, at),
            light_spread: number(from.light_spread, to.light_spread, at),
        }),
        _ => to.clone(),
    }
}

/// How a layer is drawn, at the size it has and apart from where it is and what is in it. All its
/// paints and effects are in the lists of `appearance`.
pub(super) fn bare(item: &Item) -> Node {
    // Motion mixes color codes, which both ends have to mean the same way.
    let item = &*item.in_space(None);
    let node = &item.node;
    let (width, height) = (item.local.width, item.local.height);
    // Groups and instances have no outline for ordinary fills and strokes.
    // A boolean group is as good as the path it draws.
    let combined = item.combined.as_deref();
    let is_empty = matches!(node.kind, Kind::Group | Kind::Instance) && combined.is_none();
    let is_boxed = matches!(node.kind, Kind::Frame | Kind::Rectangle);
    let strokes = node.stroke_style().filter(|_| !is_empty);
    let stroke = strokes.as_ref().map(|strokes| Stroke {
        color: "#000000".into(),
        width: strokes.widest(),
    });
    let stroke_style = strokes.map(|strokes| StrokeStyle {
        base: Mix {
            visible: false,
            ..Mix::default()
        },
        paints: strokes.paints,
        align: Some(strokes.align),
        sides: is_boxed.then_some(strokes.widths),
        cap: strokes.cap,
        join: strokes.join,
        miter: strokes.miter,
        dashes: strokes.dashes,
        dash_offset: strokes.dash_offset,
        width_profile: strokes.art.width_profile,
        brush: strokes.art.brush,
        start_arrow: strokes.art.start_arrow,
        end_arrow: strokes.art.end_arrow,
        wiggle: strokes.art.wiggle,
    });
    let effects = item.effects().into_iter();
    let finish = node.appearance.finish();
    Node {
        kind: combined.map_or(node.kind, |_| Kind::Path),
        width,
        height,
        opacity: node.opacity,
        clip: node.clip,
        radius: node.radius,
        stroke,
        text: node.text.clone(),
        font_size: node.font_size,
        font_family: node.font_family.clone(),
        font_weight: node.font_weight,
        width_mode: match node.width_mode {
            Sizing::Fit if node.kind == Kind::Text && node.hugs_text() => Sizing::Fit,
            _ => Sizing::Fixed,
        },
        path: combined.unwrap_or(&node.path).clone(),
        even_odd: node.even_odd && combined.is_none(),
        view_box: match combined {
            Some(_) if width > 0. && height > 0. => Some(Rect {
                x: 0.,
                y: 0.,
                width,
                height,
            }),
            Some(_) => None,
            None => node.view_box,
        },
        appearance: Appearance {
            fills: if is_empty {
                crate::paint::group_shaders(node).cloned().collect()
            } else {
                node.fills(width, height)
            },
            stroke: stroke_style.unwrap_or_default(),
            effects: effects
                .map(|kind| Effect {
                    visible: true,
                    kind,
                })
                .collect(),
            motion_blur: node.appearance.motion_blur,
            blend: node.appearance.blend,
            mask: node.appearance.mask,
            noise: node.appearance.noise.clone(),
            rough_edge: node.appearance.rough_edge,
            adjust: finish.adjust,
            fade: finish.fade,
            dissolve: finish.dissolve,
            // The parts turn on their way, so both ends bring the light they were drawn with.
            bevel: item.bevel().filter(Bevel::shows),
            ..edges::of(&node.appearance)
        },
        shape: ShapeStyle {
            corners: Some(ink_paths::radii(node, width, height)),
            smoothing: node.shape.smoothing,
            polygon: node.shape.polygon,
            arc: node.shape.arc,
            text_path: node.shape.text_path,
            ..ShapeStyle::default()
        },
        typography: Typography {
            link: None,
            ..node.typography.clone()
        },
        ..Node::default()
    }
}

/// A frame that draws nothing.
pub(super) fn frame() -> Node {
    Node {
        kind: Kind::Frame,
        ..Node::default()
    }
}

/// The same layer before anything of it shows, with what is in it as it is.
pub(super) fn ghost(node: &Node) -> Node {
    let mut ghost = node.clone();
    let appearance = &mut ghost.appearance;
    let paints = appearance.fills.iter_mut();
    for paint in paints.chain(&mut appearance.stroke.paints) {
        paint.opacity = 0.;
    }
    for effect in &mut appearance.effects {
        effect.kind = idle(&effect.kind);
    }
    appearance.set_finish(Finish::default());
    let look = appearance.clone();
    edges::mix(appearance, &Appearance::default(), &look, 0.);
    appearance.noise = None;
    appearance.rough_edge = None;
    ghost.opacity = 1.;
    ghost
}

/// Whether one layer can turn into another in one piece. Their paints always can.
pub(super) fn is_one(from: &Item, to: &Item) -> bool {
    let is_mirrored = |item: &Item| geometry::is_mirrored(item.world);
    let is_box = |node: &Node| match node.kind {
        Kind::Frame | Kind::Instance => true,
        Kind::Group => !node.is_boolean(),
        Kind::Rectangle => node.shape.polygon.is_none(),
        _ => false,
    };
    let (a, b) = (&from.node, &to.node);
    a.appearance.blend == b.appearance.blend
        && is_mirrored(from) == is_mirrored(to)
        && match (a.kind, b.kind) {
            _ if is_box(a) || is_box(b) => is_box(a) && is_box(b),
            (Kind::Rectangle, Kind::Rectangle) => a.shape.polygon == b.shape.polygon,
            (Kind::Ellipse, Kind::Ellipse) => true,
            (Kind::Path, Kind::Path) => {
                a.path == b.path && a.even_odd == b.even_odd && a.view_box == b.view_box
            }
            (Kind::Group, Kind::Group) => from.combined == to.combined,
            (Kind::Text, Kind::Text) => is_one_text(from, to),
            _ => false,
        }
}

/// Whether both texts follow the same path, or neither follows one.
fn is_one_curve(from: &Node, to: &Node) -> bool {
    from.text_path() == to.text_path()
        && (from.text_path().is_none() || from.path == to.path && from.view_box == to.view_box)
}

/// Sizes and line widths change at the same pace, so lines that break at the same places in both
/// texts do so all the way.
fn is_one_text(from: &Item, to: &Item) -> bool {
    let style = |item: &Item| {
        let kind = &item.node.typography;
        (
            (kind.align, kind.vertical_align, kind.line_height.is_some()),
            (kind.italic, kind.underline, kind.strikethrough),
            item.node.font_weight,
        )
    };
    let breaks = |item: &Item| -> Vec<usize> {
        let lines = item.text.iter().flat_map(|text| &text.lines);
        lines.map(|line| line.range.end).collect()
    };
    from.node.text == to.node.text
        && is_one_curve(&from.node, &to.node)
        && from.node.font_family == to.node.font_family
        && style(from) == style(to)
        && from.node.typography.same_details(&to.node.typography)
        && breaks(from) == breaks(to)
}

/// Gives two layers that are one the same parts in the same order, for `node`. Strokes that have
/// nothing between them are taken off, and come back as layers that only have a stroke.
pub(super) fn level(from: &mut Node, to: &mut Node, images: &Images) -> Option<[Node; 2]> {
    if from.kind != to.kind {
        (from.kind, to.kind) = (Kind::Frame, Kind::Frame);
    }
    if from.shape.arc.is_some() || to.shape.arc.is_some() {
        for shape in [&mut from.shape, &mut to.shape] {
            shape.arc.get_or_insert_default();
        }
    }
    // Text that hugs its letters in one view only still has a width of its own in between.
    if from.width_mode != to.width_mode {
        (from.width_mode, to.width_mode) = (Sizing::Fixed, Sizing::Fixed);
    }
    let (first, last) = (&mut from.appearance, &mut to.appearance);
    paints(&mut first.fills, &mut last.fills, images);
    effects(&mut first.effects, &mut last.effects);
    let borrow = |style: &StrokeStyle| StrokeStyle {
        paints: style.paints.iter().map(clear).collect(),
        ..style.clone()
    };
    match (&from.stroke, &to.stroke) {
        (None, None) => {}
        (Some(stroke), None) => {
            to.stroke = Some(stroke.clone());
            last.stroke = borrow(&first.stroke);
        }
        (None, Some(stroke)) => {
            from.stroke = Some(stroke.clone());
            first.stroke = borrow(&last.stroke);
        }
        (Some(_), Some(_)) => {
            let (a, b) = (&mut first.stroke, &mut last.stroke);
            let is_same = (a.align, a.cap, a.join) == (b.align, b.cap, b.join)
                && a.dashes.len() == b.dashes.len()
                && super::stroke_art::is_alike(a, b);
            if !is_same {
                return Some([from, to].map(take_stroke));
            }
            paints(&mut a.paints, &mut b.paints, images);
        }
    }
    None
}

/// Takes the stroke off a layer, and gives a layer that only has the stroke.
fn take_stroke(node: &mut Node) -> Node {
    let mut only = node.clone();
    only.appearance.fills.clear();
    only.appearance.effects.clear();
    edges::clear(&mut only.appearance);
    only.clip = false;
    node.stroke = None;
    node.appearance.stroke = StrokeStyle::default();
    only
}

/// Takes the strokes off a layer to put them in it, over everything else. Those outside its box
/// can stay.
pub(super) fn border(ends: [&mut Node; 2]) -> Option<[Node; 2]> {
    let covers = |node: &&mut Node| {
        node.stroke.is_some() && node.appearance.stroke.align != Some(StrokeAlign::Outside)
    };
    ends.iter().all(covers).then(|| {
        ends.map(|node| {
            let mut only = take_stroke(node);
            only.opacity = 1.;
            only.appearance.blend = Default::default();
            only.appearance.soft_edge = None;
            // The layer around it has these for both.
            only.appearance.set_finish(Finish::default());
            only
        })
    })
}

fn all_paints(from: &[Paint], to: &[Paint], at: f32) -> Vec<Paint> {
    let mix = |(from, to): (&Paint, &Paint)| Paint {
        visible: true,
        opacity: number(from.opacity, to.opacity, at),
        blend: to.blend,
        source: source(&from.source, &to.source, at),
        pattern: pattern(from, to, at),
    };
    from.iter().zip(to).map(mix).collect()
}

/// The layer between two that `level` prepared.
pub(super) fn node(from: &Node, to: &Node, at: f32) -> Node {
    let mut node = to.clone();
    node.opacity = number(from.opacity, to.opacity, at);
    node.radius = number(from.radius, to.radius, at);
    node.font_size = number(from.font_size, to.font_size, at);
    let corners = from.shape.corners.zip(to.shape.corners);
    node.shape.corners = corners.map(|(from, to)| numbers(from, to, at));
    node.shape.smoothing = number(from.shape.smoothing, to.shape.smoothing, at);
    let arcs = from.shape.arc.zip(to.shape.arc);
    node.shape.arc = arcs.map(|(from, to)| ArcShape {
        start: number(from.start, to.start, at),
        sweep: number(from.sweep, to.sweep, at),
        inner: number(from.inner, to.inner, at),
    });
    let (first, last) = (&from.typography, &to.typography);
    node.typography.letter_spacing = number(first.letter_spacing, last.letter_spacing, at);
    let heights = first.line_height.zip(last.line_height);
    node.typography.line_height = heights.map(|(from, to)| number(from, to, at));
    let (first, last) = (&from.appearance, &to.appearance);
    let finish = first.finish().toward(&last.finish(), at);
    node.appearance.set_finish(finish);
    node.appearance.fills = all_paints(&first.fills, &last.fills, at);
    node.appearance.motion_blur = blurs::motion(first.motion_blur, last.motion_blur, at);
    let effects = first.effects.iter().zip(&last.effects);
    node.appearance.effects = effects
        .map(|(from, to)| Effect {
            visible: true,
            kind: effect(&from.kind, &to.kind, at),
        })
        .collect();
    edges::mix(&mut node.appearance, first, last, at);
    (node.appearance.noise, node.appearance.rough_edge) =
        super::texture::between(first, last, at);
    if let (Some(from), Some(to)) = (&from.stroke, &mut node.stroke) {
        to.width = number(from.width, to.width, at);
        let (first, last) = (&first.stroke, &last.stroke);
        let style = &mut node.appearance.stroke;
        style.paints = all_paints(&first.paints, &last.paints, at);
        let sides = first.sides.zip(last.sides);
        style.sides = sides.map(|(from, to)| numbers(from, to, at));
        let dashes = first.dashes.iter().zip(&last.dashes);
        style.dashes = dashes.map(|(from, to)| number(*from, *to, at)).collect();
        style.dash_offset = number(first.dash_offset, last.dash_offset, at);
        style.miter = number(first.miter, last.miter, at);
        style.set_art(super::stroke_art::between(first, last, at));
    }
    node
}
