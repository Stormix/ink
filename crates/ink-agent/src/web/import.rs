//! Builds the edit that adds a page, or part of it, to a document.

use std::collections::{BTreeSet, HashMap};
use std::sync::Arc;

use ink_model::{
    Asset, Cap, Command, Document, Fill, ImageFit, Join, Kind, Node, Sizing, Source, Stroke,
    StrokeStyle, TextAlign,
};
use serde::Deserialize;
use serde_json::{Value, json};
use uuid::Uuid;

use super::build::{Builder, Coat, Layer, Want, WantKind, shorten, turn};
use super::css::{self, Colors};
use super::session::{Area, Page, Session};
use super::snapshot::{self, Snapshot};
use crate::wire::Fault;

const NAMESPACE: Uuid = Uuid::from_u128(0x51c8_0f6e_7a1d_4e0b_9f27_c3a4_1d86_e25b);
const MAX_LAYERS: usize = 4000;
const MAX_CAPTURES: usize = 80;
const MAX_IMAGE: usize = 8 * 1024 * 1024;
/// Leaves room in one 64 MiB request once the images are base64.
const MAX_IMAGES: usize = 32 * 1024 * 1024;

#[derive(Clone, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Import {
    pub document_id: String,
    pub page_id: String,
    pub base_revision: u64,
    pub request_id: String,
    label: Option<String>,
    parent: Option<String>,
    x: f32,
    y: f32,
    element: Option<String>,
    #[serde(default)]
    mode: Mode,
    #[serde(default = "default_layers")]
    max_layers: usize,
}

#[derive(Clone, Copy, Default, Deserialize, PartialEq)]
#[serde(rename_all = "snake_case")]
enum Mode {
    #[default]
    Layers,
    Image,
}

fn default_layers() -> usize {
    1500
}

/// Parameters for `apply`, and what the agent should know about the result.
#[derive(Clone)]
pub struct Edit {
    pub params: Value,
    pub report: Value,
}

pub(super) struct Prepared {
    pub commands: Vec<Command>,
    pub report: Value,
    label: String,
}

impl Import {
    pub fn check(&self) -> Result<(), Fault> {
        if self.request_id.is_empty() || self.request_id.len() > 128 {
            return Err(Fault::invalid("request_id must be 1 to 128 characters"));
        }
        if !self.x.is_finite() || !self.y.is_finite() {
            return Err(Fault::invalid("x and y must be numbers"));
        }
        if !(1..=MAX_LAYERS).contains(&self.max_layers) {
            return Err(Fault::invalid(format!(
                "max_layers must be between 1 and {MAX_LAYERS}"
            )));
        }
        Ok(())
    }

    pub async fn run(&self, session: &Session) -> Result<Edit, Fault> {
        let page = session.enter().await?;
        let Prepared {
            commands,
            report,
            label,
        } = self.run_in(session, &page, None).await?;
        Ok(Edit {
            params: json!({
                "page_id": self.page_id,
                "base_revision": self.base_revision,
                "request_id": self.request_id,
                "label": label,
                "commands": commands,
            }),
            report,
        })
    }

    pub(super) async fn run_in(
        &self,
        session: &Session,
        page: &Page,
        viewport: Option<Area>,
    ) -> Result<Prepared, Fault> {
        let info = session.run(page, "ink.page()").await?;
        let whole = session.extent().await?;
        let area = match &self.element {
            Some(element) => session.area_of(page, element).await?.meet(whole),
            None => Some(viewport.unwrap_or(whole)),
        }
        .ok_or_else(|| Fault::invalid("that element has nothing to import"))?;
        let title = info["title"].as_str().unwrap_or_default();
        let title = shorten(if title.is_empty() { "Web page" } else { title });

        let mut draft = Draft::new(self);
        let root = match self.mode {
            Mode::Image => {
                let image = session.shoot(area, area.scale(2.)).await?;
                let asset = draft.add_base64(&image)?;
                draft.layers.push(Layer {
                    node: Node {
                        name: title.clone(),
                        width: area.width as f32,
                        height: area.height as f32,
                        fill: Some(Fill::Image {
                            asset,
                            fit: ImageFit::Stretch,
                        }),
                        ..Node::default()
                    },
                    center: area.center(),
                    ..Layer::default()
                });
                0
            }
            Mode::Layers => self.layers(session, page, area, &title, &mut draft).await?,
        };

        let mut created = Vec::new();
        draft.create(root, None, &mut created);
        if created.len() > self.max_layers {
            return Err(Fault::new(
                "too_large",
                format!(
                    "this needs {} layers and max_layers is {}; import one element at a time, raise max_layers, or use mode image",
                    created.len(),
                    self.max_layers
                ),
            ));
        }
        let layers = created.len();
        let root_id = format!("{}-1", draft.prefix);
        if let Some(Command::Create { node, parent, .. }) = created.first_mut() {
            node.x = self.x;
            node.y = self.y;
            parent.clone_from(&self.parent);
            if self.parent.is_none() {
                node.page_id.clone_from(&self.page_id);
            }
        }
        let images = draft.assets.len();
        let commands: Vec<_> = draft
            .assets
            .into_iter()
            .map(|(id, asset)| Command::PutAsset { id, asset })
            .chain(created)
            .collect();
        let label = match self.label.as_deref().map(str::trim) {
            Some(label) if !label.is_empty() => label.to_owned(),
            _ => format!("Import {title}"),
        };
        let mut report = json!({
            "root_id": root_id,
            "layers": layers,
            "images": images,
            "source": info["url"],
            "size": { "width": area.width, "height": area.height },
            "pictures": draft.pictures,
            "left_out": draft.left_out,
            "notes": draft.notes,
        });
        session.add_blocked(&mut report);
        Ok(Prepared {
            commands,
            label,
            report,
        })
    }

    async fn layers(
        &self,
        session: &Session,
        page: &Page,
        area: Area,
        title: &str,
        draft: &mut Draft,
    ) -> Result<usize, Fault> {
        let element = match &self.element {
            Some(element) => Some(session.node_of(page, element).await?),
            None => None,
        };
        let value = session
            .send("DOMSnapshot.captureSnapshot", snapshot::request())
            .await?;
        let snapshot = Snapshot::read(value).ok_or_else(unreadable)?;
        let found: BTreeSet<_> = snapshot.values().flat_map(css::colors).collect();
        let found = format!("ink.colors({})", json!(found));
        let colors: Colors =
            serde_json::from_value(session.run(page, &found).await?).map_err(|_| unreadable())?;
        let start = match element {
            Some(element) => Some(
                snapshot
                    .find(element)
                    .ok_or_else(|| Fault::invalid("that element is not displayed"))?,
            ),
            None => None,
        };
        let title = title.to_owned();
        // Pages can nest deeper than a worker thread's stack allows.
        let built = on_large_stack(move || {
            let mut builder = Builder::new(&snapshot, &colors, area);
            let root = builder.root(start, &title);
            Built {
                root,
                layers: builder.layers,
                wants: builder.wants,
                fonts: builder
                    .fonts
                    .into_iter()
                    .map(|font| (font.list, font.element))
                    .collect(),
                notes: builder.notes,
            }
        })
        .await?;
        draft.layers = built.layers;
        draft
            .notes
            .extend(built.notes.into_iter().map(str::to_owned));

        draft.name_fonts(session, built.fonts).await;
        let captures = built
            .wants
            .iter()
            .filter(|want| matches!(want.kind, WantKind::Capture { .. }));
        if captures.count() > MAX_CAPTURES {
            return Err(Fault::new(
                "too_large",
                format!(
                    "more than {MAX_CAPTURES} elements would become pictures; import one element at a time or use mode image"
                ),
            ));
        }
        let mut captured = BTreeSet::new();
        for want in built.wants {
            // One capture already shows every image of that element.
            if !captured.contains(&want.layer) {
                draft.fulfil(session, page, want, &mut captured).await?;
            }
        }
        for layer in &mut draft.layers {
            layer.paint();
        }
        let layers = std::mem::take(&mut draft.layers);
        let (layers, rebroken) = on_large_stack(move || keep_lines(layers)).await?;
        draft.layers = layers;
        if rebroken > 0 {
            draft.notes.insert(format!(
                "{rebroken} wrapped texts would break differently in Ink, so they have fixed line breaks."
            ));
        }
        Ok(built.root)
    }
}

struct Built {
    root: usize,
    layers: Vec<Layer>,
    wants: Vec<Want>,
    fonts: Vec<(String, i64)>,
    notes: BTreeSet<&'static str>,
}

fn unreadable() -> Fault {
    super::browser::failed("this browser describes pages in a way Ink cannot read; update it")
}

async fn on_large_stack<T: Send + 'static>(
    work: impl FnOnce() -> T + Send + 'static,
) -> Result<T, Fault> {
    let (done, result) = tokio::sync::oneshot::channel();
    let crashed = || Fault::new("internal", "the page could not be converted");
    std::thread::Builder::new()
        .name("ink-web-import".into())
        .stack_size(64 * 1024 * 1024)
        .spawn(move || {
            let _ = done.send(work());
        })
        .map_err(|_| crashed())?;
    result.await.map_err(|_| crashed())
}

/// Everything collected for one import.
struct Draft {
    prefix: String,
    layers: Vec<Layer>,
    assets: HashMap<String, Asset>,
    bytes: usize,
    pictures: Vec<Value>,
    left_out: Vec<Value>,
    notes: BTreeSet<String>,
}

impl Draft {
    fn new(import: &Import) -> Self {
        // The same request always makes the same ids, so a retry is the same edit.
        let id = Uuid::new_v5(
            &NAMESPACE,
            format!("{}\n{}", import.document_id, import.request_id).as_bytes(),
        );
        Self {
            prefix: format!("web-{}", &id.simple().to_string()[..12]),
            layers: Vec::new(),
            assets: HashMap::new(),
            bytes: 0,
            pictures: Vec::new(),
            left_out: Vec::new(),
            notes: BTreeSet::new(),
        }
    }

    fn add_base64(&mut self, data: &str) -> Result<String, Fault> {
        use base64::Engine as _;
        let data = base64::engine::general_purpose::STANDARD
            .decode(data)
            .map_err(|_| super::browser::failed("the browser returned a damaged image"))?;
        self.add("image/png", data)
    }

    fn add(&mut self, mime: &str, data: Vec<u8>) -> Result<String, Fault> {
        let id = format!("web-{}", Uuid::new_v5(&NAMESPACE, &data).simple());
        if !self.assets.contains_key(&id) {
            self.bytes += data.len();
            if self.bytes > MAX_IMAGES {
                return Err(Fault::new(
                    "too_large",
                    "the images are larger than 32 MiB together; import one element at a time",
                ));
            }
            self.assets.insert(
                id.clone(),
                Asset {
                    mime: mime.to_owned(),
                    data: Arc::from(data),
                },
            );
        }
        Ok(id)
    }

    /// Puts the font the browser really used in front of each list, so Ink picks the same one.
    async fn name_fonts(&mut self, session: &Session, fonts: Vec<(String, i64)>) {
        let elements: Vec<_> = fonts.iter().map(|(_, element)| *element).collect();
        let nodes = async {
            session.send("DOM.enable", json!({})).await?;
            session.send("CSS.enable", json!({})).await?;
            session
                .send("DOM.getDocument", json!({ "depth": 0 }))
                .await?;
            session
                .send(
                    "DOM.pushNodesByBackendIdsToFrontend",
                    json!({ "backendNodeIds": elements }),
                )
                .await
        }
        .await;
        let nodes = nodes.unwrap_or_default();
        let mut lists = Vec::new();
        let mut web = BTreeSet::new();
        for (index, (list, _)) in fonts.into_iter().enumerate() {
            let used = session
                .send(
                    "CSS.getPlatformFontsForNode",
                    json!({ "nodeId": nodes["nodeIds"][index] }),
                )
                .await
                .unwrap_or_default();
            let main = used["fonts"]
                .as_array()
                .into_iter()
                .flatten()
                .max_by_key(|font| font["glyphCount"].as_f64().unwrap_or_default() as u64);
            let family = main
                .and_then(|font| font["familyName"].as_str())
                .unwrap_or_default();
            if main.is_some_and(|font| font["isCustomFont"] == true) {
                web.insert(family.to_owned());
            }
            let known = family.is_empty()
                || list
                    .split(',')
                    .next()
                    .is_some_and(|first| first.trim().trim_matches('"') == family);
            lists.push(if known {
                list
            } else {
                format!("\"{family}\", {list}")
            });
        }
        // Reading fonts is the only use of these, and they slow the page down.
        let _ = session.send("CSS.disable", json!({})).await;
        let _ = session.send("DOM.disable", json!({})).await;
        for layer in &mut self.layers {
            if let Some(list) = layer.font.and_then(|font| lists.get(font)) {
                layer.node.font_family.clone_from(list);
            }
        }
        if !web.is_empty() {
            let names: Vec<_> = web.into_iter().collect();
            self.notes.insert(format!(
                "The page loads its own copy of {}. Ink shows a substitute unless the font is installed or added to the document.",
                names.join(", ")
            ));
        }
    }

    async fn fulfil(
        &mut self,
        session: &Session,
        page: &Page,
        want: Want,
        captured: &mut BTreeSet<usize>,
    ) -> Result<(), Fault> {
        let index = want.layer;
        let (contents, reason) = match want.kind {
            WantKind::Capture { contents, reason } => (contents, reason),
            WantKind::Image {
                url,
                fit,
                coat,
                instead,
            } => {
                let image = session.image(page, &url).await;
                let kind = image.as_deref().and_then(mime);
                if let (Some(mime), Some(data)) = (kind, image)
                    && data.len() <= MAX_IMAGE
                {
                    let asset = self.add(mime, data)?;
                    self.layers[index].coats[coat] = Coat::Other(Source::Image {
                        asset,
                        fit,
                        crop: None,
                        link: None,
                    });
                    return Ok(());
                }
                let reason = "its image is not a PNG, JPEG or WebP file up to 8 MiB";
                let Some(contents) = instead else {
                    self.leave_out(&want.name, reason);
                    return Ok(());
                };
                (contents, reason.to_owned())
            }
            WantKind::Drawing => {
                let Some(element) = want.element else {
                    return Ok(());
                };
                let drawing = session
                    .call_on(
                        page,
                        element,
                        "function () { return ink.vectors(this); }",
                        Value::Null,
                    )
                    .await?;
                match self.draw(index, &drawing) {
                    Ok(()) => return Ok(()),
                    Err(reason) => (true, format!("it uses {reason}")),
                }
            }
        };
        let (Some(element), Some(area)) = (want.element, want.area.meet(session.extent().await?))
        else {
            self.leave_out(&want.name, &reason);
            return Ok(());
        };
        let image = session.isolate(page, element, contents, area).await?;
        let asset = self.add("image/png", image)?;
        let layer = &mut self.layers[index];
        layer.coats = vec![Coat::Other(Source::Image {
            asset,
            fit: ImageFit::Stretch,
            crop: None,
            link: None,
        })];
        if contents {
            // The picture already shows the border, the corners and any rotation.
            layer.children.clear();
            layer.center = area.center();
            layer.angle = 0.;
            layer.node = Node {
                name: std::mem::take(&mut layer.node.name),
                width: area.width as f32,
                height: area.height as f32,
                opacity: layer.node.opacity,
                shadow: layer.node.shadow.take(),
                appearance: ink_model::Appearance {
                    blend: layer.node.appearance.blend,
                    ..Default::default()
                },
                ..Node::default()
            };
        }
        captured.insert(index);
        self.pictures
            .push(json!({ "name": want.name, "reason": reason }));
        Ok(())
    }

    fn leave_out(&mut self, name: &str, reason: &str) {
        self.left_out
            .push(json!({ "name": name, "reason": reason }));
    }

    /// Adds the shapes of an SVG, or returns what stands in the way.
    fn draw(&mut self, svg: usize, drawing: &Value) -> Result<(), String> {
        if let Some(reason) = drawing["reason"].as_str() {
            return Err(reason.to_owned());
        }
        let shapes: Vec<Drawn> = serde_json::from_value(drawing["shapes"].clone())
            .map_err(|_| "shapes Ink cannot read".to_owned())?;
        let shapes = shapes
            .into_iter()
            .map(Drawn::layer)
            .collect::<Result<Vec<_>, _>>()?;
        for shape in shapes.into_iter().flatten() {
            self.layers.push(shape);
            let index = self.layers.len() - 1;
            self.layers[svg].children.push(index);
        }
        Ok(())
    }

    /// Lists the commands for a layer and everything in it, parents first.
    fn create(
        &mut self,
        index: usize,
        parent: Option<(&str, (f64, f64), (f64, f64), f64)>,
        out: &mut Vec<Command>,
    ) {
        let layer = &mut self.layers[index];
        let mut node = std::mem::take(&mut layer.node);
        let children = std::mem::take(&mut layer.children);
        let (center, angle) = (layer.center, layer.angle);
        let size = (f64::from(node.width), f64::from(node.height));
        let id = format!("{}-{}", self.prefix, out.len() + 1);
        node.id.clone_from(&id);
        if let Some((_, origin, around, turned)) = parent {
            let offset = (center.0 - origin.0, center.1 - origin.1);
            let (x, y) = turn(offset, -turned);
            node.x = (x + around.0 / 2. - size.0 / 2.) as f32;
            node.y = (y + around.1 / 2. - size.1 / 2.) as f32;
            node.rotation = (angle - turned) as f32;
        } else {
            node.rotation = angle as f32;
        }
        out.push(Command::Create {
            node,
            parent: parent.map(|(id, ..)| id.to_owned()),
            index: None,
        });
        for child in children {
            self.create(child, Some((&id, center, size, angle)), out);
        }
    }
}

/// A shape of an inline SVG as the page script reports it.
#[derive(Deserialize)]
struct Drawn {
    d: String,
    matrix: [f64; 6],
    name: String,
    opacity: f64,
    fill: Option<String>,
    fill_opacity: f64,
    even_odd: bool,
    stroke: Option<String>,
    stroke_opacity: f64,
    stroke_width: f64,
    cap: String,
    join: String,
    miter: f64,
    dashes: Vec<f64>,
    dash_offset: f64,
}

impl Drawn {
    fn layer(self) -> Result<Option<Layer>, String> {
        let mut path = ink_paths::parse(&self.d).map_err(|_| "a damaged path".to_owned())?;
        let [a, b, c, d, e, f] = self.matrix;
        let place = |point: &mut ink_model::Point| {
            let (x, y) = (f64::from(point.x), f64::from(point.y));
            point.x = (a * x + c * y + e) as f32;
            point.y = (b * x + d * y + f) as f32;
        };
        for anchor in path.contours.iter_mut().flat_map(|c| &mut c.anchors) {
            place(&mut anchor.position);
            anchor.incoming.iter_mut().for_each(place);
            anchor.outgoing.iter_mut().for_each(place);
        }
        let Some(bounds) = ink_paths::bounds(&path) else {
            return Ok(None);
        };
        ink_paths::translate(&mut path, -bounds.x, -bounds.y);
        let mut node = Node {
            name: shorten(&self.name),
            kind: Kind::Path,
            width: bounds.width,
            height: bounds.height,
            opacity: self.opacity.clamp(0., 1.) as f32,
            even_odd: self.even_odd,
            path,
            ..Node::default()
        };
        node.fill = self.fill.map(|color| Fill::Solid {
            color: css::fade(&color, self.fill_opacity),
        });
        if let Some(color) = self.stroke {
            node.stroke = Some(Stroke {
                color: css::fade(&color, self.stroke_opacity),
                width: self.stroke_width as f32,
            });
            // An odd list of dashes repeats once to come out even.
            let mut dashes: Vec<_> = self.dashes.iter().map(|dash| *dash as f32).collect();
            if dashes.len() % 2 == 1 {
                dashes.extend_from_within(..);
            }
            node.appearance.stroke = StrokeStyle {
                cap: match self.cap.as_str() {
                    "round" => Cap::Round,
                    "square" => Cap::Square,
                    _ => Cap::Butt,
                },
                join: match self.join.as_str() {
                    "round" => Join::Round,
                    "bevel" => Join::Bevel,
                    _ => Join::Miter,
                },
                miter: self.miter as f32,
                dashes,
                dash_offset: self.dash_offset as f32,
                ..StrokeStyle::default()
            };
        }
        let center = (
            f64::from(bounds.x) + f64::from(bounds.width) / 2.,
            f64::from(bounds.y) + f64::from(bounds.height) / 2.,
        );
        Ok(Some(Layer {
            node,
            center,
            ..Layer::default()
        }))
    }
}

/// Lays out the wrapped texts the way Ink will, and fixes the line breaks of those that would
/// come out differently. Returns how many did.
fn keep_lines(mut layers: Vec<Layer>) -> (Vec<Layer>, usize) {
    let mut document = Document::default();
    for (index, layer) in layers.iter().enumerate() {
        if layer.lines.len() > 1 {
            let id = format!("text-{index}");
            document.roots.push(id.clone());
            document.nodes.insert(
                id.clone(),
                Node {
                    id,
                    ..layer.node.clone()
                },
            );
        }
    }
    let scene = ink_scene::resolve(&document);
    let mut rebroken = 0;
    for (index, layer) in layers.iter_mut().enumerate() {
        let Some(text) = scene
            .get(&format!("text-{index}"))
            .and_then(|item| item.text.as_ref())
        else {
            continue;
        };
        let same = text.lines.len() == layer.lines.len()
            && text
                .lines
                .iter()
                .zip(&layer.lines)
                .all(|(ink, page)| ink.text.trim() == page);
        if same {
            continue;
        }
        rebroken += 1;
        let node = &mut layer.node;
        node.text = layer.lines.join("\n");
        // Justified lines need their width. Others get room for a wider font.
        if node.typography.align == TextAlign::Justify {
            continue;
        }
        let spare = f64::from(node.width) * 0.1;
        match node.typography.align {
            TextAlign::Right => layer.center.0 -= spare / 2.,
            TextAlign::Center => {}
            _ => layer.center.0 += spare / 2.,
        }
        node.width += spare as f32;
        node.width_mode = Sizing::Fixed;
    }
    (layers, rebroken)
}

fn mime(data: &[u8]) -> Option<&'static str> {
    if data.starts_with(b"\x89PNG\r\n\x1a\n") {
        Some("image/png")
    } else if data.starts_with(&[255, 216, 255]) {
        Some("image/jpeg")
    } else if data.starts_with(b"RIFF") && data.get(8..12) == Some(b"WEBP") {
        Some("image/webp")
    } else {
        None
    }
}
