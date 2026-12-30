//! Bounded previews for fragment programs in the same coordinates as the tile compositor.

use super::{Canvas, Painter, fill::Target, glass};
use crate::{
    Item, geometry,
    shader::{self, Frame, Program, TILE_WORK},
    style,
    style::Shape,
};
use ink_model::{EffectKind, Point, Shader, ShaderDetail, Source};
use std::{
    collections::HashMap,
    sync::{Arc, atomic::Ordering},
    time::Instant,
};
use tiny_skia::{
    FilterQuality, IntRect, Paint, Pattern, Pixmap, PremultipliedColorU8, SpreadMode, Transform,
};

pub(super) const CAPTURE_WORK: usize = 640_000_000;
const MAX_PROGRAMS: usize = 1024;
const MAX_PROGRAM_BYTES: usize = 64 * 1024 * 1024;

#[derive(Clone, Default, Debug)]
pub(crate) struct Programs {
    layers: HashMap<String, Vec<(Shader, Arc<Program>)>>,
    pub(crate) animated: bool,
    /// Some layers went without a program because there were too many different ones.
    pub(crate) skipped: bool,
}

fn visible(item: &Item) -> impl Iterator<Item = &Shader> {
    let style = &item.node.appearance;
    let fills = style
        .fills
        .iter()
        .chain(&style.stroke.paints)
        .filter_map(|paint| match &paint.source {
            Source::Shader { shader } if paint.visible && paint.opacity > 0. => Some(shader),
            _ => None,
        });
    fills.chain(
        style
            .effects
            .iter()
            .filter_map(|effect| match &effect.kind {
                EffectKind::Shader(shader) if effect.visible && shader.opacity > 0. => Some(shader),
                _ => None,
            }),
    )
}

fn key(shader: &Shader) -> (Option<&str>, Option<&serde_json::Value>, &[String], u8) {
    let pen = shader.pen_ref();
    (
        pen.get("code")
            .and_then(|v| v.as_str())
            .or(shader.linked_code.as_deref()),
        pen.get("uniforms"),
        &shader.image_uniforms,
        shader
            .images
            .iter()
            .fold(1u8, |mask, id| (mask << 1) | u8::from(id.is_some())),
    )
}

impl Programs {
    pub(crate) fn prepare<'a>(items: impl IntoIterator<Item = &'a Item>) -> Self {
        Self::default().additional(items)
    }

    fn additional<'a>(&self, items: impl IntoIterator<Item = &'a Item>) -> Self {
        let mut out = Self::default();
        let candidates = items
            .into_iter()
            .filter(|item| item.visible && item.node.opacity > 0.)
            .flat_map(|item| visible(item).map(move |shader| (item, shader)));
        // A component may occur thousands of times. Only distinct programs and
        // their uniform values need compilation. Textures bind at draw time.
        let mut compiled = HashMap::new();
        let mut candidates = candidates.peekable();
        if candidates.peek().is_none() {
            return out;
        }
        let mut bytes = 0;
        for (shader, program) in self.layers.values().flatten() {
            compiled.entry(key(shader)).or_insert_with(|| {
                bytes += program.storage();
                Some(program.clone())
            });
        }
        for (item, shader) in candidates {
            let key = key(shader);
            if compiled.len() >= MAX_PROGRAMS && !compiled.contains_key(&key) {
                out.skipped = true;
                continue;
            }
            let program = compiled.entry(key).or_insert_with(|| {
                if out.skipped {
                    return None;
                }
                let program = shader::compile(shader)?;
                bytes += program.storage();
                if bytes > MAX_PROGRAM_BYTES {
                    out.skipped = true;
                    return None;
                }
                Some(Arc::new(program))
            });
            if let Some(program) = program {
                #[cfg(windows)]
                if shader.linked_code.is_some() {
                    program.prepare_noise();
                }
                out.animated |= program.animated();
                out.layers
                    .entry(item.node.id.clone())
                    .or_default()
                    .push((shader.clone(), program.clone()));
            }
        }
        out
    }

    pub(crate) fn subset(&self, items: &[Item]) -> Self {
        let mut out = Self {
            skipped: self.skipped,
            ..Self::default()
        };
        for item in items {
            if let Some(programs) = self.layers.get(&item.node.id) {
                out.animated |= programs.iter().any(|(_, p)| p.animated());
                out.layers.insert(item.node.id.clone(), programs.clone());
            }
        }
        out
    }

    /// Prepares some layers again and leaves the rest as they are.
    pub(crate) fn refresh(&mut self, changed: &[&Item]) {
        if changed.is_empty() {
            return;
        }
        for item in changed {
            self.layers.remove(&item.node.id);
        }
        let new = self.additional(changed.iter().copied());
        self.layers.extend(new.layers);
        self.skipped |= new.skipped;
        let mut programs = self.layers.values().flatten();
        self.animated = programs.any(|(_, program)| program.animated());
    }

    /// Compiles the shaders whose settings an animation changed. `moved` has the places of layers
    /// that play in `items`, and `rest` the same layers without motion.
    pub(crate) fn follow(&self, items: &[Item], rest: &[Item], moved: &[usize]) -> Option<Self> {
        let stale = |index: &&usize| {
            let (item, before) = (&items[**index], &rest[**index]);
            let known = |shader: &Shader| {
                // One that didn't compile at rest has no program either.
                self.get(item, shader).is_some()
                    || before.node.opacity > 0.
                        && visible(before).any(|old| std::ptr::eq(old.pen_ref(), shader.pen_ref()))
            };
            item.visible && !visible(item).all(known)
        };
        let stale: Vec<_> = moved.iter().filter(stale).map(|i| &items[*i]).collect();
        if stale.is_empty() {
            return None;
        }
        let mut next = self.clone();
        next.refresh(&stale);
        Some(next)
    }

    pub(super) fn on(&self, item: &Item) -> impl Iterator<Item = &(Shader, Arc<Program>)> {
        self.layers.get(&item.node.id).into_iter().flatten()
    }

    pub(crate) fn get(&self, item: &Item, shader: &Shader) -> Option<&Program> {
        // Paint lists clone the Shader, but share the immutable source object.
        self.on(item)
            .find(|(source, _)| std::ptr::eq(source.pen_ref(), shader.pen_ref()))
            .map(|(_, p)| p.as_ref())
    }

    /// Where a shader comes among the ones on its layer.
    pub(super) fn position(&self, item: &Item, shader: &Shader) -> Option<usize> {
        self.on(item)
            .position(|(source, _)| std::ptr::eq(source.pen_ref(), shader.pen_ref()))
    }

    pub(crate) fn moves(&self, item: &Item) -> bool {
        self.on(item).any(|(_, p)| p.animated())
    }

    pub(crate) fn samples_canvas(&self, item: &Item) -> bool {
        self.on(item)
            .any(|(_, p)| p.uses_sampler(0) || p.uses_sampler(1))
    }

    pub(crate) fn flatten(&self, item: &Item) -> bool {
        self.layers.contains_key(&item.node.id) || visible(item).any(|shader| shader.mask.is_some())
    }
}

pub fn can_preview(shader: &Shader) -> bool {
    shader::compile(shader).is_some()
}

fn sample(image: &Pixmap, x: f32, y: f32) -> [f32; 4] {
    let [r, g, b, a] = glass::sample(image, x - 0.5, y - 0.5);
    if a > 0. {
        [r / a, g / a, b / a, a / 255.]
    } else {
        [0.; 4]
    }
}

/// Distance and inward normal in shader coordinates, independent of tile size and zoom.
fn box_field([w, h]: [f32; 2], radius: f32, x: f32, y: f32) -> [f32; 4] {
    let (x, y) = (x - w * 0.5, y - h * 0.5);
    let dx = x.abs() - w * 0.5 + radius;
    let dy = y.abs() - h * 0.5 + radius;
    let (ax, ay) = (dx.max(0.), dy.max(0.));
    let outer = (ax * ax + ay * ay).sqrt();
    let depth = radius - outer - dx.max(dy).min(0.);
    let (nx, ny) = if outer > 0. {
        (ax / outer, ay / outer)
    } else if dx > dy {
        (1., 0.)
    } else if dy > dx {
        (0., 1.)
    } else {
        let diagonal = std::f32::consts::FRAC_1_SQRT_2;
        (diagonal, diagonal)
    };
    [
        depth,
        if x == 0. { 0. } else { -nx.copysign(x) },
        if y == 0. { 0. } else { -ny.copysign(y) },
        1.,
    ]
}

impl Painter<'_> {
    pub(super) fn fragment(
        &self,
        canvas: &Canvas,
        item: &Item,
        shader: &Shader,
        region: IntRect,
    ) -> Option<(Pixmap, Transform)> {
        let program = self.scene.shaders.get(item, shader)?;
        let [w, h] = [item.local.width, item.local.height];
        if w <= 0. || h <= 0. {
            return None;
        }
        let place = canvas.map.pre_concat(item.world);
        let inverse = place.invert()?;
        let available = self.budget.left.load(Ordering::Relaxed);
        // A single captured shader need not reserve half the picture for other layers.
        let limit = if self.single_shader {
            available
        } else if available > TILE_WORK {
            CAPTURE_WORK / 2
        } else {
            TILE_WORK / 2
        };
        let limit = limit.min(available);
        let origin = [canvas.map.tx, canvas.map.ty].map(|side| side.round() as i32);
        let (grid, work) = shader::grid(program, shader.detail, region, origin, limit)?;
        let (width, height) = (grid.width, grid.height);
        let covered = if shader.detail == ShaderDetail::Full {
            region
        } else {
            grid.area()?
        };
        self.budget
            .left
            .try_update(Ordering::Relaxed, Ordering::Relaxed, |left| {
                left.checked_sub(work)
            })
            .ok()?;
        let mut pixels = Pixmap::new(width, height)?;
        let step = grid.step as f32;
        let to_local = inverse
            .pre_translate(grid.left as f32, grid.top as f32)
            .pre_scale(step, step);
        let scale = place.get_scale().0.max(1e-6);
        let shape = program
            .uses_edge()
            .then(|| Shape::of(item).unwrap_or_else(|| Shape::frame(item)));
        let radius = match shape {
            Some(Shape::Box(_, radii)) => radii.uniform(),
            Some(Shape::Ellipse(_)) if w == h => Some(w / 2.),
            _ => None,
        };
        let field = if let Some(shape) = shape
            && radius.is_none()
        {
            let (path, rule) = style::outline(item, shape)?;
            glass::Field::new(
                &path,
                rule,
                place,
                covered,
                (w.min(h) * scale * 0.5).clamp(1., 2048.),
            )
        } else {
            None
        };
        let premultiplied = shader.linked_code.is_some();
        let (sx, sy) = place.get_scale();
        let pictures: [_; 4] = std::array::from_fn(|i| {
            let id = shader.images.get(i)?.as_ref()?;
            let image = self.scene.images.get(id)?;
            Some(if premultiplied && program.uses_sampler(i as u8 + 2) {
                image.linked_texture([w * sx, h * sy])
            } else {
                image
            })
        });
        let channels = pictures.map(|image| image.map(|p| p.level(1.).0));
        for (i, channel) in channels.iter().enumerate() {
            if program.uses_sampler(i as u8 + 2) && channel.is_none() {
                return None;
            }
        }
        let texture = |slot: u8, [u, v]: [f32; 2]| {
            if slot == 0 && premultiplied {
                // The content texture has transparent texels outside the layer,
                // even when a capture or tile ends exactly at the layer edge.
                let axis = |uv: f32, size: f32, scale: f32| {
                    let inset = (0.5 / scale).min(size * 0.5);
                    let weight = (uv.min(1. - uv) * size * scale + 0.5).clamp(0., 1.);
                    ((uv * size).clamp(inset, size - inset), weight)
                };
                let (x, ax) = axis(u, w, sx);
                let (y, ay) = axis(1. - v, h, sy);
                let at = geometry::map(place, Point { x, y });
                return glass::sample(&canvas.pixmap, at.x - 0.5, at.y - 0.5)
                    .map(|v| v * ax * ay / 255.);
            }
            let (u, v) = (u.clamp(0., 1.), 1. - v.clamp(0., 1.));
            if slot == 6 {
                if let Some(radius) = radius {
                    return box_field([w, h], radius, u * w, (1. - v) * h);
                }
                let at = geometry::map(place, Point { x: u * w, y: v * h });
                return field.as_ref().map_or([0.; 4], |f| {
                    let (depth, [x, y]) =
                        f.at(at.x - covered.x() as f32, at.y - covered.y() as f32);
                    let nx = (place.sx * x + place.ky * y) / scale;
                    let ny = (place.kx * x + place.sy * y) / scale;
                    [depth / scale, nx, -ny, 1.]
                });
            }
            if slot < 2 {
                let at = geometry::map(place, Point { x: u * w, y: v * h });
                let image = if slot == 0 {
                    Some(&canvas.pixmap)
                } else {
                    canvas.backdrop.as_ref()
                };
                return image.map_or([0.; 4], |image| sample(image, at.x, at.y));
            }
            channels[(slot - 2) as usize].map_or([0.; 4], |image| {
                sample(image, u * image.width() as f32, v * image.height() as f32)
            })
        };
        let pointer = self.scene.pointer.map_or([0.; 2], |p| {
            let p = item.to_local(p);
            [p.x, h - p.y]
        });
        #[cfg(windows)]
        if premultiplied {
            let started = Instant::now();
            if let Some(bytes) = program.hardware_noise(
                [width, height],
                to_local,
                [w, h],
                pointer,
                self.scene.seconds,
                || pictures.map(|image| image.cloned()),
                available > TILE_WORK,
            ) {
                program.record(started.elapsed(), bytes.len() / 4);
                pixels.data_mut().copy_from_slice(&bytes);
                return Some((pixels, to_local));
            }
        }
        let mut textures = [[w, h]; shader::TEXTURES];
        for (size, image) in textures[2..6].iter_mut().zip(&channels) {
            if let Some(image) = image {
                *size = [image.width() as f32, image.height() as f32];
            }
        }
        let render_rows = |offset: usize, rows: &mut [PremultipliedColorU8]| {
            let started = Instant::now();
            let mut run = program.start(Frame {
                size: [w, h],
                pointer,
                time: self.scene.seconds,
                textures,
            });
            let mut coords = vec![[0.; 2]; width as usize];
            let mut edges = vec![
                0.;
                if program.uses_edge() {
                    width as usize
                } else {
                    0
                }
            ];
            let mut colors = vec![[0.; 4]; width as usize];
            for (y, row) in rows.chunks_exact_mut(width as usize).enumerate() {
                let y = offset + y;
                for (x, coord) in coords.iter_mut().enumerate() {
                    let center = Point {
                        x: x as f32 + 0.5,
                        y: y as f32 + 0.5,
                    };
                    let p = geometry::map(to_local, center);
                    *coord = [p.x, h - p.y];
                    if let Some(radius) = radius {
                        edges[x] = box_field([w, h], radius, p.x, h - p.y)[0].max(0.);
                    } else if let Some(field) = &field {
                        edges[x] = field.at(center.x * step, center.y * step).0 / scale;
                    }
                }
                run.pixels(&coords, &edges, &mut colors, &texture);
                for (pixel, &[r, g, b, a]) in row.iter_mut().zip(&colors) {
                    let byte = |v: f32| (v * 255.).round() as u8;
                    let channel = |v: f32| byte(if premultiplied { v.min(a) } else { v * a });
                    *pixel = PremultipliedColorU8::from_rgba(
                        channel(r),
                        channel(g),
                        channel(b),
                        byte(a),
                    )
                    .unwrap_or(PremultipliedColorU8::TRANSPARENT);
                }
            }
            program.record(started.elapsed(), rows.len());
        };
        // Tiles already have their own workers. Split only expensive capture passes.
        if work > TILE_WORK && height >= 16 {
            let workers = std::thread::available_parallelism()
                .map_or(1, usize::from)
                .min(8);
            let strip = (height as usize).div_ceil(workers);
            std::thread::scope(|scope| {
                for (i, rows) in pixels
                    .pixels_mut()
                    .chunks_mut(strip * width as usize)
                    .enumerate()
                {
                    let render = &render_rows;
                    scope.spawn(move || render(i * strip, rows));
                }
            });
        } else {
            render_rows(0, pixels.pixels_mut());
        }
        Some((pixels, to_local))
    }

    pub(super) fn draw_fragment(
        &self,
        canvas: &mut Canvas,
        item: &Item,
        layer: &ink_model::Paint,
        shader: &Shader,
        target: Target,
        opacity: f32,
    ) -> Option<()> {
        let region = self.shaded(canvas, item, shader)?;
        let live = self.fragment_in_space(canvas, item, shader, region);
        if live.is_none() && shader.mask.is_none() {
            return None;
        }
        let mut surface = canvas.sub(region)?;
        let place = surface.map.pre_concat(item.world);
        let replace = live.is_some()
            && ((shader.linked_code.is_some() && matches!(target, Target::Effect(..)))
                || shader.preset().is_some_and(|p| p.category == "Shape"))
            && layer.blend == ink_model::Blend::Normal
            && shader.mask.is_none()
            && self
                .scene
                .shaders
                .get(item, shader)
                .is_some_and(|p| p.uses_sampler(0));
        if let Some((pixels, put)) = live {
            let pattern = Pattern::new(
                pixels.as_ref(),
                SpreadMode::Pad,
                FilterQuality::Bilinear,
                1.,
                put,
            );
            target.draw(
                &mut surface.pixmap,
                &Paint {
                    shader: pattern,
                    ..Paint::default()
                },
                place,
            );
        } else {
            self.draw_source(
                &mut surface,
                item,
                &layer.source,
                target,
                1.,
                tiny_skia::BlendMode::SourceOver,
            );
        }
        if let Some(id) = &shader.mask {
            let Some(mask) = self.scene.images.get(id) else {
                return Some(());
            };
            let (w, h) = mask.size();
            let map = place.pre_scale(item.local.width / w, item.local.height / h);
            let paint = tiny_skia::PixmapPaint {
                quality: FilterQuality::Bilinear,
                blend_mode: tiny_skia::BlendMode::DestinationIn,
                ..Default::default()
            };
            surface
                .pixmap
                .draw_pixmap(0, 0, mask.level(1.).0.as_ref(), &paint, map, None);
        }
        if replace && let Target::Fill(path, rule) | Target::Effect(path, rule) = target {
            let mut mask = tiny_skia::Mask::new(region.width(), region.height())?;
            mask.fill_path(path, rule, false, place);
            canvas.swap(&surface.pixmap, region, &mask, opacity);
        } else {
            canvas.stamp(&surface.pixmap, region, opacity, layer.blend);
        }
        Some(())
    }
}
