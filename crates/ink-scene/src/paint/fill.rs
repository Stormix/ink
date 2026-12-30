//! Paint sources as tiny-skia shaders.

use super::{Canvas, Painter, clipped, gradient, mesh, mode};
use crate::{Item, geometry, model, style};
use ink_model::{GradientShape, ImageFit, Paint as Layer, Point, Rect, Source, Stop};
use tiny_skia::{
    Color, FillRule, FilterQuality, GradientStop, LinearGradient, Paint, Path, Pattern, Pixmap,
    RadialGradient, Shader, SpreadMode, Stroke, SweepGradient, Transform,
};
use std::sync::PoisonError;

/// What a paint is applied to, in the layer's own space.
#[derive(Clone, Copy)]
pub enum Target<'a> {
    Fill(&'a Path, FillRule),
    Effect(&'a Path, FillRule),
    Stroke(&'a Path, &'a Stroke),
}

impl Target<'_> {
    pub(super) fn draw(self, pixmap: &mut Pixmap, paint: &Paint, place: Transform) {
        match self {
            Self::Fill(path, rule) | Self::Effect(path, rule) => {
                pixmap.fill_path(path, paint, rule, place, None)
            }
            Self::Stroke(path, stroke) => pixmap.stroke_path(path, paint, stroke, place, None),
        }
    }
}

impl Painter<'_> {
    pub(super) fn paint(
        &self,
        canvas: &mut Canvas,
        item: &Item,
        layer: &Layer,
        target: Target,
        opacity: f32,
    ) {
        let opacity = opacity * layer.opacity;
        let pattern = self.pattern(item, layer);
        let draw = |canvas: &mut Canvas, blend_mode| match pattern {
            Some((pattern, tile)) => self.draw_pattern(
                canvas,
                item,
                (pattern, &**tile),
                target,
                opacity,
                blend_mode,
            ),
            None => self.draw_source(canvas, item, &layer.source, target, opacity, blend_mode),
        };
        if pattern.is_none()
            && let Source::Shader { shader } = &layer.source
            && self
                .draw_fragment(canvas, item, layer, shader, target, opacity)
                .is_some()
        {
            return;
        }
        if let Some(blend_mode) = mode(layer.blend) {
            return draw(canvas, blend_mode);
        }
        let Some(region) = canvas.region(item.reach) else {
            return;
        };
        let Some(mut surface) = canvas.sub(region) else {
            return;
        };
        draw(&mut surface, tiny_skia::BlendMode::SourceOver);
        canvas.linear_blend(&surface.pixmap, region, 1., layer.blend);
    }

    pub(super) fn draw_source(
        &self,
        canvas: &mut Canvas,
        item: &Item,
        source: &Source,
        target: Target,
        opacity: f32,
        blend_mode: tiny_skia::BlendMode,
    ) {
        let (width, height) = (item.local.width, item.local.height);
        let place = canvas.map.pre_concat(item.world);
        let paint = |shader| Paint {
            shader,
            blend_mode,
            ..Paint::default()
        };
        match source {
            source @ (Source::Image { .. } | Source::Shader { .. } | Source::Model { .. }) => {
                let (sx, sy) = place.get_scale();
                let need = self.budget.need;
                let prints = self.prints(item, source);
                let size = [width, height];
                let seen = match model::picture(self.scene, source, size, sx.max(sy), need, &prints) {
                    Some(Err(error)) => {
                        let trouble = self.budget.trouble.lock();
                        *trouble.unwrap_or_else(PoisonError::into_inner) = Some(error);
                        return;
                    }
                    seen => seen.and_then(Result::ok),
                };
                let placed = match &seen {
                    Some(image) => Some((&**image, ImageFit::Stretch, None)),
                    None => crate::image::placement(&self.scene.images, source)
                        .map(|(_, image, fit, crop)| (image, fit, crop)),
                };
                let Some((image, fit, crop)) = placed else {
                    return;
                };
                let (put, shown) = image.place(fit, crop, width, height);
                let (sx, sy) = place.pre_concat(put).get_scale();
                let flat = self.level(item).map(|level| image.flat(sx.max(sy), level));
                let (pixels, x, y) = match &flat {
                    Some((pixels, x, y)) => (&**pixels, *x, *y),
                    None => {
                        image.level_in(sx.max(sy), item.node.appearance.color_space, self.space())
                    }
                };
                let shader = Pattern::new(
                    pixels.as_ref(),
                    SpreadMode::Pad,
                    FilterQuality::Bilinear,
                    opacity,
                    put.pre_scale(x, y),
                );
                let paint = paint(shader);
                let draw = |canvas: &mut Canvas| {
                    let place = canvas.map.pre_concat(item.world);
                    target.draw(&mut canvas.pixmap, &paint, place);
                };
                let draw_picture = |canvas: &mut Canvas| {
                    // A tilted picture leaves empty corners inside its bounding box.
                    if (put.kx == 0. && put.ky == 0.) || (put.sx == 0. && put.sy == 0.) {
                        return draw(canvas);
                    }
                    let Some(region) = canvas.region(item.reach) else {
                        return;
                    };
                    let edge = geometry::rounded(image.bounds(), 0.).and_then(|p| p.transform(put));
                    if let Some(edge) = edge {
                        clipped(canvas, item, region, (&edge, FillRule::Winding, true), draw);
                    }
                };
                if geometry::covers(shown, item.frame()) {
                    return draw_picture(canvas);
                }
                // The pattern repeats its edge pixels, so the rest of the box has to stay unpainted.
                let region = canvas.region(geometry::cover(item.world, shown));
                let (Some(region), Some(edge)) = (region, geometry::rounded(shown, 0.)) else {
                    return;
                };
                let clip = (&edge, FillRule::Winding, true);
                clipped(canvas, item, region, clip, draw_picture);
            }
            Source::Mesh { mesh } => {
                let (Some(region), Some(inverse)) = (canvas.region(item.reach), place.invert())
                else {
                    return;
                };
                let local = place.pre_scale(width, height);
                let Some(colors) = mesh::raster(mesh, local, region) else {
                    return;
                };
                let at = Transform::from_translate(region.x() as f32, region.y() as f32);
                let shader = Pattern::new(
                    colors.as_ref(),
                    SpreadMode::Pad,
                    FilterQuality::Nearest,
                    opacity,
                    inverse.pre_concat(at),
                );
                target.draw(&mut canvas.pixmap, &paint(shader), place);
            }
            source if source.gradient_style().is_some() => {
                let (Some(region), Some(inverse)) = (canvas.region(item.reach), place.invert())
                else {
                    return;
                };
                let placing = gradient::Placing {
                    size: [width, height],
                    place,
                    region,
                    origin: [canvas.map.tx, canvas.map.ty].map(|at| at.round() as i32),
                    opacity,
                    space: self.space(),
                };
                let Some(colors) = gradient::raster(source, &placing) else {
                    return;
                };
                let at = Transform::from_translate(region.x() as f32, region.y() as f32);
                let shader = Pattern::new(
                    colors.as_ref(),
                    SpreadMode::Pad,
                    FilterQuality::Nearest,
                    1.,
                    inverse.pre_concat(at),
                );
                target.draw(&mut canvas.pixmap, &paint(shader), place);
            }
            source => {
                let Some(mut shader) = shader(source, width, height) else {
                    return;
                };
                shader.apply_opacity(opacity);
                target.draw(&mut canvas.pixmap, &paint(shader), place);
            }
        }
    }
}

/// One mesh, gradient or color over the layer's box, uncut and without opacity or blending.
pub(crate) fn tile(item: &Item, source: &Source, scale: f32) -> Option<Pixmap> {
    let (width, height) = (item.local.width, item.local.height);
    let area = Rect {
        width,
        height,
        ..Rect::default()
    };
    let (across, down) = super::pixels(area, scale, |side| side.ceil().max(1.)).ok()?;
    let mut pixmap = Pixmap::new(across, down)?;
    let map = Transform::from_scale(scale, scale);
    if let Source::Mesh { mesh } = source {
        let all = tiny_skia::IntRect::from_xywh(0, 0, across, down)?;
        return mesh::raster(mesh, map.pre_scale(width, height), all);
    }
    if source.gradient_style().is_some() {
        let placing = gradient::Placing {
            size: [width, height],
            place: map,
            region: tiny_skia::IntRect::from_xywh(0, 0, across, down)?,
            origin: [0, 0],
            opacity: 1.,
            space: None,
        };
        return gradient::raster(source, &placing);
    }
    let paint = Paint {
        shader: shader(source, width, height)?,
        ..Paint::default()
    };
    // Whole pixels, so a fractional box keeps solid edges to clip.
    let all = tiny_skia::Rect::from_xywh(0., 0., across as f32 / scale, down as f32 / scale)?;
    pixmap.fill_rect(all, &paint, map, None);
    Some(pixmap)
}

/// Colors and gradients in the layer's own space.
fn shader(source: &Source, width: f32, height: f32) -> Option<Shader<'static>> {
    match source {
        Source::Solid { color } => Some(Shader::SolidColor(style::color(color))),
        Source::Gradient {
            shape,
            from,
            to,
            side,
            stops,
            ..
        } => {
            let map = handles(*from, *to, *side, width, height);
            let origin = tiny_skia::Point::zero();
            let colors = ramp(stops);
            match shape {
                GradientShape::Linear => {
                    LinearGradient::new(origin, (1., 0.).into(), colors, SpreadMode::Pad, map)
                }
                GradientShape::Radial => {
                    RadialGradient::new(origin, 0., origin, 1., colors, SpreadMode::Pad, map)
                }
                GradientShape::Angular => {
                    SweepGradient::new(origin, 0., 360., colors, SpreadMode::Pad, map)
                }
            }
            .or_else(|| last(stops))
        }
        Source::Mesh { .. }
        | Source::Image { .. }
        | Source::Shader { .. }
        | Source::Model { .. } => None,
    }
}

/// Maps a gradient of unit length into a box of the given size.
pub(super) fn handles(from: Point, to: Point, side: Point, width: f32, height: f32) -> Transform {
    Transform::from_row(
        (to.x - from.x) * width,
        (to.y - from.y) * height,
        (side.x - from.x) * width,
        (side.y - from.y) * height,
        from.x * width,
        from.y * height,
    )
}

fn ramp(stops: &[Stop]) -> Vec<GradientStop> {
    stops
        .iter()
        .map(|stop| GradientStop::new(stop.offset, style::color(&stop.color)))
        .collect()
}

/// A gradient squeezed to nothing shows its final color, as SVG does.
fn last(stops: &[Stop]) -> Option<Shader<'static>> {
    stops
        .last()
        .map(|stop| style::color(&stop.color))
        .map(|color: Color| Shader::SolidColor(color))
}
