//! Turns a laid-out page into layers.

use std::collections::{BTreeSet, HashMap};

use ink_model::{
    Appearance, Blend, BlurEffect, Cap, Effect, EffectKind, Fill, GradientShape, ImageFit, Kind,
    Mix, Node, Paint, Point, Shadow, ShadowEffect, ShapeStyle, Sizing, Source, Stop, Stroke,
    TextAlign, VerticalAlign, is_link,
};

use super::css::{self, Colors, Matrix};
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
}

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
    /// The part of the page being imported.
    bounds: Area,
    pub layers: Vec<Layer>,
    pub wants: Vec<Want>,
    pub fonts: Vec<Font>,
    pub notes: BTreeSet<&'static str>,
    /// Texts inside each block, to tell paragraphs with one style from mixed ones.
    texts: HashMap<usize, usize>,
}

impl<'a> Builder<'a> {
    pub fn new(page: &'a Snapshot, colors: &'a Colors, bounds: Area) -> Self {
        let mut builder = Self {
            page,
            colors,
            bounds,
            layers: Vec::new(),
            wants: Vec::new(),
            fonts: Vec::new(),
            notes: BTreeSet::new(),
            texts: HashMap::new(),
        };
        for at in 0..page.boxes.len() {
            if page.boxes[at].text && !is_blank(page, at) {
                *builder.texts.entry(builder.block(at)).or_default() += 1;
            }
        }
        builder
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
            .find(|at| !matches!(self.css(*at, "display"), "inline" | "contents"))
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
            match self.background(at, (width / sx, height / sy)) {
                Some((coats, images)) => {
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
        if !layer.node.clip && !visual && (layer.children.len() < 2 || depth > MAX_DEPTH) {
            return layer.children;
        }
        if !layer.children.is_empty() || tag == "svg" {
            layer.node.kind = Kind::Frame;
        }
        if angle == 0. && layer.node.shadow.is_none() && area.meet(self.bounds).is_none() {
            return Vec::new();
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
            effects.push(EffectKind::LayerBlur(BlurEffect {
                radius: (blur * 2. * scale) as f32,
            }));
        }
        let behind = self.css(at, "backdrop-filter");
        if let Some(blur) = radius(behind) {
            effects.push(EffectKind::BackdropBlur(BlurEffect {
                radius: (blur * 2. * scale) as f32,
            }));
        } else if behind != "none" {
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
        let color = self.color(at, "-webkit-text-fill-color");
        if css::is_clear(color) {
            return;
        }
        let block = self.block(at);
        let mut node = self.type_style(at, scale);
        node.typography.underline = false;
        for up in std::iter::once(at).chain(page.ancestors(at)) {
            let lines = self.css(up, "text-decoration-line");
            node.typography.underline |= lines.contains("underline");
            node.typography.strikethrough |= lines.contains("line-through");
            if up == block {
                break;
            }
        }
        node.typography.link = page
            .ancestors(at)
            .find(|up| page.tag(*up) == "A")
            .and_then(|up| page.attribute(up, "href"))
            .filter(|link| is_link(link))
            .map(str::to_owned);
        let font = self.font(at);
        let size = f64::from(node.font_size);
        let line_height = css::px(self.css(at, "line-height")).map(|height| height * scale);
        let lines: Vec<_> = page.boxes[at]
            .lines
            .iter()
            .filter(|line| !line.text.trim().is_empty())
            .collect();

        let alone = self.texts.get(&block) == Some(&1);
        if alone && angle == 0. && lines.len() > 1 {
            let edge = self.sides(block, "border-", "-width");
            let space = self.sides(block, "padding-", "");
            let around = page.boxes[block].area;
            let left = around.x + (edge[3] + space[3]) * scale;
            let width = around.width - (edge[1] + edge[3] + space[1] + space[3]) * scale;
            let (first, last) = (lines[0].area, lines[lines.len() - 1].area);
            let pitch = (last.center().1 - first.center().1) / (lines.len() - 1) as f64;
            let align = node.typography.align;
            let even = !matches!(align, TextAlign::Left | TextAlign::Justify)
                || lines.iter().all(|line| (line.area.x - left).abs() < 1.);
            if even && pitch > 0. && width > 0. {
                let mut text = String::new();
                for line in &lines {
                    if !text.is_empty() {
                        text.push_str(match line {
                            line if line.broken => "\n",
                            line if line.joined => "",
                            _ => " ",
                        });
                    }
                    text.push_str(line.text.trim_end());
                }
                let height = pitch * lines.len() as f64;
                node.name = shorten(&text);
                node.text = text;
                node.width = width as f32;
                node.height = height as f32;
                node.height_mode = Sizing::Fit;
                node.typography.line_height = ratio(pitch, size);
                let layer = self.push(Layer {
                    node,
                    center: (
                        left + width / 2.,
                        first.center().1 - pitch / 2. + height / 2.,
                    ),
                    coats: vec![Coat::Color(color.to_owned())],
                    lines: lines
                        .iter()
                        .map(|line| line.text.trim().to_owned())
                        .collect(),
                    font: Some(font),
                    ..Layer::default()
                });
                out.push(layer);
                return;
            }
        }
        if lines.len() > 1 || !alone && self.texts.get(&block).is_some_and(|count| *count > 1) {
            self.notes.insert(
                "Paragraphs with mixed styles or inline elements became one text layer per piece and line.",
            );
        }
        if node.typography.align == TextAlign::Justify {
            self.notes
                .insert("Justified text in mixed paragraphs has ordinary word spacing.");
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
            let layer = self.push(Layer {
                node,
                center: line.area.center(),
                angle,
                coats: vec![Coat::Color(color.to_owned())],
                font: Some(font),
                ..Layer::default()
            });
            out.push(layer);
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
    }
}
