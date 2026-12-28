//! Turns the layers of a Figma page into Ink layers.

use super::container::Archive;
use super::vector;
use crate::report::Report;
use crate::{files, paint, place, stack};
use ink_model as ink;
use ink_model::{Kind, Node, Sizing};
use kurbo::{Affine, BezPath, Point, Rect};
use open_pencil_fig::Properties;
use open_pencil_fig::expand::{Expansion, OccurrenceId};
use open_pencil_fig::index::{RecordFlags, RecordId};
use open_pencil_fig::model::{self as fig, NodeChange, NodeType};
use std::collections::{BTreeMap, HashMap};

const MAX_LAYERS: usize = 60_000;
const MAX_DEPTH: usize = 80;

/// Where an imported layer came from, for finding instances again.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Trace {
    pub record: RecordId,
    /// The component an instance shows.
    pub component: Option<RecordId>,
    pub is_component: bool,
    pub is_family: bool,
}

pub struct Layers<'a> {
    pub archive: &'a Archive,
    pub nodes: BTreeMap<String, Node>,
    pub assets: BTreeMap<String, ink::Asset>,
    pub traces: HashMap<String, Trace>,
    pub report: Report,
    images: HashMap<String, Option<String>>,
}

pub struct Page<'a> {
    pub expansion: &'a Expansion<'a>,
    pub values: &'a Properties<'a>,
}

/// What a layer needs to know about the one around it.
#[derive(Clone, Copy)]
struct Parent {
    to: Affine,
    direction: ink::Direction,
    depth: usize,
}

fn matrix(m: &fig::Matrix) -> Affine {
    Affine::new([m.m00, m.m10, m.m01, m.m11, m.m02, m.m12])
}

fn color(color: &fig::Color) -> String {
    paint::hex([color.r, color.g, color.b, color.a].map(|channel| (channel * 255.) as f32))
}

fn blend(mode: Option<&fig::BlendMode>) -> Option<ink::Blend> {
    use fig::BlendMode as B;
    Some(match mode {
        None | Some(B::PassThrough | B::Normal | B::Unset) => ink::Blend::Normal,
        Some(B::Darken) => ink::Blend::Darken,
        Some(B::Multiply) => ink::Blend::Multiply,
        Some(B::ColorBurn) => ink::Blend::ColorBurn,
        Some(B::LinearBurn) => ink::Blend::LinearBurn,
        Some(B::Lighten) => ink::Blend::Lighten,
        Some(B::Screen) => ink::Blend::Screen,
        Some(B::ColorDodge) => ink::Blend::ColorDodge,
        Some(B::LinearDodge) => ink::Blend::LinearDodge,
        Some(B::Overlay) => ink::Blend::Overlay,
        Some(B::SoftLight) => ink::Blend::SoftLight,
        Some(B::HardLight) => ink::Blend::HardLight,
        Some(B::Difference) => ink::Blend::Difference,
        Some(B::Exclusion) => ink::Blend::Exclusion,
        Some(B::Hue) => ink::Blend::Hue,
        Some(B::Saturation) => ink::Blend::Saturation,
        Some(B::Color) => ink::Blend::Color,
        Some(B::Luminosity) => ink::Blend::Luminosity,
        Some(B::Unlisted(_)) => return None,
    })
}

fn length(value: Option<f64>) -> f32 {
    value
        .map(|value| value as f32)
        .filter(|value| value.is_finite())
        .unwrap_or(0.)
}

impl<'a> Layers<'a> {
    pub fn new(archive: &'a Archive) -> Self {
        Self {
            archive,
            nodes: BTreeMap::new(),
            assets: BTreeMap::new(),
            traces: HashMap::new(),
            report: Report::default(),
            images: HashMap::new(),
        }
    }

    fn add(&mut self, mut node: Node, trace: Option<Trace>) -> Result<String, String> {
        if self.nodes.len() >= MAX_LAYERS {
            return Err(format!(
                "These pages have more than {MAX_LAYERS} layers. Import fewer at a time"
            ));
        }
        node.id = format!("fig-{}", uuid::Uuid::new_v4().simple());
        let id = node.id.clone();
        if let Some(trace) = trace {
            self.traces.insert(id.clone(), trace);
        }
        self.nodes.insert(id.clone(), node);
        Ok(id)
    }

    pub fn page(&mut self, page: &Page<'_>, root: OccurrenceId) -> Result<Vec<String>, String> {
        let parent = Parent {
            to: Affine::IDENTITY,
            direction: ink::Direction::Free,
            depth: 0,
        };
        self.children(page, root, parent)
    }

    fn children(
        &mut self,
        page: &Page<'_>,
        of: OccurrenceId,
        parent: Parent,
    ) -> Result<Vec<String>, String> {
        if parent.depth > MAX_DEPTH {
            return Err("The Figma layers are nested too deeply".into());
        }
        let list: Vec<OccurrenceId> = page.expansion.children_of(of).collect();
        let mut out = Vec::new();
        // A mask covers the layers above it, which move into a clipping frame.
        let mut masked: Option<(Node, Vec<String>)> = None;
        for child in list {
            let fields = page
                .values
                .of(child)
                .map_err(|error| format!("A Figma layer cannot be read: {error}"))?;
            if fields.mask() == Some(true) && fields.visible() != Some(false) {
                if let Some((mut frame, children)) = masked.take() {
                    frame.children = children;
                    out.push(self.add(frame, None)?);
                }
                masked = Some((self.mask(&fields, parent.to), vec![]));
                continue;
            }
            match &mut masked {
                Some((frame, inside)) => {
                    let parent = Parent {
                        to: place::space(frame).inverse() * parent.to,
                        direction: ink::Direction::Free,
                        ..parent
                    };
                    inside.extend(self.layer(page, child, &fields, parent)?);
                }
                None => out.extend(self.layer(page, child, &fields, parent)?),
            }
        }
        if let Some((mut frame, children)) = masked {
            frame.children = children;
            out.push(self.add(frame, None)?);
        }
        Ok(out)
    }

    fn mask(&mut self, fields: &NodeChange, to: Affine) -> Node {
        let mut frame = Node {
            name: fields.name().cloned().unwrap_or_else(|| "Mask".into()),
            kind: Kind::Frame,
            clip: true,
            ..Node::default()
        };
        let size = self.place(&mut frame, fields, to);
        let boxed = match fields.r#type() {
            Some(NodeType::Rectangle | NodeType::RoundedRectangle | NodeType::Frame) => {
                self.corners(&mut frame, fields);
                true
            }
            Some(NodeType::Ellipse) => {
                frame.radius = (size[0].min(size[1]) / 2.) as f32;
                (size[0] - size[1]).abs() < 0.01
            }
            _ => false,
        };
        let solid = matches!(fields.mask_type(), None | Some(fig::MaskType::Outline))
            || fields.fill_paints().is_some_and(|paints| {
                paints.iter().any(|paint| {
                    paint.r#type == Some(fig::PaintType::Solid) && paint.opacity.unwrap_or(1.) >= 1.
                })
            });
        if !boxed || !solid {
            self.report.add(
                "Masks with other shapes or see-through parts became rectangles",
                &frame.name,
            );
        }
        frame
    }

    /// Places a layer and returns its size.
    fn place(&mut self, node: &mut Node, fields: &NodeChange, to: Affine) -> [f64; 2] {
        let size = fields.size().map_or([0., 0.], |size| {
            [size.x, size.y].map(|side| if side.is_finite() { side.max(0.) } else { 0. })
        });
        let own = fields.transform().map_or(Affine::IDENTITY, matrix);
        let to = to * own;
        if place::keeps_boxes(to) && to.is_finite() {
            place::place(node, to, Rect::new(0., 0., size[0], size[1]));
        } else {
            self.report
                .add("Skewed layers were straightened", &node.name);
            let to = if to.is_finite() { to } else { Affine::IDENTITY };
            place::place(node, to, Rect::new(0., 0., size[0], size[1]));
        }
        size
    }

    fn corners(&mut self, node: &mut Node, fields: &NodeChange) {
        let whole = fields.corner_radius();
        let radii = [
            fields.rectangle_top_left_corner_radius(),
            fields.rectangle_top_right_corner_radius(),
            fields.rectangle_bottom_right_corner_radius(),
            fields.rectangle_bottom_left_corner_radius(),
        ]
        .map(|own| length(own.or(whole)).max(0.));
        node.radius = radii[0];
        if radii.iter().any(|radius| *radius != radii[0]) {
            node.radius = 0.;
            node.shape.corners = Some(radii);
        }
    }

    fn layer(
        &mut self,
        page: &Page<'_>,
        at: OccurrenceId,
        fields: &NodeChange,
        parent: Parent,
    ) -> Result<Option<String>, String> {
        let occurrence = page.expansion.occurrences[at];
        let kind = fields.r#type().cloned().unwrap_or(NodeType::None);
        let mut node = Node {
            name: fields.name().cloned().unwrap_or_else(|| "Layer".into()),
            visible: fields.visible() != Some(false),
            locked: fields.locked() == Some(true),
            opacity: fields
                .opacity()
                .map_or(1., |value| value.clamp(0., 1.) as f32),
            ..Node::default()
        };
        node.name = node.name.chars().take(1000).collect();
        let size = self.place(&mut node, fields, parent.to);
        node.appearance.blend = blend(fields.blend_mode()).unwrap_or_else(|| {
            self.report
                .add("An unknown blend mode became normal", &node.name);
            ink::Blend::Normal
        });

        let mut holds = false;
        match kind.clone() {
            NodeType::Frame | NodeType::Group if is_group(fields, &kind) => {
                node.kind = Kind::Group;
                (node.width_mode, node.height_mode) = (Sizing::Fit, Sizing::Fit);
                holds = true;
            }
            NodeType::Frame
            | NodeType::Symbol
            | NodeType::Instance
            | NodeType::Section
            | NodeType::Slide
            | NodeType::Module => {
                node.kind = Kind::Frame;
                node.clip = fields.frame_mask_disabled() == Some(false);
                self.corners(&mut node, fields);
                self.layout(&mut node, fields);
                holds = true;
            }
            NodeType::Rectangle | NodeType::RoundedRectangle | NodeType::Media => {
                self.corners(&mut node, fields);
            }
            NodeType::Ellipse => {
                node.kind = Kind::Ellipse;
                node.shape.arc = fields.arc_data().and_then(arc);
            }
            NodeType::RegularPolygon => {
                let sides = fields.count().unwrap_or(3).clamp(3, 128);
                node.shape.polygon = Some(ink::Polygon { sides });
                node.radius = length(fields.corner_radius()).max(0.);
            }
            NodeType::Star
            | NodeType::Vector
            | NodeType::Line
            | NodeType::BooleanOperation
            | NodeType::TextPath
            | NodeType::Highlight
            | NodeType::WashiTape => {
                node.kind = Kind::Path;
                if kind == NodeType::BooleanOperation {
                    self.report
                        .add("Boolean groups became single editable paths", &node.name);
                }
                if kind == NodeType::TextPath {
                    self.report
                        .add("Text on a path became outlines", &node.name);
                }
                if !self.outline(&mut node, fields, &kind, size) {
                    self.report
                        .add("Shapes without stored geometry were left out", &node.name);
                    return Ok(None);
                }
            }
            NodeType::Text => self.text(&mut node, fields),
            NodeType::Slice
            | NodeType::Variable
            | NodeType::VariableSet
            | NodeType::VariableOverride
            | NodeType::SectionOverlay
            | NodeType::None => return Ok(None),
            other => {
                self.report.add(
                    format!(
                        "{} layers are not supported and became frames",
                        label(&other)
                    ),
                    &node.name,
                );
                node.kind = Kind::Frame;
                holds = true;
            }
        }

        if node.kind != Kind::Group {
            self.paints(&mut node, fields, size, &kind);
        }
        self.effects(&mut node, fields);
        self.sizing(&mut node, fields, parent.direction);

        if holds {
            let inside = Parent {
                to: Affine::IDENTITY,
                direction: node.layout.direction,
                depth: parent.depth + 1,
            };
            node.children = self.children(page, at, inside)?;
            if node.kind == Kind::Group {
                if node.children.is_empty() {
                    return Ok(None);
                }
                self.fit(&mut node);
            }
        }

        let flags = page.expansion.index().records[occurrence.record].flags;
        let trace = Trace {
            record: occurrence.record,
            component: (occurrence.component != RecordId::NONE).then_some(occurrence.component),
            is_component: kind == NodeType::Symbol,
            is_family: flags.contains(RecordFlags::STATE_GROUP),
        };
        node.component = trace.is_component;
        self.add(node, Some(trace)).map(Some)
    }

    /// Moves a group's origin to its content, as a fitted group measures from there.
    fn fit(&mut self, group: &mut Node) {
        let mut low = [f32::INFINITY; 2];
        let mut high = [f32::NEG_INFINITY; 2];
        for child in group.children.iter().filter_map(|id| self.nodes.get(id)) {
            low = [low[0].min(child.x), low[1].min(child.y)];
            high = [
                high[0].max(child.x + child.width),
                high[1].max(child.y + child.height),
            ];
        }
        let bounds = Rect::new(low[0] as f64, low[1] as f64, high[0] as f64, high[1] as f64);
        let origin = place::space(group);
        for id in &group.children {
            if let Some(child) = self.nodes.get_mut(id) {
                child.x = place::tidy((child.x - low[0]) as f64);
                child.y = place::tidy((child.y - low[1]) as f64);
            }
        }
        place::place(group, origin, bounds);
    }

    fn layout(&mut self, node: &mut Node, fields: &NodeChange) {
        let direction = match fields.stack_mode() {
            Some(fig::StackMode::Horizontal) => ink::Direction::Row,
            Some(fig::StackMode::Vertical) => ink::Direction::Column,
            Some(fig::StackMode::Grid) => {
                self.report
                    .add("Grid layouts keep their positions only", &node.name);
                return;
            }
            _ => return,
        };
        if fields.stack_wrap() == Some(&fig::StackWrap::Wrap) {
            self.report
                .add("Wrapping rows keep their positions only", &node.name);
            return;
        }
        let base = fields.stack_padding();
        let side = |own: Option<f64>| length(own.or(base)).max(0.);
        node.layout = ink::Layout {
            direction,
            gap: length(fields.stack_spacing()),
            padding: [
                side(fields.stack_vertical_padding()),
                side(fields.stack_padding_right()),
                side(fields.stack_padding_bottom()),
                side(fields.stack_horizontal_padding()),
            ],
            justify: justify(fields),
            align: match (
                fields.stack_counter_align_items(),
                fields.stack_counter_align(),
            ) {
                (Some(fig::StackAlign::Center), _)
                | (None, Some(fig::StackCounterAlign::Center)) => ink::Align::Center,
                (Some(fig::StackAlign::Max), _) | (None, Some(fig::StackCounterAlign::Max)) => {
                    ink::Align::End
                }
                (Some(fig::StackAlign::Baseline), _) => {
                    self.report
                        .add("Baseline alignment became top alignment", &node.name);
                    ink::Align::Start
                }
                _ => ink::Align::Start,
            },
            ..ink::Layout::default()
        };
        node.flow.include_stroke = fields.borders_take_space() == Some(true);
        let fits = |size: Option<&fig::StackSize>, missing: bool| match size {
            None => missing,
            Some(size) => matches!(
                size,
                fig::StackSize::ResizeToFit | fig::StackSize::ResizeToFitWithImplicitSize
            ),
        };
        // Figma leaves the main axis out when it fits the content.
        let main = fits(fields.stack_primary_sizing(), true);
        let cross = fits(fields.stack_counter_sizing(), false);
        let (width, height) = if direction == ink::Direction::Row {
            (main, cross)
        } else {
            (cross, main)
        };
        if width {
            node.width_mode = Sizing::Fit;
        }
        if height {
            node.height_mode = Sizing::Fit;
        }
        if fields.stack_reverse_z_index() == Some(true) {
            self.report
                .add("The first layer no longer overlaps the next", &node.name);
        }
    }

    /// How the layer takes part in the row or column around it.
    fn sizing(&mut self, node: &mut Node, fields: &NodeChange, around: ink::Direction) {
        if fields.min_size().is_some_and(|size| size.value.is_some())
            || fields.max_size().is_some_and(|size| size.value.is_some())
        {
            self.report
                .add("Minimum and maximum sizes were left out", &node.name);
        }
        if around == ink::Direction::Free {
            return;
        }
        if fields.stack_positioning() == Some(&fig::StackPositioning::Absolute) {
            node.flow.absolute = true;
            return;
        }
        let grows = fields.stack_child_primary_grow().unwrap_or(0.) > 0.;
        let stretches = fields.stack_child_align_self() == Some(&fig::StackCounterAlign::Stretch);
        let (across, down) = if around == ink::Direction::Row {
            (grows, stretches)
        } else {
            (stretches, grows)
        };
        if across {
            node.width_mode = Sizing::Fill;
        }
        if down {
            node.height_mode = Sizing::Fill;
        }
    }

    fn paints(&mut self, node: &mut Node, fields: &NodeChange, size: [f64; 2], kind: &NodeType) {
        let empty = vec![];
        let fills = fields
            .fill_paints()
            .or(fields.background_paints())
            .unwrap_or(&empty);
        let fills = self.stack(fills, &node.name);
        // A line without an area never shows its fill.
        let open = *kind == NodeType::Line
            || node.kind == Kind::Path
                && node.path.contours.iter().all(|contour| !contour.closed)
                && fields.fill_geometry().is_none_or(Vec::is_empty);
        if !open {
            stack::set_fills(node, fills, &mut self.report);
        }

        let Some(strokes) = fields.stroke_paints().filter(|list| !list.is_empty()) else {
            return;
        };
        let strokes = self.stack(strokes, &node.name);
        let mut width = length(fields.stroke_weight());
        let sides = [
            fields.border_top_weight(),
            fields.border_right_weight(),
            fields.border_bottom_weight(),
            fields.border_left_weight(),
        ];
        let mut own = None;
        if fields.border_stroke_weights_independent() == Some(true) {
            let sides = sides.map(|side| length(side).max(0.));
            width = sides.into_iter().fold(0., f32::max);
            own = Some(sides);
        }
        stack::set_strokes(node, width, strokes, &mut self.report);
        let style = &mut node.appearance.stroke;
        style.sides = own;
        style.align = Some(match fields.stroke_align() {
            Some(fig::StrokeAlign::Inside) => ink::StrokeAlign::Inside,
            Some(fig::StrokeAlign::Outside) => ink::StrokeAlign::Outside,
            _ => ink::StrokeAlign::Center,
        });
        style.cap = match fields.stroke_cap() {
            None | Some(fig::StrokeCap::None) => ink::Cap::Butt,
            Some(fig::StrokeCap::Round) => ink::Cap::Round,
            Some(fig::StrokeCap::Square) => ink::Cap::Square,
            Some(_) => {
                self.report
                    .add("Arrowheads became plain line ends", &node.name);
                ink::Cap::Butt
            }
        };
        style.join = match fields.stroke_join() {
            Some(fig::StrokeJoin::Round) => ink::Join::Round,
            Some(fig::StrokeJoin::Bevel) => ink::Join::Bevel,
            _ => ink::Join::Miter,
        };
        if let Some(dashes) = fields.dash_pattern().filter(|dashes| !dashes.is_empty()) {
            style.dashes = dashes
                .iter()
                .take(32)
                .map(|dash| length(Some(*dash)).max(0.))
                .collect();
        }
        if size[0] <= 0. && size[1] <= 0. {
            self.report.add("Layers without a size", &node.name);
        }
    }

    fn stack(&mut self, paints: &[fig::Paint], layer: &str) -> Vec<ink::Paint> {
        paints
            .iter()
            .filter_map(|paint| self.paint(paint, layer))
            .collect()
    }

    fn paint(&mut self, paint: &fig::Paint, layer: &str) -> Option<ink::Paint> {
        use fig::PaintType as P;
        let mix = ink::Mix {
            visible: paint.visible != Some(false),
            opacity: paint.opacity.map_or(1., |value| value.clamp(0., 1.) as f32),
            blend: blend(paint.blend_mode.as_ref()).unwrap_or_else(|| {
                self.report
                    .add("An unknown blend mode became normal", layer);
                ink::Blend::Normal
            }),
        };
        if paint.paint_filter.is_some() || paint.filter_color_adjust.is_some() {
            self.report
                .add("Image color adjustments were left out", layer);
        }
        let source = match paint.r#type.as_ref()? {
            P::Solid => ink::Source::Solid {
                color: color(paint.color.as_ref()?),
            },
            P::GradientLinear => self.gradient(paint, ink::GradientShape::Linear, layer)?,
            P::GradientRadial => self.gradient(paint, ink::GradientShape::Radial, layer)?,
            P::GradientAngular => self.gradient(paint, ink::GradientShape::Angular, layer)?,
            P::GradientDiamond => {
                let mut source = self.gradient(paint, ink::GradientShape::Radial, layer)?;
                if let ink::Source::Gradient { style, .. } = &mut source {
                    style.get_or_insert_default().diamond = true;
                }
                source
            }
            P::Image => self.picture(paint, layer)?,
            other => {
                let name = format!("{other:?}").to_lowercase();
                self.report
                    .add(format!("Unsupported {name} fills were left out"), layer);
                return None;
            }
        };
        Some(ink::Paint::new(source, mix))
    }

    fn gradient(
        &mut self,
        paint: &fig::Paint,
        shape: ink::GradientShape,
        layer: &str,
    ) -> Option<ink::Source> {
        let stops: Vec<ink::Stop> = paint
            .stops
            .iter()
            .flatten()
            .map(|stop| ink::Stop {
                offset: stop.position as f32,
                color: color(&stop.color),
            })
            .collect();
        let first = stops.first()?.color.clone();
        // Figma stores how the layer maps onto the gradient, so the handles need the way back.
        let to = paint.transform.as_ref().map_or(Affine::IDENTITY, matrix);
        let points = match shape {
            ink::GradientShape::Linear => [(0., 0.5), (1., 0.5), (0., 1.)],
            _ => [(0.5, 0.5), (1., 0.5), (0.5, 1.)],
        };
        let back = to.inverse();
        let [from, to, side] = points.map(|(x, y)| place::point(back * Point::new(x, y)));
        let near = |p: &ink::Point| p.x.abs() <= 10_000. && p.y.abs() <= 10_000.;
        if ![from, to, side].iter().all(near) {
            self.report.add(
                "A gradient that could not be placed became one color",
                layer,
            );
            return Some(ink::Source::Solid { color: first });
        }
        Some(ink::Source::Gradient {
            shape,
            from,
            to,
            side,
            stops: paint::normalize(stops),
            style: None,
        })
    }

    fn picture(&mut self, paint: &fig::Paint, layer: &str) -> Option<ink::Source> {
        let asset = self.asset(paint.image.as_deref()?, layer)?;
        let mut crop = None;
        let fit = match paint.image_scale_mode {
            Some(fig::ImageScaleMode::Fit) => ink::ImageFit::Contain,
            Some(fig::ImageScaleMode::Stretch) => {
                let to = paint.transform.as_ref().map_or(Affine::IDENTITY, matrix);
                let [a, b, c, d, x, y] = to.as_coeffs();
                if to != Affine::IDENTITY {
                    // Figma maps from layer fractions to the image. Ink stores the reverse.
                    let part = if b == 0. && c == 0. && a > 0. && d > 0. {
                        ink::ImageCrop::Rect(ink::Rect {
                            x: x as f32,
                            y: y as f32,
                            width: a as f32,
                            height: d as f32,
                        })
                    } else {
                        ink::ImageCrop::Transform(to.inverse().as_coeffs().map(|n| n as f32))
                    };
                    if part.valid() {
                        crop = Some(part);
                    } else {
                        self.report.add("An invalid image crop was dropped", layer);
                    }
                }
                ink::ImageFit::Stretch
            }
            Some(fig::ImageScaleMode::Tile) => {
                self.report
                    .add("Tiled images now cover their layer once", layer);
                ink::ImageFit::Cover
            }
            _ => ink::ImageFit::Cover,
        };
        if paint.rotation.is_some_and(|turn| turn != 0.) {
            self.report.add("Turned image fills are upright", layer);
        }
        Some(ink::Source::Image {
            asset,
            fit,
            crop,
            link: None,
            poster: None,
        })
    }

    fn asset(&mut self, image: &fig::Image, layer: &str) -> Option<String> {
        let hash: String = image
            .hash
            .as_ref()
            .map(|hash| hash.iter().map(|byte| format!("{byte:02x}")).collect())
            .unwrap_or_default();
        let key = if hash.is_empty() {
            format!("blob {}", image.data_blob?)
        } else {
            hash.clone()
        };
        if let Some(known) = self.images.get(&key) {
            if known.is_none() {
                self.report.add(MISSING_IMAGE, layer);
            }
            return known.clone();
        }
        let bytes = image
            .data_blob
            .and_then(|blob| self.archive.blob(blob))
            .map(|blob| Ok(blob.to_vec()))
            .or_else(|| self.archive.image(&hash));
        let id = match bytes {
            Some(Ok(bytes)) => match files::mime(&bytes) {
                Some(mime) => {
                    let id = format!("image-{}", uuid::Uuid::new_v4().simple());
                    self.assets.insert(
                        id.clone(),
                        ink::Asset {
                            mime: mime.into(),
                            data: bytes.into(),
                        },
                    );
                    Some(id)
                }
                None => {
                    self.report
                        .add("GIF and other unsupported images were left out", layer);
                    None
                }
            },
            Some(Err(error)) => {
                self.report.add(error, layer);
                None
            }
            None => {
                self.report.add(MISSING_IMAGE, layer);
                None
            }
        };
        self.images.insert(key, id.clone());
        id
    }

    fn effects(&mut self, node: &mut Node, fields: &NodeChange) {
        use fig::EffectType as E;
        let mut out = Vec::new();
        for effect in fields.effects().into_iter().flatten() {
            let shadow = || {
                let offset = effect.offset.as_ref();
                ink::ShadowEffect {
                    x: length(offset.map(|offset| offset.x)),
                    y: length(offset.map(|offset| offset.y)),
                    blur: length(effect.radius).max(0.),
                    spread: length(effect.spread),
                    color: effect.color.as_ref().map_or("#00000040".into(), color),
                    opacity: 1.,
                    blend: blend(effect.blend_mode.as_ref()).unwrap_or_default(),
                }
            };
            let blur = ink::BlurEffect::even(length(effect.radius).max(0.));
            let kind = match &effect.r#type {
                Some(E::DropShadow) => ink::EffectKind::DropShadow(shadow()),
                Some(E::InnerShadow) => ink::EffectKind::InnerShadow(shadow()),
                Some(E::ForegroundBlur) => ink::EffectKind::LayerBlur(blur),
                Some(E::BackgroundBlur) => ink::EffectKind::BackdropBlur(blur),
                Some(E::Glass) => {
                    self.report
                        .add("Glass effects use Ink's own refraction", &node.name);
                    let share = |value: Option<f64>, usual: f32| {
                        value.map_or(usual, |value| value.clamp(0., 1.) as f32)
                    };
                    let usual = ink::Glass::default();
                    ink::EffectKind::Glass(ink::Glass {
                        tint: "#FFFFFF00".into(),
                        depth: effect
                            .bevel_size
                            .map_or(usual.depth, |size| length(Some(size)).max(0.)),
                        refraction: share(effect.refraction_intensity, usual.refraction),
                        frost: length(effect.radius).max(0.),
                        light: share(effect.specular_intensity, usual.light),
                        ..usual
                    })
                }
                other => {
                    let name = other
                        .as_ref()
                        .map_or("unknown".into(), |kind| format!("{kind:?}").to_lowercase());
                    self.report.add(
                        format!("Unsupported {name} effects were left out"),
                        &node.name,
                    );
                    continue;
                }
            };
            out.push(ink::Effect {
                visible: effect.visible != Some(false),
                kind,
            });
        }
        stack::set_effects(node, out, &mut self.report);
    }

    /// Fills in a path layer's curves. False when the file has none.
    fn outline(
        &mut self,
        node: &mut Node,
        fields: &NodeChange,
        kind: &NodeType,
        size: [f64; 2],
    ) -> bool {
        if *kind == NodeType::Line {
            let mut line = BezPath::new();
            line.move_to((0., 0.));
            line.line_to((size[0], 0.));
            node.path = ink_paths::from_bez(&line);
            return true;
        }
        let vector = fields.vector_data();
        let scale = vector
            .and_then(|vector| vector.normalized_size.as_ref())
            .map_or(Affine::IDENTITY, |normal| {
                let side = |own: f64, normal: f64| if normal > 0. { own / normal } else { 1. };
                Affine::scale_non_uniform(side(size[0], normal.x), side(size[1], normal.y))
            });
        let rounded = fields.corner_radius().is_some_and(|radius| radius > 0.);
        let network = vector
            .and_then(|vector| vector.vector_network_blob)
            .and_then(|blob| vector::network(self.archive.blob(blob)?, scale));
        let stored = self.geometry(fields);

        if let Some(network) = network
            .filter(|network| !network.path.elements().is_empty() && !(rounded && stored.is_some()))
        {
            if network.has_styles {
                self.report.add(
                    "Areas and corners with their own style use the layer's",
                    &node.name,
                );
            }
            if network.has_regions && network.has_loose_lines {
                self.report.add(
                    "Lines beside filled areas may now be filled too",
                    &node.name,
                );
            }
            node.path = ink_paths::from_bez(&network.path);
            node.even_odd = network.even_odd;
            return true;
        }
        if rounded && fields.vector_data().is_some() {
            self.report
                .add("Rounded corners became part of the curves", &node.name);
        }
        let Some((path, even_odd)) = stored else {
            return false;
        };
        node.path = ink_paths::from_bez(&path);
        node.even_odd = even_odd;
        true
    }

    /// The outline Figma computed for a layer's area.
    fn geometry(&self, fields: &NodeChange) -> Option<(BezPath, bool)> {
        let mut whole = BezPath::new();
        let mut even_odd = false;
        for path in fields.fill_geometry()? {
            let Some(blob) = path.commands_blob else {
                continue;
            };
            whole.extend(vector::commands(self.archive.blob(blob)?)?);
            even_odd |= path.winding_rule == Some(fig::WindingRule::Odd);
        }
        (!whole.elements().is_empty()).then_some((whole, even_odd))
    }

    fn text(&mut self, node: &mut Node, fields: &NodeChange) {
        node.kind = Kind::Text;
        let layer = node.name.clone();
        let data = fields.text_data();
        node.text = data
            .and_then(|data| data.characters.clone())
            .unwrap_or_default();
        // Text that has one style throughout may still carry it as a range.
        let mut merged = None;
        if let Some(data) = data {
            let ids = data.character_style_ids.as_deref().unwrap_or(&[]);
            let count = node.text.encode_utf16().count();
            let first = ids.first().copied().unwrap_or(0);
            let same = ids.iter().all(|id| *id == first) && (first == 0 || ids.len() >= count);
            if !same {
                self.report
                    .add("Text with several styles uses the layer's style", &layer);
            } else if first != 0 {
                let style = data
                    .style_override_table
                    .iter()
                    .flatten()
                    .find(|style| style.style_id() == Some(first));
                if let Some(style) = style {
                    let mut all = fields.clone();
                    all.overlay(style.clone());
                    merged = Some(all);
                }
            }
            let listed = |line: &fig::TextLineData| {
                line.line_type
                    .as_ref()
                    .is_some_and(|kind| *kind != fig::LineType::Plain)
            };
            if data.lines.iter().flatten().any(listed) {
                self.report.add("Lists became plain paragraphs", &layer);
            }
        }
        let fields = merged.as_ref().unwrap_or(fields);

        if let Some(font) = fields.font_name() {
            node.font_family.clone_from(&font.family);
            (node.font_weight, node.typography.italic) = face(&font.style);
        }
        node.font_size = fields
            .font_size()
            .map_or(12., |size| (size as f32).clamp(0.1, 4096.));
        let size = node.font_size;
        node.typography.line_height = fields.line_height().and_then(|height| {
            let value = height.value as f32;
            let times = match height.units {
                fig::NumberUnits::Pixels => value / size,
                fig::NumberUnits::Percent if value == 100. => return None,
                fig::NumberUnits::Percent => value / 100.,
                _ => value,
            };
            times.is_finite().then(|| times.clamp(0.1, 100.))
        });
        node.typography.letter_spacing = fields.letter_spacing().map_or(0., |space| {
            let value = space.value as f32;
            let value = match space.units {
                fig::NumberUnits::Pixels => value,
                _ => value / 100. * size,
            };
            if value.is_finite() {
                value.clamp(-4096., 4096.)
            } else {
                0.
            }
        });
        node.typography.align = match fields.text_align_horizontal() {
            Some(fig::TextAlignHorizontal::Center) => ink::TextAlign::Center,
            Some(fig::TextAlignHorizontal::Right) => ink::TextAlign::Right,
            Some(fig::TextAlignHorizontal::Justified) => ink::TextAlign::Justify,
            _ => ink::TextAlign::Left,
        };
        node.typography.vertical_align = match fields.text_align_vertical() {
            Some(fig::TextAlignVertical::Center) => ink::VerticalAlign::Middle,
            Some(fig::TextAlignVertical::Bottom) => ink::VerticalAlign::Bottom,
            _ => ink::VerticalAlign::Top,
        };
        match fields.text_decoration() {
            Some(fig::TextDecoration::Underline) => node.typography.underline = true,
            Some(fig::TextDecoration::Strikethrough) => node.typography.strikethrough = true,
            _ => {}
        }
        node.typography.link = fields
            .hyperlink()
            .and_then(|link| link.url.clone())
            .filter(|link| ink::is_link(link));
        match fields.text_case() {
            Some(fig::TextCase::Upper) => {
                node.text = node.text.to_uppercase();
                self.report
                    .add("Letter case settings changed the text itself", &layer);
            }
            Some(fig::TextCase::Lower) => {
                node.text = node.text.to_lowercase();
                self.report
                    .add("Letter case settings changed the text itself", &layer);
            }
            None | Some(fig::TextCase::Original) => {}
            Some(_) => self
                .report
                .add("Title case and small capitals were left out", &layer),
        }
        if fields.paragraph_spacing().is_some_and(|space| space != 0.)
            || fields.paragraph_indent().is_some_and(|space| space != 0.)
        {
            self.report
                .add("Paragraph spacing and indents were left out", &layer);
        }
        match fields.text_auto_resize() {
            Some(fig::TextAutoResize::WidthAndHeight) => {
                (node.width_mode, node.height_mode) = (Sizing::Fit, Sizing::Fit);
            }
            Some(fig::TextAutoResize::Height) => node.height_mode = Sizing::Fit,
            _ => {}
        }
    }
}

const MISSING_IMAGE: &str = "Images that Figma did not include were left out";

/// Figma saves a plain group as a frame that fits its content.
fn is_group(fields: &NodeChange, kind: &NodeType) -> bool {
    *kind == NodeType::Group
        || fields.resize_to_fit() == Some(true)
            && matches!(fields.stack_mode(), None | Some(fig::StackMode::None))
}

fn justify(fields: &NodeChange) -> ink::Align {
    use fig::StackJustify as J;
    match fields
        .stack_primary_align_items()
        .or(fields.stack_justify())
    {
        Some(J::Center) => ink::Align::Center,
        Some(J::Max) => ink::Align::End,
        Some(J::SpaceBetween | J::SpaceEvenly) => ink::Align::SpaceBetween,
        Some(J::SpaceAround) => ink::Align::SpaceAround,
        _ => ink::Align::Start,
    }
}

/// Figma measures arcs in radians, clockwise from the right.
fn arc(data: &fig::ArcData) -> Option<ink::ArcShape> {
    let start = data.starting_angle.unwrap_or(0.);
    let end = data.ending_angle.unwrap_or(std::f64::consts::TAU);
    let sweep = (end - start).to_degrees().clamp(-360., 360.) as f32;
    let inner = data.inner_radius.unwrap_or(0.).clamp(0., 1.) as f32;
    let shape = ink::ArcShape {
        start: start.to_degrees() as f32,
        sweep,
        inner,
    };
    (shape.start.is_finite() && (sweep.abs() < 359.99 || inner > 0.)).then_some(shape)
}

/// Reads weight and slant from a style name such as `Semi Bold Italic`.
fn face(style: &str) -> (u16, bool) {
    let name: String = style
        .to_lowercase()
        .chars()
        .filter(|c| c.is_alphanumeric())
        .collect();
    let weights = [
        ("extralight", 200),
        ("ultralight", 200),
        ("extrabold", 800),
        ("ultrabold", 800),
        ("semibold", 600),
        ("demibold", 600),
        ("thin", 100),
        ("hairline", 100),
        ("light", 300),
        ("medium", 500),
        ("bold", 700),
        ("black", 900),
        ("heavy", 900),
    ];
    let weight = weights
        .into_iter()
        .find(|(word, _)| name.contains(word))
        .map_or(400, |(_, weight)| weight);
    (weight, name.contains("italic") || name.contains("oblique"))
}

fn label(kind: &NodeType) -> String {
    match kind {
        NodeType::Unlisted(name) if !name.is_empty() => name.to_lowercase().replace('_', " "),
        other => {
            let mut out = String::new();
            for letter in format!("{other:?}").chars() {
                if letter.is_uppercase() && !out.is_empty() {
                    out.push(' ');
                    out.extend(letter.to_lowercase());
                } else {
                    out.push(letter);
                }
            }
            out
        }
    }
}

/// Reads one record without expanding the page around it.
pub fn record(archive: &Archive, id: RecordId) -> Result<NodeChange, String> {
    archive
        .document
        .record(id)
        .map_err(|error| format!("The Figma file cannot be read: {error}"))
}
