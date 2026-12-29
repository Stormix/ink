//! Turns a laid-out page into layers.

use std::collections::{BTreeSet, HashMap};

use ink_model::{
    Align, Appearance, Blend, BlurEffect, Cap, Effect, EffectKind, Fill, GradientShape, ImageFit,
    Kind, Mix, Node, Paint, Point, Shadow, ShadowEffect, ShapeStyle, Sizing, Source, Stop, Stroke,
    TextAlign, TextSpan, VerticalAlign, is_link,
};
use serde::Deserialize;

use super::arrange::{Authored, Container, Display, Item};
use super::css::{self, Colors, Matrix};
use super::grid;
use super::session::Area;
use super::snapshot::Snapshot;

/// Nesting beyond this is flattened, well inside what a document allows.
const MAX_DEPTH: usize = 60;
const NO_BACKGROUND: &str = "its background has no Ink equivalent";

/// Index of the coat, address and fit of a background image.
type Waiting = (usize, String, ImageFit);

/// A layer with its center and angle on the page. Its children are other layers.
#[derive(Default)]
pub struct Layer {
    pub node: Node,
    pub center: (f64, f64),
    pub angle: f64,
    pub children: Vec<usize>,
    pub coats: Vec<Coat>,
    /// The lines the browser broke a wrapped text into.
    pub lines: Vec<String>,
    /// Which font this text asked for, as an index into `Builder::fonts`.
    pub font: Option<usize>,
    /// The same for spans of this text that ask for another font.
    pub span_fonts: Vec<(usize, usize)>,
    pub text: Option<TextKind>,
    /// Where a text of one line is when no layout places it.
    pub tight: Option<Tight>,
    /// What the page says about how this box lays out what is in it.
    pub container: Option<Container>,
    /// What the page says about how it sits among its siblings.
    pub item: Option<Item>,
    /// The shapes of an inline SVG, which no layout places.
    pub drawing: bool,
    /// A frame that the import added around other layers.
    pub made: bool,
    /// Why its layers keep the positions the page gave them.
    pub fixed: Option<String>,
    /// Whether the size along each axis still depends on what its own layout finds.
    pub soft: [bool; 2],
    /// Properties that follow a variable of the page, by property path.
    pub bound: Vec<(String, String)>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TextKind {
    /// One line that is as wide as its words.
    Hug,
    /// As wide as its block lets it be, and wraps in that width.
    Block,
    /// Part of a paragraph that could not become one text.
    Piece,
}

pub struct Tight {
    pub center: (f64, f64),
    pub width: f32,
}

/// What `inkImport.styles()` read from the page.
#[derive(Default, Deserialize)]
pub struct Styles {
    #[serde(default)]
    pub variables: HashMap<String, Value>,
    #[serde(default)]
    elements: HashMap<String, Hint>,
}

/// The value of a variable of the page: a color as hex, or a length in pixels.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Value {
    Color(String),
    Number(f64),
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct Hint {
    w: Authored,
    h: Authored,
    grow: f64,
    basis: Option<f64>,
    columns: Option<String>,
    links: HashMap<String, String>,
}

/// Text that reads on through links, bold words and the like.
struct Run {
    block: usize,
    /// Its text boxes in reading order, also those that are only white space.
    texts: Vec<usize>,
    /// Places in `texts` that a line break comes before.
    breaks: Vec<usize>,
    /// Nothing in it needs a layer of its own.
    plain: bool,
    state: Joining,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Joining {
    Untried,
    Joined,
    Apart,
}

/// How some characters look.
#[derive(PartialEq)]
struct Look {
    color: String,
    family: String,
    size: f32,
    weight: u16,
    spacing: f32,
    italic: bool,
    underline: bool,
    strikethrough: bool,
}

/// Elements that take room in a line of text as one piece.
const WHOLE: [&str; 12] = [
    "IMG", "svg", "CANVAS", "VIDEO", "IFRAME", "INPUT", "TEXTAREA", "SELECT", "BUTTON", "OBJECT",
    "EMBED", "METER",
];

/// A fill, bottom first.
pub enum Coat {
    Color(String),
    Linear {
        angle: f64,
        stops: Vec<Stop>,
    },
    Other(Source),
    /// Waits for an image to load.
    Empty,
}

/// Something the browser still has to provide for a layer.
pub struct Want {
    pub layer: usize,
    /// The element, or `None` for generated content, which cannot be captured by itself.
    pub element: Option<i64>,
    pub area: Area,
    pub name: String,
    pub kind: WantKind,
}

pub enum WantKind {
    /// Put a loaded image in one of the layer's coats. If that fails, capture the element.
    Image {
        url: String,
        fit: ImageFit,
        coat: usize,
        /// Whether a capture would include the contents. `None` leaves the image out.
        instead: Option<bool>,
    },
    /// Replace the layer's fills with a capture.
    Capture { contents: bool, reason: String },
    /// Add the shapes of an inline SVG as children.
    Drawing,
}

/// A family, weight and style, with an element that uses them.
pub struct Font {
    pub list: String,
    weight: String,
    style: String,
    pub element: i64,
}

pub struct Builder<'a> {
    page: &'a Snapshot,
    colors: &'a Colors,
    styles: &'a Styles,
    /// The part of the page being imported.
    bounds: Area,
    pub layers: Vec<Layer>,
    pub wants: Vec<Want>,
    pub fonts: Vec<Font>,
    pub notes: BTreeSet<&'static str>,
    pub skipped_styles: BTreeSet<&'static str>,
    runs: Vec<Run>,
    /// The run each text box belongs to.
    run_of: HashMap<usize, usize>,
}

impl<'a> Builder<'a> {
    pub fn new(page: &'a Snapshot, colors: &'a Colors, styles: &'a Styles, bounds: Area) -> Self {
        let mut builder = Self {
            page,
            colors,
            styles,
            bounds,
            layers: Vec::new(),
            wants: Vec::new(),
            fonts: Vec::new(),
            notes: BTreeSet::new(),
            skipped_styles: BTreeSet::new(),
            runs: Vec::new(),
            run_of: HashMap::new(),
        };
        for at in 0..page.boxes.len() {
            if !page.boxes[at].text && !builder.inline(at) {
                let mut run = Run::new(at);
                builder.gather(at, &mut run);
                builder.close(run);
            }
        }
        builder
    }

    /// Whether the text of an element runs on with the text around it.
    fn inline(&self, at: usize) -> bool {
        !self.page.boxes[at].text
            && matches!(self.css(at, "display"), "inline" | "contents")
            && !WHOLE.contains(&self.page.tag(at))
    }

    /// Whether an element in a line does nothing but style its text.
    fn bare(&self, at: usize) -> bool {
        let plain = |name: &str, value: &str| self.css(at, name) == value;
        css::is_clear(self.color(at, "background-color"))
            && plain("background-image", "none")
            && plain("box-shadow", "none")
            && plain("opacity", "1")
            && plain("visibility", "visible")
            && plain("vertical-align", "baseline")
            && plain("mix-blend-mode", "normal")
            && self.sides(at, "border-", "-width") == [0.; 4]
            && self.length(at, "padding-left") == 0.
            && self.length(at, "padding-right") == 0.
            && self.unsupported(at, self.page.tag(at)).is_none()
    }

    /// Collects the text that reads on inside a block. Boxes that start a line of their own end
    /// it, and what comes after them reads on in another run.
    fn gather(&mut self, at: usize, run: &mut Run) {
        let page = self.page;
        for child in page.in_order(at) {
            if page.tag(child) == "BR" {
                run.breaks.push(run.texts.len());
            } else if page.boxes[child].text {
                if !page.boxes[child].lines.is_empty() {
                    run.plain &= self.css(child, "visibility") == "visible";
                    run.texts.push(child);
                }
            } else if page.pseudo(child).is_some_and(|kind| kind.contains("marker"))
                || matches!(self.css(child, "position"), "absolute" | "fixed")
                || self.css(child, "float") != "none"
            {
                // Outside the line, so the text reads on past it.
            } else if self.inline(child) {
                run.plain &= self.bare(child);
                self.gather(child, run);
            } else if self.css(child, "display").starts_with("inline") {
                run.plain = false;
            } else {
                let block = run.block;
                self.close(std::mem::replace(run, Run::new(block)));
            }
        }
    }

    fn close(&mut self, run: Run) {
        if run.texts.iter().all(|text| is_blank(self.page, *text)) {
            return;
        }
        for text in &run.texts {
            self.run_of.insert(*text, self.runs.len());
        }
        self.runs.push(run);
    }

    fn hint(&self, at: usize) -> Option<&'a Hint> {
        self.styles.elements.get(self.page.path(at)?)
    }

    /// The variable of the page that a property of an element takes its value from.
    fn link(&self, at: usize, property: &str) -> Option<&'a str> {
        let name = self.hint(at)?.links.get(property)?;
        self.styles.variables.contains_key(name).then_some(name)
    }

    /// How an element lays out what is in it, with lengths as they are on the page.
    fn container(&self, at: usize, scale: f64) -> Container {
        let display = self.css(at, "display");
        let display = if display.contains("flex") {
            Display::Flex
        } else if display.contains("grid") {
            Display::Grid
        } else {
            Display::Block
        };
        let direction = self.css(at, "flex-direction");
        // Browsers differ in what they call the ends: flex-end, end or flow-end.
        let justify = match self.css(at, "justify-content") {
            "center" => Align::Center,
            "space-between" => Align::SpaceBetween,
            "space-around" => Align::SpaceAround,
            end if end.ends_with("end") || end == "right" => Align::End,
            _ => Align::Start,
        };
        let justify = match justify {
            Align::Start if direction.ends_with("reverse") => Align::End,
            Align::End if direction.ends_with("reverse") => Align::Start,
            other => other,
        };
        let edge = self.sides(at, "border-", "-width");
        let space = self.sides(at, "padding-", "");
        let named = |property: &str| {
            self.link(at, property)
                .filter(|_| scale == 1.)
                .map(str::to_owned)
        };
        let columns = self.hint(at).and_then(|hint| {
            grid::parse(
                hint.columns.as_deref()?,
                scale,
                self.length(at, "column-gap"),
            )
        });
        let mut tracks = Vec::new();
        if display == Display::Grid {
            tracks = self
                .css(at, "grid-template-columns")
                .split_whitespace()
                .take(usize::from(ink_model::MAX_TRACKS) + 1)
                .map(|track| css::px(track).map(|width| width * scale))
                .collect::<Option<Vec<_>>>()
                .unwrap_or_default();
            if matches!(columns, Some(grid::Columns::Auto { collapse: true, .. })) {
                while tracks.last() == Some(&0.) {
                    tracks.pop();
                }
            }
        }
        let sides = ["top", "right", "bottom", "left"];
        Container {
            display,
            column: direction.starts_with("column"),
            wraps: display == Display::Flex && self.css(at, "flex-wrap") != "nowrap",
            justify,
            align: match self.css(at, "align-items") {
                "center" => Some(Align::Center),
                end if end.ends_with("end") => Some(Align::End),
                start if start.ends_with("start") => Some(Align::Start),
                _ => None,
            },
            gaps: ["column-gap", "row-gap"].map(|name| self.length(at, name) * scale),
            padding: std::array::from_fn(|side| (edge[side] + space[side]) * scale),
            tracks,
            columns,
            gap_names: ["column-gap", "row-gap"].map(named),
            padding_names: std::array::from_fn(|side| {
                named(&format!("padding-{}", sides[side])).filter(|_| edge[side] == 0.)
            }),
        }
    }

    /// How an element sits among its siblings.
    fn item(&self, at: usize, scale: f64) -> Item {
        let hint = self.hint(at);
        let around = self.page.boxes[at].parent;
        let grows = around
            .filter(|around| self.css(*around, "display").contains("flex"))
            .map(|around| usize::from(self.css(around, "flex-direction").starts_with("column")));
        let limit = |name: &str| {
            css::px(self.css(at, name))
                .filter(|limit| *limit > 0.)
                .map(|limit| limit * scale)
        };
        let covers = |start_name: &str, end_name: &str| {
            let (start, end) = (self.css(at, start_name), self.css(at, end_name));
            let span = end
                .strip_prefix("span ")
                .or_else(|| start.strip_prefix("span "));
            let count = match span {
                Some(count) => count.trim().parse::<i32>().ok(),
                None if start_name == "grid-column-start" && start == "1" && end == "-1" => {
                    let columns = self.css(around?, "grid-template-columns");
                    Some(columns.split_whitespace().count() as i32)
                }
                None => end
                    .parse::<i32>()
                    .ok()?
                    .checked_sub(start.parse::<i32>().ok()?),
            };
            count
                .filter(|count| (1..=i32::from(ink_model::MAX_TRACKS)).contains(count))
                .map(|count| count as u16)
        };
        Item {
            floats: matches!(self.css(at, "position"), "absolute" | "fixed"),
            grows: grows.filter(|_| hint.is_some_and(|hint| hint.grow > 0.)),
            basis: hint.and_then(|hint| hint.basis).map(|basis| basis * scale),
            size: hint.map_or([Authored::Unknown; 2], |hint| [hint.w, hint.h]),
            min: [limit("min-width"), limit("min-height")],
            max: [limit("max-width"), limit("max-height")],
            spans: [
                covers("grid-column-start", "grid-column-end").unwrap_or(1),
                covers("grid-row-start", "grid-row-end").unwrap_or(1),
            ],
        }
    }

    /// Whether a layer has the box of an element.
    fn covers(&self, at: usize, layer: usize) -> bool {
        let area = self.page.boxes[at].area;
        let layer = &self.layers[layer];
        let (w, h) = (f64::from(layer.node.width), f64::from(layer.node.height));
        layer.angle == 0.
            && (layer.center.0 - w / 2. - area.x).abs() <= 1.
            && (layer.center.1 - h / 2. - area.y).abs() <= 1.
            && (w - area.width).abs() <= 1.
            && (h - area.height).abs() <= 1.
    }

    /// Tells a layer how the box that it stands in for sits among its siblings.
    fn stand_in(&mut self, at: usize, scale: f64, layers: &[usize]) {
        let item = self.item(at, scale);
        for index in layers {
            let same = layers.len() == 1 && self.covers(at, *index);
            let layer = &mut self.layers[*index];
            // A layer in a smaller box keeps what its own styles say about its size. What it
            // grew along was the box that is gone.
            let inner = layer.item.take().unwrap_or_default();
            layer.item = Some(if same {
                item.clone()
            } else {
                Item {
                    floats: item.floats || inner.floats,
                    grows: None,
                    basis: None,
                    ..inner
                }
            });
        }
    }

    /// Builds the element at `at` under a frame that covers the imported area. `None` imports the
    /// whole page.
    pub fn root(&mut self, at: Option<usize>, name: &str) -> usize {
        let mut coats = Vec::new();
        let mut images = Vec::new();
        let children = match at {
            Some(at) => {
                let outer = self
                    .page
                    .ancestors(at)
                    .collect::<Vec<_>>()
                    .into_iter()
                    .rev()
                    .filter_map(|at| self.own_matrix(at))
                    .fold(Matrix::IDENTITY, Matrix::over);
                self.element(at, outer, 1)
            }
            None => {
                // The page takes its background from <html>, or else from <body>.
                let sources = ["HTML", "BODY"].map(|tag| self.page.find_tag(tag));
                for at in sources.into_iter().flatten() {
                    if !coats.is_empty() || !images.is_empty() {
                        break;
                    }
                    let size = (self.bounds.width, self.bounds.height);
                    let tiled = sources[0].is_some_and(|html| {
                        let tile = self.page.boxes[html].area;
                        (tile.height - size.1).abs() > 1. || (tile.width - size.0).abs() > 1.
                    });
                    match self.background(at, size) {
                        Some((found, _))
                            if tiled
                                && found.iter().any(|coat| !matches!(coat, Coat::Color(_))) =>
                        {
                            images.push((
                                at,
                                WantKind::Capture {
                                    contents: false,
                                    reason: "it repeats across the page".into(),
                                },
                            ));
                        }
                        Some((found, waiting)) => {
                            coats = found;
                            images.extend(
                                waiting
                                    .into_iter()
                                    .map(|image| (at, waiting_for(image, Some(false)))),
                            );
                        }
                        None => images.push((
                            at,
                            WantKind::Capture {
                                contents: false,
                                reason: NO_BACKGROUND.into(),
                            },
                        )),
                    }
                }
                if coats.is_empty() && images.is_empty() {
                    coats.push(Coat::Color("#FFFFFF".into()));
                }
                sources[1]
                    .or(sources[0])
                    .map(|at| self.children(at, Matrix::IDENTITY, 1))
                    .unwrap_or_default()
            }
        };
        if at.is_some()
            && let [only] = children[..]
            && self.layers[only].node.kind != Kind::Text
        {
            name.clone_into(&mut self.layers[only].node.name);
            return only;
        }
        // The page's own box says how its sections follow each other, if it is the whole frame.
        let whole = self.page.find_tag("BODY").filter(|body| {
            let area = self.page.boxes[*body].area;
            let same = |a: f64, b: f64| (a - b).abs() <= 1.;
            at.is_none()
                && same(area.x, self.bounds.x)
                && same(area.y, self.bounds.y)
                && same(area.width, self.bounds.width)
                && same(area.height, self.bounds.height)
        });
        let root = self.push(Layer {
            node: Node {
                name: name.to_owned(),
                kind: Kind::Frame,
                width: self.bounds.width as f32,
                height: self.bounds.height as f32,
                clip: true,
                ..Node::default()
            },
            center: self.bounds.center(),
            children,
            coats,
            container: Some(whole.map_or_else(Container::default, |body| self.container(body, 1.))),
            // A page is at least as tall as the window it was read in.
            item: Some(Item {
                min: [None, Some(self.bounds.height)],
                ..Item::default()
            }),
            ..Layer::default()
        });
        for (at, kind) in images {
            self.wants.push(Want {
                layer: root,
                element: Some(self.page.backend(at)),
                area: self.bounds,
                name: "page background".into(),
                kind,
            });
        }
        root
    }

    pub fn push(&mut self, layer: Layer) -> usize {
        self.layers.push(layer);
        self.layers.len() - 1
    }

    fn css(&self, at: usize, name: &str) -> &'a str {
        self.page.style(at, name)
    }

    fn color(&self, at: usize, name: &str) -> &'a str {
        self.colors
            .get(self.css(at, name))
            .map_or("#00000000", String::as_str)
    }

    fn length(&self, at: usize, name: &str) -> f64 {
        css::px(self.css(at, name)).unwrap_or_default()
    }

    fn sides(&self, at: usize, before: &str, after: &str) -> [f64; 4] {
        ["top", "right", "bottom", "left"]
            .map(|side| self.length(at, &format!("{before}{side}{after}")))
    }

    /// `None` for transforms that a layer cannot have.
    fn own_matrix(&self, at: usize) -> Option<Matrix> {
        if self.css(at, "display") == "inline" {
            return Some(Matrix::IDENTITY);
        }
        css::transform(
            self.css(at, "rotate"),
            self.css(at, "scale"),
            self.css(at, "transform"),
        )
    }

    fn block(&self, text: usize) -> usize {
        self.page
            .ancestors(text)
            .find(|at| !self.inline(*at))
            .unwrap_or(text)
    }

    fn children(&mut self, at: usize, matrix: Matrix, depth: usize) -> Vec<usize> {
        let page = self.page;
        let mut layers = Vec::new();
        for child in &page.boxes[at].children {
            if page.boxes[*child].text {
                self.text(*child, matrix, &mut layers);
            } else {
                layers.extend(self.element(*child, matrix, depth));
            }
        }
        layers
    }

    fn element(&mut self, at: usize, outer: Matrix, depth: usize) -> Vec<usize> {
        let layout = &self.page.boxes[at];
        let area = layout.area;
        let clips = ["overflow-x", "overflow-y"]
            .iter()
            .any(|axis| self.css(at, axis) != "visible");
        // Pages hide text meant for screen readers in boxes of one pixel.
        if self.css(at, "opacity") == "0" || (clips && area.width <= 1. && area.height <= 1.) {
            return Vec::new();
        }
        let tag = self.page.tag(at);
        let placed = self
            .own_matrix(at)
            .map(|own| outer.over(own))
            .and_then(|matrix| Some((matrix, matrix.parts()?)));
        let Some((matrix, (angle, sx, sy))) = placed else {
            return self.capture(at, "it is skewed, mirrored or in 3D");
        };
        if let Some(reason) = self.unsupported(at, tag) {
            return self.capture(at, reason);
        }
        if layout.children.is_empty() && (area.width <= 0. || area.height <= 0.) {
            return Vec::new();
        }

        let scale = (sx * sy).sqrt();
        let (width, height) = self.size(at, angle, sx, sy);
        let mut layer = Layer {
            node: Node {
                name: self.name(at),
                width: width as f32,
                height: height as f32,
                opacity: self.css(at, "opacity").parse().unwrap_or(1.),
                ..Node::default()
            },
            center: area.center(),
            angle,
            ..Layer::default()
        };
        let index = self.push(Layer::default());
        let shown = self.css(at, "visibility") == "visible" && area.width > 0. && area.height > 0.;
        let mut visual = layer.node.opacity < 1.;
        let mut wants = Vec::new();
        let picture = tag == "IMG";
        if shown {
            visual |= self.borders(at, tag, &mut layer.node, scale);
            let round = self.corners(at, &mut layer.node, width, height, scale);
            visual |= self.effects(at, &mut layer.node, scale);
            if let Some(side) = self.painted_side(at)
                && layer.node.stroke.is_some()
                && let Some(name) = self.link(at, &format!("border-{side}-color"))
                && ["top", "right", "bottom", "left"].into_iter().all(|side| {
                    self.length(at, &format!("border-{side}-width")) == 0.
                        || self.link(at, &format!("border-{side}-color")) == Some(name)
                })
            {
                layer.bound.push(("stroke.color".into(), name.into()));
            }
            if layer.node.radius > 0.
                && scale == 1.
                && let Some(name) = self.link(at, "border-top-left-radius")
                && ["top-right", "bottom-right", "bottom-left"].into_iter().all(|corner| {
                    self.link(at, &format!("border-{corner}-radius")) == Some(name)
                })
            {
                layer.bound.push(("radius".into(), name.into()));
            }
            match self.background(at, (width / sx, height / sy)) {
                Some((coats, images)) => {
                    if matches!(coats.first(), Some(Coat::Color(_)))
                        && let Some(name) = self.link(at, "background-color")
                    {
                        layer.bound.push(("fill".into(), name.into()));
                    }
                    layer.coats = coats;
                    let instead = (angle == 0.).then_some(false);
                    wants.extend(images.into_iter().map(|image| waiting_for(image, instead)));
                }
                None if angle == 0. && self.page.pseudo(at).is_none() => {
                    wants.push(WantKind::Capture {
                        contents: false,
                        reason: NO_BACKGROUND.into(),
                    });
                }
                None => return self.capture(at, NO_BACKGROUND),
            }
            if picture {
                let fit = match self.css(at, "object-fit") {
                    "fill" => Some(ImageFit::Stretch),
                    "cover" => Some(ImageFit::Cover),
                    "contain" => Some(ImageFit::Contain),
                    _ => None,
                };
                let centered = self.css(at, "object-position") == "50% 50%";
                let source = self.page.source(at);
                match fit {
                    Some(fit) if centered || fit == ImageFit::Stretch => {
                        layer.coats.push(Coat::Empty);
                        wants.push(WantKind::Image {
                            url: source.to_owned(),
                            fit,
                            coat: layer.coats.len() - 1,
                            instead: Some(true),
                        });
                    }
                    _ => return self.capture(at, "its image is placed in a way Ink cannot repeat"),
                }
            }
            if tag == "svg" {
                wants.push(WantKind::Drawing);
            }
            visual |= !layer.coats.is_empty() || !wants.is_empty();
            if round && layout.children.is_empty() {
                layer.node.kind = Kind::Ellipse;
                layer.node.radius = 0.;
            } else if round {
                self.skipped_styles.insert("border-radius");
                self.notes
                    .insert("Some elliptical corners became circular ones.");
            }
        }

        if tag != "svg" && !picture {
            layer.children = self.children(at, matrix, depth + 1);
            if shown && matches!(tag, "INPUT" | "TEXTAREA") {
                layer
                    .children
                    .extend(self.field(at, tag, angle, scale, (width, height)));
            }
        }
        layer.node.clip = clips && !layer.children.is_empty() && !matches!(tag, "HTML" | "BODY")
            || tag == "svg" && clips;
        // The pieces of a paragraph stay together in a frame, so that the frames around it can
        // still be rows and columns.
        let pieces = layer
            .children
            .iter()
            .any(|child| self.layers[*child].text == Some(TextKind::Piece));
        // Even a single visible child can leave other grid columns empty.
        let grid = self.css(at, "display").contains("grid") && layer.children.len() == 1;
        let few = depth > MAX_DEPTH || (layer.children.len() < 2 && !grid);
        // A box that takes the room its siblings leave, or stops growing at some width, says how
        // the layout reflows. It stays unless its only layer has the same box.
        let item = self.item(at, scale);
        let shapes = angle == 0.
            && (item.grows.is_some() || item.max[0].is_some())
            && matches!(layer.children[..], [only] if !self.covers(at, only));
        if !layer.node.clip && !visual && !pieces && !shapes && few {
            self.stand_in(at, scale, &layer.children);
            return layer.children;
        }
        if !layer.children.is_empty() || tag == "svg" {
            layer.node.kind = Kind::Frame;
        }
        if angle == 0. && layer.node.shadow.is_none() && area.meet(self.bounds).is_none() {
            return Vec::new();
        }
        layer.drawing = tag == "svg";
        layer.item = Some(item);
        layer.container = Some(self.container(at, scale));
        if pieces {
            layer.fixed = Some("its text has pieces that Ink cannot join".into());
        }
        let name = layer.node.name.clone();
        self.layers[index] = layer;
        let element = self
            .page
            .pseudo(at)
            .is_none()
            .then(|| self.page.backend(at));
        for kind in wants {
            self.wants.push(Want {
                layer: index,
                element,
                area,
                name: name.clone(),
                kind,
            });
        }
        vec![index]
    }

    /// Why an element has to come in as a picture.
    fn unsupported(&self, at: usize, tag: &str) -> Option<&'static str> {
        let kind = self.page.attribute(at, "type").unwrap_or_default();
        Some(match tag {
            "CANVAS" => "it is a canvas",
            "VIDEO" => "it is a video",
            "IFRAME" | "FRAME" | "OBJECT" | "EMBED" => "it is another page",
            "SELECT" | "METER" | "PROGRESS" => "it is a native control",
            "INPUT"
                if matches!(
                    kind.to_ascii_lowercase().as_str(),
                    "checkbox"
                        | "radio"
                        | "range"
                        | "color"
                        | "file"
                        | "image"
                        | "date"
                        | "time"
                        | "datetime-local"
                        | "month"
                        | "week"
                ) =>
            {
                "it is a native control"
            }
            "MATH" | "math" => "it is a formula",
            _ if self.css(at, "clip-path") != "none" => "it has a clip path",
            _ if self.css(at, "mask-image") != "none" => "it has a mask",
            _ if self.css(at, "background-clip").contains("text") => {
                "its background fills its text"
            }
            _ if self.css(at, "filter") != "none"
                && css::blur(self.css(at, "filter")).is_none() =>
            {
                "it has a filter"
            }
            _ if self.css(at, "writing-mode") != "horizontal-tb" => "its text runs vertically",
            _ => return None,
        })
    }

    fn capture(&mut self, at: usize, reason: &str) -> Vec<usize> {
        let Some(area) = self.page.boxes[at].area.meet(self.bounds) else {
            return Vec::new();
        };
        if self.css(at, "visibility") != "visible" {
            return Vec::new();
        }
        let name = self.name(at);
        let layer = self.push(Layer {
            node: Node {
                name: name.clone(),
                width: area.width as f32,
                height: area.height as f32,
                opacity: self.css(at, "opacity").parse().unwrap_or(1.),
                appearance: Appearance {
                    blend: self.blend(at),
                    ..Appearance::default()
                },
                ..Node::default()
            },
            center: area.center(),
            item: Some(self.item(at, 1.)),
            ..Layer::default()
        });
        self.wants.push(Want {
            layer,
            element: self
                .page
                .pseudo(at)
                .is_none()
                .then(|| self.page.backend(at)),
            area,
            name,
            kind: WantKind::Capture {
                contents: true,
                reason: reason.to_owned(),
            },
        });
        vec![layer]
    }

    fn name(&self, at: usize) -> String {
        if let Some(pseudo) = self.page.pseudo(at) {
            return pseudo.to_owned();
        }
        let tag = self.page.tag(at).to_ascii_lowercase();
        let attribute = |name| {
            self.page
                .attribute(at, name)
                .map(str::trim)
                .filter(|value| !value.is_empty())
        };
        let class = || attribute("class")?.split_whitespace().next();
        let name = if let Some(label) = attribute("aria-label").or_else(|| attribute("alt")) {
            label.to_owned()
        } else if let Some(id) = attribute("id") {
            format!("{tag}#{id}")
        } else if let Some(class) = class() {
            format!("{tag}.{class}")
        } else {
            tag
        };
        shorten(&name)
    }

    /// Size without rotation. Bounds of rotated boxes are larger than the boxes.
    fn size(&self, at: usize, angle: f64, sx: f64, sy: f64) -> (f64, f64) {
        let layout = &self.page.boxes[at];
        let area = layout.area;
        if angle == 0. {
            return (area.width, area.height);
        }
        unrotate(area, angle).unwrap_or_else(|| {
            layout
                .plain
                .map_or((area.width, area.height), |(w, h)| (w * sx, h * sy))
        })
    }

    /// The first side with a border that shows. The layer's stroke takes its color.
    fn painted_side(&self, at: usize) -> Option<&'static str> {
        ["top", "right", "bottom", "left"].into_iter().find(|side| {
            let line = self.css(at, &format!("border-{side}-style"));
            let paint = self.color(at, &format!("border-{side}-color"));
            self.length(at, &format!("border-{side}-width")) > 0.
                && !matches!(line, "none" | "hidden")
                && !css::is_clear(paint)
        })
    }

    fn blend(&self, at: usize) -> Blend {
        let name = self.css(at, "mix-blend-mode");
        Blend::ALL
            .into_iter()
            .find(|blend| blend.css() == name)
            .unwrap_or_default()
    }

    /// Adds the border and returns whether there is one.
    fn borders(&mut self, at: usize, tag: &str, node: &mut Node, scale: f64) -> bool {
        let names = ["top", "right", "bottom", "left"];
        let mut widths = self.sides(at, "border-", "-width");
        let mut color = None;
        let mut style = "solid";
        let mut mixed = false;
        for (width, side) in widths.iter_mut().zip(names) {
            let line = self.css(at, &format!("border-{side}-style"));
            let paint = self.color(at, &format!("border-{side}-color"));
            if matches!(line, "none" | "hidden") || css::is_clear(paint) {
                *width = 0.;
            }
            if *width > 0. {
                mixed |= color.is_some_and(|color| color != paint);
                color.get_or_insert(paint);
                style = line;
            }
        }
        let Some(color) = color else { return false };
        if matches!(tag, "INPUT" | "TEXTAREA" | "BUTTON") && matches!(style, "inset" | "outset") {
            // The computed border of an unstyled control is not the one the browser draws.
            node.stroke = Some(Stroke {
                color: "#767676".into(),
                width: scale as f32,
            });
            node.radius = (2. * scale) as f32;
            return true;
        }
        if mixed {
            self.skipped_styles.insert("border-color");
            self.notes
                .insert("Borders with a different color on each side use the first color.");
        }
        let widest = widths.into_iter().fold(0., f64::max) * scale;
        node.stroke = Some(Stroke {
            color: color.to_owned(),
            width: widest as f32,
        });
        let stroke = &mut node.appearance.stroke;
        if widths.iter().any(|width| *width != widths[0]) {
            stroke.sides = Some(widths.map(|width| (width * scale) as f32));
        }
        match style {
            "dashed" => stroke.dashes = vec![(widest * 2.) as f32, widest as f32],
            "dotted" => {
                stroke.dashes = vec![0., (widest * 2.) as f32];
                stroke.cap = Cap::Round;
            }
            "solid" => {}
            _ => {
                self.skipped_styles.insert("border-style");
                self.notes
                    .insert("Double, groove, ridge, inset and outset borders became solid.");
            }
        }
        true
    }

    /// Adds the corner radii and returns whether the box is really an ellipse.
    fn corners(&self, at: usize, node: &mut Node, width: f64, height: f64, scale: f64) -> bool {
        let (w, h) = (width / scale, height / scale);
        let corners = ["top-left", "top-right", "bottom-right", "bottom-left"].map(|corner| {
            let value = self.css(at, &format!("border-{corner}-radius"));
            let (x, y) = value.split_once(' ').unwrap_or((value, value));
            (
                css::length(x, w).unwrap_or_default(),
                css::length(y, h).unwrap_or_default(),
            )
        });
        if corners.iter().all(|(x, y)| *x <= 0. || *y <= 0.) {
            return false;
        }
        // Radii that do not fit are all reduced by the same share.
        let [tl, tr, br, bl] = corners;
        let fit = [
            w / (tl.0 + tr.0),
            w / (bl.0 + br.0),
            h / (tl.1 + bl.1),
            h / (tr.1 + br.1),
        ]
        .into_iter()
        .filter(|share| share.is_finite())
        .fold(1., f64::min);
        let radii = corners.map(|(x, y)| (x.min(y) * fit * scale) as f32);
        if radii.iter().all(|radius| (radius - radii[0]).abs() < 0.01) {
            node.radius = radii[0];
        } else {
            node.shape = ShapeStyle {
                corners: Some(radii),
                ..ShapeStyle::default()
            };
        }
        corners.iter().all(|(x, y)| {
            (x * fit - y * fit).abs() > 1. && x * fit >= w / 2. - 0.5 && y * fit >= h / 2. - 0.5
        })
    }

    fn effects(&mut self, at: usize, node: &mut Node, scale: f64) -> bool {
        let mut effects = Vec::new();
        for shadow in css::shadows(self.css(at, "box-shadow"), self.colors)
            .into_iter()
            .rev()
        {
            let entry = ShadowEffect {
                x: (shadow.x * scale) as f32,
                y: (shadow.y * scale) as f32,
                blur: (shadow.blur * scale) as f32,
                spread: (shadow.spread * scale) as f32,
                color: shadow.color,
                ..ShadowEffect::default()
            };
            effects.push(if shadow.inset {
                EffectKind::InnerShadow(entry)
            } else {
                EffectKind::DropShadow(entry)
            });
        }
        // The first shadow has its own property, which older tools also read.
        if let Some(EffectKind::DropShadow(first)) = effects.first().cloned() {
            effects.remove(0);
            node.shadow = Some(Shadow {
                x: first.x,
                y: first.y,
                blur: first.blur,
                spread: first.spread,
                color: first.color,
            });
        }
        // CSS gives the deviation of a blur and Ink twice that.
        let radius = |value: &str| css::blur(value).filter(|blur| *blur > 0.);
        if let Some(blur) = radius(self.css(at, "filter")) {
            effects.push(EffectKind::LayerBlur(BlurEffect::even(
                (blur * 2. * scale) as f32,
            )));
        }
        let behind = self.css(at, "backdrop-filter");
        if let Some(blur) = radius(behind) {
            effects.push(EffectKind::BackdropBlur(BlurEffect::even(
                (blur * 2. * scale) as f32,
            )));
        } else if behind != "none" {
            self.skipped_styles.insert("backdrop-filter");
            self.notes
                .insert("Backdrop filters other than a plain blur were left out.");
        }
        node.appearance.blend = self.blend(at);
        let any =
            node.shadow.is_some() || !effects.is_empty() || node.appearance.blend != Blend::Normal;
        node.appearance.effects = effects
            .into_iter()
            .map(|kind| Effect {
                visible: true,
                kind,
            })
            .collect();
        any
    }

    /// The fills of an element and the images they wait for, or `None` if Ink cannot draw them.
    fn background(
        &self,
        at: usize,
        (width, height): (f64, f64),
    ) -> Option<(Vec<Coat>, Vec<Waiting>)> {
        let mut coats = Vec::new();
        let mut images = Vec::new();
        let color = self.color(at, "background-color");
        if !css::is_clear(color) {
            coats.push(Coat::Color(color.to_owned()));
        }
        let entries = css::split(self.css(at, "background-image"), ',');
        let option = |name: &str, index: usize| {
            let values = css::split(self.css(at, name), ',');
            values
                .get(index % values.len().max(1))
                .copied()
                .unwrap_or_default()
        };
        for (index, entry) in entries.iter().enumerate().rev() {
            if *entry == "none" {
                continue;
            }
            let size = option("background-size", index);
            let centered = option("background-position", index) == "50% 50%";
            if let Some(url) = entry.strip_prefix("url(") {
                let url = url.strip_suffix(')')?.trim_matches('"');
                let fit = match size {
                    "cover" if centered => ImageFit::Cover,
                    "contain" if centered && option("background-repeat", index) == "no-repeat" => {
                        ImageFit::Contain
                    }
                    "100% 100%" => ImageFit::Stretch,
                    _ => return None,
                };
                images.push((coats.len(), url.to_owned(), fit));
                coats.push(Coat::Empty);
                continue;
            }
            if !matches!(
                size,
                "auto" | "auto auto" | "cover" | "contain" | "100% 100%" | "100%"
            ) {
                return None;
            }
            let gradient = css::gradient(entry, width, height, self.colors)?;
            let stops = gradient
                .stops
                .into_iter()
                .map(|(offset, color)| Stop {
                    offset: offset as f32,
                    color,
                })
                .collect();
            coats.push(coat(gradient.shape, stops, width, height));
        }
        Some((coats, images))
    }

    fn text(&mut self, at: usize, matrix: Matrix, out: &mut Vec<usize>) {
        let page = self.page;
        if is_blank(page, at) || self.css(at, "visibility") != "visible" {
            return;
        }
        let Some((angle, sx, sy)) = matrix.parts() else {
            return;
        };
        let scale = (sx * sy).sqrt();
        let run = self.run_of.get(&at).copied();
        if let Some(run) = run {
            let state = self.runs[run].state;
            if state == Joining::Joined {
                return;
            }
            if state == Joining::Untried {
                let joined = (self.runs[run].plain && angle == 0.)
                    .then(|| self.paragraph(run, scale))
                    .flatten();
                self.runs[run].state = match joined {
                    Some(_) => Joining::Joined,
                    None => Joining::Apart,
                };
                if let Some(layer) = joined {
                    out.push(layer);
                    return;
                }
            }
        }
        let color = self.color(at, "-webkit-text-fill-color");
        if css::is_clear(color) {
            return;
        }
        let block = self.block(at);
        let mut node = self.type_style(at, scale);
        let look = self.look(at, block, scale);
        node.typography.underline = look.underline;
        node.typography.strikethrough = look.strikethrough;
        node.typography.link = self.address(at);
        let font = self.font(at);
        let size = f64::from(node.font_size);
        let line_height = css::px(self.css(at, "line-height")).map(|height| height * scale);
        let lines: Vec<_> = page.boxes[at]
            .lines
            .iter()
            .filter(|line| !line.text.trim().is_empty())
            .collect();
        let others = run.is_some_and(|run| {
            let texts = &self.runs[run].texts;
            texts.iter().filter(|text| !is_blank(page, **text)).count() > 1
        });
        let apart = lines.len() > 1 || others;
        if apart {
            self.notes.insert(
                "Paragraphs with boxes, icons or raised text in their lines became one text layer per piece and line.",
            );
        }
        if node.typography.align == TextAlign::Justify {
            self.skipped_styles.insert("text-align");
            self.notes
                .insert("Justified text in such paragraphs has ordinary word spacing.");
        }
        // Each piece has the position the browser gave it, so its alignment no longer matters.
        node.typography.align = TextAlign::Start;
        for line in lines {
            let (width, height) = if angle == 0. {
                (line.area.width, line.area.height)
            } else {
                unrotate(line.area, angle).unwrap_or_else(|| {
                    let (sin, cos) = angle.to_radians().sin_cos();
                    let height = size * 1.35;
                    (
                        ((line.area.width - height * sin.abs()) / cos.abs()).max(1.),
                        height,
                    )
                })
            };
            let text = line.text.trim_end().to_owned();
            let mut node = node.clone();
            node.name = shorten(&text);
            node.text = text;
            node.width = width as f32;
            node.height = line_height.unwrap_or(height) as f32;
            node.width_mode = Sizing::Fit;
            node.height_mode = Sizing::Fit;
            node.typography.line_height = line_height.and_then(|height| ratio(height, size));
            let mut layer = Layer {
                node,
                center: line.area.center(),
                angle,
                coats: vec![Coat::Color(color.to_owned())],
                font: Some(font),
                text: Some(if apart { TextKind::Piece } else { TextKind::Hug }),
                ..Layer::default()
            };
            self.bind_text(&mut layer, at, scale, std::iter::once((at, &look)));
            out.push(self.push(layer));
        }
    }

    /// The address a text links to.
    fn address(&self, at: usize) -> Option<String> {
        let page = self.page;
        page.ancestors(at)
            .find(|up| page.tag(*up) == "A")
            .and_then(|up| page.attribute(up, "href"))
            .filter(|link| is_link(link))
            .map(str::to_owned)
    }

    /// What sets the characters of a text box apart from others in the same paragraph.
    fn look(&self, at: usize, block: usize, scale: f64) -> Look {
        let mut look = Look {
            color: self.color(at, "-webkit-text-fill-color").to_owned(),
            family: self.css(at, "font-family").to_owned(),
            size: ((self.length(at, "font-size") * scale) as f32).clamp(0.1, 4096.),
            weight: self
                .css(at, "font-weight")
                .parse::<f32>()
                .map_or(400, |weight| weight.clamp(1., 1000.) as u16),
            spacing: (self.length(at, "letter-spacing") * scale) as f32,
            italic: self.css(at, "font-style") != "normal",
            underline: false,
            strikethrough: false,
        };
        for up in std::iter::once(at).chain(self.page.ancestors(at)) {
            let lines = self.css(up, "text-decoration-line");
            look.underline |= lines.contains("underline");
            look.strikethrough |= lines.contains("line-through");
            if up == block {
                break;
            }
        }
        look
    }

    /// One text layer for a whole run, with spans where its style changes. `None` if the lines
    /// are not where a single text would put them.
    fn paragraph(&mut self, run: usize, scale: f64) -> Option<usize> {
        struct Row {
            top: f64,
            bottom: f64,
            left: f64,
            right: f64,
            text: String,
        }
        let page = self.page;
        let block = self.runs[run].block;
        let texts = self.runs[run].texts.clone();
        let breaks = self.runs[run].breaks.clone();
        let units = |text: &str| text.encode_utf16().count() as u32;

        let mut full = String::new();
        let mut length = 0;
        let mut rows: Vec<Row> = Vec::new();
        // The characters each text box added, with the box.
        let mut parts: Vec<(usize, u32, u32)> = Vec::new();
        let (mut space, mut broke) = (false, false);
        for (place, text) in texts.iter().copied().enumerate() {
            broke |= breaks.contains(&place);
            let layout = &page.boxes[text];
            if !is_blank(page, text) && css::is_clear(self.color(text, "-webkit-text-fill-color")) {
                return None;
            }
            let collapses = self.css(text, "white-space-collapse") == "collapse";
            let mut start = None;
            for (count, line) in layout.lines.iter().enumerate() {
                broke |= count > 0 && line.broken;
                space |= !line.joined || line.text.starts_with(char::is_whitespace);
                let words = match collapses {
                    true => line.text.trim(),
                    false => line.text.trim_end(),
                };
                if words.trim().is_empty() {
                    space |= !line.text.is_empty();
                    continue;
                }
                let between = match (full.is_empty(), broke, space) {
                    (true, ..) => "",
                    (_, true, _) => "\n",
                    (_, _, true) => " ",
                    _ => "",
                };
                full.push_str(between);
                length += units(between);
                start.get_or_insert(length);
                full.push_str(words);
                length += units(words);
                (broke, space) = (false, line.text.ends_with(char::is_whitespace));

                let area = line.area;
                let middle = area.center().1;
                let same = rows
                    .last()
                    .is_some_and(|row| between != "\n" && middle > row.top && middle < row.bottom);
                if !same {
                    rows.push(Row {
                        top: area.y,
                        bottom: area.y + area.height,
                        left: area.x,
                        right: area.x + area.width,
                        text: String::new(),
                    });
                }
                let row = rows.last_mut()?;
                row.top = row.top.min(area.y);
                row.bottom = row.bottom.max(area.y + area.height);
                row.left = row.left.min(area.x);
                row.right = row.right.max(area.x + area.width);
                if !row.text.is_empty() {
                    row.text.push_str(between);
                }
                row.text.push_str(words.trim_start());
            }
            space |= layout.trails;
            if let Some(start) = start {
                parts.push((text, start, length));
            }
        }
        // Styles are told apart by span, and a text has room for only so many.
        if rows.is_empty() || parts.len() > 512 {
            return None;
        }

        // The style most of the characters have is the layer's own.
        let looks: Vec<_> = parts
            .iter()
            .map(|(text, ..)| self.look(*text, block, scale))
            .collect();
        let weight = |look: &Look| {
            let same = parts.iter().zip(&looks).filter(|(_, other)| *other == look);
            same.map(|((_, start, end), _)| end - start).sum::<u32>()
        };
        let base = (0..looks.len()).max_by_key(|place| weight(&looks[*place]))?;
        let first = parts[base].0;
        let mut node = self.type_style(first, scale);
        let size = f64::from(node.font_size);
        node.typography.underline = looks[base].underline;
        node.typography.strikethrough = looks[base].strikethrough;
        let font = self.font(first);
        let mut span_fonts = Vec::new();
        for ((text, start, end), look) in parts.iter().zip(&looks) {
            let base = &looks[base];
            if look == base {
                continue;
            }
            let span = TextSpan {
                start: *start,
                end: *end,
                color: (look.color != base.color).then(|| look.color.clone()),
                font_family: (look.family != base.family).then(|| look.family.clone()),
                font_size: (look.size != base.size).then_some(look.size),
                font_weight: (look.weight != base.weight).then_some(look.weight),
                letter_spacing: (look.spacing != base.spacing).then_some(look.spacing),
                italic: (look.italic != base.italic).then_some(look.italic),
                underline: (look.underline != base.underline).then_some(look.underline),
                strikethrough: (look.strikethrough != base.strikethrough)
                    .then_some(look.strikethrough),
                ..TextSpan::default()
            };
            if span.font_family.is_some() {
                span_fonts.push((node.typography.spans.len(), self.font(*text)));
            }
            node.typography.spans.push(span);
        }
        let links: BTreeSet<_> = parts.iter().map(|(text, ..)| self.address(*text)).collect();
        if links.len() == 1 {
            node.typography.link = links.into_iter().next().flatten();
        } else {
            self.notes.insert(
                "Links inside a paragraph kept their color and underline, but a text layer holds one address, so theirs were left out.",
            );
        }

        // Where the block lets its text be.
        let edge = self.sides(block, "border-", "-width");
        let space = self.sides(block, "padding-", "");
        let around = page.boxes[block].area;
        let left = around.x + (edge[3] + space[3]) * scale;
        let width = around.width - (edge[1] + edge[3] + space[1] + space[3]) * scale;
        let right = left + width;
        let placed = rows.iter().all(|row| match node.typography.align {
            TextAlign::Center => (row.left + row.right - left - right).abs() < 2.,
            TextAlign::Right => (row.right - right).abs() < 1.,
            _ => (row.left - left).abs() < 1.,
        });
        let (top, bottom) = (&rows[0], &rows[rows.len() - 1]);
        let one = rows.len() == 1;
        let set = css::px(self.css(first, "line-height")).map(|height| height * scale);
        let pitch = match one {
            true => set.unwrap_or(top.bottom - top.top),
            false => (bottom.top + bottom.bottom - top.top - top.bottom) / 2. / (rows.len() - 1) as f64,
        };
        if pitch <= 0. || width <= 0. || !placed && !one {
            return None;
        }
        let height = pitch * rows.len() as f64;
        let middle = (top.top + top.bottom) / 2. - pitch / 2. + height / 2.;
        let hugged = ((top.left + top.right) / 2., top.right - top.left);
        let wide = placed && !(one && width - hugged.1 <= 1.);
        node.name = shorten(&full);
        node.text = full;
        node.height = height as f32;
        node.height_mode = Sizing::Fit;
        node.typography.line_height = match (one, set) {
            (true, None) => None,
            _ => ratio(pitch, size),
        };
        let mut layer = Layer {
            node,
            coats: vec![Coat::Color(looks[base].color.clone())],
            lines: match one {
                true => Vec::new(),
                false => rows.iter().map(|row| row.text.trim().to_owned()).collect(),
            },
            font: Some(font),
            span_fonts,
            ..Layer::default()
        };
        if wide {
            layer.node.width = width as f32;
            layer.center = (left + width / 2., middle);
            layer.text = Some(TextKind::Block);
            layer.tight = one.then_some(Tight {
                center: (hugged.0, middle),
                width: hugged.1 as f32,
            });
        } else {
            layer.node.width = hugged.1 as f32;
            layer.node.width_mode = Sizing::Fit;
            layer.node.typography.align = TextAlign::Start;
            layer.center = (hugged.0, middle);
            layer.text = Some(TextKind::Hug);
        }
        self.bind_text(
            &mut layer,
            first,
            scale,
            parts.iter().map(|(text, ..)| *text).zip(&looks),
        );
        Some(self.push(layer))
    }

    /// A binding changes every span that inherits the layer's color or size.
    fn bind_text<'b>(
        &self,
        layer: &mut Layer,
        first: usize,
        scale: f64,
        mut parts: impl Iterator<Item = (usize, &'b Look)> + Clone,
    ) {
        let link = |text: usize, property: &str| self.link(self.page.boxes[text].parent?, property);
        let color = "-webkit-text-fill-color";
        if let Some(name) = link(first, color)
            && parts.clone().all(|(text, look)| {
                look.color != self.color(first, color) || link(text, color) == Some(name)
            })
        {
            layer.bound.push(("fill".into(), name.into()));
        }
        if scale == 1.
            && let Some(name) = link(first, "font-size")
            && parts.all(|(text, look)| {
                look.size != layer.node.font_size || link(text, "font-size") == Some(name)
            })
        {
            layer.bound.push(("font_size".into(), name.into()));
        }
    }

    /// Family, size, weight, slant, spacing, alignment and shadow shared by all kinds of text.
    fn type_style(&mut self, at: usize, scale: f64) -> Node {
        let mut node = Node {
            kind: Kind::Text,
            font_size: ((self.length(at, "font-size") * scale) as f32).clamp(0.1, 4096.),
            font_family: self.css(at, "font-family").to_owned(),
            font_weight: self
                .css(at, "font-weight")
                .parse::<f32>()
                .map_or(400, |weight| weight.clamp(1., 1000.) as u16),
            ..Node::default()
        };
        let right = self.css(at, "direction") == "rtl";
        let typography = &mut node.typography;
        typography.italic = self.css(at, "font-style") != "normal";
        typography.letter_spacing = (self.length(at, "letter-spacing") * scale) as f32;
        typography.align = match self.css(at, "text-align") {
            "center" | "-webkit-center" => TextAlign::Center,
            "right" | "-webkit-right" => TextAlign::Right,
            "end" if !right => TextAlign::Right,
            "start" if right => TextAlign::Right,
            "justify" => TextAlign::Justify,
            _ => TextAlign::Left,
        };
        let mut shadows = css::shadows(self.css(at, "text-shadow"), self.colors);
        if shadows.len() > 1 {
            self.skipped_styles.insert("text-shadow");
            self.notes
                .insert("Text with several shadows kept only the front one.");
        }
        if !shadows.is_empty() {
            let shadow = shadows.swap_remove(0);
            node.shadow = Some(Shadow {
                x: (shadow.x * scale) as f32,
                y: (shadow.y * scale) as f32,
                blur: (shadow.blur * scale) as f32,
                spread: 0.,
                color: shadow.color,
            });
        }
        node
    }

    fn font(&mut self, at: usize) -> usize {
        let page = self.page;
        let [list, weight, style] =
            ["font-family", "font-weight", "font-style"].map(|name| self.css(at, name));
        let known = self
            .fonts
            .iter()
            .position(|font| font.list == list && font.weight == weight && font.style == style);
        known.unwrap_or_else(|| {
            let element = std::iter::once(at)
                .chain(page.ancestors(at))
                .find(|up| !page.boxes[*up].text && page.pseudo(*up).is_none())
                .unwrap_or(at);
            self.fonts.push(Font {
                list: list.to_owned(),
                weight: weight.to_owned(),
                style: style.to_owned(),
                element: page.backend(element),
            });
            self.fonts.len() - 1
        })
    }

    /// The text of a form field, which the browser does not report as laid-out text.
    fn field(
        &mut self,
        at: usize,
        tag: &str,
        angle: f64,
        scale: f64,
        (width, height): (f64, f64),
    ) -> Option<usize> {
        let kind = self.page.attribute(at, "type").unwrap_or_default();
        let value = self.page.value(at);
        let value = match kind.to_ascii_lowercase().as_str() {
            "password" => "",
            "submit" if value.is_empty() => "Submit",
            "reset" if value.is_empty() => "Reset",
            _ => value,
        };
        let hint = self.page.attribute(at, "placeholder").unwrap_or_default();
        let (text, fade) = if value.is_empty() {
            (hint, 0.6)
        } else {
            (value, 1.)
        };
        if text.trim().is_empty() {
            return None;
        }
        let edge = self.sides(at, "border-", "-width");
        let space = self.sides(at, "padding-", "");
        let inset: [f64; 4] = std::array::from_fn(|side| (edge[side] + space[side]) * scale);
        let color = css::fade(self.color(at, "-webkit-text-fill-color"), fade);
        let mut node = self.type_style(at, scale);
        node.name = shorten(text);
        node.text = text.to_owned();
        node.width = (width - inset[1] - inset[3]).max(1.) as f32;
        node.height = (height - inset[0] - inset[2]).max(1.) as f32;
        if tag == "INPUT" {
            node.typography.vertical_align = VerticalAlign::Middle;
        }
        let (dx, dy) = ((inset[3] - inset[1]) / 2., (inset[0] - inset[2]) / 2.);
        let (x, y) = turn((dx, dy), angle);
        let center = self.page.boxes[at].area.center();
        let font = Some(self.font(at));
        Some(self.push(Layer {
            node,
            center: (center.0 + x, center.1 + y),
            angle,
            coats: vec![Coat::Color(color)],
            font,
            ..Layer::default()
        }))
    }
}

impl Run {
    fn new(block: usize) -> Self {
        Self {
            block,
            texts: Vec::new(),
            breaks: Vec::new(),
            plain: true,
            state: Joining::Untried,
        }
    }
}

fn waiting_for((coat, url, fit): Waiting, instead: Option<bool>) -> WantKind {
    WantKind::Image {
        url,
        fit,
        coat,
        instead,
    }
}

fn is_blank(page: &Snapshot, at: usize) -> bool {
    page.boxes[at]
        .lines
        .iter()
        .all(|line| line.text.trim().is_empty())
}

fn ratio(line: f64, size: f64) -> Option<f32> {
    Some(((line / size) as f32).clamp(0.1, 100.))
}

/// The box whose rotation gives these bounds. Near 45 degrees many boxes do, so there is none.
fn unrotate(area: Area, angle: f64) -> Option<(f64, f64)> {
    let (sin, cos) = angle.to_radians().sin_cos();
    let (sin, cos) = (sin.abs(), cos.abs());
    let spread = cos * cos - sin * sin;
    if spread.abs() < 0.3 {
        return None;
    }
    Some((
        ((area.width * cos - area.height * sin) / spread).max(0.),
        ((area.height * cos - area.width * sin) / spread).max(0.),
    ))
}

/// Rotates a vector clockwise.
pub fn turn((x, y): (f64, f64), angle: f64) -> (f64, f64) {
    let (sin, cos) = angle.to_radians().sin_cos();
    (x * cos - y * sin, x * sin + y * cos)
}

pub fn shorten(name: &str) -> String {
    let name: String = name
        .chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .collect();
    let name = name.trim();
    if name.chars().count() <= 60 {
        return name.to_owned();
    }
    let mut short: String = name.chars().take(59).collect();
    short.push('…');
    short
}

fn coat(shape: css::Shape, stops: Vec<Stop>, width: f64, height: f64) -> Coat {
    let at = |x: f64, y: f64| Point {
        x: (x / width) as f32,
        y: (y / height) as f32,
    };
    let (shape, from, to, side) = match shape {
        css::Shape::Linear(angle) => return Coat::Linear { angle, stops },
        css::Shape::Radial { center, radii } => (
            GradientShape::Radial,
            at(center.0, center.1),
            at(center.0 + radii.0, center.1),
            at(center.0, center.1 + radii.1),
        ),
        css::Shape::Conic { center, angle } => {
            let radius = width.min(height) / 2.;
            let (x, y) = turn((radius, 0.), angle);
            (
                GradientShape::Angular,
                at(center.0, center.1),
                at(center.0 + x, center.1 + y),
                at(center.0 - y, center.1 + x),
            )
        }
    };
    Coat::Other(Source::Gradient {
        shape,
        from,
        to,
        side,
        stops,
        style: None,
    })
}

impl Layer {
    /// Moves the coats into the node: the first where every tool finds it, the others above it.
    pub fn paint(&mut self) {
        let size = (f64::from(self.node.width), f64::from(self.node.height));
        let node = &mut self.node;
        for coat in self.coats.drain(..) {
            let free = node.fill.is_none() && node.appearance.fills.is_empty();
            let source = match coat {
                Coat::Empty => continue,
                Coat::Color(color) if free => {
                    node.fill = Some(Fill::Solid { color });
                    continue;
                }
                Coat::Linear { angle, stops } if free => {
                    node.fill = Some(Fill::Linear {
                        angle: angle as f32,
                        stops,
                    });
                    continue;
                }
                Coat::Other(Source::Image {
                    asset,
                    fit,
                    crop: None,
                    link: None,
                    poster: None,
                }) if free => {
                    node.fill = Some(Fill::Image { asset, fit });
                    continue;
                }
                Coat::Color(color) => Source::Solid { color },
                Coat::Linear { angle, stops } => linear(angle, stops, size),
                Coat::Other(source) => source,
            };
            node.appearance
                .fills
                .push(Paint::new(source, Mix::default()));
        }
    }
}

fn linear(angle: f64, stops: Vec<Stop>, (width, height): (f64, f64)) -> Source {
    let (x, y) = turn((1., 0.), angle);
    let half = ((width * x).abs() + (height * y).abs()) / 2.;
    let at = |along: f64, across: f64| Point {
        x: (0.5 + (x * along - y * across) * half / width) as f32,
        y: (0.5 + (y * along + x * across) * half / height) as f32,
    };
    Source::Gradient {
        shape: GradientShape::Linear,
        from: at(-1., 0.),
        to: at(1., 0.),
        side: at(-1., 1.),
        stops,
        style: None,
    }
}
