//! Describes layers of a page that began in Ink, with everything that Figma can show of them.
//!
//! Figma has no version of such a page yet, so a whole design goes there and not only simple
//! layers. What Figma has nothing like becomes a drawing, or is left out and listed.

use super::merge::{at, copy, near, subtree, value};
use super::outgoing::{changes, label, rows, side, solid, words};
use crate::{paint, place, stack};
use base64::{Engine as _, engine::general_purpose::STANDARD};
use ink_model as ink;
use ink_model::{
    Blend, Direction, Document, EffectKind, GradientShape, Kind, Node, Sizing, Source,
};
use ink_scene::{SvgOptions, portable_svg, resolve_isolated};
use kurbo::{Affine, PathEl, Shape};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};

/// A layer the way it went to Figma.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Given {
    raw: Node,
    /// With the values of its variables and styles.
    drawn: Node,
    /// What Figma didn't get, in the words of [`label`].
    lost: BTreeSet<String>,
}

/// A value that is written in one way here and in another in Figma, such as the outline of a path
/// that Figma stores with other rounding. It is no edit on either side.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Pair {
    path: String,
    ink: Value,
    figma: Value,
}

pub type Same = BTreeMap<String, Vec<Pair>>;

/// These say which layer it is, not how it looks.
const IDENTITY: [&str; 7] = [
    "id",
    "page_id",
    "kind",
    "children",
    "component",
    "master",
    "overrides",
];

/// Compares new layers as they went to Figma with how they came back.
pub fn pairs<'a>(
    after: &Document,
    given: &BTreeMap<String, Given>,
    new: impl Iterator<Item = &'a str>,
) -> Same {
    let mut same = Same::new();
    for id in new.flat_map(|id| {
        subtree(after, id)
            .into_iter()
            .map(str::to_owned)
            .collect::<Vec<_>>()
    }) {
        let Some((figma, given)) = after.nodes.get(&id).zip(given.get(&id)) else {
            continue;
        };
        let whole = value(figma);
        let mut found: Vec<Pair> = vec![];
        for own in [&given.raw, &given.drawn] {
            let ink = value(own);
            for path in changes(figma, own) {
                let is_lost = label(&path, own).is_some_and(|what| given.lost.contains(what));
                if is_lost || IDENTITY.contains(&path.as_str()) {
                    continue;
                }
                let pair = Pair {
                    ink: at(&ink, &path).clone(),
                    figma: at(&whole, &path).clone(),
                    path,
                };
                if !found.contains(&pair) {
                    found.push(pair);
                }
            }
        }
        same.insert(id, found);
    }
    same
}

/// The design with Figma's way of writing wherever it means the same, so that only edits differ.
pub fn alike(here: &Document, figma: &Document, same: &Same) -> Document {
    let mut out = here.clone();
    for (id, pairs) in same {
        let Some((own, last)) = out.nodes.get_mut(id).zip(figma.nodes.get(id)) else {
            continue;
        };
        let (ink, whole) = (value(own), value(last));
        let paths: Vec<&str> = pairs
            .iter()
            .filter(|pair| {
                near(at(&ink, &pair.path), &pair.ink) && near(at(&whole, &pair.path), &pair.figma)
            })
            .map(|pair| pair.path.as_str())
            .collect();
        if !paths.is_empty() {
            *own = copy(&paths, last, own);
        }
    }
    out
}

/// Puts the real layer in place of what Figma shows for it. Only where it is, its size, its name
/// and whether it shows come from there.
pub fn restore(
    after: &mut Document,
    kept: &BTreeMap<String, String>,
    before: Option<&Document>,
    given: &BTreeMap<String, Given>,
) {
    for id in kept.keys() {
        let last = before.and_then(|before| before.nodes.get(id));
        let last = last.or_else(|| given.get(id).map(|given| &given.drawn));
        let (Some(last), Some(figma)) = (last, after.nodes.get(id).cloned()) else {
            continue;
        };
        let inside: Vec<String> = subtree(after, id).into_iter().map(str::to_owned).collect();
        after.nodes.retain(|own, _| !inside.contains(own));
        let node = copy(
            &[
                "page_id",
                "name",
                "visible",
                "locked",
                "x",
                "y",
                "width",
                "height",
                "rotation",
                "flip_x",
                "flip_y",
                "width_mode",
                "height_mode",
                "flow.absolute",
            ],
            &figma,
            last,
        );
        let node = Node {
            children: vec![],
            ..node
        };
        after.nodes.insert(id.clone(), node);
    }
}

pub struct Full<'a> {
    source: &'a Document,
    /// The page with what is in each instance, and every layer where the layout puts it.
    laid: Document,
    pub given: BTreeMap<String, Given>,
    /// The images in it, by Ink's ID.
    pub images: BTreeMap<String, Value>,
}

/// What is around a layer.
#[derive(Clone, Copy, Default)]
struct Around {
    /// It is part of something that is one layer in Ink.
    is_inside: bool,
    /// Figma has no components in components.
    in_component: bool,
    /// Its frame puts it in its place.
    is_arranged: bool,
}

impl<'a> Full<'a> {
    pub fn new(source: &'a Document, page: &str) -> Result<Self, String> {
        let on_page = |id: &&String| {
            let node = source.nodes.get(*id);
            node.is_some_and(|node| node.page_id == page)
        };
        let roots = source.roots.iter().filter(on_page).cloned().collect();
        let mut laid = source.expanded_roots(roots)?;
        let scene = resolve_isolated(&laid, source);
        for (id, node) in &mut laid.nodes {
            if let Some(item) = scene.get(id) {
                let place = item.local;
                (node.x, node.y) = (place.x, place.y);
                (node.width, node.height) = (place.width, place.height);
            }
        }
        Ok(Self {
            source,
            laid,
            given: BTreeMap::new(),
            images: BTreeMap::new(),
        })
    }

    /// A layer with everything in it. `drawn` has the layers the way they are compared later.
    pub fn layer(&mut self, id: &str, drawn: &Document) -> Option<Value> {
        self.describe(id, drawn, Around::default())
    }

    fn describe(&mut self, id: &str, drawn: &Document, around: Around) -> Option<Value> {
        let node = self.laid.nodes.get(id)?.clone();
        let own = self.source.nodes.get(id);
        let is_instance = own.is_some_and(|own| own.kind == Kind::Instance);
        let (sent, lost) = self.sendable(&node);
        let is_component = own.is_some_and(|own| own.component) && !is_instance;
        let is_masked = node.children.iter().any(|child| {
            let child = self.laid.nodes.get(child);
            child.is_some_and(|child| child.appearance.mask.is_some())
        });
        let is_leaf = !matches!(node.kind, Kind::Frame | Kind::Group | Kind::Text);
        let needs = |part: &&str| {
            matches!(
                *part,
                "fill" | "stroke" | "shadow" | "effects" | "blend mode"
            )
        };
        let is_drawing = node.shape.boolean.is_some()
            || node.shape.text_path.is_some()
            || is_masked && !is_component
            || is_leaf && !lost.is_empty()
            || node.kind == Kind::Text && lost.iter().any(|part| needs(part));

        let mut out = if is_drawing {
            self.drawing(id, &node)?
        } else {
            self.shape(&node)?
        };
        let keeps = out["keeps"].is_string() || is_instance;
        if let Some(own) = own.filter(|_| !around.is_inside) {
            let given = Given {
                raw: own.clone(),
                drawn: drawn.nodes.get(id).cloned().unwrap_or_else(|| own.clone()),
                lost: if keeps {
                    BTreeSet::new()
                } else {
                    lost.iter().map(|part| (*part).to_owned()).collect()
                },
            };
            self.given.insert(id.into(), given);
        }

        let arranges = sent.layout.direction != Direction::Free;
        if !is_drawing && matches!(node.kind, Kind::Frame | Kind::Group) {
            let inside = Around {
                is_inside: around.is_inside || is_instance,
                in_component: around.in_component || is_component || is_instance,
                is_arranged: node.kind == Kind::Frame && arranges,
            };
            let children: Vec<Value> = node
                .children
                .iter()
                .filter_map(|child| self.describe(child, drawn, inside))
                .collect();
            // Figma has no groups without layers.
            if node.kind == Kind::Group && children.is_empty() {
                return None;
            }
            out["children"] = json!(children);
        }
        if is_instance {
            out["keeps"] = json!("COPY");
            out["master"] = json!(own.and_then(|own| self.master(own, id)));
        }

        let sizing = |mode| match mode {
            Sizing::Fill if around.is_arranged && !node.flow.absolute => "FILL",
            Sizing::Fit if node.kind == Kind::Text || arranges && !is_drawing => "HUG",
            _ => "FIXED",
        };
        let more = json!({
            "id": (!around.is_inside).then_some(id),
            "name": node.name,
            "visible": node.visible,
            "locked": node.locked && !around.is_inside,
            "opacity": node.opacity,
            "blend": blend(node.appearance.blend),
            "component": is_component && !around.in_component,
            "width": node.width,
            "height": node.height,
            "transform": rows(place::space(&node)),
            "absolute": node.flow.absolute,
            "sizing": [sizing(node.width_mode), sizing(node.height_mode)],
            "limits": [node.flow.min_width, node.flow.max_width, node.flow.min_height, node.flow.max_height],
        });
        if let (Some(out), Value::Object(more)) = (out.as_object_mut(), more) {
            out.extend(more);
        }
        Some(out)
    }

    /// The layer with only what Figma can have of it, and what that leaves out.
    fn sendable(&self, node: &Node) -> (Node, BTreeSet<&'static str>) {
        let mut same = vec![
            "id",
            "page_id",
            "kind",
            "children",
            "component",
            "master",
            "overrides",
            "design",
            "script",
            "export_settings",
            "name",
            "visible",
            "locked",
            "x",
            "y",
            "width",
            "height",
            "rotation",
            "flip_x",
            "flip_y",
            "opacity",
            "clip",
            "radius",
            "shape.corners",
            "shape.smoothing",
            "shape.polygon",
            "shape.arc",
            "shape.icon",
            "path",
            "even_odd",
            "view_box",
            "width_mode",
            "height_mode",
            "flow.absolute",
            "flow.include_stroke",
            "flow.width_fallback",
            "flow.height_fallback",
            "flow.min_width",
            "flow.max_width",
            "flow.min_height",
            "flow.max_height",
            "text",
            "font_family",
            "font_size",
            "font_weight",
            "typography.italic",
            "typography.align",
            "typography.vertical_align",
            "typography.line_height",
            "typography.letter_spacing",
            "typography.underline",
            "typography.strikethrough",
            "typography.link",
            "typography.paragraph_spacing",
            "typography.spans",
            "appearance.blend",
        ];
        let layout = &node.layout;
        if layout.direction != Direction::Grid && layout.justify != ink::Align::SpaceAround {
            same.extend([
                "layout.direction",
                "layout.gap",
                "layout.padding",
                "layout.justify",
                "layout.align",
                "layout.wrap",
                "layout.line_gap",
            ]);
        }
        if stack::fills(node, node.width, node.height)
            .iter()
            .all(|paint| self.paint(paint).is_some())
        {
            same.extend(["fill", "appearance.fill", "appearance.fills"]);
        }
        let style = &node.appearance.stroke;
        let is_plain = style.width_profile.is_none()
            && style.brush.is_none()
            && style.start_arrow.is_none()
            && style.end_arrow.is_none()
            && style.wiggle.is_none();
        if is_plain
            && stack::strokes(node)
                .iter()
                .all(|paint| self.paint(paint).is_some())
        {
            same.extend(["stroke", "appearance.stroke"]);
        }
        if stack::effects(node)
            .iter()
            .all(|effect| self::effect(effect).is_some())
        {
            same.extend(["shadow", "appearance.shadow", "appearance.effects"]);
        }
        let lists = &node.typography.lists;
        if lists
            .iter()
            .all(|list| list.marker != ink::ListMarker::Letter)
        {
            same.push("typography.lists");
        }
        let sent = copy(&same, node, &Node::default());
        let lost = changes(&sent, node)
            .iter()
            .filter_map(|path| label(path, node))
            .collect();
        (sent, lost)
    }

    fn shape(&mut self, node: &Node) -> Option<Value> {
        let (sent, _) = self.sendable(node);
        let list = |full: &mut Self, paints: Vec<ink::Paint>| -> Vec<Value> {
            paints.iter().filter_map(|paint| full.used(paint)).collect()
        };
        let fills = list(self, stack::fills(&sent, node.width, node.height));
        let strokes = list(self, stack::strokes(&sent));
        let style = &sent.appearance.stroke;
        let mut out = json!({
            "fills": fills,
            "strokes": (!strokes.is_empty()).then(|| json!({
                "paints": strokes,
                "width": sent.stroke.as_ref().map_or(0., |stroke| stroke.width),
                "sides": style.sides,
                "align": match node.stroke_align() {
                    ink::StrokeAlign::Inside => "INSIDE",
                    ink::StrokeAlign::Center => "CENTER",
                    ink::StrokeAlign::Outside => "OUTSIDE",
                },
                "cap": match style.cap {
                    ink::Cap::Butt => "NONE",
                    ink::Cap::Round => "ROUND",
                    ink::Cap::Square => "SQUARE",
                },
                "join": match style.join {
                    ink::Join::Miter => "MITER",
                    ink::Join::Round => "ROUND",
                    ink::Join::Bevel => "BEVEL",
                },
                "dashes": style.dashes,
            })),
            "effects": stack::effects(&sent).iter().filter_map(effect).collect::<Vec<_>>(),
            "corners": node.shape.corners.unwrap_or([node.radius; 4]),
            "smoothing": node.shape.smoothing,
        });
        let layout = &sent.layout;
        let more = match node.kind {
            Kind::Group => json!({ "type": "GROUP" }),
            Kind::Frame | Kind::Instance => json!({
                "type": "FRAME",
                "clip": node.clip,
                "layout": (layout.direction != Direction::Free).then(|| json!({
                    "mode": if layout.direction == Direction::Row { "HORIZONTAL" } else { "VERTICAL" },
                    "gap": layout.gap,
                    "lines": layout.line_gap,
                    "wrap": layout.wrap,
                    "padding": layout.padding,
                    "justify": side(layout.justify),
                    "align": side(layout.align),
                    "strokes": node.flow.include_stroke,
                })),
            }),
            Kind::Rectangle => match node.shape.polygon {
                Some(polygon) => json!({
                    "type": "POLYGON", "sides": polygon.sides, "radius": node.radius,
                }),
                None => json!({ "type": "RECTANGLE" }),
            },
            Kind::Ellipse => json!({
                "type": "ELLIPSE",
                "arc": node.shape.arc.map(|arc| json!({
                    "startingAngle": arc.start.to_radians(),
                    "endingAngle": (arc.start + arc.sweep).to_radians(),
                    "innerRadius": arc.inner,
                })),
            }),
            Kind::Text => json!({ "type": "TEXT", "text": self.text(node) }),
            Kind::Path => outline(node)?,
        };
        if let (Some(out), Value::Object(more)) = (out.as_object_mut(), more) {
            out.extend(more);
        }
        Some(out)
    }

    fn text(&mut self, node: &Node) -> Value {
        let mut out = words(node);
        let kind = &node.typography;
        let spans: Vec<Value> = kind
            .spans
            .iter()
            .map(|span| {
                json!({
                    "start": span.start,
                    "end": span.end,
                    "family": span.font_family.as_ref().unwrap_or(&node.font_family),
                    "weight": span.font_weight.unwrap_or(node.font_weight),
                    "italic": span.italic.unwrap_or(kind.italic),
                    "size": span.font_size.unwrap_or(node.font_size),
                    "spacing": span.letter_spacing.unwrap_or(kind.letter_spacing),
                    "decoration": decoration(
                        span.underline.unwrap_or(kind.underline),
                        span.strikethrough.unwrap_or(kind.strikethrough),
                    ),
                    "fill": span.color.as_ref().and_then(|color| solid(&stack::solid(color.clone()))),
                })
            })
            .collect();
        let most = node.text.encode_utf16().count();
        let lists: Vec<Value> = kind
            .lists
            .iter()
            .filter_map(|list| {
                let marker = match list.marker {
                    ink::ListMarker::Bullet => "UNORDERED",
                    ink::ListMarker::Number => "ORDERED",
                    ink::ListMarker::Letter => return None,
                };
                let end = list.end.map_or(most, |end| end as usize);
                Some(json!({ "start": list.start, "end": end, "type": marker, "level": list.level + 1 }))
            })
            .collect();
        out["spacing"] = json!(kind.letter_spacing);
        out["decoration"] = json!(decoration(kind.underline, kind.strikethrough));
        out["paragraphs"] = json!(kind.paragraph_spacing);
        out["link"] = json!(kind.link);
        out["spans"] = json!(spans);
        out["lists"] = json!(lists);
        out
    }

    /// A layer as shapes that look like it, for what Figma has nothing like.
    fn drawing(&self, id: &str, node: &Node) -> Option<Value> {
        let inside = subtree(&self.laid, id);
        let mut alone = self.laid.clone_without_nodes();
        alone.roots = vec![id.into()];
        for own in inside {
            alone.nodes.insert(own.into(), self.laid.nodes[own].clone());
        }
        // The frame around the drawing has these.
        let root = alone.nodes.get_mut(id)?;
        (root.x, root.y, root.rotation) = (0., 0., 0.);
        (root.flip_x, root.flip_y) = (false, false);
        (root.opacity, root.visible) = (1., true);
        root.appearance.blend = Blend::Normal;
        if node.kind != Kind::Text {
            (root.width_mode, root.height_mode) = (Sizing::Fixed, Sizing::Fixed);
        }
        let scene = resolve_isolated(&alone, self.source);
        // Figma reads hardly any filters, and an image shows the same.
        let options = SvgOptions {
            filters: false,
            ..SvgOptions::default()
        };
        let made = portable_svg(&alone, &scene, &[id], options).ok()?;
        Some(json!({
            "type": "DRAWING",
            "keeps": "DRAWING",
            "svg": made.markup,
            "at": [made.area.x, made.area.y],
        }))
    }

    /// The component that an instance shows, when Figma can make the same out of it.
    fn master(&self, own: &Node, id: &str) -> Option<String> {
        let master = own.master.as_deref()?;
        let (base, copy) = (self.laid.nodes.get(master)?, self.laid.nodes.get(id)?);
        // The instance itself can have another place, size and mix.
        let is_fine = |path: &String| {
            let is_place = path.starts_with("flow.") || path.ends_with("_mode");
            let what = label(path, copy);
            is_place
                || matches!(
                    what,
                    None | Some("name" | "visibility" | "fill" | "opacity" | "component" | "lock")
                )
        };
        let is_same = base.kind == Kind::Frame
            && self.has_same_layers(base, copy)
            && changes(base, copy).iter().all(is_fine);
        is_same.then(|| master.to_owned())
    }

    /// Whether only words, fills and visibility differ, which Figma can change in an instance.
    fn is_copy(&self, master: &str, copy: &str, is_placed: bool) -> bool {
        let nodes = &self.laid.nodes;
        let Some((master, copy)) = nodes.get(master).zip(nodes.get(copy)) else {
            return false;
        };
        let is_fine = |path: &String| match path.as_str() {
            "width" => copy.width_mode != Sizing::Fixed,
            "height" => copy.height_mode != Sizing::Fixed,
            "x" | "y" => !is_placed,
            "rotation" | "flip_x" | "flip_y" => false,
            path => matches!(
                label(path, copy),
                None | Some("name" | "visibility" | "fill")
            ),
        };
        self.has_same_layers(master, copy) && changes(master, copy).iter().all(is_fine)
    }

    fn has_same_layers(&self, master: &Node, copy: &Node) -> bool {
        let is_placed = copy.layout.direction == Direction::Free;
        let mut pairs = master.children.iter().zip(&copy.children);
        master.kind == copy.kind
            && master.children.len() == copy.children.len()
            && pairs.all(|(master, copy)| self.is_copy(master, copy, is_placed))
    }

    fn used(&mut self, paint: &ink::Paint) -> Option<Value> {
        let out = self.paint(paint)?;
        if let Source::Image { asset, .. } = &paint.source
            && !self.images.contains_key(asset)
        {
            let image = self.source.assets.get(asset)?;
            let image = json!({ "mime": image.mime, "data": STANDARD.encode(&image.data) });
            self.images.insert(asset.clone(), image);
        }
        Some(out)
    }

    fn paint(&self, paint: &ink::Paint) -> Option<Value> {
        if paint.pattern.is_some() {
            return None;
        }
        let mut out = match &paint.source {
            Source::Solid { color } => solid(&ink::Paint {
                blend: Blend::Normal,
                source: Source::Solid {
                    color: color.clone(),
                },
                ..paint.clone()
            })?,
            Source::Gradient {
                shape,
                from,
                to,
                side,
                stops,
                style,
            } => {
                let is_diamond = style.as_ref().is_some_and(|style| style.diamond);
                let plain = style.as_ref().is_none_or(|style| {
                    *style
                        == ink::GradientStyle {
                            diamond: is_diamond,
                            ..ink::GradientStyle::default()
                        }
                });
                let transform = handles(*shape, [*from, *to, *side])?;
                if !plain || stops.len() < 2 {
                    return None;
                }
                json!({
                    "type": match shape {
                        GradientShape::Linear => "GRADIENT_LINEAR",
                        GradientShape::Radial if is_diamond => "GRADIENT_DIAMOND",
                        GradientShape::Radial => "GRADIENT_RADIAL",
                        GradientShape::Angular => "GRADIENT_ANGULAR",
                    },
                    "transform": rows(transform),
                    "stops": stops.iter().map(|stop| Some(json!({
                        "position": stop.offset.clamp(0., 1.),
                        "color": color(&stop.color, 1.)?,
                    }))).collect::<Option<Vec<_>>>()?,
                })
            }
            Source::Image {
                asset,
                fit,
                crop,
                link: _,
                poster: None,
            } => {
                let image = self.source.assets.get(asset)?;
                if !matches!(&*image.mime, "image/png" | "image/jpeg" | "image/webp") {
                    return None;
                }
                let (mode, transform) = match (fit, crop) {
                    (ink::ImageFit::Cover, None) => ("FILL", None),
                    (ink::ImageFit::Contain, None) => ("FIT", None),
                    (ink::ImageFit::Stretch, crop) => {
                        let to = crop.map_or(Affine::IDENTITY, |crop| {
                            Affine::new(crop.matrix().map(f64::from)).inverse()
                        });
                        ("CROP", Some(rows(to)))
                    }
                    _ => return None,
                };
                json!({ "type": "IMAGE", "asset": asset, "mode": mode, "transform": transform })
            }
            _ => return None,
        };
        out["opacity"] = match &paint.source {
            Source::Solid { .. } => out["opacity"].take(),
            _ => json!(paint.opacity),
        };
        out["visible"] = json!(paint.visible);
        out["blend"] = json!(blend(paint.blend));
        Some(out)
    }
}

fn blend(blend: Blend) -> String {
    blend.css().to_uppercase().replace('-', "_")
}

fn decoration(underline: bool, strikethrough: bool) -> &'static str {
    match (underline, strikethrough) {
        (true, _) => "UNDERLINE",
        (_, true) => "STRIKETHROUGH",
        _ => "NONE",
    }
}

fn color(text: &str, opacity: f32) -> Option<Value> {
    let [r, g, b, a] = paint::channels(&paint::color(text)?).map(|channel| channel / 255.);
    Some(json!({ "r": r, "g": g, "b": b, "a": a * opacity }))
}

fn effect(effect: &ink::Effect) -> Option<Value> {
    let shadow = |kind: &str, shadow: &ink::ShadowEffect| {
        Some(json!({
            "type": kind,
            "visible": effect.visible,
            "color": color(&shadow.color, shadow.opacity)?,
            "offset": { "x": shadow.x, "y": shadow.y },
            "radius": shadow.blur,
            "spread": shadow.spread,
            "blend": blend(shadow.blend),
        }))
    };
    let blur = |kind: &str, blur: &ink::BlurEffect| {
        let is_even = blur.progressive.is_none();
        is_even.then(|| json!({ "type": kind, "visible": effect.visible, "radius": blur.radius }))
    };
    match &effect.kind {
        EffectKind::DropShadow(own) => shadow("DROP_SHADOW", own),
        EffectKind::InnerShadow(own) => shadow("INNER_SHADOW", own),
        EffectKind::LayerBlur(own) => blur("LAYER_BLUR", own),
        EffectKind::BackdropBlur(own) => blur("BACKGROUND_BLUR", own),
        EffectKind::Glass(_) | EffectKind::Shader(_) => None,
    }
}

/// Figma's transform for a gradient, the way back from what reading one does.
fn handles(shape: GradientShape, points: [ink::Point; 3]) -> Option<Affine> {
    let [from, to, side] = points.map(|p| kurbo::Vec2::new(p.x.into(), p.y.into()));
    let (across, down) = match shape {
        GradientShape::Linear => (to - from, (side - from) * 2.),
        _ => ((to - from) * 2., (side - from) * 2.),
    };
    let corner = match shape {
        GradientShape::Linear => from - down / 2.,
        _ => from - across / 2. - down / 2.,
    };
    let back = Affine::new([across.x, across.y, down.x, down.y, corner.x, corner.y]);
    (back.determinant().abs() > 1e-9).then(|| back.inverse())
}

/// A path as Figma writes them. Its box there always fits the path, so one with room around it,
/// like most icons, comes in a frame.
fn outline(node: &Node) -> Option<Value> {
    let path = ink_paths::curves(node, node.width, node.height)?;
    let path = ink_paths::to_bez(&path);
    if path.elements().len() < 2 {
        return None;
    }
    let bounds = path.bounding_box();
    let fits = |a: f64, b: f32| (a - f64::from(b)).abs() < 0.01;
    let is_tight = fits(bounds.x0, 0.)
        && fits(bounds.y0, 0.)
        && fits(bounds.x1, node.width)
        && fits(bounds.y1, node.height);
    let path = Affine::translate((-bounds.x0, -bounds.y0)) * path;
    let at = |p: kurbo::Point| {
        // Figma refuses exponents, which tiny numbers would get.
        let tidy = |n: f64| (n * 1e5).round() / 1e5 + 0.;
        format!("{} {}", tidy(p.x), tidy(p.y))
    };
    let steps: Vec<String> = path
        .elements()
        .iter()
        .map(|step| match *step {
            PathEl::MoveTo(a) => format!("M {}", at(a)),
            PathEl::LineTo(a) => format!("L {}", at(a)),
            PathEl::QuadTo(a, b) => format!("Q {} {}", at(a), at(b)),
            PathEl::CurveTo(a, b, c) => format!("C {} {} {}", at(a), at(b), at(c)),
            PathEl::ClosePath => "Z".into(),
        })
        .collect();
    Some(json!({
        "type": "VECTOR",
        "keeps": (!is_tight).then_some("ICON"),
        "at": [bounds.x0, bounds.y0],
        "paths": [{
            "windingRule": if node.even_odd { "EVENODD" } else { "NONZERO" },
            "data": steps.join(" "),
        }],
    }))
}
