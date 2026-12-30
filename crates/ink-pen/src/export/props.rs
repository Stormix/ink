//! Writes one layer's own properties the way Pen names them.

use super::{Exporter, Target, flows, number, pen_script};
use crate::import::{corner_offset, is_placeholder};
use crate::source::Object;
use crate::{paint, shader_variables, stack};
use ink_model::*;
use serde_json::{Value, json};
use std::collections::BTreeSet;

/// One layer, with the variables that found a place in Pen.
struct Layer {
    node: Node,
    written: BTreeSet<String>,
}

/// Where Ink keeps the variables of one paint.
struct Paths {
    color: String,
    visible: String,
    inside: String,
}

impl Paths {
    fn listed(list: &str, index: usize) -> Self {
        Self {
            color: format!("{list}.{index}.source.color"),
            visible: format!("{list}.{index}.visible"),
            inside: format!("{list}.{index}.source"),
        }
    }
}

impl Exporter<'_> {
    /// Every property Pen has for this layer, including defaults, so two layers can be compared.
    /// `flex` says whether a row or column places it. `icon` holds its Pen source when available.
    pub(super) fn props(
        &mut self,
        node: &Node,
        key: &str,
        flex: bool,
        icon: Option<Object>,
    ) -> Result<Object, String> {
        let mut node = node.clone();
        let flex = flex && !node.flow.absolute;
        // Pen pivots on the corner, so automatic sizes must be resolved before converting.
        if let Some(item) = self.scene.get(key) {
            if item.settle_light(&mut node) {
                self.report.add(
                    "Pen has no shared light, so effects keep the direction they have now",
                    &node.name,
                );
            }
            if node.width_mode != Sizing::Fixed {
                node.width = item.local.width;
            }
            if node.height_mode != Sizing::Fixed {
                node.height = item.local.height;
            }
            if !flex {
                (node.x, node.y) = (item.local.x, item.local.y);
            }
            if node.flow.is_limited(0) {
                (node.width, node.width_mode) = (item.local.width, Sizing::Fixed);
            }
            if node.flow.is_limited(1) {
                (node.height, node.height_mode) = (item.local.height, Sizing::Fixed);
            }
        }
        let mut layer = Layer {
            node,
            written: BTreeSet::new(),
        };
        let mut out = Object::new();
        let node = &layer.node;
        // Import names a layer after its ID when it has no name.
        if key.rsplit('/').next() != Some(node.name.as_str()) {
            out.insert("name".into(), node.name.clone().into());
        }
        if !flex {
            let offset = corner_offset(node);
            out.insert("x".into(), number(node.x + offset.x));
            out.insert("y".into(), number(node.y + offset.y));
        }
        let turn = (-node.rotation).rem_euclid(360.);
        out.insert("rotation".into(), number(turn));
        out.insert("flipX".into(), node.flip_x.into());
        out.insert("flipY".into(), node.flip_y.into());
        out.insert("opacity".into(), number(node.opacity));
        let place = if node.flow.absolute {
            "absolute"
        } else {
            "auto"
        };
        out.insert("layoutPosition".into(), place.into());
        if self.target == Target::File {
            out.insert("theme".into(), json!(node.design.theme));
        }
        let visible = node.visible.into();
        out.insert("enabled".into(), self.bound(&mut layer, "visible", visible));
        let effects = self.effects(&mut layer);
        out.insert("effect".into(), effects);
        self.report_lost(&layer.node);

        if layer.node.kind == Kind::Group {
            let shader_fill = layer
                .node
                .appearance
                .fills
                .iter()
                .any(|paint| matches!(paint.source, Source::Shader { .. }));
            if shader_fill {
                out.insert("fill".into(), self.fills(&mut layer)?);
            }
            let node = &layer.node;
            if (node.has_fill() && !shader_fill)
                || node.stroke.is_some()
                || node.clip
                || node.radius > 0.
            {
                self.report.add(
                    "Pen groups have no fill, stroke, clip or corners",
                    &node.name,
                );
            }
            if node.layout.direction != Direction::Free {
                self.report.add(
                    "Pen groups have no layout, so positions stay fixed",
                    &node.name,
                );
            }
            self.report_bindings(&layer);
            return Ok(out);
        }

        if let Some(source) = icon {
            let fill = if layer.node.stroke.is_some() {
                let mut line = Object::new();
                self.strokes(&mut layer, &mut line)?;
                line.remove("stroke").unwrap_or_default()
            } else {
                self.fills(&mut layer)?
            };
            out.insert("fill".into(), fill);
            out.insert("width".into(), number(layer.node.width));
            out.insert("height".into(), number(layer.node.height));
            out.extend(source);
            self.report_bindings(&layer);
            return Ok(out);
        }

        let fills = self.fills(&mut layer)?;
        out.insert("fill".into(), fills);
        self.strokes(&mut layer, &mut out)?;
        let node = &layer.node;
        let fits = flows(node) || node.kind == Kind::Text;
        let bridge = self.target == Target::Bridge;
        let automatic = |mode: &str, value, fallback: Option<f32>| -> Value {
            match fallback.or(bridge.then_some(value)) {
                Some(size) => format!("{mode}({})", number(size)).into(),
                None => mode.into(),
            }
        };
        let size = |mode, value, fallback| match mode {
            Sizing::Fit if fits => automatic("fit_content", value, fallback),
            Sizing::Fill if flex => automatic("fill_container", value, fallback),
            _ => number(value),
        };
        let width = size(node.width_mode, node.width, node.flow.width_fallback);
        let height = size(node.height_mode, node.height, node.flow.height_fallback);
        out.insert("width".into(), width);
        out.insert("height".into(), height);
        match node.kind {
            Kind::Rectangle | Kind::Frame => self.corners(&mut layer, &mut out),
            Kind::Ellipse => {
                let arc = node.shape.arc.unwrap_or_default();
                out.insert("innerRadius".into(), number(arc.inner));
                out.insert("startAngle".into(), number(-arc.start));
                out.insert(
                    "sweepAngle".into(),
                    number(if node.shape.arc.is_some() {
                        -arc.sweep
                    } else {
                        360.
                    }),
                );
            }
            Kind::Path => path(node, &mut out),
            Kind::Text => self.text(&mut layer, &mut out),
            Kind::Group | Kind::Instance => {}
        }
        if layer.node.kind == Kind::Frame {
            self.layout(&mut layer, &mut out);
        }
        self.report_bindings(&layer);
        Ok(out)
    }

    /// The variable a property is bound to, or its value when Pen cannot bind it.
    fn bound(&self, layer: &mut Layer, path: &str, value: Value) -> Value {
        if self.target == Target::Bridge {
            return value;
        }
        let name = layer.node.design.bindings.get(path);
        match name.and_then(|name| self.design.variable(name)) {
            Some(name) => {
                layer.written.insert(path.to_owned());
                format!("${name}").into()
            }
            None => value,
        }
    }

    fn report_bindings(&mut self, layer: &Layer) {
        let bindings = layer.node.design.bindings.keys();
        for path in bindings.filter(|path| !layer.written.contains(*path)) {
            self.report.add(
                format!("Variables for {path} became fixed values"),
                &layer.node.name,
            );
        }
    }

    fn report_lost(&mut self, node: &Node) {
        let lost = [
            (
                node.appearance.headroom.is_some_and(|stops| stops > 0.),
                "Pen has no HDR brightness",
            ),
            (
                node.appearance.color_space.is_some(),
                "Pen has no Display P3 layers, so colors look less vivid",
            ),
            (
                node.appearance.blend != Blend::Normal,
                "Pen has no blend mode for whole layers",
            ),
            (
                node.appearance.has_edges(),
                "Pen has no glows, bevels or soft edges",
            ),
            (
                !node.appearance.finish().is_empty(),
                "Pen has no colour adjustments, fades or dissolves",
            ),
            (
                node.appearance.is_textured(),
                "Pen has no noise or rough edges",
            ),
            (
                node.flow.include_stroke,
                "Pen leaves strokes out of the layout",
            ),
            (
                node.flow.is_limited(0) || node.flow.is_limited(1),
                "Layers with a smallest or largest size keep the size they have",
            ),
            (
                node.script.is_some()
                    && (self.target == Target::Bridge || pen_script(node).is_none()),
                "Generated layers became ordinary layers",
            ),
        ];
        let look = &node.appearance;
        let paints = look.fills.iter().chain(&look.stroke.paints);
        let lighter = paints
            .filter_map(|paint| match &paint.source {
                Source::Shader { shader } => Some(shader),
                _ => None,
            })
            .chain(look.effects.iter().filter_map(|effect| match &effect.kind {
                EffectKind::Shader(shader) => Some(shader),
                _ => None,
            }))
            .any(|shader| shader.detail != ShaderDetail::Full);
        if lighter {
            self.report
                .add("Pen draws every shader at full detail", &node.name);
        }
        for (_, message) in lost.into_iter().filter(|(lost, _)| *lost) {
            self.report.add(message, &node.name);
        }
    }

    fn corners(&mut self, layer: &mut Layer, out: &mut Object) {
        let node = &layer.node;
        let is_round = node.radius > 0. || node.shape.corners.is_some();
        if node.shape.smoothing > 0. && is_round && node.shape.polygon.is_none() {
            self.report
                .add("Pen has no corner smoothing, so corners became plain arcs", &node.name);
        }
        if let Some(polygon) = node.shape.polygon.filter(|_| node.kind == Kind::Rectangle) {
            out.insert("polygonCount".into(), polygon.sides.into());
        } else if let Some(corners) = node.shape.corners {
            let corners: Vec<Value> = corners
                .into_iter()
                .enumerate()
                .map(|(index, radius)| {
                    self.bound(layer, &format!("shape.corners.{index}"), number(radius))
                })
                .collect();
            out.insert("cornerRadius".into(), corners.into());
            return;
        }
        let radius = number(node.radius);
        let radius = self.bound(layer, "radius", radius);
        out.insert("cornerRadius".into(), radius);
    }

    fn layout(&mut self, layer: &mut Layer, out: &mut Object) {
        let align = |align| match align {
            Align::Start => "start",
            Align::Center => "center",
            Align::End => "end",
            Align::SpaceBetween => "space_between",
            Align::SpaceAround => "space_around",
        };
        let layout = layer.node.layout.clone();
        let direction = match layout.direction {
            _ if layout.direction != Direction::Free && !flows(&layer.node) => {
                self.report.add(
                    "Wrapping rows and grids keep their positions only",
                    &layer.node.name,
                );
                "none"
            }
            Direction::Free | Direction::Grid => "none",
            Direction::Row => "horizontal",
            Direction::Column => "vertical",
        };
        let clip = layer.node.clip.into();
        out.insert("clip".into(), self.bound(layer, "clip", clip));
        out.insert("layout".into(), direction.into());
        let gap = self.bound(layer, "layout.gap", number(layout.gap));
        out.insert("gap".into(), gap);
        let whole = self.bound(layer, "layout.padding", Value::Null);
        let padding = if whole.is_null() {
            let sides = layout.padding.into_iter().enumerate();
            sides
                .map(|(side, value)| {
                    self.bound(layer, &format!("layout.padding.{side}"), number(value))
                })
                .collect()
        } else {
            whole
        };
        out.insert("padding".into(), padding);
        out.insert("justifyContent".into(), align(layout.justify).into());
        let across = match layout.align {
            Align::SpaceBetween | Align::SpaceAround => {
                self.report
                    .add("Spaced cross alignment became start", &layer.node.name);
                Align::Start
            }
            other => other,
        };
        out.insert("alignItems".into(), align(across).into());
        if let Some(slot) = &layer.node.design.slot
            && self.target == Target::File
        {
            let known: Vec<&String> = slot
                .suggestions
                .iter()
                .filter(|id| self.document.nodes.get(*id).is_some_and(|n| n.component))
                .collect();
            out.insert("slot".into(), json!(known));
        }
    }

    fn text(&mut self, layer: &mut Layer, out: &mut Object) {
        let node = layer.node.clone();
        if node.text_path().is_some() {
            self.report
                .add("Pen has no text on a path, so it became straight", &node.name);
        }
        let style = &node.typography;
        let growth = match (node.width_mode, node.height_mode) {
            (Sizing::Fit, Sizing::Fit) => "auto",
            (Sizing::Fixed | Sizing::Fill, Sizing::Fit) => "fixed-width",
            _ => "fixed-width-height",
        };
        out.insert("textGrowth".into(), growth.into());
        out.insert("content".into(), node.text.clone().into());
        let mut list = families(&node.font_family);
        let family = list.next().unwrap_or("Inter");
        if list.next().is_some() {
            self.report.add(
                "Pen takes one font per layer, so the fallback fonts were left out",
                &node.name,
            );
        }
        let family = self.bound(layer, "font_family", family.into());
        out.insert("fontFamily".into(), family);
        let size = self.bound(layer, "font_size", number(node.font_size));
        out.insert("fontSize".into(), size);
        out.insert("fontWeight".into(), node.font_weight.to_string().into());
        let slant = if style.italic { "italic" } else { "normal" };
        out.insert("fontStyle".into(), slant.into());
        let space = number(style.letter_spacing);
        let space = self.bound(layer, "typography.letter_spacing", space);
        out.insert("letterSpacing".into(), space);
        let line = number(style.line_height.unwrap_or(0.));
        let line = self.bound(layer, "typography.line_height", line);
        out.insert("lineHeight".into(), line);
        let align = match style.align {
            TextAlign::Start | TextAlign::Left => "left",
            TextAlign::Center => "center",
            TextAlign::Right => "right",
            TextAlign::Justify => "justify",
        };
        out.insert("textAlign".into(), align.into());
        let align = match style.vertical_align {
            VerticalAlign::Top => "top",
            VerticalAlign::Middle => "middle",
            VerticalAlign::Bottom => "bottom",
        };
        out.insert("textAlignVertical".into(), align.into());
        if style.underline || style.strikethrough || style.link.is_some() || node.stroke.is_some() {
            self.report.add(
                "Pen drops strokes, underlines, strikethrough and links on text",
                &node.name,
            );
        }
        if !style.spans.is_empty() {
            self.report.add(
                "Pen has one style per text, so words with their own became plain",
                &node.name,
            );
        }
        if !style.lists.is_empty() {
            self.report.add(
                "Pen has no lists, so their markers and indents were left out",
                &node.name,
            );
        }
        if style.small_caps || !style.axes.is_empty() || !style.features.is_empty() {
            self.report.add(
                "Pen has no small caps, font axes or OpenType features, so they were left out",
                &node.name,
            );
        }
        if style.paragraph_spacing > 0. && node.text.contains('\n') {
            self.report.add(
                "Pen has no paragraph spacing, so it was left out",
                &node.name,
            );
        }
    }

    // Paint

    fn fills(&mut self, layer: &mut Layer) -> Result<Value, String> {
        let node = &layer.node;
        let paints = stack::fills(node, node.width, node.height);
        let own = usize::from(node.fill.is_some());
        let mut out = Vec::with_capacity(paints.len());
        for (index, paint) in paints.iter().enumerate() {
            let paths = match index.checked_sub(own) {
                Some(index) => Paths::listed("appearance.fills", index),
                None => Paths {
                    color: "fill".into(),
                    visible: "appearance.fill.visible".into(),
                    inside: "fill".into(),
                },
            };
            out.push(self.paint(layer, paint, &paths)?);
        }
        Ok(short(out))
    }

    fn strokes(&mut self, layer: &mut Layer, out: &mut Object) -> Result<(), String> {
        let node = layer.node.clone();
        let dropped = node.kind == Kind::Text && self.target == Target::File;
        let Some(stroke) = node.stroke.as_ref().filter(|_| !dropped) else {
            out.insert("stroke".into(), json!([]));
            return Ok(());
        };
        let style = &node.appearance.stroke;
        let own = usize::from(style.base.visible || style.paints.is_empty());
        let mut paints = Vec::new();
        for (index, paint) in stack::strokes(&node).iter().enumerate() {
            let paths = match index.checked_sub(own) {
                Some(index) => Paths::listed("appearance.stroke.paints", index),
                None => Paths {
                    color: "stroke.color".into(),
                    visible: "appearance.stroke.base.visible".into(),
                    inside: String::new(),
                },
            };
            paints.push(self.paint(layer, paint, &paths)?);
        }
        out.insert("stroke".into(), short(paints));
        let boxed = matches!(node.kind, Kind::Frame | Kind::Rectangle);
        let width = match style.sides.filter(|_| boxed) {
            Some(sides) => {
                let mut own = Object::new();
                for (index, side) in ["top", "right", "bottom", "left"].into_iter().enumerate() {
                    let path = format!("appearance.stroke.sides.{index}");
                    let width = self.bound(layer, &path, number(sides[index]));
                    own.insert(side.into(), width);
                }
                own.into()
            }
            None => self.bound(layer, "stroke.width", number(stroke.width)),
        };
        out.insert("strokeWidth".into(), width);
        let align = match node.stroke_align() {
            StrokeAlign::Inside => "inner",
            StrokeAlign::Center => "center",
            StrokeAlign::Outside => "outer",
        };
        out.insert("strokeAlignment".into(), align.into());
        let cap = match style.cap {
            Cap::Butt => "butt",
            Cap::Round => "round",
            Cap::Square => "square",
        };
        out.insert("strokeLinecap".into(), cap.into());
        let join = match style.join {
            Join::Miter => "miter",
            Join::Round => "round",
            Join::Bevel => "bevel",
        };
        out.insert("strokeLinejoin".into(), join.into());
        if self.target == Target::File {
            let dashes: Vec<Value> = style.dashes.iter().map(|dash| number(*dash)).collect();
            out.insert("strokeDash".into(), dashes.into());
            if style.dash_offset != 0. && !style.dashes.is_empty() {
                self.report
                    .add("Dashes start at their first dash", &node.name);
            }
        } else if !style.dashes.is_empty() {
            self.report.add("Dashed strokes became solid", &node.name);
        }
        if !style.art().is_empty() {
            self.report.add(
                "Pen has no width profiles, brushes, arrowheads or wiggle, so strokes became even",
                &node.name,
            );
        }
        Ok(())
    }

    fn paint(&mut self, layer: &mut Layer, paint: &Paint, paths: &Paths) -> Result<Value, String> {
        let visible = self.bound(layer, &paths.visible, paint.visible.into());
        if paint.pattern.is_some() {
            self.report.add(
                "Pen has no layer patterns, so the copy shows the paint under them",
                &layer.node.name,
            );
        }
        let mut out = match &paint.source {
            Source::Solid { color } => {
                let fixed = paint::faded(color, paint.opacity);
                let color = if paint.opacity < 1. {
                    fixed.into()
                } else {
                    self.bound(layer, &paths.color, fixed.into())
                };
                if visible == json!(true) && paint.blend == Blend::Normal {
                    return Ok(color);
                }
                json!({ "type": "color", "color": color })
            }
            Source::Gradient {
                shape,
                from,
                to,
                side,
                stops,
                style: _,
            } => {
                if paint.source.gradient_style().is_some() {
                    self.report.add(
                        "Pen mixes gradients in sRGB, without repeats, diamonds, free points or dithering",
                        &layer.node.name,
                    );
                }
                self.gradient(layer, *shape, [*from, *to, *side], stops, paths)
            }
            Source::Mesh { mesh } => self.mesh(layer, mesh, paths),
            Source::Model { .. } => {
                self.report.missing(
                    "Pen has no 3D models, so the copy leaves them out",
                    &layer.node.name,
                );
                return Ok("#00000000".into());
            }
            Source::Shader { shader } => {
                let mut out = self.shader(shader);
                let place = format!("{}.shader", paths.inside);
                self.shader_names(layer, &mut out, shader, &place);
                out
            }
            Source::Image {
                asset,
                fit,
                crop,
                link,
                poster,
            } => {
                let picture = self.document.assets.get(asset);
                let is_video = picture.is_some_and(|asset| ink_model::is_video_mime(&asset.mime));
                let asset = match poster {
                    _ if !is_video => asset,
                    Some(poster) => {
                        self.report.add(
                            "Pen has no video fills, so the copy shows their still image",
                            &layer.node.name,
                        );
                        poster
                    }
                    None => {
                        self.report.missing(
                            "Pen has no video fills, and these have no still image to show",
                            &layer.node.name,
                        );
                        return Ok("#00000000".into());
                    }
                };
                let unread = link
                    .as_ref()
                    .filter(|_| picture.is_some_and(is_placeholder));
                let url = match unread {
                    Some(Link::Web { url }) => url,
                    Some(Link::File { path }) => path,
                    None => {
                        self.shown.insert(asset.clone());
                        self.urls
                            .get(asset)
                            .ok_or_else(|| format!("Missing image {asset}"))?
                    }
                };
                if unread.is_some() {
                    self.report.missing(
                        "These images were never loaded, so the copy points to their original place",
                        &format!("{} ({url})", layer.node.name),
                    );
                }
                let mode = match fit {
                    ImageFit::Cover => "cover",
                    ImageFit::Contain => "contain",
                    ImageFit::Stretch => "stretch",
                };
                let mut out = json!({ "type": "image", "url": url, "mode": mode });
                if let Some(crop) = crop {
                    let matrix = crop.matrix();
                    out["transform"] = matrix.map(|value| number(value + 0.)).to_vec().into();
                }
                out
            }
        };
        if visible != json!(true) || out.get("enabled").is_some() {
            out["enabled"] = visible;
        }
        let opacity = if matches!(paint.source, Source::Solid { .. }) {
            1.
        } else {
            paint.opacity
        };
        mix(&mut out, opacity, paint.blend);
        Ok(out)
    }

    fn shader_image(&mut self, image: &mut Value, asset: &str) {
        let Some(url) = self.urls.get(asset) else {
            return;
        };
        match paint::shader_image_url(image) {
            Some(source) if source.starts_with("data:") => return,
            None if !image.is_null() => return,
            _ => {}
        }
        self.shown.insert(asset.to_owned());
        if image.is_object() {
            image["url"] = url.clone().into();
        } else {
            *image = url.clone().into();
        }
    }

    /// Writes the variables that settings follow, where Pen accepts one of that type.
    fn shader_names(&self, layer: &mut Layer, out: &mut Value, shader: &Shader, place: &str) {
        for (setting, kind) in shader_variables::accepted(shader) {
            let path = format!("{place}.pen.uniforms.{setting}");
            let variable = layer.node.design.bindings.get(&path);
            let variable = variable.and_then(|name| self.document.design.variables.get(name));
            if variable.is_none_or(|variable| variable.kind != kind) {
                continue;
            }
            let reference = self.bound(layer, &path, Value::Null);
            if reference.is_null() {
                continue;
            }
            let slot = &mut out["uniforms"][&setting];
            if slot.get("value").is_some() {
                slot["value"] = reference;
            } else {
                *slot = reference;
            }
        }
    }

    fn shader(&mut self, shader: &Shader) -> Value {
        let mut out = shader.pen();
        if let Some(source) = &shader.linked_code {
            let url = self.sources.entry(source.clone()).or_insert_with(|| {
                let mut n = self.fragments.len() + 1;
                let id = loop {
                    let id = format!("shader-{n}");
                    if !self.urls.contains_key(&id) && !self.fragments.contains_key(&id) {
                        break id;
                    }
                    n += 1;
                };
                let asset = Asset {
                    mime: "text/x-glsl".into(),
                    data: source.as_bytes().into(),
                };
                let url = (self.asset_url)(&id, &asset);
                self.fragments.insert(id, asset);
                url
            });
            out["url"] = url.clone().into();
        }
        if let Some(asset) = &shader.fallback {
            self.shader_image(&mut out["fallback"], asset);
        }
        if let Some(asset) = &shader.mask
            && paint::alpha_mask(&out)
        {
            self.shader_image(&mut out["mask"], asset);
        }
        if !shader.image_uniforms.is_empty() {
            for (name, image) in shader.image_uniforms.iter().zip(&shader.images) {
                if let Some(id) = image {
                    self.shader_image(&mut out["uniforms"][name], id);
                }
            }
            return out;
        }
        if !shader.images.is_empty() && out.get("images").is_none() {
            out["images"] = json!([]);
        }
        if let Some(Value::Array(images)) = out.get_mut("images") {
            for (index, asset) in shader.images.iter().enumerate() {
                if let Some(asset) = asset {
                    if index >= images.len() {
                        images.resize(index + 1, Value::Null);
                    }
                    self.shader_image(&mut images[index], asset);
                }
            }
        }
        out
    }

    fn gradient(
        &mut self,
        layer: &mut Layer,
        shape: GradientShape,
        points: [Point; 3],
        stops: &[Stop],
        paths: &Paths,
    ) -> Value {
        let (center, [width, height], turn, exact) = paint::from_handles(shape, points);
        if !exact {
            self.report
                .add("Slanted gradients were straightened", &layer.node.name);
        }
        let kind = match shape {
            GradientShape::Linear => "linear",
            GradientShape::Radial => "radial",
            GradientShape::Angular => "angular",
        };
        let colors: Vec<Value> = stops
            .iter()
            .enumerate()
            .map(|(index, stop)| {
                let path = format!("{}.stops.{index}.color", paths.inside);
                let color = self.bound(layer, &path, json!(stop.color));
                json!({ "color": color, "position": number(stop.offset) })
            })
            .collect();
        json!({
            "type": "gradient",
            "gradientType": kind,
            "center": { "x": number(center.x), "y": number(center.y) },
            "size": { "width": number(width), "height": number(height) },
            "rotation": number(turn),
            "colors": colors,
        })
    }

    fn mesh(&mut self, layer: &mut Layer, mesh: &Mesh, paths: &Paths) -> Value {
        let colors: Vec<Value> = mesh
            .points
            .iter()
            .enumerate()
            .map(|(index, point)| {
                let path = format!("{}.mesh.points.{index}.color", paths.inside);
                self.bound(layer, &path, json!(point.color))
            })
            .collect();
        let points: Vec<Value> = mesh
            .points
            .iter()
            .map(|point| {
                let origin = point.position;
                let mut out = Object::new();
                out.insert(
                    "position".into(),
                    json!([number(origin.x), number(origin.y)]),
                );
                // Pen draws its own curve for a missing handle, so straight ends are spelled out.
                for (key, handle) in [
                    ("leftHandle", point.left),
                    ("rightHandle", point.right),
                    ("topHandle", point.up),
                    ("bottomHandle", point.down),
                ] {
                    let handle = handle.unwrap_or(origin);
                    let offset = [handle.x - origin.x, handle.y - origin.y];
                    out.insert(key.into(), offset.map(number).to_vec().into());
                }
                out.into()
            })
            .collect();
        json!({
            "type": "mesh_gradient",
            "columns": mesh.columns + 1,
            "rows": mesh.rows + 1,
            "colors": colors,
            "points": points,
        })
    }

    fn effects(&mut self, layer: &mut Layer) -> Value {
        let own = usize::from(layer.node.shadow.is_some());
        let list = stack::effects(&layer.node);
        let blur = layer.node.appearance.motion_blur;
        if blur.is_some_and(|blur| blur.shows()) {
            self.report.add("Pen has no motion blur", &layer.node.name);
        }
        let mut out = Vec::with_capacity(list.len());
        for (index, effect) in list.iter().enumerate() {
            let (inside, visible) = match index.checked_sub(own) {
                Some(index) => {
                    let place = format!("appearance.effects.{index}");
                    (format!("{place}.kind"), format!("{place}.visible"))
                }
                None => ("shadow".to_owned(), "appearance.shadow.visible".to_owned()),
            };
            let name = layer.node.name.clone();
            let mut bound = |this: &Self, part: &str, value: Value| {
                this.bound(layer, &format!("{inside}.{part}"), value)
            };
            if let EffectKind::LayerBlur(blur) | EffectKind::BackdropBlur(blur) = &effect.kind
                && blur.ramp().is_some()
            {
                self.report.add("Pen blurs have the same radius everywhere", &name);
            }
            let mut value = match &effect.kind {
                EffectKind::Shader(shader) => {
                    let mut out = self.shader(shader);
                    self.shader_names(layer, &mut out, shader, &inside);
                    mix(&mut out, shader.opacity, shader.blend);
                    out
                }
                EffectKind::DropShadow(shadow) | EffectKind::InnerShadow(shadow) => {
                    if shadow.spread != 0. {
                        self.report.add("Pen shadows have no spread", &name);
                    }
                    let color = if shadow.opacity < 1. {
                        json!(paint::faded(&shadow.color, shadow.opacity))
                    } else {
                        bound(self, "color", json!(shadow.color))
                    };
                    let inner = matches!(effect.kind, EffectKind::InnerShadow(_));
                    let mut out = json!({
                        "type": "shadow",
                        "shadowType": if inner { "inner" } else { "outer" },
                        "offset": {
                            "x": bound(self, "x", number(shadow.x)),
                            "y": bound(self, "y", number(shadow.y)),
                        },
                        "blur": bound(self, "blur", number(shadow.blur)),
                        "color": color,
                    });
                    if shadow.blend != Blend::Normal {
                        out["blendMode"] = paint::blend_to_pen(shadow.blend).into();
                    }
                    out
                }
                EffectKind::LayerBlur(blur) => json!({
                    "type": "blur",
                    "radius": bound(self, "radius", number(blur.radius)),
                }),
                EffectKind::BackdropBlur(blur) => json!({
                    "type": "background_blur",
                    "radius": bound(self, "radius", number(blur.radius)),
                }),
                EffectKind::Glass(glass) => {
                    self.report
                        .add("Pen lights the rim of glass in its own way", &name);
                    if glass.color_split > 0. {
                        self.report.add("Pen glass has no colour split", &name);
                    }
                    json!({
                        "type": "glass",
                        "tint": bound(self, "tint", json!(glass.tint)),
                        "refraction": number(glass.refraction * glass.depth),
                        "depth": bound(self, "depth", number(glass.depth)),
                        "blur": bound(self, "frost", number(glass.frost)),
                    })
                }
            };
            let visible = self.bound(layer, &visible, effect.visible.into());
            if visible != json!(true) || value.get("enabled").is_some() {
                value["enabled"] = visible;
            }
            out.push(value);
        }
        out.into()
    }
}

/// A shader carries its original Pen fields, even after an edit restores a default.
fn mix(out: &mut Value, opacity: f32, blend: Blend) {
    let original = out
        .get("blendMode")
        .and_then(Value::as_str)
        .and_then(paint::blend_from_pen);
    if blend != original.unwrap_or_default() {
        out["blendMode"] = paint::blend_to_pen(blend).into();
    }
    let original = out.get("opacity").and_then(Value::as_f64).unwrap_or(1.) as f32;
    if opacity != original {
        out["opacity"] = number(opacity);
    }
}

/// A single plain color needs no list.
fn short(mut paints: Vec<Value>) -> Value {
    if matches!(paints.as_slice(), [Value::String(_)]) {
        return paints.remove(0);
    }
    paints.into()
}

fn path(node: &Node, out: &mut Object) {
    out.insert("geometry".into(), ink_paths::to_svg(&node.path).into());
    let view = node.view_box.unwrap_or(Rect {
        x: 0.,
        y: 0.,
        width: node.width,
        height: node.height,
    });
    // A line has no area to map, and Pen then measures the geometry itself.
    if view.width > 0. && view.height > 0. {
        let view = [view.x, view.y, view.width, view.height].map(number);
        out.insert("viewBox".into(), json!(view));
    }
    let rule = if node.even_odd { "evenodd" } else { "nonzero" };
    out.insert("fillRule".into(), rule.into());
}
