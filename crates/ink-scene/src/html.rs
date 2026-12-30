//! HTML with inline styles. Boxes and type stay live, and anything CSS has no property for is an
//! inline SVG in the same place.

pub(crate) mod code;
mod masks;
mod rich;

use crate::{
    Item, Scene,
    export::{Portable, Selected, SvgOptions, selection},
    geometry,
    geometry::Radii,
    paint, style,
    style::Shape,
    svg::{
        self, Pieces, Writer, drop_shadow, escape, handles, image_source, inner_shadow,
        is_backdrop, layer_blur, n,
    },
};
use ink_model::{
    Blend, Document, EffectKind, Fade, GradientShape, Kind, Paint, Pin, Ramp, Scroll, ShadowEffect, Source,
    Stop, StrokeAlign, TextAlign,
};
use std::fmt::Write;
use tiny_skia::Transform;

fn css_blend(blend: Blend) -> &'static str {
    match blend {
        Blend::LinearBurn | Blend::LinearDodge => "normal",
        blend => blend.css(),
    }
}

/// A fade over everything inside the layer's box. CSS counts its angles from the top.
fn fade_mask(fade: &Fade) -> String {
    let ramp = format!(
        "linear-gradient({}deg,#000 {}%,rgba(0,0,0,{}) {}%)",
        n(fade.angle + 90.),
        n(fade.start * 100.),
        n(fade.opacity),
        n(fade.end * 100.),
    );
    format!("-webkit-mask-image:{ramp};mask-image:{ramp};")
}

/// Writes layers as an HTML fragment with no scripts, classes or external files.
pub fn html(document: &Document, scene: &Scene, ids: &[&str]) -> Result<Portable, String> {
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
    let mut page = Page {
        document,
        scene,
        svg: Writer::new(document, scene, area, &roots, SvgOptions::default()),
        live: None,
    };
    // Without this, blending would reach the page the fragment is pasted into.
    let isolation = if page.svg.blends(&roots) {
        ";isolation:isolate"
    } else {
        ""
    };
    let mut markup = format!(
        "<div style=\"position:relative;width:{}px;height:{}px{isolation}\">",
        n(area.width),
        n(area.height)
    );
    if let Some(image) = page.svg.composite_image()? {
        let [x, y, w, h] = [area.x, area.y, area.width, area.height].map(n);
        let _ = write!(
            markup,
            "<svg width=\"{w}\" height=\"{h}\" viewBox=\"{x} {y} {w} {h}\">{image}</svg>"
        );
    } else {
        crate::with_stack(scene.depth, || {
            for index in &roots {
                let place = scene.items[*index].world.post_translate(-area.x, -area.y);
                page.layer(&mut markup, *index, place);
            }
        });
    }
    if let Some(trouble) = page.svg.trouble.take() {
        return Err(trouble);
    }
    markup.push_str("</div>");
    warnings.append(&mut page.svg.warnings);
    Ok(Portable {
        markup,
        area,
        warnings,
    })
}

/// What a page that reacts to someone adds to the layers in it.
pub(crate) trait Live: Send {
    /// Markup in place of a layer that can look different, with every look it has.
    fn looks(&mut self, scene: &Scene, item: &Item) -> Option<String>;
    /// Attributes for the element of a layer, each after a space, when the page has to find it.
    fn marks(&mut self, item: &Item) -> Option<String>;
    /// Attributes for the element that holds text, when the page changes that.
    fn text(&self, item: &Item) -> Option<String>;
    /// A style value for an image that the page defines once.
    fn image(&self, asset: &str) -> Option<String>;
    /// The size of what is in a frame that scrolls.
    fn content(&self, scene: &Scene, index: usize) -> [f32; 2];
    fn warned(&mut self, warnings: Vec<String>);
}

/// Writes one layer and what is in it for a page that reacts to someone. `name` keeps what it
/// defines apart from the rest of the page.
pub(crate) fn live_layer<'a>(
    document: &'a Document,
    scene: &'a Scene,
    index: usize,
    name: String,
    live: &'a mut dyn Live,
) -> String {
    let area = scene.items[0].reach;
    let mut svg = Writer::new(document, scene, area, &[0], SvgOptions::default());
    svg.prefix = name;
    let mut page = Page {
        document,
        scene,
        svg,
        live: Some(live),
    };
    let mut markup = String::new();
    page.drawn(&mut markup, index, scene.items[index].placement());
    let warnings = std::mem::take(&mut page.svg.warnings);
    if let Some(live) = page.live {
        live.warned(warnings);
    }
    markup
}

struct Page<'a> {
    document: &'a Document,
    scene: &'a Scene,
    svg: Writer<'a>,
    live: Option<&'a mut dyn Live>,
}

impl Page<'_> {
    fn layer(&mut self, out: &mut String, index: usize, place: Transform) {
        if let Some(live) = &mut self.live
            && let Some(looks) = live.looks(self.scene, &self.scene.items[index])
        {
            out.push_str(&looks);
            return;
        }
        self.drawn(out, index, place);
    }

    fn drawn(&mut self, out: &mut String, index: usize, place: Transform) {
        let item = &self.scene.items[index];
        let node = &item.node;
        if !node.visible {
            return;
        }
        let mut marks = self.live.as_mut().and_then(|live| live.marks(item));
        if node.opacity <= 0. && marks.is_none() {
            return;
        }
        let effects = item.effects();
        let shape = Shape::of(item);
        let mut position = position(item, place);
        // What it does to the background comes, goes and moves with it.
        let wraps = marks.is_some() && effects.iter().any(is_backdrop);
        if wraps {
            let marks = marks.take().unwrap_or_default();
            let _ = write!(out, "<div{marks} style=\"{position}\">");
            position = "position:absolute;left:0;top:0;width:100%;height:100%;".into();
        }
        if (place.has_skew() || place.has_scale()) && self.svg.blends_within(item) {
            self.svg.warn(
                item,
                "blending inside a turned layer can look different in HTML",
            );
        }
        self.backdrop(out, index, &effects, &position);
        if node.appearance.is_textured() {
            if self.live.is_none() {
                return self.textured(out, index, position);
            }
            self.svg
                .warn(item, "noise and rough edges are left out of interactive HTML");
        }
        if item.has_edges() {
            if self.live.is_none() {
                self.svg.warn(
                    item,
                    "a glow, bevel or soft edge turned the layer into an image",
                );
                let image = self.svg.flattened(index).unwrap_or_default();
                let drawing = self.inline(item, &image);
                let blend = css_blend(node.appearance.blend);
                let _ = write!(
                    out,
                    "<div style=\"{position}mix-blend-mode:{blend}\">{drawing}</div>"
                );
                return;
            }
            self.svg.warn(
                item,
                "glows, bevels and soft edges can be left out of interactive HTML",
            );
        }
        if paint::is_directional(node, &effects) {
            if self.live.is_none() {
                self.svg.warn(item, "a directional blur turned it into an image");
                if let Some(image) = self.svg.flattened(index) {
                    let drawing = self.inline(item, &image);
                    let blend = css_blend(node.appearance.blend);
                    let _ = write!(
                        out,
                        "<div style=\"{position}mix-blend-mode:{blend}\">{drawing}</div>"
                    );
                }
                return;
            }
            self.svg.warn(
                item,
                "directional blurs are even or left out in interactive HTML",
            );
        }

        let mut css = position;
        let finish = node.appearance.finish();
        let reacts = self.live.as_ref().is_some_and(|live| {
            wraps || marks.is_some() || !item.children.is_empty() || live.text(item).is_some()
        });
        if !finish.is_empty() && !reacts {
            // This already has the layer's opacity.
            self.svg
                .warn(item, "colour, fade or dissolve turned the layer into an image");
            let image = self.svg.flattened(index).unwrap_or_default();
            let image = self.inline(item, &image);
            if node.appearance.blend != Blend::Normal {
                let _ = write!(css, "mix-blend-mode:{};", css_blend(node.appearance.blend));
            }
            let _ = write!(out, "<div style=\"{}\">{image}</div>", escape(&css));
            return;
        }
        if finish.adjust.is_some() || finish.dissolve.is_some() {
            self.svg.warn(
                item,
                "colour adjustments and dissolve are left out of layers that react or hold others",
            );
        }
        if let Some(fade) = &finish.fade {
            css.push_str(&fade_mask(fade));
        }
        if node.opacity < 1. {
            let _ = write!(css, "opacity:{};", n(node.opacity));
        }
        if self.live.is_some() && svg::linear_blend(item) {
            self.svg.warn(
                item,
                "Linear Burn and Linear Dodge become normal in interactive HTML",
            );
        }
        if node.appearance.blend != Blend::Normal {
            let _ = write!(css, "mix-blend-mode:{};", css_blend(node.appearance.blend));
        }
        css.push_str(&self.filters(item, &effects));

        let mut content = String::new();
        let bound = self.live.as_ref().and_then(|live| live.text(item));
        if bound.is_some() && live_text(item, &effects, None).is_none() {
            self.svg
                .warn(item, "text that changes keeps one plain color");
        }
        let on_path = node.text_path().is_some();
        if bound.is_some() && on_path {
            self.svg
                .warn(item, "text that changes does not follow its path");
        }
        let kind = &node.typography;
        if bound.is_some() && !(kind.spans.is_empty() && kind.lists.is_empty()) {
            self.svg
                .warn(item, "text that changes loses its spans and lists");
        }
        if let Some(text) = live_text(item, &effects, bound.as_deref()) {
            content.push_str(&text);
        } else if let Some(own) = shape.and_then(|shape| self.box_style(item, shape, &effects)) {
            css.push_str(&own);
        } else if shape.is_some() {
            if matches!(shape, Some(Shape::Glyphs)) {
                self.svg.warn(
                    item,
                    if on_path {
                        "text became outlines to follow its path"
                    } else {
                        "text became outlines to keep its fill, stroke or effects"
                    },
                );
            }
            let mut drawing = Pieces::default();
            self.svg.shape_shadows(&mut drawing, item, &effects);
            let link = node.typography.link.as_deref();
            let link = link.filter(|_| self.live.is_some() && matches!(shape, Some(Shape::Glyphs)));
            if link.is_some() {
                // The player only follows links outside a drawing.
                let mut unlinked = item.clone();
                unlinked.node.typography.link = None;
                self.svg.fills(&mut drawing, &unlinked, &effects);
            } else {
                self.svg.fills(&mut drawing, item, &effects);
            }
            let mut drawn = self.inline(item, &drawing.finish());
            if let Some(link) = link {
                drawn = format!("<a href=\"{}\">{drawn}</a>", escape(link));
            }
            // Text lets clicks through to what is behind it, also when it is drawn as shapes.
            if self.live.is_some() && matches!(shape, Some(Shape::Glyphs)) {
                let _ = write!(content, "<div data-through>{drawn}</div>");
            } else {
                content.push_str(&drawn);
            }
        } else {
            let mut drawing = Pieces::default();
            self.svg.fills(&mut drawing, item, &effects);
            content.push_str(&self.inline(item, &drawing.finish()));
            if effects.iter().any(|effect| inner_shadow(effect).is_some()) {
                self.svg.warn(item, "inner shadow on a group was left out");
            }
        }

        let scroll = node.design.scroll().filter(|_| node.kind == Kind::Frame);
        let scroll = scroll.zip(self.live.as_ref());
        let scroll = scroll.map(|(axes, live)| (axes, live.content(self.scene, index)));
        let clip = node.clip || scroll.is_some();
        if !clip {
            self.stroke(&mut content, item);
        }
        let clips = node.clip && item.overflows || scroll.is_some();
        if clips {
            let Shape::Box(_, radii) = Shape::frame(item) else {
                unreachable!("a frame is a box");
            };
            let (mark, overflow) = match scroll {
                None => ("", "hidden"),
                Some((Scroll::Vertical, _)) => (" data-scroll=\"vertical\"", "hidden auto"),
                Some((Scroll::Horizontal, _)) => (" data-scroll=\"horizontal\"", "auto hidden"),
                Some((Scroll::Both, _)) => (" data-scroll=\"both\"", "auto"),
            };
            let _ = write!(
                content,
                "<div{mark} style=\"position:absolute;inset:0;overflow:{overflow};{}\">",
                rounding(item, radii),
            );
        }
        if let Some((_, [width, height])) = scroll {
            // Padding after the last layer counts as something to scroll to.
            let _ = write!(
                content,
                "<div style=\"position:absolute;left:0;top:0;width:{}px;height:{}px;\
                 pointer-events:none\"></div>",
                n(width),
                n(height),
            );
        }
        let mut children = item.children.clone();
        if self.live.is_some() {
            // The rest scrolls under them.
            children.sort_by_key(|child| match self.scene.items[*child].node.design.pin() {
                None => 0,
                Some(Pin::Sticky) => 1,
                Some(Pin::Fixed) => 2,
            });
        }
        if crate::masks::any(&self.scene.items, &item.children) {
            self.masked(&mut content, item);
        } else {
            for child in &children {
                let place = self.scene.items[*child].placement();
                self.layer(&mut content, *child, place);
            }
        }
        if clips {
            content.push_str("</div>");
        }
        if clip {
            self.stroke(&mut content, item);
        }
        for paint in paint::shader_effects(&effects) {
            if let Some(piece) = self.svg.shader_image(item, &paint) {
                let drawing = self.inline(item, &piece);
                let _ = write!(
                    content,
                    "<div style=\"position:absolute;inset:0;pointer-events:none;mix-blend-mode:{}\">{drawing}</div>",
                    css_blend(paint.blend),
                );
            }
        }
        let marks = marks.unwrap_or_default();
        let css = escape(&css);
        let _ = write!(out, "<div{marks} style=\"{css}\">{content}</div>");
        if wraps {
            out.push_str("</div>");
        }
    }

    /// The layer and everything in it as one image.
    fn textured(&mut self, out: &mut String, index: usize, mut css: String) {
        let item = &self.scene.items[index];
        self.svg
            .warn(item, "noise or a rough edge turned it into an image");
        let Some(image) = self.svg.flattened(index) else {
            return;
        };
        let blend = item.node.appearance.blend;
        if blend != Blend::Normal {
            let _ = write!(css, "mix-blend-mode:{};", css_blend(blend));
        }
        let drawing = self.inline(item, &image);
        let _ = write!(out, "<div style=\"{}\">{drawing}</div>", escape(&css));
    }

    /// Goes before the layer, whose own opacity or blur would hide the background from it.
    fn backdrop(&mut self, out: &mut String, index: usize, effects: &[EffectKind], position: &str) {
        let item = &self.scene.items[index];
        if effects
            .iter()
            .any(|effect| match effect {
                EffectKind::Glass(_) => true,
                EffectKind::BackdropBlur(blur) => blur.ramp().is_some(),
                _ => false,
            })
        {
            if let Some(image) = self.svg.backdrop(index, effects) {
                let drawing = self.inline(item, &image);
                let _ = write!(out, "<div style=\"{position}\">{drawing}</div>");
            }
            return;
        }
        let radius = effects.iter().filter_map(|effect| match effect {
            EffectKind::BackdropBlur(blur) => Some(blur.radius * blur.radius),
            _ => None,
        });
        let radius = radius.sum::<f32>().sqrt();
        if radius <= 0. {
            return;
        }
        let edge = match Shape::of(item) {
            Some(Shape::Box(_, radii)) => rounding(item, radii),
            Some(Shape::Ellipse(_)) => "border-radius:50%;".into(),
            Some(shape) => {
                let Some((path, rule)) = style::outline(item, shape) else {
                    return;
                };
                let rule = match rule {
                    tiny_skia::FillRule::EvenOdd => "evenodd,",
                    tiny_skia::FillRule::Winding => "",
                };
                format!("clip-path:path({rule}'{}');", svg::path_data(&path))
            }
            None => return,
        };
        let blur = n(radius / 2.);
        let fade = match item.node.opacity {
            opacity if opacity < 1. => format!("opacity:{};", n(opacity)),
            _ => String::new(),
        };
        let _ = write!(
            out,
            "<div style=\"{position}{edge}{fade}-webkit-backdrop-filter:blur({blur}px);\
             backdrop-filter:blur({blur}px)\"></div>"
        );
    }

    /// Effects CSS applies to everything in the layer.
    fn filters(&mut self, item: &Item, effects: &[EffectKind]) -> String {
        let mut steps = String::new();
        if paint::shadow_shape(item).is_none() {
            for shadow in effects.iter().filter_map(drop_shadow) {
                if shadow.blend != Blend::Normal {
                    self.svg
                        .warn(item, "shadow blending is not available in HTML");
                }
                // This one takes a standard deviation, unlike box-shadow.
                let _ = write!(
                    steps,
                    " drop-shadow({}px {}px {}px {})",
                    n(shadow.x),
                    n(shadow.y),
                    n(shadow.blur / 2.),
                    color(&shadow.color, shadow.opacity),
                );
            }
        }
        let blur = layer_blur(effects);
        if blur > 0. {
            let _ = write!(steps, " blur({}px)", n(blur / 2.));
        }
        if steps.is_empty() {
            steps
        } else {
            format!("filter:{};", steps.trim_start())
        }
    }

    fn inline(&mut self, item: &Item, drawing: &str) -> String {
        let defs = self.svg.take_defs();
        if drawing.is_empty() {
            return String::new();
        }
        format!(
            "<svg width=\"{}\" height=\"{}\" style=\"position:absolute;left:0;top:0;\
             overflow:visible\">{defs}{drawing}</svg>",
            n(item.local.width.max(1.)),
            n(item.local.height.max(1.)),
        )
    }

    /// Fills and shadows of a box as CSS, when they come out the same.
    fn box_style(&self, item: &Item, shape: Shape, effects: &[EffectKind]) -> Option<String> {
        let mut css = match shape {
            // CSS only rounds with arcs, and a clip would cut off the shadows.
            Shape::Box(_, radii) if radii.is_smooth() => return None,
            Shape::Box(_, radii) => rounding(item, radii),
            Shape::Ellipse(_) => "border-radius:50%;".into(),
            Shape::Curves | Shape::Glyphs => return None,
        };
        let fills = item.node.fills(item.local.width, item.local.height);
        if fills
            .iter()
            .any(|paint| paint.blend != Blend::Normal || paint.pattern.is_some()) {
            return None;
        }
        let mut layers = Vec::new();
        for (index, paint) in fills.iter().enumerate() {
            match &paint.source {
                Source::Solid { color: value } if index == 0 => {
                    let _ = write!(css, "background-color:{};", color(value, paint.opacity));
                }
                _ => layers.push(self.background(item, paint)?),
            }
        }
        if !layers.is_empty() {
            // CSS lists the top layer first.
            layers.reverse();
            let _ = write!(css, "background-image:{};", list(&layers, |l| &l.image));
            let _ = write!(css, "background-size:{};", list(&layers, |l| &l.size));
            let _ = write!(css, "background-position:{};", list(&layers, |l| &l.at));
            css.push_str("background-repeat:no-repeat;");
        }
        let mut shadows = Vec::new();
        let cast = paint::shadow_shape(item);
        let behind = effects.iter().any(is_backdrop);
        for effect in effects {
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
            shadows.push(format!(
                "{inset}{}px {}px {}px {}px {}",
                n(shadow.x),
                n(shadow.y),
                n(shadow.blur),
                n(shadow.spread + grow),
                color(&shadow.color, shadow.opacity * strength),
            ));
        }
        if !shadows.is_empty() {
            shadows.reverse();
            let _ = write!(css, "box-shadow:{};", shadows.join(","));
        }
        Some(css)
    }

    fn background(&self, item: &Item, paint: &Paint) -> Option<Background> {
        let full = |image| Background {
            image,
            size: "100% 100%".into(),
            at: "0 0".into(),
        };
        match &paint.source {
            Source::Solid { color: value } => {
                let color = color(value, paint.opacity);
                Some(full(format!("linear-gradient({color},{color})")))
            }
            Source::Gradient {
                shape,
                from,
                to,
                side,
                stops,
                style: _,
            } => {
                let handles = handles(item, [*from, *to, *side]);
                let Some(style) = paint.source.gradient_style() else {
                    return gradient(item, *shape, handles, stops, paint.opacity).map(full);
                };
                if style.diamond || !style.points.is_empty() {
                    return None;
                }
                let mut plain = Ramp::new(stops, style, None).plain();
                for stop in &mut plain.stops {
                    stop.offset *= plain.length;
                }
                let css = gradient(item, *shape, handles, &plain.stops, paint.opacity)?;
                let repeating = if plain.repeats { "repeating-" } else { "" };
                Some(full(format!("{repeating}{css}")))
            }
            source @ Source::Image { .. } if paint.opacity >= 1. => {
                let (asset, image, fit, crop) =
                    crate::image::placement(&self.scene.images, source)?;
                if matches!(crop, Some(ink_model::ImageCrop::Transform(_))) {
                    return None;
                }
                let (place, shown) = image.place(fit, crop, item.local.width, item.local.height);
                if crop.is_some() && !geometry::covers(shown, item.frame()) {
                    return None;
                }
                let (width, height) = image.size();
                let source = || {
                    let source = image_source(self.document, self.scene, asset)?;
                    Some(format!("url({source})"))
                };
                Some(Background {
                    image: match &self.live {
                        Some(live) => live.image(asset)?,
                        None => source()?,
                    },
                    size: format!("{}px {}px", n(width * place.sx), n(height * place.sy)),
                    at: format!("{}px {}px", n(place.tx), n(place.ty)),
                })
            }
            Source::Image { .. }
            | Source::Mesh { .. }
            | Source::Shader { .. }
            | Source::Model { .. } => None,
        }
    }

    fn stroke(&mut self, out: &mut String, item: &Item) {
        if let Some(border) = border(item) {
            out.push_str(&border);
            return;
        }
        let mut drawing = Pieces::default();
        self.svg.strokes(&mut drawing, item);
        out.push_str(&self.inline(item, &drawing.finish()));
    }
}

struct Background {
    image: String,
    size: String,
    at: String,
}

fn list(layers: &[Background], part: impl Fn(&Background) -> &String) -> String {
    let parts: Vec<_> = layers.iter().map(|layer| part(layer).as_str()).collect();
    parts.join(",")
}

fn position(item: &Item, place: Transform) -> String {
    let [width, height] = [item.local.width, item.local.height].map(n);
    let moved = place.is_translate() || place.is_identity();
    if moved {
        return format!(
            "position:absolute;left:{}px;top:{}px;width:{width}px;height:{height}px;",
            n(place.tx),
            n(place.ty),
        );
    }
    let [a, b, c, d] = [place.sx, place.ky, place.kx, place.sy]
        .map(|value| (f64::from(value) * 1e6).round() / 1e6 + 0.);
    format!(
        "position:absolute;left:0;top:0;width:{width}px;height:{height}px;transform-origin:0 0;\
         transform:matrix({a},{b},{c},{d},{},{});",
        n(place.tx),
        n(place.ty),
    )
}

fn rounding(item: &Item, radii: Radii) -> String {
    let radii = geometry::corner(item.frame(), radii);
    if radii.max() <= 0. {
        return String::new();
    }
    if radii.is_smooth() {
        let path = geometry::rounded(item.frame(), radii);
        let path = path.map(|path| svg::path_data(&path));
        return format!("clip-path:path('{}');", path.unwrap_or_default());
    }
    format!("border-radius:{};", corners(radii))
}

fn corners(radii: Radii) -> String {
    match radii.uniform() {
        Some(radius) => format!("{}px", n(radius)),
        None => radii.0.map(|radius| format!("{}px", n(radius))).join(" "),
    }
}

/// A plain stroke of a box as a border on an empty element.
fn border(item: &Item) -> Option<String> {
    let strokes = item.node.stroke_style()?;
    let [paint] = strokes.paints.as_slice() else {
        return None;
    };
    let Source::Solid { color: value } = &paint.source else {
        return None;
    };
    let shape = Shape::of(item)?;
    if paint.pattern.is_some() {
        return None;
    }
    let joined = strokes.join == ink_model::Join::Miter || strokes.align == StrokeAlign::Inside;
    let shaped = !strokes.dashes.is_empty() || !strokes.art.is_empty();
    if paint.blend != Blend::Normal || shaped || !joined {
        return None;
    }
    let out = strokes.outset();
    let [top, right, bottom, left] = strokes.widths;
    // Wider borders would push their own box larger.
    if left + right > item.local.width + out[1] + out[3]
        || top + bottom > item.local.height + out[0] + out[2]
    {
        return None;
    }
    let radius = match shape {
        Shape::Ellipse(_) => "border-radius:50%;".into(),
        Shape::Box(_, radii) if radii.is_smooth() => return None,
        Shape::Box(rect, radii) => {
            let radii = geometry::corner(rect, radii);
            if radii.max() <= 0. {
                String::new()
            } else {
                // Corners only follow one distance, so uneven outer strokes are traced instead.
                let even = out.iter().all(|side| *side == out[0]);
                if !even {
                    return None;
                }
                format!("border-radius:{};", corners(radii.grow(out[0])))
            }
        }
        Shape::Curves | Shape::Glyphs => return None,
    };
    let inset = out.map(|side| format!("{}px", n(-side))).join(" ");
    let widths = strokes
        .widths
        .map(|width| format!("{}px", n(width)))
        .join(" ");
    Some(format!(
        "<div style=\"position:absolute;inset:{inset};box-sizing:border-box;border-style:solid;\
         border-width:{widths};border-color:{};{radius}pointer-events:none\"></div>",
        color(value, paint.opacity),
    ))
}

/// The same gradient in CSS, or `None` for a slanted or stretched one it has no form for.
fn gradient(
    item: &Item,
    shape: GradientShape,
    handles: Transform,
    stops: &[Stop],
    opacity: f32,
) -> Option<String> {
    let (width, height) = (item.local.width, item.local.height);
    let (x, y) = (handles.tx, handles.ty);
    let along = (handles.sx, handles.ky);
    let across = (handles.kx, handles.sy);
    let (length, breadth) = (along.0.hypot(along.1), across.0.hypot(across.1));
    if length < 1e-3 || breadth < 1e-3 {
        return None;
    }
    let square = (along.0 * across.0 + along.1 * across.1).abs() < 1e-3 * length * breadth;
    let round = square && (length - breadth).abs() < 1e-3 * length;
    // CSS measures clockwise from the top.
    let angle = n(along.0.atan2(-along.1).to_degrees());
    let ramp = |at: &dyn Fn(f32) -> String| {
        stops
            .iter()
            .map(|stop| format!("{} {}", color(&stop.color, opacity), at(stop.offset)))
            .collect::<Vec<_>>()
            .join(",")
    };
    let percent = |offset: f32| format!("{}%", n(offset * 100.));
    match shape {
        GradientShape::Linear if square => {
            let unit = (along.0 / length, along.1 / length);
            let line = (width * unit.0).abs() + (height * unit.1).abs();
            let start = (x - width / 2.) * unit.0 + (y - height / 2.) * unit.1 + line / 2.;
            let stops = ramp(&|offset| format!("{}px", n(start + offset * length)));
            Some(format!("linear-gradient({angle}deg,{stops})"))
        }
        GradientShape::Radial => {
            let level = along.1.abs() < 1e-3 * length && across.0.abs() < 1e-3 * breadth;
            let turned = along.0.abs() < 1e-3 * length && across.1.abs() < 1e-3 * breadth;
            let (rx, ry) = match (level || round, turned) {
                (true, _) => (length, breadth),
                (_, true) => (breadth, length),
                _ => return None,
            };
            Some(format!(
                "radial-gradient({}px {}px at {}px {}px,{})",
                n(rx),
                n(ry),
                n(x),
                n(y),
                ramp(&percent),
            ))
        }
        GradientShape::Angular if round && along.0 * across.1 - along.1 * across.0 > 0. => {
            Some(format!(
                "conic-gradient(from {angle}deg at {}px {}px,{})",
                n(x),
                n(y),
                ramp(&percent),
            ))
        }
        GradientShape::Linear | GradientShape::Angular => None,
    }
}

/// Text with one plain color, which a browser can set itself. `bound` has attributes for text that
/// changes, which is always written like this.
fn live_text(item: &Item, effects: &[EffectKind], bound: Option<&str>) -> Option<String> {
    let block = item.text.as_ref()?;
    let node = &item.node;
    if bound.is_none() && node.text_path().is_some() {
        return None;
    }
    let fills = node.fills(item.local.width, item.local.height);
    let flat = match fills.as_slice() {
        [paint] if paint.blend == Blend::Normal && paint.pattern.is_none() => match &paint.source {
            Source::Solid { color: value } => Some(color(value, paint.opacity)),
            _ => None,
        },
        _ => None,
    };
    let plain = |shadow: &ShadowEffect| shadow.blend == Blend::Normal && shadow.spread == 0.;
    let decorated = node.stroke_style().is_some()
        || effects.iter().any(|effect| inner_shadow(effect).is_some())
        || !effects.iter().filter_map(drop_shadow).all(plain);
    if bound.is_none() && (decorated || !rich::is_live(item, effects)) {
        return None;
    }
    let value = match flat {
        Some(value) => value,
        None => bound.map(|_| main_color(&fills))?,
    };
    let type_ = &node.typography;
    let (top, height) = match (block.lines.first(), block.lines.last()) {
        (Some(first), Some(last)) => (
            first.top,
            (last.bottom - first.top) / block.lines.len() as f32,
        ),
        _ if bound.is_some() => (0., node.font_size * type_.line_height.unwrap_or(1.2)),
        _ => return Some(String::new()),
    };
    // Its drawn lines say nothing about where another text wraps.
    let space = if bound.is_some() && !node.hugs_text() {
        "pre-wrap;overflow-wrap:anywhere"
    } else {
        "pre"
    };
    let align = match type_.align {
        // Justified lines carry their own word spacing below.
        TextAlign::Start | TextAlign::Justify => "start",
        TextAlign::Left => "left",
        TextAlign::Center => "center",
        TextAlign::Right => "right",
    };
    let mut css = format!(
        "position:absolute;left:0;right:0;top:{}px;margin:0;white-space:{space};text-align:{align};\
         font-family:{};font-size:{}px;font-weight:{};line-height:{}px;color:{value};",
        n(top),
        rich::families(&node.font_family),
        n(node.font_size),
        node.font_weight,
        n(height),
    );
    if type_.italic {
        css.push_str("font-style:italic;");
    }
    if type_.letter_spacing != 0. {
        let _ = write!(css, "letter-spacing:{}px;", n(type_.letter_spacing));
    }
    let style = node.text_style();
    css.push_str(&rich::opentype(&style));
    let decoration = rich::decoration(&style);
    if decoration != "none" {
        let _ = write!(css, "text-decoration:{decoration};");
    }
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
            let _ = write!(css, "text-shadow:{};", shadows.join(","));
        }
    }
    let segments = node.segments();
    let lines: Vec<_> = block
        .lines
        .iter()
        .map(|line| {
            let shown = line.text.trim_end();
            let text = match bound {
                Some(_) => escape(shown),
                None => rich::line(&segments, &style, line.range.start, shown),
            };
            if line.word_spacing == 0. {
                return text;
            }
            let space = n(line.word_spacing);
            format!("<span style=\"word-spacing:{space}px\">{text}</span>")
        })
        .collect();
    let mut text = lines.join("<br>");
    if let Some(link) = &type_.link {
        text = format!(
            "<a href=\"{}\" style=\"color:inherit;text-decoration:{decoration}\">{text}</a>",
            escape(link)
        );
    }
    let bound = bound.unwrap_or_default();
    Some(format!(
        "<div{bound} style=\"{}\">{text}</div>",
        escape(&css)
    ))
}

/// The color that comes closest to several fills.
fn main_color(fills: &[Paint]) -> String {
    let colors = fills.iter().rev().filter_map(|paint| {
        let value = match &paint.source {
            Source::Solid { color } => color,
            Source::Gradient { stops, .. } => &stops.first()?.color,
            _ => return None,
        };
        Some(color(value, paint.opacity))
    });
    colors
        .into_iter()
        .next()
        .unwrap_or_else(|| "transparent".into())
}

fn color(value: &str, opacity: f32) -> String {
    let color = style::color(value);
    let bytes = color.to_color_u8();
    let (r, g, b) = (bytes.red(), bytes.green(), bytes.blue());
    let alpha = color.alpha() * opacity;
    if alpha >= 1. {
        format!("#{r:02X}{g:02X}{b:02X}")
    } else {
        format!("rgba({r},{g},{b},{})", n(alpha))
    }
}
