//! Draws a scene to pixels. The order of paints and effects is described in
//! `ink_model::Appearance`.

mod effect;
mod fill;
mod glass;
mod mesh;
mod stroke;

pub(crate) use effect::{blur, shadow_shape, silhouette, tint};
pub(crate) use fill::tile;
pub(crate) use glass::{backdrop_margin, is_frosted};
pub(crate) use stroke::stroke_outline;

use crate::{Item, Scene, geometry, style, style::Shape};
use ink_model::{Blend, Document, EffectKind, Node, Rect};
use std::sync::{Mutex, PoisonError};
use tiny_skia::{
    BlendMode, FillRule, IntRect, Mask, Path, Pixmap, PixmapPaint, Transform,
};

/// Renders one layer, or the whole document, to a PNG with a transparent background.
pub fn png(
    _document: &Document,
    scene: &Scene,
    id: Option<&str>,
    scale: f32,
) -> Result<Vec<u8>, String> {
    let (area, _) = style::capture(scene, id)?;
    png_of(scene, id, area, scale)
}

/// `png` of an area that is given, so pictures of several moments line up.
pub fn png_of(scene: &Scene, id: Option<&str>, area: Rect, scale: f32) -> Result<Vec<u8>, String> {
    let (_, roots) = style::capture(scene, id)?;
    // A fractional size still needs every edge pixel.
    let (width, height) = pixels(area, scale, |side| (side - 1e-3).ceil().max(1.))?;
    let pixmap = render(scene, &roots, area, scale, width, height)?;
    pixmap
        .encode_png()
        .map_err(|error| format!("Could not encode PNG: {error}"))
}

/// Fits one layer and its visible overflow into a transparent preview, without its ancestors.
pub fn thumbnail(
    scene: &Scene,
    id: &str,
    room: [f32; 2],
    display: f32,
) -> Result<crate::deck::Picture, String> {
    let &root = scene.index.get(id).ok_or_else(|| format!("No layer {id}"))?;
    let item = &scene.items[root];
    let area = item.reach;
    if !item.node.visible || area.width <= 0. || area.height <= 0. {
        return Err(format!("Layer {id} has no visible area"));
    }
    let scale = (room[0] / area.width).min(room[1] / area.height).min(1.) * display;
    let (width, height) = pixels(area, scale, |side| side.ceil().max(1.))?;
    let pixmap = render(scene, &[root], area, scale, width, height)?;
    Ok(crate::deck::Picture {
        width,
        height,
        rgba: pixmap.take_demultiplied().into(),
    })
}

/// Renders a world rectangle to straight RGBA rows, skipping layers outside it.
pub fn raster(
    _document: &Document,
    scene: &Scene,
    viewport: Rect,
    scale: f32,
) -> Result<Vec<u8>, String> {
    let (width, height) = pixels(viewport, scale, f64::round)?;
    let roots: Vec<_> = (0..scene.items.len())
        .filter(|index| scene.items[*index].parent_index.is_none())
        .collect();
    Ok(render(scene, &roots, viewport, scale, width, height)?.take_demultiplied())
}

pub(crate) fn pixels(
    area: Rect,
    scale: f32,
    round: fn(f64) -> f64,
) -> Result<(u32, u32), String> {
    if !(scale.is_finite() && scale > 0.) {
        return Err("Scale must be a positive number".into());
    }
    let side = |length: f32| round(f64::from(length) * f64::from(scale));
    let (width, height) = (side(area.width), side(area.height));
    if !(width >= 1. && height >= 1.) {
        return Err("The rendered area is smaller than one pixel".into());
    }
    if width * height > style::PIXEL_LIMIT || width.max(height) > 32_767. {
        return Err(format!(
            "{width}×{height} pixels is too large to render. Use a smaller scale."
        ));
    }
    Ok((width as u32, height as u32))
}

pub(crate) fn render(
    scene: &Scene,
    roots: &[usize],
    area: Rect,
    scale: f32,
    width: u32,
    height: u32,
) -> Result<Pixmap, String> {
    render_at(scene, roots, area, world_to_pixels(area, scale), width, height)
}

/// `render`, with the map from the world to pixels given instead of worked out from the area.
pub(crate) fn render_at(
    scene: &Scene,
    roots: &[usize],
    area: Rect,
    map: Transform,
    width: u32,
    height: u32,
) -> Result<Pixmap, String> {
    let (canvas, pad, _) = compose(scene, roots, None, area, map, width, height)?;
    if pad == 0 {
        return Ok(canvas.pixmap);
    }
    IntRect::from_xywh(pad as i32, pad as i32, width, height)
        .and_then(|inner| canvas.pixmap.clone_rect(inner))
        .ok_or_else(no_memory)
}

/// What the backdrop blur and glass of layer `index` add, cut to its shape, when `roots` are drawn
/// up to it. `None` when it has neither or is out of the area.
pub(crate) fn backdrop(
    scene: &Scene,
    roots: &[usize],
    index: usize,
    area: Rect,
    scale: f32,
) -> Result<Option<Pixmap>, String> {
    let (width, height) = pixels(area, scale, |side| (side - 1e-3).ceil().max(1.))?;
    let map = world_to_pixels(area, scale);
    let (.., found) = compose(scene, roots, Some(index), area, map, width, height)?;
    let Some(found) = found else { return Ok(None) };
    let mut canvas = Canvas::new(map, width, height).ok_or_else(no_memory)?;
    let x = (found.x + canvas.map.tx).round() as i32;
    let y = (found.y + canvas.map.ty).round() as i32;
    canvas.pixmap.draw_pixmap(
        x,
        y,
        found.pixmap.as_ref(),
        &PixmapPaint::default(),
        Transform::identity(),
        None,
    );
    Ok(Some(canvas.pixmap))
}

fn no_memory() -> String {
    "Not enough memory to render".into()
}

fn world_to_pixels(area: Rect, scale: f32) -> Transform {
    Transform::from_row(scale, 0., 0., scale, -area.x * scale, -area.y * scale)
}

/// Draws layers on a canvas with `pad` extra pixels on every side, which blurs of what is behind a
/// layer need to look the same whatever part of the document is drawn.
fn compose(
    scene: &Scene,
    roots: &[usize],
    halt: Option<usize>,
    area: Rect,
    map: Transform,
    width: u32,
    height: u32,
) -> Result<(Canvas, u32, Option<Found>), String> {
    let pad = glass::padding(scene, area, map.sx);
    let edge = pad as f32;
    let map = map.post_translate(edge, edge);
    let mut canvas =
        Canvas::new(map, width + pad * 2, height + pad * 2).ok_or_else(no_memory)?;
    let painter = Painter {
        halt,
        ..Painter::new(scene)
    };
    crate::with_stack(scene.depth, || {
        for index in roots {
            painter.layer(&mut canvas, *index);
        }
    });
    let found = painter
        .found
        .into_inner()
        .unwrap_or_else(PoisonError::into_inner);
    Ok((canvas, pad, found))
}

/// Grows a layer's own box or curves, in its own space, by what its stroke adds.
pub(crate) fn stroke_reach(item: &Item, own: Rect) -> Rect {
    let Some(strokes) = item.node.stroke_style() else {
        return own;
    };
    let [top, right, bottom, left] = strokes.outset();
    let sharp = matches!(Shape::of(item), Some(Shape::Curves | Shape::Glyphs));
    // Mitred corners of a curve reach further than its edges. A box's do not.
    let reach = match strokes.join {
        ink_model::Join::Miter if sharp => strokes.miter,
        _ if sharp && strokes.cap == ink_model::Cap::Square => std::f32::consts::SQRT_2,
        _ => 1.,
    };
    Rect {
        x: own.x - left * reach,
        y: own.y - top * reach,
        width: own.width + (left + right) * reach,
        height: own.height + (top + bottom) * reach,
    }
}

/// Grows a world rectangle around everything a layer paints by its shadows and blur.
pub(crate) fn effect_reach(node: &Node, world: Transform, reach: Rect) -> Rect {
    if node.shadow.is_none() && node.appearance.effects.is_empty() {
        return reach;
    }
    let effects = node.effects();
    let mut out = reach;
    for effect in &effects {
        if let EffectKind::DropShadow(shadow) = effect {
            let (x, y) = effect::offset(world, shadow);
            let cast = Rect {
                x: reach.x + x,
                y: reach.y + y,
                ..reach
            };
            // Three standard deviations, with the blur radius being two.
            let spread = shadow.blur * 1.5 + shadow.spread.max(0.);
            out = geometry::union(out, geometry::grow(cast, spread));
        }
    }
    geometry::grow(out, effect::layer_sigma(&effects) * 3.)
}

/// Pixels covering part of the world.
struct Canvas {
    pixmap: Pixmap,
    /// World to pixels. Only scales and moves.
    map: Transform,
    view: Rect,
}

impl Canvas {
    fn new(map: Transform, width: u32, height: u32) -> Option<Self> {
        Some(Self::over(map, Pixmap::new(width, height)?))
    }

    fn over(map: Transform, pixmap: Pixmap) -> Self {
        let view = Rect {
            x: -map.tx / map.sx,
            y: -map.ty / map.sy,
            width: pixmap.width() as f32 / map.sx,
            height: pixmap.height() as f32 / map.sy,
        };
        Self { pixmap, map, view }
    }

    /// Whole pixels touched by a world rectangle, limited to this canvas.
    fn region(&self, world: Rect) -> Option<IntRect> {
        self.region_within(world, 0)
    }

    /// Like `region`, but reaching up to `margin` pixels past the canvas.
    fn region_within(&self, world: Rect, margin: i32) -> Option<IntRect> {
        let edge = margin as f32 / self.map.sx;
        let world = geometry::intersect(world, geometry::grow(self.view, edge))?;
        let rect = geometry::cover(self.map, world);
        let left = rect.x.floor().max(-margin as f32) as i32;
        let top = rect.y.floor().max(-margin as f32) as i32;
        let right = ((rect.x + rect.width).ceil() as i32).min(self.pixmap.width() as i32 + margin);
        let bottom =
            ((rect.y + rect.height).ceil() as i32).min(self.pixmap.height() as i32 + margin);
        IntRect::from_ltrb(left, top, right, bottom)
    }

    fn map_in(&self, region: IntRect) -> Transform {
        self.map
            .post_translate(-region.x() as f32, -region.y() as f32)
    }

    /// Empty canvas over some of this one's pixels.
    fn sub(&self, region: IntRect) -> Option<Self> {
        Self::new(self.map_in(region), region.width(), region.height())
    }

    /// Copy of some of this canvas.
    fn copy(&self, region: IntRect) -> Option<Self> {
        let pixmap = self.pixmap.clone_rect(region)?;
        Some(Self::over(self.map_in(region), pixmap))
    }

    fn stamp(&mut self, layer: &Pixmap, region: IntRect, opacity: f32, blend_mode: BlendMode) {
        let paint = PixmapPaint {
            opacity,
            blend_mode,
            ..PixmapPaint::default()
        };
        self.pixmap.draw_pixmap(
            region.x(),
            region.y(),
            layer.as_ref(),
            &paint,
            Transform::identity(),
            None,
        );
    }

    /// Replaces the pixels of a region, as far as `mask` covers them.
    fn swap(&mut self, layer: &Pixmap, region: IntRect, mask: &Mask, opacity: f32) {
        let strength = (opacity.clamp(0., 1.) * 256.).round() as u32;
        let width = region.width() as usize;
        let stride = self.pixmap.width() as usize * 4;
        let (left, top) = (region.x() as usize * 4, region.y() as usize);
        let rows = layer.data().chunks_exact(width * 4);
        for (row, (new, cover)) in rows.zip(mask.data().chunks_exact(width)).enumerate() {
            let start = (top + row) * stride + left;
            let old = &mut self.pixmap.data_mut()[start..start + width * 4];
            let pixels = old.chunks_exact_mut(4).zip(new.chunks_exact(4));
            for ((old, new), cover) in pixels.zip(cover) {
                let share = u32::from(*cover) * strength;
                match share {
                    0 => {}
                    65_280 => old.copy_from_slice(new),
                    _ => {
                        for (old, new) in old.iter_mut().zip(new) {
                            let mixed =
                                u32::from(*old) * (65_280 - share) + u32::from(*new) * share;
                            *old = ((mixed + 32_640) / 65_280) as u8;
                        }
                    }
                }
            }
        }
    }
}

fn mode(blend: Blend) -> BlendMode {
    match blend {
        Blend::Normal => BlendMode::SourceOver,
        Blend::Multiply => BlendMode::Multiply,
        Blend::Screen => BlendMode::Screen,
        Blend::Overlay => BlendMode::Overlay,
        Blend::Darken => BlendMode::Darken,
        Blend::Lighten => BlendMode::Lighten,
        Blend::ColorDodge => BlendMode::ColorDodge,
        Blend::ColorBurn => BlendMode::ColorBurn,
        Blend::HardLight => BlendMode::HardLight,
        Blend::SoftLight => BlendMode::SoftLight,
        Blend::Difference => BlendMode::Difference,
        Blend::Exclusion => BlendMode::Exclusion,
        Blend::Hue => BlendMode::Hue,
        Blend::Saturation => BlendMode::Saturation,
        Blend::Color => BlendMode::Color,
        Blend::Luminosity => BlendMode::Luminosity,
    }
}

/// Backdrop pixels of the layer drawing stopped at. The offsets are from the world's origin.
struct Found {
    pixmap: Pixmap,
    x: f32,
    y: f32,
}

struct Painter<'a> {
    scene: &'a Scene,
    /// Stop at this layer and keep its backdrop instead of drawing it.
    halt: Option<usize>,
    found: Mutex<Option<Found>>,
}

impl<'a> Painter<'a> {
    fn new(scene: &'a Scene) -> Self {
        Self {
            scene,
            halt: None,
            found: Mutex::new(None),
        }
    }
}

impl Painter<'_> {
    fn is_done(&self) -> bool {
        self.halt.is_some()
            && self
                .found
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .is_some()
    }

    fn layer(&self, canvas: &mut Canvas, index: usize) {
        let item = &self.scene.items[index];
        let node = &item.node;
        if !node.visible || node.opacity <= 0. || self.is_done() {
            return;
        }
        let Some(region) = canvas.region(item.reach) else {
            return;
        };
        let effects = node.effects();
        let mut frosted = false;
        if let Some((pixmap, region, mask)) = glass::behind(canvas, item, &effects) {
            if self.halt == Some(index) {
                let mut pixmap = pixmap;
                pixmap.apply_mask(&mask);
                let found = Found {
                    pixmap,
                    x: region.x() as f32 - canvas.map.tx,
                    y: region.y() as f32 - canvas.map.ty,
                };
                *self.found.lock().unwrap_or_else(PoisonError::into_inner) = Some(found);
                return;
            }
            canvas.swap(&pixmap, region, &mask, node.opacity);
            frosted = true;
        }

        let sigma = effect::layer_sigma(&effects) * canvas.map.sx;
        let blend = mode(node.appearance.blend);
        // A single paint can carry the opacity itself. Anything that overlaps needs flattening.
        let single = || {
            let paints = node.fills(1., 1.).len()
                + node.stroke_style().map_or(0, |stroke| stroke.paints.len());
            item.children.is_empty() && effects.is_empty() && paints <= 1
        };
        if sigma <= 0. && blend == BlendMode::SourceOver && (node.opacity >= 1. || single()) {
            self.body(canvas, item, &effects, frosted, node.opacity);
            return;
        }
        // What is just out of view still blurs into it.
        let region = if sigma > 0. {
            canvas.region_within(item.reach, (sigma * 3.).ceil() as i32)
        } else {
            Some(region)
        };
        let Some((region, mut layer)) = region.and_then(|region| Some((region, canvas.sub(region)?)))
        else {
            return;
        };
        self.body(&mut layer, item, &effects, frosted, 1.);
        effect::soften(&mut layer.pixmap, sigma, false);
        canvas.stamp(&layer.pixmap, region, node.opacity, blend);
    }

    fn body(
        &self,
        canvas: &mut Canvas,
        item: &Item,
        effects: &[EffectKind],
        frosted: bool,
        opacity: f32,
    ) {
        for effect in effects {
            if let EffectKind::DropShadow(shadow) = effect {
                self.drop_shadow(canvas, item, shadow, frosted);
            }
        }
        self.content(canvas, item, effects, opacity);
    }

    fn content(&self, canvas: &mut Canvas, item: &Item, effects: &[EffectKind], opacity: f32) {
        let node = &item.node;
        let shape = Shape::of(item);
        if let Some((path, rule)) = shape.and_then(|shape| style::outline(item, shape)) {
            let target = fill::Target::Fill(&path, rule);
            for paint in node.fills(item.local.width, item.local.height) {
                self.paint(canvas, item, &paint, target, opacity);
            }
            self.inner_shadows(canvas, item, effects);
        }
        // Clipped content runs under the border. Loose children sit on top of it.
        if !node.clip {
            self.stroke(canvas, item, opacity);
        }
        self.children(canvas, item);
        if node.clip {
            self.stroke(canvas, item, opacity);
        }
        if shape.is_none() {
            self.inner_shadows(canvas, item, effects);
        }
    }

    fn children(&self, canvas: &mut Canvas, item: &Item) {
        let clips = item.node.clip && item.overflows && {
            let radii = ink_paths::radii(&item.node, item.local.width, item.local.height);
            let radius = geometry::corner(item.local, radii).max();
            !(geometry::upright(item.world)
                && geometry::covers(geometry::grow(item.bounds, -radius), canvas.view))
        };
        let draw = |canvas: &mut Canvas| {
            for child in &item.children {
                self.layer(canvas, *child);
            }
        };
        if !clips {
            return draw(canvas);
        }
        let Some(region) = canvas.region(item.bounds) else {
            return;
        };
        if let Some((path, _)) = style::outline(item, Shape::frame(item)) {
            clipped(canvas, item, region, (&path, FillRule::Winding, true), draw);
        }
    }
}

/// Draws with everything outside a path, or inside it, left as it was. What is drawn still sees the
/// pixels under it, so blending and backdrop effects reach through the clip.
fn clipped(
    canvas: &mut Canvas,
    item: &Item,
    region: IntRect,
    (path, rule, inside): (&Path, FillRule, bool),
    draw: impl FnOnce(&mut Canvas),
) {
    let Some(mut layer) = canvas.copy(region) else {
        return;
    };
    let Some(mut mask) = Mask::new(region.width(), region.height()) else {
        return;
    };
    mask.fill_path(path, rule, true, layer.map.pre_concat(item.world));
    if !inside {
        mask.invert();
    }
    draw(&mut layer);
    canvas.swap(&layer.pixmap, region, &mask, 1.);
}
