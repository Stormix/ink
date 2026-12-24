//! HTML with inline styles. Boxes and type stay live, and anything CSS has no property for is an
//! inline SVG in the same place.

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
    Blend, Document, EffectKind, GradientShape, Paint, ShadowEffect, Source, Stop, StrokeAlign,
    TextAlign,
};
use std::fmt::Write;
use tiny_skia::Transform;

/// Writes layers as an HTML fragment with no scripts, classes or external files.
pub fn html(document: &Document, scene: &Scene, ids: &[&str]) -> Result<Portable, String> {
    let Selected {
        area,
        roots,
        mut warnings,
    } = selection(scene, ids)?;
    let mut page = Page {
        document,
        scene,
        svg: Writer::new(document, scene, area, &roots, SvgOptions::default()),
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
    crate::with_stack(scene.depth, || {
        for index in &roots {
            let place = scene.items[*index].world.post_translate(-area.x, -area.y);
            page.layer(&mut markup, *index, place);
        }
    });
    markup.push_str("</div>");
    warnings.append(&mut page.svg.warnings);
    Ok(Portable {
        markup,
        area,
        warnings,
    })
}

struct Page<'a> {
    document: &'a Document,
    scene: &'a Scene,
    svg: Writer<'a>,
}

impl Page<'_> {
    fn layer(&mut self, out: &mut String, index: usize, place: Transform) {
        let item = &self.scene.items[index];
        let node = &item.node;
        if !node.visible || node.opacity <= 0. {
            return;
        }
        let effects = node.effects();
        let shape = Shape::of(item);
        let position = position(item, place);
        if (place.has_skew() || place.has_scale()) && self.svg.blends_within(item) {
            self.svg.warn(
                item,
                "blending inside a turned layer can look different in HTML",
            );
        }
        self.backdrop(out, index, &effects, &position);

        let mut css = position;
        if node.opacity < 1. {
            let _ = write!(css, "opacity:{};", n(node.opacity));
        }
        if node.appearance.blend != Blend::Normal {
            let _ = write!(css, "mix-blend-mode:{};", node.appearance.blend.css());
        }
        css.push_str(&self.filters(item, &effects));

        let mut content = String::new();
        if let Some(text) = live_text(item, &effects) {
            content.push_str(&text);
        } else if let Some(own) = shape.and_then(|shape| self.box_style(item, shape, &effects)) {
            css.push_str(&own);
        } else if shape.is_some() {
            if matches!(shape, Some(Shape::Glyphs)) {
                self.svg.warn(
                    item,
                    "text became outlines to keep its fill, stroke or effects",
                );
            }
            let mut drawing = Pieces::default();
            self.svg.shape_shadows(&mut drawing, item, &effects);
            self.svg.fills(&mut drawing, item, &effects);
            content.push_str(&self.inline(item, &drawing.finish()));
        } else if effects.iter().any(|effect| inner_shadow(effect).is_some()) {
            self.svg.warn(item, "inner shadow on a group was left out");
        }

        if !node.clip {
            self.stroke(&mut content, item);
        }
        let clips = node.clip && item.overflows;
        if clips {
            let Shape::Box(_, radii) = Shape::frame(item) else {
                unreachable!("a frame is a box");
            };
            let _ = write!(
                content,
                "<div style=\"position:absolute;inset:0;overflow:hidden;{}\">",
                rounding(item, radii),
            );
        }
        for child in &item.children {
            let place = self.scene.items[*child].placement();
            self.layer(&mut content, *child, place);
        }
        if clips {
            content.push_str("</div>");
        }
        if node.clip {
            self.stroke(&mut content, item);
        }
        let _ = write!(out, "<div style=\"{}\">{content}</div>", escape(&css));
    }

    /// Goes before the layer, whose own opacity or blur would hide the background from it.
    fn backdrop(&mut self, out: &mut String, index: usize, effects: &[EffectKind], position: &str) {
        let item = &self.scene.items[index];
        if effects
            .iter()
            .any(|effect| matches!(effect, EffectKind::Glass(_)))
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
            Shape::Box(_, radii) => rounding(item, radii),
            Shape::Ellipse(_) => "border-radius:50%;".into(),
            Shape::Curves | Shape::Glyphs => return None,
        };
        let fills = item.node.fills(item.local.width, item.local.height);
        if fills.iter().any(|paint| paint.blend != Blend::Normal) {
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
            } => {
                let handles = handles(item, [*from, *to, *side]);
                gradient(item, *shape, handles, stops, paint.opacity).map(full)
            }
            Source::Image {
                asset, fit, crop, ..
            } if paint.opacity >= 1. => {
                let image = self.scene.images.get(asset)?;
                let (place, shown) = image.place(*fit, *crop, item.local.width, item.local.height);
                if crop.is_some() && !geometry::covers(shown, item.frame()) {
                    return None;
                }
                let (width, height) = image.size();
                Some(Background {
                    image: format!("url({})", image_source(self.document, self.scene, asset)?),
                    size: format!("{}px {}px", n(width * place.sx), n(height * place.sy)),
                    at: format!("{}px {}px", n(place.tx), n(place.ty)),
                })
            }
            Source::Image { .. } | Source::Mesh { .. } => None,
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
    let joined = strokes.join == ink_model::Join::Miter || strokes.align == StrokeAlign::Inside;
    if paint.blend != Blend::Normal || !strokes.dashes.is_empty() || !joined {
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

/// Text with one plain color, which a browser can set itself.
fn live_text(item: &Item, effects: &[EffectKind]) -> Option<String> {
    let block = item.text.as_ref()?;
    let node = &item.node;
    let fills = node.fills(item.local.width, item.local.height);
    let value = match fills.as_slice() {
        [paint] if paint.blend == Blend::Normal => match &paint.source {
            Source::Solid { color: value } => color(value, paint.opacity),
            _ => return None,
        },
        _ => return None,
    };
    let plain = |shadow: &ShadowEffect| shadow.blend == Blend::Normal && shadow.spread == 0.;
    if node.stroke_style().is_some()
        || effects.iter().any(|effect| inner_shadow(effect).is_some())
        || !effects.iter().filter_map(drop_shadow).all(plain)
    {
        return None;
    }
    let (Some(first), Some(last)) = (block.lines.first(), block.lines.last()) else {
        return Some(String::new());
    };
    let type_ = &node.typography;
    let align = match type_.align {
        // Justified lines carry their own word spacing below.
        TextAlign::Start | TextAlign::Justify => "start",
        TextAlign::Left => "left",
        TextAlign::Center => "center",
        TextAlign::Right => "right",
    };
    let families: Vec<_> = ink_model::families(&node.font_family)
        .map(|name| format!("'{}'", name.replace(['\\', '\''], "")))
        .chain(["sans-serif".into()])
        .collect();
    let mut css = format!(
        "position:absolute;left:0;right:0;top:{}px;margin:0;white-space:pre;text-align:{align};\
         font-family:{};font-size:{}px;font-weight:{};line-height:{}px;color:{value};",
        n(first.top),
        families.join(","),
        n(node.font_size),
        node.font_weight,
        n((last.bottom - first.top) / block.lines.len() as f32),
    );
    if type_.italic {
        css.push_str("font-style:italic;");
    }
    if type_.letter_spacing != 0. {
        let _ = write!(css, "letter-spacing:{}px;", n(type_.letter_spacing));
    }
    let decoration = match (type_.underline, type_.strikethrough) {
        (true, true) => "underline line-through",
        (true, false) => "underline",
        (false, true) => "line-through",
        (false, false) => "none",
    };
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
    let lines: Vec<_> = block
        .lines
        .iter()
        .map(|line| {
            let text = escape(line.text.trim_end());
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
    Some(format!("<div style=\"{}\">{text}</div>", escape(&css)))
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
