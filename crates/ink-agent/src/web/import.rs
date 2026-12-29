//! Builds the edit that adds a page, or part of it, to a document.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::sync::Arc;

use ink_model::{
    Asset, Cap, Command, Direction, Document, DocumentFont, Fill, ImageFit, Join, Kind, Node,
    Sizing, Source, Stroke, StrokeStyle, Term, TextAlign, Variable, VariableKind,
};
use serde::Deserialize;
use serde_json::{Value, json};
use uuid::Uuid;

use super::arrange;
use super::build::{self, Builder, Coat, Layer, Styles, Want, WantKind, shorten};
use super::css::{self, Colors};
use super::paste::fonts::Loaded;
use super::session::{Area, Page, Session};
use super::snapshot::{self, Snapshot};
use crate::wire::Fault;

const SCRIPT: &str = include_str!("import.js");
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

/// An import that is ready to go to the document's owner.
#[derive(Clone)]
pub struct Edit {
    page_id: String,
    base_revision: u64,
    request_id: String,
    prepared: Prepared,
}

impl Edit {
    /// Whether the import needs the document's variables or attached fonts.
    pub fn links(&self) -> bool {
        !self.prepared.variables.uses.is_empty()
            || self.prepared.report["missing_fonts"]
                .as_array()
                .is_some_and(|fonts| !fonts.is_empty())
    }

    /// Parameters for `apply` and the import report, using the owner's document or just its design.
    pub fn finish(self, document: Option<&Value>) -> (Value, Value) {
        let known = document
            .map(|info| info.get("design").unwrap_or(info))
            .and_then(|design| serde_json::from_value(design["variables"].clone()).ok());
        let fonts: Vec<DocumentFont> = document
            .and_then(|info| serde_json::from_value(info["fonts"].clone()).ok())
            .unwrap_or_default();
        let edit = self.prepared.finalize(known.as_ref()).with_fonts(&fonts);
        let params = json!({
            "page_id": self.page_id,
            "base_revision": self.base_revision,
            "request_id": self.request_id,
            "label": edit.label,
            "commands": edit.commands,
        });
        (params, edit.report)
    }
}

/// The page's literals and their proven origins, before a destination is chosen.
#[derive(Clone)]
pub struct Prepared {
    pub root: String,
    pub commands: Vec<Command>,
    pub report: Value,
    pub variables: Variables,
    pub(super) label: String,
}

/// One batch, including any new variables, and the report for that exact batch.
pub struct Finalized {
    pub root: String,
    pub commands: Vec<Command>,
    pub report: Value,
    pub label: String,
}

impl Prepared {
    pub fn finalize(mut self, known: Option<&BTreeMap<String, Variable>>) -> Finalized {
        self.report["variables"] = match known {
            Some(known) => self.variables.link(known, &mut self.commands),
            None => {
                if !self.variables.uses.is_empty()
                    && let Some(notes) = self.report["notes"].as_array_mut()
                {
                    notes.push(json!(
                        "The document's variables could not be read, so no layer follows one."
                    ));
                }
                json!([])
            }
        };
        Finalized {
            root: self.root,
            commands: self.commands,
            label: self.label,
            report: self.report,
        }
    }
}

impl Finalized {
    pub fn renamed(&self) -> impl Iterator<Item = (&str, &str)> {
        self.report["variables"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|entry| {
                if entry["renamed"] != true {
                    return None;
                }
                Some((entry["css"].as_str()?, entry["name"].as_str()?))
            })
    }

    pub fn with_fonts(mut self, fonts: &[DocumentFont]) -> Self {
        if let Some(missing) = self.report["missing_fonts"].as_array_mut() {
            missing.retain(|name| {
                !fonts.iter().any(|font| {
                    name.as_str()
                        .is_some_and(|name| font.family.eq_ignore_ascii_case(name))
                })
            });
        }
        self
    }
}

/// Variables of the page that imported layers took a color or a length from.
#[derive(Clone, Default)]
pub struct Variables {
    /// By the name the page gives them, such as `--accent`.
    values: BTreeMap<String, build::Value>,
    /// Layer, property and the page's name for the variable.
    uses: Vec<(String, String, String)>,
}

impl Variables {
    /// Adds the variables the document lacks and binds the layers to them. A variable the
    /// document already has is used if it has the same value, and left alone otherwise. Returns
    /// what was linked, for the report.
    fn link(&self, known: &BTreeMap<String, Variable>, commands: &mut Vec<Command>) -> Value {
        let mut bindings = HashMap::<_, Vec<_>>::new();
        let mut layers = HashMap::<_, HashSet<_>>::new();
        for (id, property, css) in &self.uses {
            bindings.entry(id).or_default().push((property, css));
            layers.entry(css).or_default().insert(id);
        }
        let mut names = BTreeMap::new();
        let mut added = BTreeMap::new();
        let mut listed = Vec::new();
        for (css, value) in &self.values {
            let Some(users) = layers.get(css) else {
                continue;
            };
            let base = shorten(css.trim_start_matches('-'));
            if base.is_empty() {
                continue;
            }
            let (kind, term) = match value {
                build::Value::Color(color) => (VariableKind::Color, Term::Text(color.clone())),
                build::Value::Number(number) => {
                    (VariableKind::Number, Term::Number(*number as f32))
                }
            };
            let same = |variable: &Variable| {
                variable.kind == kind
                    && !variable.unitless
                    && variable.values.iter().any(|v| v.theme.is_empty())
                    && variable.values.iter().all(|v| match (&v.value, &term) {
                        (Term::Text(a), Term::Text(b)) => ink_model::parse_color(a)
                            .is_some_and(|a| Some(a) == ink_model::parse_color(b)),
                        (a, b) => a == b,
                    })
            };
            let mut name = base.clone();
            let mut count = 1;
            let new = loop {
                match known.get(&name).or_else(|| added.get(&name)) {
                    Some(variable) if same(variable) => break false,
                    None => break true,
                    Some(_) => {
                        count += 1;
                        name = format!("{base} {count}");
                    }
                }
            };
            if new {
                let variable = Variable {
                    description: format!("{css} on the imported page"),
                    ..Variable::new(kind, term.clone())
                };
                added.insert(name.clone(), variable);
            }
            listed.push(json!({
                "name": name, "css": css, "value": term, "layers": users.len(),
                "new": new, "renamed": name != base,
            }));
            names.insert(css.as_str(), name);
        }
        for command in commands.iter_mut() {
            let Command::Create { node, .. } = command else {
                continue;
            };
            for (property, css) in bindings.remove(&node.id).unwrap_or_default() {
                if let Some(name) = names.get(css.as_str()) {
                    node.design.bindings.insert(property.clone(), name.clone());
                }
            }
        }
        if !added.is_empty() {
            let design = json!({ "design": { "variables": added } });
            if let Value::Object(patch) = design {
                commands.insert(0, Command::SetDocument { patch });
            }
        }
        json!(listed)
    }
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
        Ok(Edit {
            page_id: self.page_id.clone(),
            base_revision: self.base_revision,
            request_id: self.request_id.clone(),
            prepared: self.run_in(session, &page, None).await?,
        })
    }

    /// Imports `element`, or else `viewport`, or else the whole page. The page is first made ready:
    /// entrances are ended and fonts and images waited for. A whole page is also scrolled through
    /// once, and unless it is a viewport, what sticks to the window goes where it stands on the
    /// page. The page is left as it was.
    pub(super) async fn run_in(
        &self,
        session: &Session,
        page: &Page,
        viewport: Option<Area>,
    ) -> Result<Prepared, Fault> {
        self.run_loaded(session, page, viewport, None).await
    }

    pub(super) async fn run_loaded(
        &self,
        session: &Session,
        page: &Page,
        viewport: Option<Area>,
        fonts: Option<Loaded>,
    ) -> Result<Prepared, Fault> {
        session.run(page, &format!("{SCRIPT}\ntrue")).await?;
        let options = json!({
            "sweep": self.element.is_none() && viewport.is_none(),
            "unstick": viewport.is_none(),
        });
        let ready = session
            .run(page, &format!("inkImport.prepare({options})"))
            .await;
        let result = match ready {
            Ok(ready) => self.read(session, page, viewport, &ready, fonts).await,
            Err(fault) => Err(fault),
        };
        let _ = session.run(page, "inkImport.tidy()").await;
        result
    }

    async fn read(
        &self,
        session: &Session,
        page: &Page,
        viewport: Option<Area>,
        ready: &Value,
        fonts: Option<Loaded>,
    ) -> Result<Prepared, Fault> {
        let info = session.run(page, "ink.page()").await?;
        let mut whole = session.extent().await?;
        // A page that loads more whenever its end comes near has no end to import.
        let endless = ready["stop"].as_f64().filter(|stop| *stop < whole.height);
        if let Some(stop) = endless {
            whole.height = stop;
        }
        let area = match &self.element {
            Some(element) => session.area_of(page, element).await?.meet(whole),
            None => Some(viewport.unwrap_or(whole)),
        }
        .ok_or_else(|| Fault::invalid("that element has nothing to import"))?;
        let title = info["title"].as_str().unwrap_or_default();
        let title = shorten(if title.is_empty() { "Web page" } else { title });

        let mut draft = Draft::new(self);
        draft.offline = fonts;
        if endless.is_some() {
            draft.notes.insert(
                "The page kept growing while it was scrolled, so the import ends where the page ended at first.".into(),
            );
        }
        match ready["images"].as_u64() {
            Some(0) | None => {}
            Some(count) => {
                draft.notes.insert(format!(
                    "{count} images had not loaded after 4 seconds and may be missing."
                ));
            }
        }
        if ready["fonts"] == true {
            draft.notes.insert(
                "Fonts were still loading, so some text may be set in another font.".into(),
            );
        }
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
        let mut ids = HashMap::new();
        draft.create(root, None, &mut created, &mut ids);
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
        let layout = draft.layout(root, &ids);
        let assets = std::mem::take(&mut draft.assets);
        let commands: Vec<_> = assets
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
            "layout": layout,
            "pictures": draft.pictures,
            "left_out": draft.left_out,
            "missing_fonts": draft.missing_fonts,
            "skipped_styles": draft.skipped_styles,
            "notes": draft.notes,
        });
        if let Some(offline) = draft.offline {
            report["font_runs"] = Value::Array(offline.runs);
        }
        session.add_blocked(&mut report);
        let uses = std::mem::take(&mut draft.uses);
        let uses = uses
            .into_iter()
            .filter_map(|(layer, property, name)| Some((ids.get(&layer)?.clone(), property, name)));
        Ok(Prepared {
            root: root_id,
            commands,
            label,
            report,
            variables: Variables {
                uses: uses.collect(),
                values: draft.variables,
            },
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
        // An older browser that cannot say this still gives rows and columns by position.
        let styles = session.run(page, "inkImport.styles()").await;
        let styles: Styles = styles
            .ok()
            .and_then(|styles| serde_json::from_value(styles).ok())
            .unwrap_or_else(|| {
                draft.notes.insert(
                    "The browser could not read layout hints or CSS variable links.".into(),
                );
                Styles::default()
            });
        let value = session
            .send("DOMSnapshot.captureSnapshot", snapshot::request())
            .await?;
        let sharpness = session.run(page, "devicePixelRatio").await?;
        let sharpness = sharpness.as_f64().unwrap_or(1.);
        let snapshot = Snapshot::read(value, sharpness).ok_or_else(unreadable)?;
        if let Some(fonts) = &mut draft.offline {
            fonts
                .measure(
                    session,
                    &snapshot,
                    &mut draft.missing_fonts,
                    &mut draft.notes,
                )
                .await?;
        }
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
            let mut builder = Builder::new(&snapshot, &colors, &styles, area);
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
                skipped_styles: builder.skipped_styles,
                variables: styles.variables,
            }
        })
        .await?;
        draft.layers = built.layers;
        draft.variables = built.variables.into_iter().collect();
        draft.skipped_styles = built.skipped_styles;
        draft
            .notes
            .extend(built.notes.into_iter().map(str::to_owned));

        if draft.offline.is_none() {
            draft.name_fonts(session, built.fonts).await;
        }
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
        let root = built.root;
        let document = draft
            .offline
            .as_mut()
            .map(|fonts| std::mem::take(&mut fonts.document))
            .unwrap_or_default();
        let (layers, rebroken, moved) = on_large_stack(move || {
            let mut layers = layers;
            arrange::arrange(&mut layers, root);
            arrange::settle(&mut layers, root);
            arrange::loose_text(&mut layers, root);
            keep_lines(layers, root, document)
        })
        .await?;
        draft.layers = layers;
        if rebroken > 0 {
            draft.notes.insert(format!(
                "{rebroken} wrapped texts would break differently in Ink, so they have fixed line breaks."
            ));
        }
        if moved > 0 {
            draft.notes.insert(format!(
                "{moved} wrapped texts break at other words in Ink than on the page. In rows and columns, what comes after them sits a little higher or lower."
            ));
        }
        draft.follow();
        Ok(root)
    }
}

struct Built {
    root: usize,
    layers: Vec<Layer>,
    wants: Vec<Want>,
    fonts: Vec<(String, i64)>,
    notes: BTreeSet<&'static str>,
    skipped_styles: BTreeSet<&'static str>,
    variables: HashMap<String, build::Value>,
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
    missing_fonts: BTreeSet<String>,
    offline: Option<Loaded>,
    skipped_styles: BTreeSet<&'static str>,
    /// The page's variables by name, and which layer follows which with what property.
    variables: BTreeMap<String, build::Value>,
    uses: Vec<(usize, String, String)>,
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
            missing_fonts: BTreeSet::new(),
            offline: None,
            skipped_styles: BTreeSet::new(),
            variables: BTreeMap::new(),
            uses: Vec::new(),
        }
    }

    /// Keeps the links to variables whose value the layer really ended up with.
    fn follow(&mut self) {
        for (index, layer) in self.layers.iter_mut().enumerate() {
            let node = &layer.node;
            for (property, name) in std::mem::take(&mut layer.bound) {
                let number = |value: f32| build::Value::Number(f64::from(value));
                let has = match (property.as_str(), &node.fill, &node.stroke) {
                    ("fill", Some(Fill::Solid { color }), _) => build::Value::Color(color.clone()),
                    ("stroke.color", _, Some(stroke)) => build::Value::Color(stroke.color.clone()),
                    ("radius", ..) => number(node.radius),
                    ("font_size", ..) => number(node.font_size),
                    ("layout.gap", ..) => number(node.layout.gap),
                    ("layout.line_gap", ..) => number(node.layout.line_gap()),
                    (side, ..) => {
                        let side = side.strip_prefix("layout.padding.");
                        let side = side.and_then(|side| side.parse::<usize>().ok());
                        match side.and_then(|side| node.layout.padding.get(side)) {
                            Some(padding) => number(*padding),
                            None => continue,
                        }
                    }
                };
                let same = match (self.variables.get(&name), &has) {
                    (Some(build::Value::Color(a)), build::Value::Color(b)) => {
                        a.eq_ignore_ascii_case(b)
                    }
                    (Some(build::Value::Number(a)), build::Value::Number(b)) => {
                        (a - b).abs() < 0.01
                    }
                    _ => false,
                };
                let laid_out = node.layout.direction != Direction::Free;
                if same && (laid_out || !property.starts_with("layout.")) {
                    self.uses.push((index, property, name));
                }
            }
        }
    }

    /// What the report says about rows, columns and grids. Every frame whose layers kept the
    /// positions the page gave them is listed with the reason.
    fn layout(&self, root: usize, ids: &HashMap<usize, String>) -> Value {
        let mut counts = [0_usize; 5];
        let mut fixed = Vec::new();
        let mut waiting = vec![root];
        while let Some(index) = waiting.pop() {
            let layer = &self.layers[index];
            if !arrange::holds(layer) {
                continue;
            }
            waiting.extend(layer.children.iter().rev());
            counts[4] += usize::from(layer.made);
            let layout = &layer.node.layout;
            match layout.direction {
                Direction::Row if layout.wrap => counts[2] += 1,
                Direction::Row => counts[0] += 1,
                Direction::Column => counts[1] += 1,
                Direction::Grid => counts[3] += 1,
                Direction::Free => fixed.push(json!({
                    "id": ids.get(&index),
                    "name": layer.node.name,
                    "reason": layer.fixed.as_deref().unwrap_or("its layers are placed by position"),
                })),
            }
        }
        json!({
            "rows": counts[0],
            "columns": counts[1],
            "wrapping_rows": counts[2],
            "grids": counts[3],
            "added_groups": counts[4],
            "fixed": fixed,
        })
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
        let installed = ink_scene::text::Fonts::system();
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
            let first = ink_model::families(&list).next();
            for name in first.into_iter().chain([family]) {
                if !name.is_empty() && !installed.has(name) {
                    self.missing_fonts.insert(name.to_owned());
                }
            }
            let known =
                family.is_empty() || first.is_some_and(|name| name.eq_ignore_ascii_case(family));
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
            for (span, font) in &layer.span_fonts {
                let span = layer.node.typography.spans.get_mut(*span);
                if let (Some(span), Some(list)) = (span, lists.get(*font)) {
                    span.font_family = Some(list.clone());
                }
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
                        poster: None,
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
            poster: None,
        })];
        layer.bound.retain(|(property, _)| property != "fill");
        if contents {
            // The picture already shows the border, the corners and any rotation.
            layer.bound.clear();
            layer.container = None;
            layer.fixed = None;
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
        &self,
        index: usize,
        parent: Option<(usize, &str)>,
        out: &mut Vec<Command>,
        ids: &mut HashMap<usize, String>,
    ) {
        let (x, y, rotation) = arrange::seat(&self.layers, index, parent.map(|(layer, _)| layer));
        let layer = &self.layers[index];
        let mut node = layer.node.clone();
        let children = layer.children.clone();
        let id = format!("{}-{}", self.prefix, out.len() + 1);
        node.id.clone_from(&id);
        (node.x, node.y, node.rotation) = (x as f32, y as f32, rotation as f32);
        out.push(Command::Create {
            node,
            parent: parent.map(|(_, id)| id.to_owned()),
            index: None,
        });
        ids.insert(index, id.clone());
        for child in children {
            self.create(child, Some((index, &id)), out, ids);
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

/// Lays out the wrapped texts the way Ink will. Those that would come out differently get fixed
/// line breaks, unless a row or column places them: there they wrap as Ink wraps, and what
/// follows makes room. Returns how many there were of each.
fn keep_lines(
    mut layers: Vec<Layer>,
    root: usize,
    mut document: Document,
) -> (Vec<Layer>, usize, usize) {
    let mut placed = HashSet::new();
    let mut waiting = vec![root];
    while let Some(index) = waiting.pop() {
        let layer = &layers[index];
        if !arrange::holds(layer) {
            continue;
        }
        let arranges = layer.node.layout.direction != Direction::Free;
        for child in &layer.children {
            if arranges && !layers[*child].node.flow.absolute {
                placed.insert(*child);
            }
            waiting.push(*child);
        }
    }
    for (index, layer) in layers.iter().enumerate() {
        if layer.lines.len() > 1 {
            let id = format!("text-{index}");
            document.roots.push(id.clone());
            document.nodes.insert(
                id.clone(),
                Node {
                    id,
                    width_mode: Sizing::Fixed,
                    ..layer.node.clone()
                },
            );
        }
    }
    let scene = ink_scene::resolve(&document);
    let (mut rebroken, mut moved) = (0, 0);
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
        if placed.contains(&index) {
            moved += 1;
            continue;
        }
        let node = &mut layer.node;
        // A break can replace a space, but inserting one shifts all following span offsets.
        let lines = layer.lines.join("\n");
        let normal = |c: char| if c.is_whitespace() { ' ' } else { c };
        if !node.typography.spans.is_empty()
            && !lines.chars().map(normal).eq(node.text.chars().map(normal))
        {
            moved += 1;
            continue;
        }
        rebroken += 1;
        node.text = lines;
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
    (layers, rebroken, moved)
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
