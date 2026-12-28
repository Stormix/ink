//! Shadows, blurs and backdrops, as SVG filters or as embedded pixels.

use super::{Pieces, Writer, markup::*};
use crate::{Item, Scene, geometry, paint, style, style::Shape};
use ink_model::{Blend, EffectKind, Rect, ShadowEffect};
use std::fmt::Write;
use tiny_skia::{Pixmap, Transform};

impl Writer<'_> {
    /// A clip that keeps shadows from showing through a layer that blurs its background.
    pub(super) fn cut(&mut self, item: &Item, effects: &[EffectKind]) -> Option<String> {
        if !effects.iter().any(is_backdrop) || !effects.iter().any(|e| drop_shadow(e).is_some()) {
            return None;
        }
        let (path, _) = style::outline(item, Shape::of(item)?)?;
        Some(self.clip_outside(&path, self.own_area(item)))
    }

    /// Shadows cast by the layer's outline alone.
    pub fn shape_shadows(&mut self, out: &mut Pieces, item: &Item, effects: &[EffectKind]) {
        let (Some((strength, outset)), Some(shape)) = (paint::shadow_shape(item), Shape::of(item))
        else {
            return;
        };
        let cut = self.cut(item, effects);
        for shadow in effects.iter().filter_map(drop_shadow) {
            let grow = shadow.spread + outset;
            let strength = strength * shadow.opacity;
            let cast = self.shape_shadow(item, shape, shadow, grow, strength);
            let cast = clipped(&cast.unwrap_or_default(), cut.as_deref());
            out.put(&cast, shadow.blend);
        }
    }

    fn shape_shadow(
        &mut self,
        item: &Item,
        shape: Shape,
        shadow: &ShadowEffect,
        grow: f32,
        strength: f32,
    ) -> Option<String> {
        let (path, _) = style::outline(item, shape.grow(grow))?;
        // Curves cannot be grown, so a line around them is added or taken away instead.
        let line = if matches!(shape, Shape::Curves | Shape::Glyphs) {
            grow
        } else {
            0.
        };
        let reach = shadow.blur * 1.5 + line.max(0.) * 2. + 1.;
        let area = geometry::grow(geometry::from_path(&path), reach);
        let moved = Transform::from_translate(shadow.x, shadow.y);
        if !self.options.filters {
            let scale = self.scale(item, area);
            let image = bake(area, scale, |pixels, place| {
                paint::silhouette(pixels, place, item, shape, grow);
                let cover = blurred(pixels, shadow.blur / 2. * scale);
                paint::tint(
                    pixels,
                    cover.into_iter(),
                    style::color(&shadow.color),
                    strength,
                );
            })
            .and_then(|pixels| picture(&pixels, covered(area, &pixels, scale), moved, ""));
            self.warn(item, "shadow became an image");
            return image;
        }
        let (color, alpha) = split(&shadow.color);
        let (mut attributes, mut steps) = moved_edge(line, &color);
        // The filter fades the finished silhouette, so its line and fill do not add up.
        attributes.push_str(&opacity(alpha * strength));
        attributes.push_str(&transform(moved));
        if shadow.blur > 0. {
            steps.push_str(&gaussian(shadow.blur, ""));
        }
        if !steps.is_empty() {
            let name = self.filter(area, &steps);
            let _ = write!(attributes, " filter=\"url(#{name})\"");
        }
        Some(element(item, shape.grow(grow), &attributes, false))
    }

    /// A shadow cast by everything the layer paints, which `name` refers to.
    pub(super) fn content_shadow(
        &mut self,
        index: usize,
        shadow: &ShadowEffect,
        name: &str,
    ) -> String {
        let item = &self.scene.items[index];
        if !self.options.filters {
            self.warn(item, "shadow became an image");
            return self.baked_shadow(index, shadow).unwrap_or_default();
        }
        let own = self.own_area(item);
        // The filter has to see what casts the shadow as well as where it lands.
        let area = Rect {
            x: own.x - shadow.x.max(0.),
            y: own.y - shadow.y.max(0.),
            width: own.width + shadow.x.abs(),
            height: own.height + shadow.y.abs(),
        };
        let (color, alpha) = split(&shadow.color);
        let steps = format!(
            "{}<feOffset dx=\"{}\" dy=\"{}\" result=\"cast\"/><feFlood flood-color=\"{color}\" \
             flood-opacity=\"{}\"/><feComposite in2=\"cast\" operator=\"in\"/>",
            gaussian(shadow.blur, " in=\"SourceAlpha\""),
            n(shadow.x),
            n(shadow.y),
            n(alpha * shadow.opacity),
        );
        let filter = self.filter(area, &steps);
        format!("<use xlink:href=\"#{name}\" filter=\"url(#{filter})\"/>")
    }

    fn baked_shadow(&mut self, index: usize, shadow: &ShadowEffect) -> Option<String> {
        // Draw the layer without its own finish, which the shadow is not made of.
        let mut scene = self.scene.clone();
        let node = &mut scene.items[index].node;
        node.shadow = None;
        node.appearance.effects.clear();
        node.appearance.blend = Blend::Normal;
        node.opacity = 1.;
        let item = &self.scene.items[index];
        let area = geometry::grow(item.reach, shadow.blur * 1.5 + 1.);
        let scale = self.scale(item, area);
        let (width, height) = paint::pixels(area, scale, f64::ceil).ok()?;
        let mut pixels = paint::render(&scene, &[index], area, scale, width, height).ok()?;
        let cover = blurred(&pixels, shadow.blur / 2. * scale);
        let color = style::color(&shadow.color);
        paint::tint(&mut pixels, cover.into_iter(), color, shadow.opacity);
        let place = item.world.invert()?.post_translate(shadow.x, shadow.y);
        picture(&pixels, covered(area, &pixels, scale), place, "")
    }

    /// A shadow inside the outline, along the edges the light does not reach.
    pub(super) fn inner_shadow(
        &mut self,
        item: &Item,
        shape: Shape,
        shadow: &ShadowEffect,
    ) -> Option<String> {
        let (path, _) = style::outline(item, shape)?;
        let area = geometry::grow(geometry::from_path(&path), 1.);
        if !self.options.filters {
            let scale = self.scale(item, area);
            let image = bake(area, scale, |pixels, place| {
                // Light from past the edge still counts, so it needs room around the shape.
                let room = shadow.blur * 1.5 + shadow.x.abs().max(shadow.y.abs()) + 1.;
                let margin = (room * scale).ceil() as usize;
                let wide = geometry::grow(area, margin as f32 / scale);
                let open = bake(wide, scale, |pixels, place| {
                    let place = place.pre_translate(shadow.x, shadow.y);
                    paint::silhouette(pixels, place, item, shape, -shadow.spread);
                });
                let Some(open) = open else { return };
                let light = blurred(&open, shadow.blur / 2. * scale);
                paint::silhouette(pixels, place, item, shape, 0.);
                let (width, across) = (pixels.width() as usize, open.width() as usize);
                let shade: Vec<u8> = pixels
                    .pixels()
                    .iter()
                    .enumerate()
                    .map(|(at, pixel)| {
                        let from = (at / width + margin) * across + at % width + margin;
                        let dark = 255 - u32::from(light.get(from).copied().unwrap_or(0));
                        ((u32::from(pixel.alpha()) * dark + 127) / 255) as u8
                    })
                    .collect();
                let color = style::color(&shadow.color);
                paint::tint(pixels, shade.into_iter(), color, shadow.opacity);
            })
            .and_then(|pixels| {
                let area = covered(area, &pixels, scale);
                picture(&pixels, area, Transform::identity(), "")
            });
            self.warn(item, "inner shadow became an image");
            return image;
        }
        if shadow.spread != 0. {
            return Some(self.spread_shadow(item, shape, shadow, area));
        }
        let name = self.inner_filter(area, shadow);
        let attributes = format!(" filter=\"url(#{name})\"");
        Some(element(item, shape, &attributes, false))
    }

    /// An inner shadow whose light has its own size.
    fn spread_shadow(
        &mut self,
        item: &Item,
        shape: Shape,
        shadow: &ShadowEffect,
        area: Rect,
    ) -> String {
        let (color, alpha) = split(&shadow.color);
        let alpha = alpha * shadow.opacity;
        let light = shape.grow(-shadow.spread);
        let lit = match light {
            Shape::Box(rect, _) | Shape::Ellipse(rect) => rect.width > 0. && rect.height > 0.,
            Shape::Curves | Shape::Glyphs => true,
        };
        if !lit {
            let attributes = format!(" fill=\"{color}\"") + &opacity(alpha);
            return element(item, shape, &attributes, false);
        }
        let (paint, edge) = match light {
            Shape::Curves | Shape::Glyphs => moved_edge(-shadow.spread, "#000000"),
            Shape::Box(..) | Shape::Ellipse(_) => Default::default(),
        };
        let blur = if shadow.blur > 0. {
            gaussian(shadow.blur, "")
        } else {
            String::new()
        };
        let steps = format!(
            "{edge}<feOffset dx=\"{}\" dy=\"{}\"/>{blur}<feOffset dx=\"0\" dy=\"0\" \
             result=\"light\"/><feFlood flood-color=\"{color}\" flood-opacity=\"{}\"/>\
             <feComposite in2=\"light\" operator=\"out\"/>",
            n(shadow.x),
            n(shadow.y),
            n(alpha),
        );
        let room = shadow.blur * 1.5 + shadow.spread.abs() + shadow.x.abs().max(shadow.y.abs());
        let filter = self.filter(geometry::grow(area, room), &steps);
        let shade = element(
            item,
            light,
            &format!("{paint} filter=\"url(#{filter})\""),
            false,
        );
        let clip = self.clip(&element(item, shape, "", false));
        clipped(&shade, Some(&clip))
    }

    /// Shades whatever is drawn with it along its edges. Spread needs an outline, so it has none.
    pub(super) fn inner_filter(&mut self, area: Rect, shadow: &ShadowEffect) -> String {
        let (color, alpha) = split(&shadow.color);
        let mut steps = format!(
            "<feOffset in=\"SourceAlpha\" dx=\"{}\" dy=\"{}\"/>",
            n(shadow.x),
            n(shadow.y)
        );
        if shadow.blur > 0. {
            steps.push_str(&gaussian(shadow.blur, ""));
        }
        // Naming the last step needs a primitive of its own.
        let _ = write!(
            steps,
            "<feOffset dx=\"0\" dy=\"0\" result=\"light\"/><feFlood flood-color=\"{color}\" \
             flood-opacity=\"{}\"/><feComposite in2=\"light\" operator=\"out\"/>\
             <feComposite in2=\"SourceAlpha\" operator=\"in\"/>",
            n(alpha * shadow.opacity),
        );
        let room = shadow.blur * 1.5 + shadow.x.abs().max(shadow.y.abs());
        self.filter(geometry::grow(area, room), &steps)
    }

    /// What blurring or bending the layers behind this one adds, in the layer's own space.
    pub fn backdrop(&mut self, index: usize, effects: &[EffectKind]) -> Option<String> {
        let glass = effects
            .iter()
            .any(|effect| matches!(effect, EffectKind::Glass(_)));
        let blur = effects
            .iter()
            .any(|effect| matches!(effect, EffectKind::BackdropBlur(_)));
        if !glass && !blur {
            return None;
        }
        let item = &self.scene.items[index];
        let area = geometry::intersect(item.bounds, self.area)?;
        let scale = self.scale(item, area);
        let pixels = paint::backdrop(self.scene, self.roots, index, area, scale).ok()??;
        self.warn(
            item,
            if glass {
                "glass became an image of what is behind it"
            } else {
                "background blur became an image of what is behind it"
            },
        );
        let fade = opacity(item.node.opacity);
        picture(
            &pixels,
            covered(area, &pixels, scale),
            item.world.invert()?,
            &fade,
        )
    }

    /// The finished layer as one image, in its own space, without what `backdrop` adds.
    pub fn flattened(&mut self, index: usize) -> Option<String> {
        let item = &self.scene.items[index];
        let area = geometry::intersect(item.reach, self.area)?;
        let scale = self.scale(item, area);
        let (width, height) = paint::pixels(area, scale, f64::ceil).ok()?;
        // Glass still cuts the shadow under it, but its tint and light are in the backdrop.
        let clear = effects_clear(self.scene, index);
        let scene = clear.as_ref().unwrap_or(self.scene);
        let pixels = paint::render(scene, &[index], area, scale, width, height).ok()?;
        picture(
            &pixels,
            covered(area, &pixels, scale),
            item.world.invert()?,
            "",
        )
    }
}

/// The scene with nothing to see in the glass of one layer. `None` when it has no glass.
fn effects_clear(scene: &Scene, index: usize) -> Option<Scene> {
    let glass = |effect: &ink_model::Effect| matches!(effect.kind, EffectKind::Glass(_));
    if !scene.items[index].node.appearance.effects.iter().any(glass) {
        return None;
    }
    let mut scene = scene.clone();
    for effect in &mut scene.items[index].node.appearance.effects {
        if let EffectKind::Glass(glass) = &mut effect.kind {
            glass.tint = "#00000000".into();
            glass.light = 0.;
        }
    }
    Some(scene)
}

/// Paint for a curved outline, and the filter steps that turn it into a silhouette of `color` with
/// its edge moved outwards by `amount`. A line along the edge is added, or cut away when negative.
fn moved_edge(amount: f32, color: &str) -> (String, String) {
    if amount == 0. {
        return (format!(" fill=\"{color}\""), String::new());
    }
    let width = n(amount.abs() * 2.);
    if amount > 0. {
        let paint = format!(" fill=\"{color}\" stroke=\"{color}\" stroke-width=\"{width}\"");
        return (paint, String::new());
    }
    // Only what stays white is kept.
    let paint = format!(" fill=\"#FFFFFF\" stroke=\"#000000\" stroke-width=\"{width}\"");
    let color = style::color(color);
    let [r, g, b] = [color.red(), color.green(), color.blue()].map(n);
    let keep = format!("<feColorMatrix values=\"0 0 0 0 {r} 0 0 0 0 {g} 0 0 0 0 {b} 1 0 0 0 0\"/>");
    (paint, keep)
}

pub fn drop_shadow(effect: &EffectKind) -> Option<&ShadowEffect> {
    match effect {
        EffectKind::DropShadow(shadow) => Some(shadow),
        _ => None,
    }
}

pub fn inner_shadow(effect: &EffectKind) -> Option<&ShadowEffect> {
    match effect {
        EffectKind::InnerShadow(shadow) => Some(shadow),
        _ => None,
    }
}

pub fn is_inner(effect: &EffectKind) -> bool {
    inner_shadow(effect).is_some()
}

pub fn shadow(effect: &EffectKind) -> Option<&ShadowEffect> {
    drop_shadow(effect).or_else(|| inner_shadow(effect))
}

pub fn is_backdrop(effect: &EffectKind) -> bool {
    matches!(effect, EffectKind::BackdropBlur(_) | EffectKind::Glass(_))
}

/// Blur radius of the finished layer where it is widest. Several blurs add up the way Gaussians do.
pub fn layer_blur(effects: &[EffectKind]) -> f32 {
    let squares = effects.iter().filter_map(|effect| match effect {
        EffectKind::LayerBlur(blur) => Some(blur.widest() * blur.widest()),
        _ => None,
    });
    squares.sum::<f32>().sqrt()
}

/// Draws on an empty canvas over `area`, which is in the layer's own space.
pub fn bake(area: Rect, scale: f32, draw: impl FnOnce(&mut Pixmap, Transform)) -> Option<Pixmap> {
    let side = |length: f32| (length * scale).ceil().max(1.) as u32;
    let mut canvas = Pixmap::new(side(area.width), side(area.height))?;
    let place = Transform::from_row(scale, 0., 0., scale, -area.x * scale, -area.y * scale);
    draw(&mut canvas, place);
    Some(canvas)
}

pub fn blurred(cast: &Pixmap, sigma: f32) -> Vec<u8> {
    let mut alpha: Vec<u8> = cast.pixels().iter().map(|pixel| pixel.alpha()).collect();
    paint::blur(
        &mut alpha,
        cast.width() as usize,
        cast.height() as usize,
        sigma,
    );
    alpha
}
