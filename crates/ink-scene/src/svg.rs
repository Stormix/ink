mod effects;
mod markup;
mod masks;
mod pattern;

pub(crate) use effects::{drop_shadow, inner_shadow, is_backdrop, layer_blur};
pub(crate) use markup::{escape, n, path_data};

use crate::{model::{self, Need}, 
    Item, Scene,
    export::{NO_EMOJI, Portable, SvgOptions, label},
    geometry, paint,
    patterns::Patterns,
    style,
    style::Shape,
};
use base64::{Engine as _, engine::general_purpose::STANDARD};
use effects::{is_inner, shadow};
use image::{ImageDecoder, ImageFormat, ImageReader, metadata::Orientation};
use ink_model::{
    Asset, Blend, Cap, Document, EffectKind, GradientShape, Join, Paint, Point, Ramp, Rect, Source,
    StrokeAlign, Strokes,
};
use markup::*;
use std::{
    collections::HashMap,
    fmt::Write,
    hash::{DefaultHasher, Hash, Hasher},
    io::Cursor,
};
use tiny_skia::{FillRule, Path, Transform};

/// Most pixels one embedded fallback may have. Larger ones are drawn at a lower scale.
const FALLBACK_PIXELS: f32 = 16_000_000.;

/// Writes one layer, or the whole document, as a standalone SVG with outlined text.
/// [`crate::portable_svg`] also reports what had to be flattened.
pub fn svg(document: &Document, scene: &Scene, id: Option<&str>) -> Result<String, String> {
    crate::export::portable_svg(document, scene, id.as_slice(), SvgOptions::default())
        .map(|portable| portable.markup)
}

pub(crate) fn write(
    document: &Document,
    scene: &Scene,
    (area, roots): (Rect, Vec<usize>),
    options: SvgOptions,
) -> Result<Portable, String> {
    let mut writer = Writer::new(document, scene, area, &roots, options);
    let mut body = if let Some(image) = writer.composite_image()? {
        image
    } else {
        let mut body = String::new();
        crate::with_stack(scene.depth, || {
            for index in &roots {
                let base = scene.items[*index]
                    .parent_index
                    .map_or(Transform::identity(), |parent| scene.items[parent].world);
                let mut pieces = Pieces::default();
                writer.layer(&mut pieces, *index);
                let _ = write!(body, "<g{}>{}</g>", transform(base), pieces.finish());
            }
        });
        if writer.blends(&roots) {
            // Without this, blending would reach the page the SVG is placed on.
            body = format!("<g style=\"isolation:isolate\">{body}</g>");
        }
        body
    };
    if let Some(trouble) = writer.trouble.take() {
        return Err(trouble);
    }
    if let Some([r, g, b]) = options.background {
        let fill = format!(" fill=\"#{r:02X}{g:02X}{b:02X}\"");
        body.insert_str(0, &rect_element(area, 0., &fill));
    }
    let [x, y, width, height] = [area.x, area.y, area.width, area.height].map(n);
    let defs = writer.take_defs();
    Ok(Portable {
        markup: format!(
            "<svg xmlns=\"http://www.w3.org/2000/svg\" \
             xmlns:xlink=\"http://www.w3.org/1999/xlink\" width=\"{width}\" height=\"{height}\" \
             viewBox=\"{x} {y} {width} {height}\">{defs}{body}</svg>"
        ),
        area,
        warnings: writer.warnings,
    })
}

pub(crate) struct Writer<'a> {
    document: &'a Document,
    scene: &'a Scene,
    area: Rect,
    roots: &'a [usize],
    options: SvgOptions,
    /// Keeps names apart when several exports end up in one page.
    pub prefix: String,
    count: usize,
    defs: String,
    images: HashMap<&'a str, String>,
    patterns: &'a Patterns,
    /// Names of the layers that patterns repeat.
    copies: HashMap<String, String>,
    /// How many patterns this is inside of.
    nested: usize,
    pub warnings: Vec<String>,
    /// Why a 3D model is missing.
    pub trouble: Option<String>,
}

/// Markup in paint order. A clip in SVG keeps its content from blending with what is behind it, so
/// a piece that blends gets a clip of its own that carries the blend mode.
#[derive(Default)]
pub(crate) struct Pieces {
    markup: String,
    /// The clip around everything here.
    clip: Option<Clip>,
    open: bool,
}

#[derive(Clone)]
struct Clip {
    name: String,
    shape: String,
    /// Moves the shape into the space of the layer being drawn.
    place: Transform,
    /// Cuts this clip, in the same space.
    outer: Option<Box<Clip>>,
}

impl Pieces {
    fn within(clip: Option<Clip>) -> Self {
        Self {
            clip,
            ..Self::default()
        }
    }

    fn put(&mut self, piece: &str, mode: Blend) {
        if piece.is_empty() {
            return;
        }
        if mode != Blend::Normal {
            self.close();
            let clip = self.clip_path();
            let _ = write!(self.markup, "<g{clip}{}>{piece}</g>", blend(mode));
            return;
        }
        if self.clip.is_some() && !self.open {
            let clip = self.clip_path();
            let _ = write!(self.markup, "<g{clip}>");
            self.open = true;
        }
        self.markup.push_str(piece);
    }

    /// Adds markup that already applies the clip to its own pieces.
    fn put_clipped(&mut self, piece: &str) {
        self.close();
        self.markup.push_str(piece);
    }

    fn clip_path(&self) -> String {
        let clip = self.clip.as_ref();
        clip.map_or_else(String::new, |clip| {
            format!(" clip-path=\"url(#{})\"", clip.name)
        })
    }

    fn close(&mut self) {
        if std::mem::take(&mut self.open) {
            self.markup.push_str("</g>");
        }
    }

    pub fn finish(mut self) -> String {
        self.close();
        self.markup
    }
}

/// How a source fills an outline without needing pixels.
enum Ink {
    Flat(String, f32),
    Server(String),
}

impl Ink {
    fn attribute(&self, property: &str) -> String {
        match self {
            Self::Flat(color, alpha) if *alpha < 1. => {
                format!(
                    " {property}=\"{color}\" {property}-opacity=\"{}\"",
                    n(*alpha)
                )
            }
            Self::Flat(color, _) => format!(" {property}=\"{color}\""),
            Self::Server(name) => format!(" {property}=\"url(#{name})\""),
        }
    }
}

impl<'a> Writer<'a> {
    pub fn new(
        document: &'a Document,
        scene: &'a Scene,
        area: Rect,
        roots: &'a [usize],
        options: SvgOptions,
    ) -> Self {
        let mut hash = DefaultHasher::new();
        (&document.id, document.revision, roots).hash(&mut hash);
        Self {
            document,
            scene,
            area,
            roots,
            options,
            prefix: format!("ink-{:08x}", hash.finish() as u32),
            count: 0,
            defs: String::new(),
            images: HashMap::new(),
            patterns: &scene.patterns,
            copies: HashMap::new(),
            nested: 0,
            warnings: Vec::new(),
            trouble: None,
        }
    }

    /// Definitions written since the last call.
    pub fn take_defs(&mut self) -> String {
        if self.defs.is_empty() {
            return String::new();
        }
        format!("<defs>{}</defs>", std::mem::take(&mut self.defs))
    }

    fn name(&mut self) -> String {
        self.count += 1;
        format!("{}-{}", self.prefix, self.count)
    }

    pub fn warn(&mut self, item: &Item, what: &str) {
        let warning = format!("{}: {what}", label(item));
        if !self.warnings.contains(&warning) {
            self.warnings.push(warning);
        }
    }

    fn layer(&mut self, out: &mut Pieces, index: usize) {
        let item = &self.scene.items[index];
        let node = &item.node;
        if !node.visible || node.opacity <= 0. {
            return;
        }
        let effects = item.effects();
        let blur = layer_blur(&effects);
        let silhouette = Shape::of(item).is_none() && effects.iter().any(is_inner);
        let finished = !node.appearance.finish().is_empty() || node.appearance.is_textured();
        let directional = paint::is_directional(node, &effects);
        let edges = item.has_edges();
        let flat = edges
            || finished
            || directional
            || (blur > 0. || silhouette) && !self.options.filters;
        let place = transform(item.placement());
        let id = escape(&node.id);
        if let Some(backdrop) = self.backdrop(index, &effects) {
            out.put(&format!("<g{place}>{backdrop}</g>"), Blend::Normal);
        }
        // Whatever blends in here has to reach past the clip around this layer.
        if !flat && out.clip.is_some() && self.blends_within(item) {
            let clip = out
                .clip
                .clone()
                .and_then(|clip| self.clip_inside(&clip, item));
            let mut pieces = Pieces::within(clip);
            self.body(&mut pieces, index, &effects);
            out.put_clipped(&format!("<g id=\"{id}\"{place}>{}</g>", pieces.finish()));
            return;
        }
        let mut finish = String::new();
        let content = if flat {
            // This already has the layer's opacity.
            self.warn(
                item,
                if edges {
                    "a glow, bevel or soft edge turned the layer into an image"
                } else {
                    "effects on the whole layer turned it into an image"
                },
            );
            self.flattened(index).unwrap_or_default()
        } else {
            finish.push_str(&opacity(node.opacity));
            if blur > 0. {
                let area = self.own_area(item);
                let name = self.filter(area, &gaussian(blur, ""));
                let _ = write!(finish, " filter=\"url(#{name})\"");
            }
            let mut pieces = Pieces::default();
            self.body(&mut pieces, index, &effects);
            pieces.finish()
        };
        out.put(
            &format!("<g id=\"{id}\"{place}{finish}>{content}</g>"),
            node.appearance.blend,
        );
    }

    fn body(&mut self, out: &mut Pieces, index: usize, effects: &[EffectKind]) {
        self.shaded(out, index, effects);
        for paint in paint::shader_effects(effects) {
            if let Some(piece) = self.shader_image(&self.scene.items[index], &paint) {
                out.put(&piece, paint.blend);
            }
        }
    }

    fn shaded(&mut self, out: &mut Pieces, index: usize, effects: &[EffectKind]) {
        let item = &self.scene.items[index];
        if paint::shadow_shape(item).is_some() {
            self.shape_shadows(out, item, effects);
            self.content(out, item, effects);
            return;
        }
        let shadows: Vec<_> = effects.iter().filter_map(drop_shadow).collect();
        // Without an outline of its own, a layer is lit along the edges of what is in it.
        let inner: Vec<_> = match Shape::of(item) {
            Some(_) => vec![],
            None => effects.iter().filter_map(inner_shadow).collect(),
        };
        if shadows.is_empty() && inner.is_empty() {
            self.content(out, item, effects);
            return;
        }
        if out.clip.is_some() && self.blends_within(item) {
            self.warn(
                item,
                "blending under this shadow can look different inside a clipped frame",
            );
        }
        // The shadows refer to the content, which therefore has to stay in one piece.
        let mut content = Pieces::default();
        self.content(&mut content, item, effects);
        let content = content.finish();
        if content.is_empty() {
            return;
        }
        let name = self.name();
        let cut = self.cut(item, effects);
        for shadow in shadows {
            let cast = self.content_shadow(index, shadow, &name);
            out.put(&clipped(&cast, cut.as_deref()), shadow.blend);
        }
        out.put(&format!("<g id=\"{name}\">{content}</g>"), Blend::Normal);
        for shadow in inner {
            let area = self.own_area(item);
            let filter = self.inner_filter(area, shadow);
            let lit = format!("<use xlink:href=\"#{name}\" filter=\"url(#{filter})\"/>");
            out.put(&lit, shadow.blend);
        }
    }

    fn content(&mut self, out: &mut Pieces, item: &Item, effects: &[EffectKind]) {
        self.fills(out, item, effects);
        if !item.node.clip {
            self.strokes(out, item);
        }
        self.children(out, item);
        if item.node.clip {
            self.strokes(out, item);
        }
    }

    fn children(&mut self, out: &mut Pieces, item: &Item) {
        if !(item.node.clip && item.overflows) {
            self.layers(out, item);
            return;
        }
        if item.children.is_empty() {
            return;
        }
        let shape = element(item, Shape::frame(item), "", false);
        let outer = out.clip.clone().map(Box::new);
        let clip = self.layer_clip(shape, Transform::identity(), outer);
        let mut pieces = Pieces::within(Some(clip));
        self.layers(&mut pieces, item);
        out.put_clipped(&pieces.finish());
    }

    fn layer_clip(&mut self, shape: String, place: Transform, outer: Option<Box<Clip>>) -> Clip {
        let cut = outer.as_ref().map_or_else(String::new, |outer| {
            format!(" clip-path=\"url(#{})\"", outer.name)
        });
        // Readers disagree on whether a transform on the clip also moves the clip that cuts it, so
        // the shape carries it.
        let moved = shape.replace("/>", &format!("{}/>", transform(place)));
        Clip {
            name: self.clip_with(&moved, &cut),
            shape,
            place,
            outer,
        }
    }

    /// A clip from around a layer, in the layer's own space.
    fn clip_inside(&mut self, clip: &Clip, item: &Item) -> Option<Clip> {
        let back = item.placement().invert()?;
        Some(if back.is_identity() {
            clip.clone()
        } else {
            self.moved_clip(clip, back)
        })
    }

    fn moved_clip(&mut self, clip: &Clip, back: Transform) -> Clip {
        let outer = clip.outer.as_ref();
        let outer = outer.map(|outer| Box::new(self.moved_clip(outer, back)));
        self.layer_clip(clip.shape.clone(), back.pre_concat(clip.place), outer)
    }

    /// Shader inputs and linear blends can depend on the entire backdrop.
    pub fn composite_image(&mut self) -> Result<Option<String>, String> {
        let mut pending = self.roots.to_vec();
        while let Some(index) = pending.pop() {
            let item = &self.scene.items[index];
            if !item.node.visible || item.node.opacity <= 0. {
                continue;
            }
            if self.scene.shaders.flatten(item) {
                self.warn(
                    item,
                    "the selection became an image to keep its shader appearance",
                );
            } else if edges_need_backdrop(item) {
                self.warn(
                    item,
                    "the selection became an image to keep its glow or soft edge",
                );
            } else if linear_blend(item) {
                self.warn(
                    item,
                    "the selection became an image to keep Linear Burn or Linear Dodge",
                );
            } else if self.mask_needs_pixels(item) {
                self.warn(
                    item,
                    "the selection became an image to keep blending or background effects with its mask",
                );
            } else {
                pending.extend_from_slice(&item.children);
                continue;
            }
            let area = self.area;
            let scale = self
                .scale(item, area)
                .min(32_766. / area.width.max(area.height));
            let (width, height) = paint::pixels(area, scale, f64::ceil)?;
            let pixels = paint::render(self.scene, self.roots, area, scale, width, height)?;
            let area = covered(area, &pixels, scale);
            return picture(&pixels, area, Transform::identity(), "")
                .map(Some)
                .ok_or_else(|| "Could not encode the blended image".into());
        }
        Ok(None)
    }

    /// Whether any of these layers blends with what is behind all of them.
    pub fn blends(&self, roots: &[usize]) -> bool {
        roots.iter().any(|index| {
            let item = &self.scene.items[*index];
            item.node.appearance.blend != Blend::Normal || self.blends_within(item)
        })
    }

    /// Whether anything in a layer blends with what is behind the layer itself.
    pub fn blends_within(&self, item: &Item) -> bool {
        let node = &item.node;
        let effects = item.effects();
        let isolated = node.opacity < 1.
            || node.appearance.blend != Blend::Normal
            || !node.appearance.finish().is_empty()
            || node.appearance.is_textured()
            || item.has_edges()
            || layer_blur(&effects) > 0.
            || paint::has_motion(node);
        if !node.visible || isolated {
            return false;
        }
        paint_blends(item, &effects).any(|blend| blend != Blend::Normal)
            || item.children.iter().any(|child| {
                let child = &self.scene.items[*child];
                child.node.visible
                    && (child.node.appearance.blend != Blend::Normal || self.blends_within(child))
            })
    }

    /// Everything a layer paints under its stroke and children, apart from content shadows.
    pub fn fills(&mut self, out: &mut Pieces, item: &Item, effects: &[EffectKind]) {
        let Some(shape) = Shape::of(item) else {
            for paint in paint::group_shaders(&item.node) {
                if let Some(piece) = self.shader_image(item, paint) {
                    out.put(&piece, paint.blend);
                }
            }
            return;
        };
        if item.text.as_ref().is_some_and(|text| text.unpainted > 0) {
            self.warn(item, NO_EMOJI);
        }
        let link = item
            .node
            .typography
            .link
            .as_deref()
            .filter(|_| matches!(shape, Shape::Glyphs));
        let mut pieces = Pieces::within(out.clip.clone());
        let is_tinted = style::tints(item).next().is_some();
        let filled = is_tinted.then(|| style::filled(item, shape));
        let body = |attributes: &str| match &filled {
            None => element(item, shape, attributes, false),
            Some(Some((path, rule))) => path_element(path, *rule, attributes, false),
            Some(None) => String::new(),
        };
        let mut fills = item.node.fills(item.local.width, item.local.height);
        if matches!(filled, Some(None)) {
            fills.clear();
        }
        for paint in fills {
            let fade = opacity(paint.opacity);
            let piece = match self.paint_ink(item, &paint) {
                Some(ink) => body(&(ink.attribute("fill") + &fade)),
                None => self
                    .pixels(item, &paint, &body(""), &fade)
                    .unwrap_or_default(),
            };
            pieces.put(&piece, paint.blend);
        }
        for (path, paint) in style::tints(item) {
            if let Some(ink) = self.ink(item, &paint.source) {
                let piece = path_element(path, FillRule::Winding, &ink.attribute("fill"), false);
                pieces.put(&piece, paint.blend);
            }
        }
        let pieces = pieces.finish();
        match link {
            Some(link) => {
                out.put_clipped(&format!("<a xlink:href=\"{}\">{pieces}</a>", escape(link)))
            }
            None => out.put_clipped(&pieces),
        }
        for effect in effects {
            if let EffectKind::InnerShadow(shadow) = effect {
                let shade = self.inner_shadow(item, shape, shadow).unwrap_or_default();
                out.put(&shade, shadow.blend);
            }
        }
    }

    pub fn strokes(&mut self, out: &mut Pieces, item: &Item) {
        let (Some(strokes), Some(shape)) = (item.node.stroke_style(), Shape::of(item)) else {
            return;
        };
        let native = native_line(shape, &strokes);
        // Traced once, and only for strokes that need it.
        let mut region = None;
        for paint in &strokes.paints {
            let fade = opacity(paint.opacity);
            let ink = self.paint_ink(item, paint);
            match (&ink, &native) {
                (Some(ink), Some(Line::Along(line))) => {
                    let attributes = ink.attribute("stroke") + &stroke_attributes(&strokes) + &fade;
                    // Ellipses and rectangles may start their dashes elsewhere than paths do.
                    let traced = !strokes.dashes.is_empty();
                    out.put(&element(item, *line, &attributes, traced), paint.blend);
                    continue;
                }
                (Some(ink), Some(Line::Whole)) => {
                    let attributes = ink.attribute("fill") + &fade;
                    out.put(&element(item, shape, &attributes, false), paint.blend);
                    continue;
                }
                _ => {}
            }
            let region = region.get_or_insert_with(|| self.stroke_region(item, &strokes));
            let Some((path, rule, clip)) = region else {
                return;
            };
            let piece = match ink {
                Some(ink) => path_element(path, *rule, &(ink.attribute("fill") + &fade), false),
                None => {
                    let shape = path_element(path, *rule, "", false);
                    self.pixels(item, paint, &shape, &fade).unwrap_or_default()
                }
            };
            out.put(&clipped(&piece, clip.as_deref()), paint.blend);
        }
    }

    /// The outline of a stroke, with the name of the clip it needs.
    fn stroke_region(
        &mut self,
        item: &Item,
        strokes: &Strokes,
    ) -> Option<(Path, FillRule, Option<String>)> {
        let outline = paint::stroke_outline(item, strokes)?;
        let (path, rule) = (outline.path, outline.rule);
        let clip = outline.clip.map(|clip| {
            if clip.inside {
                self.clip(&path_element(&clip.path, clip.rule, "", false))
            } else {
                self.clip_outside(&clip.path, geometry::from_path(&path))
            }
        });
        Some((path, rule, clip))
    }

    /// A paint SVG has a color or gradient for.
    fn ink(&mut self, item: &Item, source: &Source) -> Option<Ink> {
        let Source::Gradient {
            shape,
            from,
            to,
            side,
            stops,
            style: _,
        } = source
        else {
            return match source {
                Source::Solid { color } => {
                    let (color, alpha) = split(color);
                    Some(Ink::Flat(color, alpha))
                }
                _ => None,
            };
        };
        let style = source.gradient_style();
        let is_drawn = style.is_some_and(|style| style.diamond || !style.points.is_empty());
        if *shape == GradientShape::Angular || is_drawn {
            return None;
        }
        let mut handles = handles(item, [*from, *to, *side]);
        if handles.invert().is_none() {
            // A gradient squeezed to nothing shows its final color.
            let (color, alpha) = split(&stops.last()?.color);
            return Some(Ink::Flat(color, alpha));
        }
        let plain = style.map(|style| Ramp::new(stops, style, None).plain());
        let mut spread = "";
        if let Some(plain) = plain.as_ref().filter(|plain| plain.repeats) {
            handles = handles.pre_scale(plain.length, plain.length);
            spread = " spreadMethod=\"repeat\"";
        }
        let stops = plain.as_ref().map_or(stops, |plain| &plain.stops);
        let name = self.name();
        let (tag, line) = match shape {
            GradientShape::Radial => ("radialGradient", "cx=\"0\" cy=\"0\" r=\"1\""),
            _ => ("linearGradient", "x1=\"0\" y1=\"0\" x2=\"1\" y2=\"0\""),
        };
        let _ = write!(
            self.defs,
            "<{tag} id=\"{name}\" gradientUnits=\"userSpaceOnUse\"{spread} {line} \
             gradientTransform=\"{}\">{}</{tag}>",
            matrix(handles),
            ramp(stops),
        );
        Some(Ink::Server(name))
    }

    pub fn shader_image(&mut self, item: &Item, paint: &Paint) -> Option<String> {
        let shape = Shape::of(item).unwrap_or_else(|| Shape::frame(item));
        let clip = element(item, shape, "", false);
        self.pixels(item, paint, &clip, &opacity(paint.opacity))
    }

    /// Draws an image, or a gradient SVG has no element for, inside a clip.
    fn pixels(&mut self, item: &Item, paint: &Paint, clip: &str, fade: &str) -> Option<String> {
        let content = match &paint.source {
            source @ (Source::Image { .. } | Source::Shader { .. }) => {
                if let Source::Shader { shader } = source {
                    self.warn(item, crate::export::shader_warning(self.scene, shader));
                }
                let (asset, image, fit, crop) =
                    crate::image::placement(&self.scene.images, source)?;
                let (place, shown) = image.place(fit, crop, item.local.width, item.local.height);
                let (asset, _) = self.document.assets.get_key_value(asset)?;
                let source = self.image(asset)?;
                let picture = format!("<use xlink:href=\"#{source}\"{}/>", transform(place));
                if crop.is_some() && !geometry::covers(shown, item.frame()) {
                    let name = self.clip(&rect_element(shown, 0., ""));
                    format!("<g clip-path=\"url(#{name})\">{picture}</g>")
                } else {
                    picture
                }
            }
            source => {
                let scale = self.scale(item, item.frame());
                let size = [item.local.width, item.local.height];
                let drawn = match paint::prints(self.scene, self.patterns, item, source) {
                    Ok(prints) => {
                        model::picture(self.scene, source, size, scale, Need::Export, &prints)
                    }
                    Err(error) => Some(Err(error)),
                };
                let tile = match drawn {
                    Some(Ok(picture)) => picture.level(1.).0.clone(),
                    Some(Err(error)) => {
                        self.warn(item, &error);
                        self.trouble = Some(error);
                        return None;
                    }
                    None => paint::tile(item, source, scale)?,
                };
                let what = match source {
                    Source::Mesh { .. } => "mesh gradient became an image",
                    Source::Model { .. } => "3D model became an image",
                    Source::Gradient {
                        shape: GradientShape::Angular,
                        ..
                    } => "angular gradient became an image",
                    source => match source.gradient_style() {
                        Some(style) if style.diamond => "diamond gradient became an image",
                        _ => "gradient with free points became an image",
                    },
                };
                self.warn(item, what);
                picture(
                    &tile,
                    covered(item.frame(), &tile, scale),
                    Transform::identity(),
                    "",
                )?
            }
        };
        let name = self.clip(clip);
        Some(format!("<g clip-path=\"url(#{name})\"{fade}>{content}</g>"))
    }

    /// Defines an asset once, at its natural size.
    fn image(&mut self, id: &'a str) -> Option<String> {
        if let Some(name) = self.images.get(id) {
            return Some(name.clone());
        }
        let source = image_source(self.document, self.scene, id)?;
        let (width, height) = self.scene.images.get(id)?.size();
        let name = self.name();
        let _ = write!(
            self.defs,
            "<image id=\"{name}\" width=\"{width}\" height=\"{height}\" \
             preserveAspectRatio=\"none\" xlink:href=\"{source}\"/>"
        );
        self.images.insert(id, name.clone());
        Some(name)
    }

    fn clip(&mut self, shape: &str) -> String {
        self.clip_with(shape, "")
    }

    fn clip_with(&mut self, shape: &str, attributes: &str) -> String {
        let name = self.name();
        // Clips read their own fill rule property.
        let shape = shape.replace("fill-rule=", "clip-rule=");
        let _ = write!(
            self.defs,
            "<clipPath id=\"{name}\"{attributes}>{shape}</clipPath>"
        );
        name
    }

    /// Keeps what is outside a path, up to the edges of `area`.
    fn clip_outside(&mut self, path: &Path, area: Rect) -> String {
        let around = geometry::grow(geometry::union(area, geometry::from_path(path)), 1.);
        let [left, top, width, height] = [around.x, around.y, around.width, around.height].map(n);
        self.clip(&format!(
            "<path fill-rule=\"evenodd\" d=\"M{left} {top}h{width}v{height}h{}Z{}\"/>",
            -width,
            path_data(path),
        ))
    }

    fn filter(&mut self, area: Rect, steps: &str) -> String {
        let name = self.name();
        let [x, y, width, height] = [area.x, area.y, area.width, area.height].map(n);
        let _ = write!(
            self.defs,
            "<filter id=\"{name}\" filterUnits=\"userSpaceOnUse\" x=\"{x}\" y=\"{y}\" \
             width=\"{width}\" height=\"{height}\" color-interpolation-filters=\"sRGB\">{steps}\
             </filter>"
        );
        name
    }

    /// Everything the layer paints, in its own space.
    fn own_area(&self, item: &Item) -> Rect {
        let inverse = item.world.invert().unwrap_or_default();
        geometry::cover(inverse, item.reach)
    }

    /// Pixels per unit for a fallback of this size.
    fn scale(&mut self, item: &Item, area: Rect) -> f32 {
        let units = (area.width * area.height).max(1.);
        let most = (FALLBACK_PIXELS / units).sqrt();
        if most < 1. {
            let what = format!("too large for a sharp image, so it was drawn at {most:.2}×");
            self.warn(item, &what);
        }
        self.options.raster_scale.min(most)
    }
}

fn paint_blends<'a>(item: &Item, effects: &'a [EffectKind]) -> impl Iterator<Item = Blend> + 'a {
    let node = &item.node;
    let paints = node.fills(item.local.width, item.local.height);
    let strokes = node.stroke_style().map_or(vec![], |strokes| strokes.paints);
    paints
        .into_iter()
        .chain(strokes)
        .map(|paint| paint.blend)
        .chain(effects.iter().filter_map(shadow).map(|shadow| shadow.blend))
        .chain(paint::shader_effects(effects).map(|paint| paint.blend))
}

/// Whether a layer drawn on its own would lose how its glow blends or how its background fades.
fn edges_need_backdrop(item: &Item) -> bool {
    let look = &item.node.appearance;
    let mut glows = look.outer_glow.iter().chain(&look.inner_glow);
    glows.any(|glow| glow.shows() && glow.blend != Blend::Normal)
        || look.soft_edge.is_some_and(|edge| edge.shows()) && paint::is_frosted(&item.node)
}

pub(crate) fn linear_blend(item: &Item) -> bool {
    let linear = |blend| matches!(blend, Blend::LinearBurn | Blend::LinearDodge);
    linear(item.node.appearance.blend) || paint_blends(item, &item.node.effects()).any(linear)
}

/// How a stroke can be written without tracing its outline.
pub(crate) enum Line {
    /// Along this shape's edge, with the full width.
    Along(Shape),
    /// So wide that it covers the whole shape.
    Whole,
}

pub(crate) fn native_line(shape: Shape, strokes: &Strokes) -> Option<Line> {
    if !strokes.art.is_empty() {
        return None;
    }
    let width = strokes.uniform()?;
    let inside = strokes.align == StrokeAlign::Inside;
    match shape {
        Shape::Box(..) | Shape::Ellipse(_) if inside && shape.is_swallowed(width) => {
            Some(Line::Whole)
        }
        // Only the edge itself is exact, so the others are traced.
        Shape::Box(_, radii) if radii.is_smooth() && strokes.align != StrokeAlign::Center => None,
        // The middle of an inner stroke has no curve left where a corner is tighter than this.
        Shape::Box(rect, radii)
            if inside
                && geometry::corner(rect, radii)
                    .0
                    .iter()
                    .any(|radius| *radius > 0. && *radius < width / 2.) =>
        {
            None
        }
        Shape::Box(..) | Shape::Ellipse(_) => Some(Line::Along(shape.grow(match strokes.align {
            StrokeAlign::Inside => -width / 2.,
            StrokeAlign::Center => 0.,
            StrokeAlign::Outside => width / 2.,
        }))),
        Shape::Curves | Shape::Glyphs => {
            (strokes.align == StrokeAlign::Center).then_some(Line::Along(shape))
        }
    }
}

fn stroke_attributes(strokes: &Strokes) -> String {
    let mut out = format!(" fill=\"none\" stroke-width=\"{}\"", n(strokes.widest()));
    match strokes.cap {
        Cap::Butt => {}
        Cap::Round => out.push_str(" stroke-linecap=\"round\""),
        Cap::Square => out.push_str(" stroke-linecap=\"square\""),
    }
    match strokes.join {
        Join::Miter if strokes.miter == 4. => {}
        Join::Miter => {
            let _ = write!(out, " stroke-miterlimit=\"{}\"", n(strokes.miter));
        }
        Join::Round => out.push_str(" stroke-linejoin=\"round\""),
        Join::Bevel => out.push_str(" stroke-linejoin=\"bevel\""),
    }
    if !strokes.dashes.is_empty() {
        let dashes: Vec<_> = strokes
            .dashes
            .iter()
            .map(|dash| n(*dash).to_string())
            .collect();
        let _ = write!(out, " stroke-dasharray=\"{}\"", dashes.join(" "));
        if strokes.dash_offset != 0. {
            let _ = write!(out, " stroke-dashoffset=\"{}\"", n(strokes.dash_offset));
        }
    }
    out
}

/// Maps gradient space, where the line runs from (0, 0) to (1, 0), into the layer.
pub(crate) fn handles(item: &Item, points: [Point; 3]) -> Transform {
    let (width, height) = (item.local.width, item.local.height);
    let [from, to, side] = points.map(|point| (point.x * width, point.y * height));
    Transform::from_row(
        to.0 - from.0,
        to.1 - from.1,
        side.0 - from.0,
        side.1 - from.1,
        from.0,
        from.1,
    )
}

/// An asset as a data address. Photos that rely on orientation metadata are turned first, because
/// many readers ignore it.
pub(crate) fn image_source(document: &Document, scene: &Scene, id: &str) -> Option<String> {
    let asset = document.assets.get(id)?;
    if is_turned(asset) {
        return png_source(scene.images.get(id)?.level(1.).0);
    }
    let data = STANDARD.encode(&asset.data);
    Some(format!("data:{};base64,{data}", escape(&asset.mime)))
}

fn is_turned(asset: &Asset) -> bool {
    let turned = || {
        let format = ImageFormat::from_mime_type(&asset.mime)?;
        let mut decoder = ImageReader::with_format(Cursor::new(&asset.data[..]), format)
            .into_decoder()
            .ok()?;
        Some(decoder.orientation().ok()? != Orientation::NoTransforms)
    };
    turned().unwrap_or(false)
}
