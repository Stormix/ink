//! Writes an Ink document as Pen's JSON.

mod design;
mod props;

use crate::icons;
use crate::report::Report;
use crate::source::Object;
use design::Design;
use ink_model::*;
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet, HashSet};

/// Who reads the result.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Target {
    /// A file in the published schema, with pages, variables and variants.
    File,
    /// The older Pen that the bridge talks to, which takes one list of layers.
    Bridge,
}

pub struct Output {
    pub value: Value,
    pub assets: BTreeMap<String, Asset>,
    pub reports: Vec<String>,
}

struct Exporter<'a> {
    document: &'a Document,
    target: Target,
    /// Every layer with instances and variables resolved, keyed by path.
    expanded: Document,
    scene: ink_scene::Scene,
    urls: BTreeMap<String, String>,
    asset_url: &'a dyn Fn(&str, &Asset) -> String,
    sources: BTreeMap<std::sync::Arc<str>, String>,
    fragments: BTreeMap<String, Asset>,
    /// Images that some layer shows.
    shown: BTreeSet<String>,
    /// A file for each script, by its source.
    scripts: BTreeMap<String, ScriptFile>,
    design: Design,
    /// IDs already written. Pen needs them to be unique, also inside replaced content.
    taken: HashSet<String>,
    report: Report,
}

/// Builds schema JSON. `url` names the file that will hold each image.
pub fn document(
    document: &Document,
    target: Target,
    url: impl Fn(&str, &Asset) -> String,
) -> Result<Output, String> {
    document.validate()?;
    if target == Target::Bridge && document.pages.len() > 1 {
        return Err("The Pen bridge moves one page. Export the page on its own first".into());
    }
    let mut report = Report::default();
    let design = match target {
        Target::File => Design::new(document, &mut report),
        Target::Bridge => {
            if !document.design.variables.is_empty() {
                report.note("Variables and themes became fixed values");
            }
            Design::default()
        }
    };
    let images = document
        .assets
        .iter()
        .filter(|(_, asset)| !is_font_mime(&asset.mime));
    let mut assets: BTreeMap<String, Asset> = images
        .map(|(id, asset)| (id.clone(), asset.clone()))
        .collect();
    let mut exporter = Exporter {
        document,
        target,
        expanded: document.expanded()?,
        scene: ink_scene::resolve(document),
        asset_url: &url,
        sources: BTreeMap::new(),
        fragments: BTreeMap::new(),
        urls: assets
            .iter()
            .map(|(id, asset)| (id.clone(), url(id, asset)))
            .collect(),
        shown: BTreeSet::new(),
        scripts: script_files(document, &assets, &url),
        design,
        taken: document.nodes.keys().cloned().collect(),
        report,
    };
    let lost = [
        (
            document.comments.is_empty(),
            "Comments are not part of a Pen file",
        ),
        (
            document.slides.is_empty(),
            "The slide order is not part of a Pen file",
        ),
        (
            document
                .nodes
                .values()
                .all(|node| node.design.interactions.is_empty() && node.targets().is_empty()),
            "Prototype links are not part of a Pen file",
        ),
        (
            document
                .nodes
                .values()
                .all(|node| node.design.motion.is_empty()),
            "Motion is not part of a Pen file",
        ),
        (
            document.design.libraries.is_empty(),
            "Linked libraries became part of the file",
        ),
    ];
    for (_, message) in lost.into_iter().filter(|(empty, _)| !empty) {
        exporter.report.note(message);
    }

    for font in &document.fonts {
        exporter.report.add(
            "Pen files cannot hold fonts. Install these where you open the copy",
            &font.family,
        );
    }

    let mut out = Object::new();
    let value = if target == Target::Bridge {
        let mut roots = Vec::with_capacity(document.roots.len());
        for id in &document.roots {
            roots.push(exporter.layer(id, false)?);
        }
        out.insert("version".into(), crate::BRIDGE_SCHEMA.into());
        out.insert("children".into(), roots.into());
        out
    } else {
        let mut pages = Vec::with_capacity(document.pages.len());
        for page in &document.pages {
            let mut roots = Vec::new();
            for id in &document.roots {
                if document.nodes.get(id).is_some_and(|n| n.page_id == page.id) {
                    roots.push(exporter.layer(id, false)?);
                }
            }
            let id = exporter.fresh(&page.id);
            pages.push(json!({
                "type": "page",
                "id": id,
                "name": page.name,
                "children": roots,
            }));
        }
        out.insert("version".into(), crate::SCHEMA.into());
        exporter.design.write(&document.design, &mut out);
        out.insert("children".into(), pages.into());
        out
    };
    assets.retain(|id, _| exporter.shown.contains(id));
    for (source, file) in exporter.scripts {
        if file.used {
            assets.insert(file.id, script_asset(&source));
        }
    }
    assets.extend(exporter.fragments);
    Ok(Output {
        value: value.into(),
        assets,
        reports: exporter.report.lines(),
    })
}

/// Writes the shortest decimal that reads back as the same `f32`.
fn number(value: f32) -> Value {
    if value.fract() == 0. && value.abs() < 1e7 {
        return json!(value as i64);
    }
    value
        .to_string()
        .parse::<f64>()
        .map_or(Value::Null, Value::from)
}

/// Whether Pen can lay out a frame's children itself. It has no wrapping lines or grids, so those
/// keep the positions Ink gave them.
fn flows(node: &Node) -> bool {
    node.kind == Kind::Frame
        && matches!(node.layout.direction, Direction::Row | Direction::Column)
        && !node.layout.wrap
}

/// Equal values, or the same automatic sizing with a different fallback size, which the bridge
/// always writes.
fn same(key: &str, a: &Value, b: &Value) -> bool {
    let mode = |value: &Value| {
        let mode = value.as_str()?.split('(').next()?;
        matches!(mode, "fit_content" | "fill_container").then(|| mode.to_owned())
    };
    a == b || matches!(key, "width" | "height") && mode(a).is_some_and(|a| Some(a) == mode(b))
}

/// Values Pen assumes when a property is absent.
fn is_default(key: &str, value: &Value) -> bool {
    match key {
        "fill" | "stroke" | "effect" | "strokeDash" => value.as_array().is_some_and(Vec::is_empty),
        "theme" => value.as_object().is_some_and(Object::is_empty),
        "opacity" => value == &json!(1),
        "enabled" => value == &json!(true),
        "rotation" | "cornerRadius" | "letterSpacing" | "lineHeight" | "innerRadius"
        | "startAngle" => value == &json!(0),
        "sweepAngle" => value == &json!(360),
        "clip" | "flipX" | "flipY" => value == &json!(false),
        "layoutPosition" => value == &json!("auto"),
        "strokeLinecap" => value == &json!("butt"),
        "strokeLinejoin" => value == &json!("miter"),
        "fontStyle" => value == &json!("normal"),
        "textAlign" => value == &json!("left"),
        "textAlignVertical" => value == &json!("top"),
        "fillRule" => value == &json!("nonzero"),
        _ => false,
    }
}

/// A sticky note that holds text and nothing else.
fn note(node: &Node, texts: &[&Node]) -> Option<Object> {
    node.shape.note.as_ref()?;
    if texts.is_empty() || !texts.iter().all(|child| child.kind == Kind::Text) {
        return None;
    }
    let mut out = Object::new();
    let content: Vec<&str> = texts.iter().map(|child| child.text.as_str()).collect();
    out.insert("content".into(), content.join("\n").into());
    if let Some(Fill::Solid { color }) = &node.fill {
        out.insert("color".into(), color.clone().into());
    }
    Some(out)
}

/// Where the source of a Pen script goes, and whether a layer was written that runs it.
struct ScriptFile {
    id: String,
    url: String,
    used: bool,
}

fn script_asset(source: &str) -> Asset {
    Asset {
        mime: "text/javascript".into(),
        data: source.as_bytes().into(),
    }
}

/// Whether a script was written for Pen, which asks each one to name its schema first.
fn for_pen(source: &str) -> bool {
    let header = source.trim_start().strip_prefix("/**");
    let header = header.and_then(|rest| rest.split("*/").next());
    header.is_some_and(|header| header.contains("@schema"))
}

/// Names a file for every Pen script in the document, so each source is written once.
fn script_files(
    document: &Document,
    images: &BTreeMap<String, Asset>,
    url: &impl Fn(&str, &Asset) -> String,
) -> BTreeMap<String, ScriptFile> {
    fn sources<'a>(nodes: &'a BTreeMap<String, Node>, out: &mut Vec<&'a str>) {
        for node in nodes.values() {
            out.extend(node.script.iter().map(|script| script.source.as_str()));
            for content in node.design.replacements.values() {
                sources(&content.nodes, out);
            }
        }
    }
    let mut found = Vec::new();
    sources(&document.nodes, &mut found);
    let mut ids = (1..)
        .map(|count| format!("script-{count}"))
        .filter(|id| !images.contains_key(id));
    let mut files = BTreeMap::new();
    for source in found.into_iter().filter(|source| for_pen(source)) {
        if files.contains_key(source) {
            continue;
        }
        let Some(id) = ids.next() else { break };
        let url = url(&id, &script_asset(source));
        let used = false;
        files.insert(source.to_owned(), ScriptFile { id, url, used });
    }
    files
}

/// The script of a frame that Pen can run again: one written for Pen that has drawn nothing here.
fn pen_script(node: &Node) -> Option<&Generated> {
    let script = node.script.as_ref()?;
    let untouched = node.kind == Kind::Frame && node.children.is_empty();
    (untouched && for_pen(&script.source)).then_some(script)
}

impl<'a> Exporter<'a> {
    /// A script layer, with its source in a file beside the images.
    fn script(&mut self, script: &Generated, frame: &Object) -> Object {
        const KEPT: [&str; 13] = [
            "name",
            "theme",
            "x",
            "y",
            "width",
            "height",
            "rotation",
            "flipX",
            "flipY",
            "opacity",
            "enabled",
            "layoutPosition",
            "clip",
        ];
        let mut out = frame.clone();
        out.retain(|key, _| KEPT.contains(&key.as_str()));
        if let Some(file) = self.scripts.get_mut(&script.source) {
            file.used = true;
            out.insert("scriptUri".into(), file.url.clone().into());
        }
        if !script.inputs.is_empty() {
            out.insert("inputs".into(), json!(script.inputs));
        }
        out.insert("type".into(), "script".into());
        out
    }

    /// The ID itself, or a new one when another layer has it.
    fn fresh(&mut self, id: &str) -> String {
        if self.taken.insert(id.to_owned()) {
            return id.to_owned();
        }
        let id = format!("ink-{}", uuid::Uuid::new_v4().simple());
        self.taken.insert(id.clone());
        id
    }

    /// A layer as drawn. Pen has no boolean groups, so each of them is the path it draws.
    fn shown(&self, key: &str) -> Result<Node, String> {
        let nodes = &self.expanded.nodes;
        let node = nodes
            .get(key)
            .ok_or_else(|| format!("Missing layer {key}"))?;
        if !node.is_boolean() {
            return Ok(node.clone());
        }
        // One that leaves nothing stays as an empty path.
        Ok(ink_paths::flatten(nodes, node, true).unwrap_or_else(|_| Node {
            kind: Kind::Path,
            children: Vec::new(),
            ..node.clone()
        }))
    }

    fn layer(&mut self, id: &str, flex: bool) -> Result<Value, String> {
        let document = self.document;
        let node = document
            .nodes
            .get(id)
            .ok_or_else(|| format!("Missing layer {id}"))?;
        let mut out = if node.kind == Kind::Instance {
            self.instance(node, id, flex)?
        } else {
            let shown = self.shown(id)?;
            if node.is_boolean() {
                self.report
                    .add("Boolean groups became single paths", &node.name);
            }
            if node.is_mask() {
                self.report.add(
                    "Pen has no layer masks, so these show and hide nothing",
                    &node.name,
                );
            }
            let children: Vec<&Node> = node
                .children
                .iter()
                .filter_map(|child| document.nodes.get(child))
                .collect();
            let (mut out, holds) = self.plain(&shown, id, &children, flex)?;
            if holds {
                let mut children = Vec::with_capacity(node.children.len());
                for child in &node.children {
                    children.push(self.layer(child, flows(node))?);
                }
                out.insert("children".into(), children.into());
            }
            out
        };
        out.insert("id".into(), id.into());
        if let Some(family) = self.design.sets.get(id) {
            out.insert("type".into(), "variants".into());
            let family = &document.design.families[family];
            out.insert("reusable".into(), design::axes(family));
        } else if node.component {
            out.insert("reusable".into(), self.design.reusable(id));
        }
        Ok(out.into())
    }

    /// A layer that is not an instance, without its ID or children. The flag says whether Pen lets
    /// it hold layers.
    fn plain(
        &mut self,
        shown: &Node,
        key: &str,
        children: &[&Node],
        flex: bool,
    ) -> Result<(Object, bool), String> {
        if shown.locked {
            self.report.add(
                "Pen has no lock, so these layers will be unlocked",
                &shown.name,
            );
        }
        let source = self.icon(shown);
        let icon = source.is_some();
        let mut out = self.props(shown, key, flex, source)?;
        if let Some(own) = note(shown, children) {
            const SHARED: [&str; 9] = [
                "name",
                "x",
                "y",
                "width",
                "height",
                "rotation",
                "opacity",
                "enabled",
                "layoutPosition",
            ];
            out.retain(|key, value| {
                (SHARED.contains(&key.as_str()) && !is_default(key, value))
                    || (key == "effect" && crate::paint::has_shader(value))
            });
            out.extend(own);
            out.insert("type".into(), "note".into());
            return Ok((out, false));
        }
        out.retain(|key, value| !is_default(key, value));
        if self.target == Target::File
            && let Some(script) = pen_script(shown)
        {
            return Ok((self.script(script, &out), false));
        }
        if !out.contains_key("stroke") {
            out.retain(|key, _| !key.starts_with("stroke"));
        }
        let kind = match shown.kind {
            Kind::Frame => "frame",
            Kind::Group => "group",
            Kind::Rectangle if shown.shape.polygon.is_some() => "polygon",
            Kind::Rectangle => "rectangle",
            Kind::Ellipse => "ellipse",
            Kind::Text => "text",
            Kind::Path if icon => "icon",
            Kind::Path | Kind::Instance => "path",
        };
        out.insert("type".into(), kind.into());
        Ok((out, matches!(kind, "frame" | "group")))
    }

    /// Whether Pen can draw the layer as one of its icons. A component stays a path, because its
    /// instances may change it in ways an icon cannot.
    fn icon(&self, node: &Node) -> Option<Object> {
        if self.target != Target::File || node.component {
            return None;
        }
        icons::source(node)
    }

    /// An instance that is drawn at `key`, without its ID.
    fn instance(&mut self, node: &'a Node, key: &str, flex: bool) -> Result<Object, String> {
        if node.locked {
            self.report.add(
                "Pen has no lock, so these layers will be unlocked",
                &node.name,
            );
        }
        let master = node
            .master
            .as_deref()
            .ok_or("An instance has no component")?;
        let home = self.shown(master)?;
        let shown = self.shown(key)?;
        let original = self.props(&home, master, flex, None)?;
        let mut out = self.props(&shown, key, flex, None)?;
        out.retain(|key, value| {
            matches!(key.as_str(), "x" | "y")
                || original.get(key).is_none_or(|old| !same(key, old, value))
        });
        // An instance without a name shows its component's.
        if shown.name == master {
            out.remove("name");
        }
        let target = self.design.reference(master);
        out.insert("type".into(), "ref".into());
        out.insert("ref".into(), target.id.into());
        if let Some(variant) = target.variant {
            out.insert("variant".into(), variant.into());
        }

        let mut descendants = Object::new();
        let replacements = &node.design.replacements;
        if self.target == Target::Bridge && !replacements.is_empty() {
            return Err(format!(
                "{} replaces layers of its component, which the Pen bridge cannot move. Save a \
                 Pen file instead",
                node.name
            ));
        }
        let within = |path: &str| {
            replacements.iter().any(|(own, content)| {
                let rest = path.strip_prefix(own.as_str());
                rest.is_some_and(|rest| rest.starts_with('/') || rest.is_empty() && content.whole)
            })
        };
        for path in node.overrides.keys() {
            // Replaced content is written as it looks, with these overrides in it.
            if path == master || within(path) {
                continue;
            }
            let Some(shown) = self.expanded.nodes.get(&format!("{key}/{path}")).cloned() else {
                continue;
            };
            let (base, pen) = self.places(node, master, path);
            let Some(before) = self.expanded.nodes.get(&base).cloned() else {
                self.report.add(
                    "An override could not be compared and was left out",
                    &shown.name,
                );
                continue;
            };
            let full = format!("{key}/{path}");
            let flex = self.parent_flows(&full);
            let icon = self.icon(&before);
            let replacement = icon.as_ref().and_then(|_| self.icon(&shown));
            if icon.is_some() && replacement.is_none() {
                // Pen's icons have no outline or line width to change, so a path takes its place.
                let (mut layer, _) = self.plain(&shown, &full, &[], flex)?;
                let id = path.rsplit('/').next().unwrap_or(path);
                layer.insert("id".into(), self.fresh(id).into());
                descendants.insert(pen, layer.into());
                continue;
            }
            let before = self.props(&before, &base, flex, icon)?;
            let mut patch = self.props(&shown, &full, flex, replacement)?;
            patch.retain(|key, value| before.get(key).is_none_or(|old| !same(key, old, value)));
            if !patch.is_empty() {
                descendants.insert(pen, patch.into());
            }
        }
        for (path, content) in replacements {
            let (_, pen) = self.places(node, master, path);
            let full = format!("{key}/{path}");
            if content.whole {
                let root = content.roots.first().ok_or("Replaced content is empty")?;
                let flex = self.parent_flows(&full);
                let layer = self.held(content, root, &full, flex)?;
                descendants.insert(pen, layer);
                continue;
            }
            let flex = self.expanded.nodes.get(&full).is_some_and(flows);
            let mut children = Vec::with_capacity(content.roots.len());
            for root in &content.roots {
                children.push(self.held(content, root, &format!("{full}/{root}"), flex)?);
            }
            let slot = descendants
                .entry(pen)
                .or_insert_with(|| Object::new().into());
            slot["children"] = children.into();
        }
        if !descendants.is_empty() {
            out.insert("descendants".into(), descendants.into());
        }
        Ok(out)
    }

    /// A layer that only exists inside an instance's replaced content.
    fn held(
        &mut self,
        content: &'a Replacement,
        id: &str,
        key: &str,
        flex: bool,
    ) -> Result<Value, String> {
        let node = content
            .nodes
            .get(id)
            .ok_or_else(|| format!("Missing layer {id}"))?;
        let mut out = if node.kind == Kind::Instance {
            self.instance(node, key, flex)?
        } else {
            let shown = self.shown(key)?;
            let children: Vec<&Node> = node
                .children
                .iter()
                .filter_map(|child| content.nodes.get(child))
                .collect();
            let (mut out, holds) = self.plain(&shown, key, &children, flex)?;
            if holds {
                let mut children = Vec::with_capacity(node.children.len());
                for child in &node.children {
                    let key = format!("{key}/{child}");
                    children.push(self.held(content, child, &key, flows(node))?);
                }
                out.insert("children".into(), children.into());
            }
            out
        };
        out.insert("id".into(), self.fresh(id).into());
        Ok(out.into())
    }

    fn parent_flows(&self, key: &str) -> bool {
        key.rsplit_once('/')
            .and_then(|(parent, _)| self.expanded.nodes.get(parent))
            .is_some_and(flows)
    }

    /// Where an overridden layer resolves without this instance, and its key in Pen's form.
    ///
    /// Ink's path names every ancestor. Pen's names only nested instances and the layer itself.
    fn places(&self, node: &Node, master: &str, path: &str) -> (String, String) {
        let segments: Vec<&str> = path.split('/').collect();
        let last = segments.len() - 1;
        let nested: Vec<bool> = (0..=last)
            .map(|index| {
                let layer = self.source(node, &segments[..=index]);
                layer.is_some_and(|layer| layer.kind == Kind::Instance)
            })
            .collect();
        let chained = self
            .document
            .nodes
            .get(master)
            .is_some_and(|master| master.kind == Kind::Instance);
        let home = if chained {
            format!("{master}/{path}")
        } else {
            let first = nested.iter().position(|nested| *nested).unwrap_or(last);
            segments[first..].join("/")
        };
        let pen: Vec<&str> = segments
            .iter()
            .enumerate()
            .filter(|(index, _)| *index == last || nested[*index])
            .map(|(_, id)| *id)
            .collect();
        (home, pen.join("/"))
    }

    /// The stored layer that an instance shows at a path.
    fn source<'n>(&'n self, top: &'n Node, path: &[&str]) -> Option<&'n Node> {
        let Some((first, rest)) = path.split_first() else {
            return Some(top);
        };
        let (chain, _) = self.document.component_chain(top).ok()?;
        for (own, content) in chain.iter().flat_map(|node| &node.design.replacements) {
            let own: Vec<&str> = own.split('/').collect();
            let Some(rest) = path.strip_prefix(own.as_slice()) else {
                continue;
            };
            let (root, rest) = if content.whole {
                (content.roots.first()?.as_str(), rest)
            } else {
                let Some((child, rest)) = rest.split_first() else {
                    continue;
                };
                (*child, rest)
            };
            let mut node = content.nodes.get(root)?;
            for (index, id) in rest.iter().enumerate() {
                if node.kind == Kind::Instance {
                    return self.source(node, &rest[index..]);
                }
                node = content.nodes.get(*id)?;
            }
            return Some(node);
        }
        self.source(self.document.nodes.get(*first)?, rest)
    }
}
