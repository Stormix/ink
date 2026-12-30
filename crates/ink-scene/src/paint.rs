//! Draws a scene to pixels. The order of paints and effects is described in
//! `ink_model::Appearance`.

mod artwork;
mod bevel;
mod effect;
mod fill;
mod finish;
mod glass;
mod glow;
mod gradient;
mod masks;
mod mesh;
mod pattern;
mod program;
mod reach;
mod soft_edge;
mod softness;
mod space;
mod stroke;
mod texture;
mod tilt;

pub(crate) use artwork::prints;
pub(crate) use crate::shader::TILE_WORK;
pub(crate) use effect::{blur, shadow_shape, silhouette, tint};
pub(crate) use fill::tile;
pub(crate) use glass::{backdrop_margin, is_frosted};
pub(crate) use masks::{mask_picture, mask_shows, within};
pub(crate) use pattern::{Grid, Print};
pub(crate) use program::Programs;
pub use program::can_preview as can_preview_shader;
pub(crate) use softness::{has_motion, is_directional};
use space::Medium;
pub(crate) use stroke::stroke_outline;

use crate::{Item, Scene, geometry, patterns::Patterns, style, style::Shape, model::Need};
use ink_model::{Blend, ColorSpace, Document, EffectKind, Node, Paint, Rect, Source};
use std::sync::{Mutex, PoisonError, atomic::AtomicUsize};
use tiny_skia::{BlendMode, FillRule, IntRect, Mask, Path, Pixmap, PixmapPaint, Transform};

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
    let (width, height) = png_size(area, scale)?;
    let pixmap = render(scene, &roots, area, scale, width, height)?;
    pixmap
        .encode_png()
        .map_err(|error| format!("Could not encode PNG: {error}"))
}

/// Pixel dimensions of a PNG, including fractional edge pixels.
pub fn png_size(area: Rect, scale: f32) -> Result<(u32, u32), String> {
    pixels(area, scale, |side| (side - 1e-3).ceil().max(1.))
}

/// Fits one layer and its visible overflow into a transparent preview, without its ancestors.
pub fn thumbnail(
    scene: &Scene,
    id: &str,
    room: [f32; 2],
    display: f32,
) -> Result<crate::deck::Picture, String> {
    let &root = scene
        .index
        .get(id)
        .ok_or_else(|| format!("No layer {id}"))?;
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

pub(crate) fn pixels(area: Rect, scale: f32, round: fn(f64) -> f64) -> Result<(u32, u32), String> {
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
    render_at(
        scene,
        roots,
        area,
        world_to_pixels(area, scale),
        width,
        height,
        program::CAPTURE_WORK,
    )
}

/// `render` on a canvas in a color space.
pub(crate) fn render_picture(
    scene: &Scene,
    roots: &[usize],
    area: Rect,
    scale: f32,
    size: [u32; 2],
    space: Option<ColorSpace>,
) -> Result<Pixmap, String> {
    let map = world_to_pixels(area, scale);
    render_in(scene, roots, area, map, size, program::CAPTURE_WORK, space)
}

/// `render`, with the map from the world to pixels given instead of worked out from the area.
pub(crate) fn render_at(
    scene: &Scene,
    roots: &[usize],
    area: Rect,
    map: Transform,
    width: u32,
    height: u32,
    work: usize,
) -> Result<Pixmap, String> {
    render_in(scene, roots, area, map, [width, height], work, None)
}

/// `render_at` on a canvas in a color space, which the pixels are for.
pub(crate) fn render_in(
    scene: &Scene,
    roots: &[usize],
    area: Rect,
    map: Transform,
    [width, height]: [u32; 2],
    work: usize,
    space: Option<ColorSpace>,
) -> Result<Pixmap, String> {
    let medium = Medium::Color(space);
    finished(scene, roots, area, map, [width, height], work, medium)
}

/// The gain map that belongs to `render_in`.
pub(crate) fn render_gain(
    scene: &Scene,
    roots: &[usize],
    area: Rect,
    map: Transform,
    size: [u32; 2],
    work: usize,
) -> Result<Pixmap, String> {
    finished(scene, roots, area, map, size, work, Medium::Gain)
}

/// `render_gain` for a whole picture.
pub(crate) fn picture_gain(
    scene: &Scene,
    roots: &[usize],
    area: Rect,
    scale: f32,
    size: [u32; 2],
) -> Result<Pixmap, String> {
    let map = world_to_pixels(area, scale);
    render_gain(scene, roots, area, map, size, program::CAPTURE_WORK)
}

/// How far outside an area background effects in it reach, in the world.
pub(crate) fn reach_behind(scene: &Scene, area: Rect, scale: f32) -> f32 {
    reach::padding(&reach::ahead(scene, area, scale)) as f32 / scale
}

fn finished(
    scene: &Scene,
    roots: &[usize],
    area: Rect,
    map: Transform,
    [width, height]: [u32; 2],
    work: usize,
    medium: Medium,
) -> Result<Pixmap, String> {
    let (canvas, pad, _) = compose(scene, roots, None, area, map, width, height, work, medium)?;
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
    let (.., found) = compose(
        scene,
        roots,
        Some(index),
        area,
        map,
        width,
        height,
        program::CAPTURE_WORK,
        Medium::Color(None),
    )?;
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

/// Draws layers on a canvas with `pad` extra pixels on every side, which blurs and shaders of what
/// is behind a layer need to look the same whatever part of the document is drawn.
fn compose(
    scene: &Scene,
    roots: &[usize],
    halt: Option<usize>,
    area: Rect,
    map: Transform,
    width: u32,
    height: u32,
    work: usize,
    medium: Medium,
) -> Result<(Canvas, u32, Option<Found>), String> {
    let ahead = reach::ahead(scene, area, map.sx);
    let pad = reach::padding(&ahead);
    let edge = pad as f32;
    let map = map.post_translate(edge, edge);
    let mut canvas = Canvas::new(map, width + pad * 2, height + pad * 2).ok_or_else(no_memory)?;
    canvas.shown = Some(reach::Shown {
        area: canvas.view,
        spare: edge,
        spent: vec![],
    });
    let budget = Budget::new(work, scene.hurried);
    let painter = Painter {
        single_shader: work == program::CAPTURE_WORK
            && roots.len() == 1
            && scene.items[roots[0]].children.is_empty()
            && scene.shaders.on(&scene.items[roots[0]]).count() == 1,
        halt,
        medium,
        ahead,
        ..Painter::new(scene, &budget)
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
    // The canvas can leave a hole. A file or a picture for an agent would pass it off as finished.
    let trouble = budget.trouble.into_inner();
    match trouble.unwrap_or_else(PoisonError::into_inner) {
        Some(trouble) if budget.need == Need::Export => Err(trouble),
        _ => Ok((canvas, pad, found)),
    }
}

/// Grows a layer's own box or curves, in its own space, by what its stroke adds.
pub(crate) fn stroke_reach(item: &Item, own: Rect) -> Rect {
    let Some(strokes) = item.node.stroke_style() else {
        return own;
    };
    if !strokes.art.is_empty() {
        let reach = stroke::art_reach(item, &strokes);
        return reach.map_or(own, |reach| geometry::union(own, reach));
    }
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
pub(crate) fn effect_reach(item: &Item, reach: Rect) -> Rect {
    let (node, world) = (&item.node, item.world);
    if node.shadow.is_none()
        && node.appearance.effects.is_empty()
        && node.appearance.outer_glow.is_none()
        && !has_motion(node)
    {
        return reach;
    }
    let effects = item.effects();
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
    if let Some(lit) = glow::reach(node, reach) {
        out = geometry::union(out, lit);
    }
    softness::spread(
        node,
        world,
        geometry::grow(out, effect::layer_sigma(&effects) * 3.),
    )
}

/// Groups have no outline of their own. Their shader fills use the group's local box.
pub(crate) fn group_shaders(node: &Node) -> impl Iterator<Item = &Paint> {
    node.appearance.fills.iter().filter(|paint| {
        paint.visible && paint.opacity > 0. && matches!(paint.source, Source::Shader { .. })
    })
}

/// A shader effect goes over the layer's complete content, including its children.
pub(crate) fn shader_effects(effects: &[EffectKind]) -> impl Iterator<Item = Paint> {
    effects.iter().filter_map(|effect| match effect {
        EffectKind::Shader(shader) if shader.opacity > 0. => Some(Paint {
            visible: true,
            opacity: shader.opacity,
            blend: shader.blend,
            source: Source::Shader {
                shader: shader.clone(),
            },
            pattern: None,
        }),
        _ => None,
    })
}

/// Pixels covering part of the world.
struct Canvas {
    pixmap: Pixmap,
    backdrop: Option<Pixmap>,
    /// World to pixels. Only scales and moves.
    map: Transform,
    view: Rect,
    /// `None` when all of it has to come out right.
    shown: Option<reach::Shown>,
    /// Pixels it has past the edge of the first canvas for shaders to read.
    grown: f32,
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
        Self {
            pixmap,
            backdrop: None,
            map,
            view,
            shown: None,
            grown: 0.,
        }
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
        let mut sub = Self::new(self.map_in(region), region.width(), region.height())?;
        sub.grown = self.grown;
        Some(sub)
    }

    /// Copy of some of this canvas.
    fn copy(&self, region: IntRect) -> Option<Self> {
        let pixmap = self.pixmap.clone_rect(region)?;
        let mut copy = Self::over(self.map_in(region), pixmap);
        copy.backdrop = self
            .backdrop
            .as_ref()
            .and_then(|image| image.clone_rect(region));
        copy.shown.clone_from(&self.shown);
        copy.grown = self.grown;
        Some(copy)
    }

    fn stamp(&mut self, layer: &Pixmap, region: IntRect, opacity: f32, blend: Blend) {
        let Some(blend_mode) = mode(blend) else {
            return self.linear_blend(layer, region, opacity, blend);
        };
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

    fn linear_blend(&mut self, layer: &Pixmap, region: IntRect, opacity: f32, blend: Blend) {
        // A blurred layer can extend past all four canvas edges.
        let bounds = IntRect::from_xywh(0, 0, self.pixmap.width(), self.pixmap.height());
        let Some(overlap) = bounds.and_then(|bounds| region.intersect(&bounds)) else {
            return;
        };
        let stride = self.pixmap.width() as usize * 4;
        let source_stride = layer.width() as usize * 4;
        let width = overlap.width() as usize * 4;
        let left = overlap.x() as usize * 4;
        let offset = (overlap.x() - region.x()) as usize * 4;
        for y in overlap.top()..overlap.bottom() {
            let dst = y as usize * stride + left;
            let src = (y - region.y()) as usize * source_stride + offset;
            let below = &mut self.pixmap.data_mut()[dst..dst + width];
            let above = &layer.data()[src..src + width];
            for (dst, src) in below.chunks_exact_mut(4).zip(above.chunks_exact(4)) {
                if src[3] == 0 {
                    continue;
                }
                // In premultiplied RGBA only the overlapping coverage is burned or dodged.
                let a = f32::from(dst[3]) / 255.;
                let b = f32::from(src[3]) * opacity / 255.;
                let both = a * b * 255.;
                let alpha = ((a + b) * 255. - both).round() as u8;
                for i in 0..3 {
                    let d = f32::from(dst[i]);
                    let s = f32::from(src[i]) * opacity;
                    let outside = d * (1. - b) + s * (1. - a);
                    let result = if blend == Blend::LinearBurn {
                        (d + s - both).max(outside)
                    } else {
                        (d + s).min(outside + both)
                    };
                    dst[i] = (result.round() as u8).min(alpha);
                }
                dst[3] = alpha;
            }
        }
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

fn mode(blend: Blend) -> Option<BlendMode> {
    Some(match blend {
        Blend::LinearBurn | Blend::LinearDodge => return None,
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
    })
}

/// Backdrop pixels of the layer drawing stopped at. The offsets are from the world's origin.
struct Found {
    pixmap: Pixmap,
    x: f32,
    y: f32,
}

/// What everything that is drawn for one picture shares.
struct Budget {
    /// Work left for shaders.
    left: AtomicUsize,
    need: Need,
    /// Why a 3D model is missing.
    trouble: Mutex<Option<String>>,
}

impl Budget {
    fn new(work: usize, is_hurried: bool) -> Self {
        Self {
            left: AtomicUsize::new(work),
            need: match is_hurried {
                _ if work == program::CAPTURE_WORK => Need::Export,
                true => Need::Draft,
                false => Need::Final,
            },
            trouble: Mutex::default(),
        }
    }
}

struct Painter<'a> {
    scene: &'a Scene,
    budget: &'a Budget,
    single_shader: bool,
    /// Stop at this layer and keep its backdrop instead of drawing it.
    halt: Option<usize>,
    medium: Medium,
    /// Layers that show what is behind them, and the pixels around the view they need.
    ahead: Vec<(usize, f32)>,
    found: Mutex<Option<Found>>,
    patterns: &'a Patterns,
    /// How many patterns this is inside of.
    nested: usize,
}

impl<'a> Painter<'a> {
    fn new(scene: &'a Scene, budget: &'a Budget) -> Self {
        Self {
            scene,
            budget,
            single_shader: false,
            halt: None,
            medium: Medium::Color(None),
            ahead: vec![],
            found: Mutex::new(None),
            patterns: &scene.patterns,
            nested: 0,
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
        let item = &*self.written(index);
        let node = &item.node;
        if !node.visible || node.opacity <= 0. || self.is_done() {
            return;
        }
        if item.is_tilted() {
            self.tilted(canvas, index, item);
        } else {
            self.upright(canvas, index, item);
        }
    }

    /// Draws a layer in the plane of the canvas.
    fn upright(&self, canvas: &mut Canvas, index: usize, item: &Item) {
        let node = &item.node;
        let Some(region) = canvas.region(item.reach) else {
            return;
        };
        let mut effects = item.effects();
        let available = |shader: &ink_model::Shader| {
            self.scene.shaders.get(item, shader).is_some()
                || shader
                    .fallback
                    .as_ref()
                    .is_some_and(|id| self.scene.images.contains_key(id))
        };
        effects.retain(|effect| match effect {
            EffectKind::Shader(shader) => shader.opacity > 0. && available(shader),
            _ => true,
        });
        let finish = node.appearance.finish();
        let soft = soft_edge::of(item);
        let mut frosted = false;
        if let Some((pixmap, region, mut mask)) = glass::behind(canvas, item, &effects) {
            finish::trim(&finish, item, canvas.map_in(region), &mut mask);
            if let Some(edge) = soft {
                soft_edge::fade_mask(&mut mask, item, edge, canvas.map, region);
            }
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
        let margin = sigma * 3. + softness::margin(item, canvas.map.sx);
        let blend = node.appearance.blend;
        // A single paint can carry the opacity itself. Anything that overlaps needs flattening.
        let single = || {
            let strokes = node
                .stroke_style()
                .into_iter()
                .flat_map(|stroke| stroke.paints);
            let paints = node.fills(1., 1.).into_iter().chain(strokes).filter(
                |paint| !matches!(&paint.source, Source::Shader { shader } if !available(shader)),
            );
            item.children.is_empty()
                && effects.is_empty()
                && !item.has_edges()
                && paints.count() <= 1
        };
        let isolate = self.scene.shaders.samples_canvas(item);
        let plain = !isolate
            && finish.is_empty()
            && soft.is_none()
            && margin <= 0.
            && blend == Blend::Normal;
        if plain && (node.opacity >= 1. || single()) {
            self.body(canvas, item, &effects, frosted, node.opacity);
            return;
        }
        // What is just out of view still blurs into it, or is read by a shader.
        let Some(mut shown) = self.shown(canvas, index) else {
            return;
        };
        let mut wide = margin;
        let region = if isolate {
            let scale = canvas.map.sx;
            let near = geometry::grow(shown.area, margin / scale);
            let read = self.scene.shaders.reach(self.scene, item, near, scale);
            let extra = read.around.min(reach::room(canvas));
            let missing = read.around - extra;
            shown.spent = read.spent.iter().map(|s| (s - missing).max(0.)).collect();
            wide += extra;
            // One more pixel, because the area can end between two.
            let around = geometry::grow(shown.area, (wide.ceil() + 1.) / scale);
            geometry::intersect(item.reach, around)
                .and_then(|world| canvas.region_within(world, wide.ceil() as i32))
        } else if !finish.is_empty()
            && item.reach.width.max(item.reach.height) * canvas.map.sx <= 128.
        {
            wide = wide.max(128.);
            canvas.region_within(item.reach, wide.ceil() as i32)
        } else if margin > 0. {
            canvas.region_within(item.reach, margin.ceil() as i32)
        } else {
            Some(region)
        };
        shown.area = geometry::grow(shown.area, (wide.ceil() + 1.) / canvas.map.sx);
        let Some((region, mut layer)) =
            region.and_then(|region| Some((region, canvas.sub(region)?)))
        else {
            return;
        };
        layer.shown = Some(shown);
        layer.grown += wide - margin;
        if self.scene.shaders.samples_backdrop(item) {
            let mut behind = Pixmap::new(region.width(), region.height());
            if let Some(behind) = &mut behind {
                behind.draw_pixmap(
                    -region.x(),
                    -region.y(),
                    canvas.pixmap.as_ref(),
                    &PixmapPaint::default(),
                    Transform::identity(),
                    None,
                );
            }
            layer.backdrop = behind;
        }
        self.body(&mut layer, item, &effects, frosted, 1.);
        softness::finish(&mut layer.pixmap, item, &effects, layer.map);
        if let Some(edge) = soft {
            soft_edge::fade(&mut layer.pixmap, item, edge, canvas.map, region);
        }
        finish::apply(&finish, item, layer.map, &mut layer.pixmap);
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
        self.outer_glow(canvas, item);
        texture::textured(canvas, item, opacity, |canvas, opacity| {
            self.content(canvas, item, effects, opacity, true);
            for paint in shader_effects(effects) {
                self.shader_image(canvas, item, &paint, opacity, true);
            }
        });
    }

    fn shader_image(
        &self,
        canvas: &mut Canvas,
        item: &Item,
        paint: &Paint,
        opacity: f32,
        effect: bool,
    ) {
        let shape = Shape::of(item).unwrap_or_else(|| Shape::frame(item));
        if let Some((path, rule)) = style::outline(item, shape) {
            self.paint(
                canvas,
                item,
                paint,
                if effect {
                    fill::Target::Effect(&path, rule)
                } else {
                    fill::Target::Fill(&path, rule)
                },
                opacity,
            );
        }
    }

    /// Without `lit`, the layer's own inner glow and bevel stay off, as for the shape of a shadow.
    fn content(
        &self,
        canvas: &mut Canvas,
        item: &Item,
        effects: &[EffectKind],
        opacity: f32,
        lit: bool,
    ) {
        let node = &item.node;
        let shape = Shape::of(item);
        if let Some(shape) = shape {
            if let Some((path, rule)) = style::filled(item, shape) {
                let target = fill::Target::Fill(&path, rule);
                for paint in node.fills(item.local.width, item.local.height) {
                    self.paint(canvas, item, &paint, target, opacity);
                }
            }
            for (path, paint) in style::tints(item) {
                let target = fill::Target::Fill(path, FillRule::Winding);
                self.paint(canvas, item, &paint, target, opacity);
            }
            self.inner_shadows(canvas, item, effects);
            if lit {
                self.inner_glow(canvas, item);
                self.bevel(canvas, item);
            }
        } else {
            for paint in group_shaders(node) {
                self.shader_image(canvas, item, paint, opacity, false);
            }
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
            if lit {
                self.inner_glow(canvas, item);
            }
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
            for run in crate::masks::runs(&self.scene.items, &item.children) {
                self.run(canvas, &run);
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
