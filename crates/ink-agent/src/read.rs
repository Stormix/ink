//! Read-only views of a snapshot, shaped for agents.

mod captures;
mod focus;
pub use focus::focus;
pub(crate) mod frame;
pub(crate) use captures::{Captures, stale};
pub(crate) use ink_review::capture::{MAX_CAPTURES, MAX_PIXELS, MAX_SIDE};
use std::borrow::Cow;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::Arc;

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use ink_model::{Change, Document, Kind, Node, Rect};
use ink_owner::{Owner, Snapshot};
use ink_review::clip::{Clip, Clips};
use ink_review::layout::{self, Issue};
use ink_scene::Scene;
use serde::Deserialize;
use serde_json::{Map, Value, json};

use crate::credit::Names;
use crate::space::union;
use crate::wire::Fault;

const MAX_NODES: usize = 2000;
const MAX_SVG: usize = 1024 * 1024;
const MAX_AFFECTED: usize = 500;
const MAX_CLIPPED: usize = 500;
/// An hour, in milliseconds.
pub const LATEST_MOMENT: f64 = 3_600_000.;
const MAX_ISSUES: usize = 100;

#[derive(Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Inspect {
    page_id: Option<String>,
    pub node_ids: Vec<String>,
    pub depth: usize,
    limit: usize,
    expand_instances: bool,
    include_paths: bool,
}

impl Inspect {
    pub fn of(
        page_id: Option<String>,
        node_ids: Option<Vec<String>>,
        depth: Option<usize>,
        limit: Option<usize>,
    ) -> Self {
        let base = Self::default();
        Self {
            page_id,
            node_ids: node_ids.unwrap_or_default(),
            depth: depth.unwrap_or(base.depth),
            limit: limit.unwrap_or(base.limit),
            ..base
        }
    }
}

impl Default for Inspect {
    fn default() -> Self {
        Self {
            page_id: None,
            node_ids: Vec::new(),
            depth: 4,
            limit: 400,
            expand_instances: false,
            include_paths: false,
        }
    }
}

#[derive(Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Find {
    page_id: Option<String>,
    query: Option<String>,
    kind: Option<Kind>,
    component: Option<bool>,
    master: Option<String>,
    limit: Option<usize>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Capture {
    page_id: Option<String>,
    pub node_id: Option<String>,
    #[serde(default)]
    pub node_ids: Vec<String>,
    /// Draw what the user has selected instead of named layers.
    #[serde(default)]
    user_selection: bool,
    #[serde(default)]
    layout_issues: bool,
    #[serde(default)]
    numbered: bool,
    responsive: Option<crate::responsive::Responsive>,
    #[serde(default = "one")]
    scale: f32,
    /// Milliseconds since every animation began. At rest when left out.
    at_ms: Option<Moments>,
    /// Play what motion styles have for people who ask for less motion.
    #[serde(default)]
    reduced_motion: bool,
}

#[derive(Deserialize)]
#[serde(untagged)]
enum Moments {
    One(f64),
    Several(Vec<f64>),
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Svg {
    page_id: Option<String>,
    node_id: Option<String>,
}

fn one() -> f32 {
    1.
}

/// The page a request works on. Nothing is assumed when the file has several.
pub fn resolve_page(document: &Document, page: Option<&str>) -> Result<String, Fault> {
    match page {
        Some(id) if document.has_page(id) => Ok(id.into()),
        Some(id) => Err(Fault {
            revision: Some(document.revision),
            ..Fault::new(
                "not_found",
                format!("page '{id}' does not exist; {}", page_list(document)),
            )
        }),
        None => match document.pages.as_slice() {
            [page] => Ok(page.id.clone()),
            _ => Err(Fault::new(
                "page_required",
                format!("give a page_id; {}", page_list(document)),
            )),
        },
    }
}

/// The page a layer is on, checked against the one the request named.
pub fn node_page(snapshot: &Snapshot, id: &str, page: Option<&str>) -> Result<String, Fault> {
    let document = &snapshot.document;
    if let Some(page) = page {
        resolve_page(document, Some(page))?;
    }
    if !document.nodes.contains_key(id) && snapshot.scene.get(id).is_none() {
        return Err(missing(snapshot, id));
    }
    let authored = id.split('/').next().unwrap_or(id);
    let found = document
        .page_of(authored)
        .ok_or_else(|| missing(snapshot, id))?;
    match page {
        Some(page) if page != found => Err(Fault {
            revision: Some(document.revision),
            ..Fault::new(
                "not_found",
                format!("node '{id}' is on page '{found}', not '{page}'"),
            )
        }),
        _ => Ok(found.into()),
    }
}

/// Every layer's page.
pub fn pages(document: &Document) -> HashMap<&str, &str> {
    let mut pages = HashMap::new();
    let mut stack: Vec<_> = document
        .roots
        .iter()
        .filter_map(|id| Some((id, document.nodes.get(id)?.page_id.as_str())))
        .collect();
    while let Some((id, page)) = stack.pop() {
        pages.insert(id.as_str(), page);
        if let Some(node) = document.nodes.get(id) {
            stack.extend(node.children.iter().map(|child| (child, page)));
        }
    }
    pages
}

fn page_list(document: &Document) -> String {
    let pages: Vec<_> = document
        .pages
        .iter()
        .take(50)
        .map(|page| format!("'{}' ({})", page.id, page.name))
        .collect();
    format!("the pages are {}", pages.join(", "))
}

/// Listing open documents needs only page names and ids, even when there are thousands of layers.
pub fn summary(snapshot: &Snapshot, file: Option<&str>) -> Value {
    let document = &snapshot.document;
    let pages: Vec<_> = document
        .pages
        .iter()
        .map(|page| json!({"id": page.id, "name": page.name}))
        .collect();
    json!({
        "name": document.name,
        "file": file,
        "revision": document.revision,
        "pages": pages,
        "participants": snapshot.presence.len(),
    })
}

pub fn document(snapshot: &Snapshot, file: Option<&str>) -> Value {
    let document = &snapshot.document;
    let pages: Vec<_> = document
        .pages
        .iter()
        .map(|page| {
            let roots: Vec<_> = document
                .roots
                .iter()
                .filter(|id| {
                    document
                        .nodes
                        .get(*id)
                        .is_some_and(|node| node.page_id == page.id)
                })
                .collect();
            json!({ "id": page.id, "name": page.name, "roots": roots })
        })
        .collect();
    let open_comments = document.comments.iter().filter(|c| !c.resolved).count();
    let assets: Vec<_> = document
        .assets
        .iter()
        .map(|(id, asset)| json!({ "id": id, "mime": asset.mime, "bytes": asset.data.len() }))
        .collect();
    let mut by_master: HashMap<&str, Vec<&str>> = HashMap::new();
    for node in document.nodes.values() {
        if let Some(master) = node.master.as_deref() {
            by_master.entry(master).or_default().push(&node.id);
        }
    }
    let components: Vec<_> = document
        .nodes
        .values()
        .filter(|node| node.component)
        .map(|node| {
            let instances = by_master.remove(node.id.as_str()).unwrap_or_default();
            json!({ "id": node.id, "name": node.name, "instances": instances })
        })
        .collect();
    let recent: Vec<_> = snapshot.changes.iter().rev().take(10).collect();
    json!({
        "document_id": document.id,
        "name": document.name,
        "file": file,
        "revision": document.revision,
        "pages": pages,
        "node_count": document.nodes.len(),
        "presence": snapshot.presence,
        "components": components,
        "assets": assets,
        "fonts": document.fonts,
        "design": crate::guard::design(document),
        "design_issues": document.design_issues(),
        "slides": document.slides,
        "open_comments": open_comments,
        "recent_changes": recent,
    })
}

pub fn inspect(snapshot: &Snapshot, params: Inspect) -> Result<Value, Fault> {
    let document = &snapshot.document;
    if let Some(page) = &params.page_id {
        resolve_page(document, Some(page))?;
    }
    let virtual_ids = params.node_ids.iter().any(|id| id.contains('/'));
    let expanded = if params.expand_instances || virtual_ids {
        Some(document.expanded().map_err(|e| Fault::new("rejected", e))?)
    } else {
        None
    };
    let clips = Clips::new(&snapshot.scene);
    let mut walk = Walk {
        snapshot,
        clips: &clips,
        expanded: expanded.as_ref(),
        defaults: object(&Node::default()),
        include_paths: params.include_paths,
        left: params.limit.clamp(1, MAX_NODES),
        truncated: false,
    };
    let page = params.page_id.as_deref();
    let ids: Vec<_> = if params.node_ids.is_empty() {
        document
            .roots
            .iter()
            .filter(|id| {
                let on = document.nodes.get(*id).map(|node| node.page_id.as_str());
                page.is_none_or(|page| on == Some(page))
            })
            .collect()
    } else {
        params.node_ids.iter().collect()
    };
    let mut nodes = Vec::new();
    for id in &ids {
        if walk.find(id).is_none() {
            return Err(missing(snapshot, id));
        }
        let page = node_page(snapshot, id, page)?;
        if let Some(mut node) = walk.node(id, params.depth, !params.node_ids.is_empty()) {
            node["parent"] = json!(walk.parent(id));
            node["page_id"] = json!(page);
            if !params.node_ids.is_empty() && node["kind"] == json!(Kind::Instance) {
                let properties = match &expanded {
                    Some(expanded) => document.instance_properties(expanded, id),
                    None => document
                        .expanded()
                        .map(|expanded| document.instance_properties(&expanded, id))
                        .unwrap_or_default(),
                };
                if !properties.is_empty() {
                    node["component_properties"] = json!(properties);
                }
            }
            nodes.push(node);
        }
    }
    let clipped = clipped(snapshot, &clips, &ids);
    Ok(json!({
        "clipped": clipped,
        "document_id": document.id,
        "revision": document.revision,
        "truncated": walk.truncated,
        "nodes": nodes,
    }))
}

fn describe_clip(clip: &Clip) -> Value {
    json!({
        "state": if clip.full { "full" } else { "partial" },
        "by": clip.by,
        "visible_bounds": clip.visible,
    })
}

/// Every clipped layer at or below `ids`, whatever depth the tree stops at.
fn clipped(snapshot: &Snapshot, clips: &Clips, ids: &[&String]) -> Value {
    let mut inside: HashSet<&str> = ids.iter().map(|id| id.as_str()).collect();
    let mut layers = Vec::new();
    let (mut partial, mut full) = (0, 0);
    for item in &snapshot.scene.items {
        let id = item.node.id.as_str();
        if item
            .parent
            .as_deref()
            .is_some_and(|parent| inside.contains(parent))
        {
            inside.insert(id);
        }
        if !inside.contains(id) {
            continue;
        }
        let Some(clip) = clips.get(id) else { continue };
        *(if clip.full { &mut full } else { &mut partial }) += 1;
        if layers.len() < MAX_CLIPPED {
            let mut layer = describe_clip(clip);
            layer["id"] = json!(id);
            layer["name"] = json!(item.node.name);
            layers.push(layer);
        }
    }
    json!({ "partial": partial, "full": full, "layers": layers })
}

struct Walk<'a> {
    snapshot: &'a Snapshot,
    clips: &'a Clips<'a>,
    expanded: Option<&'a Document>,
    defaults: Map<String, Value>,
    include_paths: bool,
    left: usize,
    truncated: bool,
}

impl<'a> Walk<'a> {
    fn find(&self, id: &str) -> Option<&'a Node> {
        let authored = self.snapshot.document.nodes.get(id);
        authored.or_else(|| self.expanded?.nodes.get(id))
    }

    fn children(&self, node: &'a Node) -> &'a [String] {
        self.expanded
            .and_then(|document| document.nodes.get(&node.id))
            .map_or(&node.children, |resolved| &resolved.children)
    }

    fn parent(&self, id: &str) -> Option<&'a String> {
        let document = self.expanded.unwrap_or(&self.snapshot.document);
        document
            .nodes
            .values()
            .find(|node| node.children.iter().any(|child| child == id))
            .map(|node| &node.id)
    }

    /// Values in effect where they differ from the authored ones, because of variables, themes or,
    /// for an instance's own root, its component and overrides.
    fn resolved(&self, node: &Node, detailed: bool) -> Option<Value> {
        let shown: &Node = &self.snapshot.scene.get(&node.id)?.node;
        // Nearly every property of an instance differs, so a plain outline leaves them out.
        let outline = self.expanded.is_none() && !detailed;
        if shown == node || node.kind == Kind::Instance && outline {
            return None;
        }
        let authored = object(node);
        let mut values = object(shown);
        values.retain(|key, value| {
            !matches!(
                key.as_str(),
                "id" | "children"
                    | "page_id"
                    | "design"
                    | "overrides"
                    | "master"
                    | "component"
                    | "script"
            ) && authored.get(key) != Some(value)
        });
        if !detailed && !self.include_paths && values.contains_key("path") {
            values.insert("path".into(), path_summary(shown));
        }
        (!values.is_empty()).then_some(Value::Object(values))
    }

    fn node(&mut self, id: &str, depth: usize, detailed: bool) -> Option<Value> {
        let node = self.find(id)?;
        if self.left == 0 {
            self.truncated = true;
            return None;
        }
        self.left -= 1;

        let mut fields = object(node);
        fields.retain(|key, value| {
            matches!(
                key.as_str(),
                "id" | "name" | "kind" | "x" | "y" | "width" | "height"
            ) || self.defaults.get(key) != Some(value)
        });
        fields.remove("children");
        // Only top-level layers carry a page, and those report it separately.
        fields.remove("page_id");
        if !detailed && !self.include_paths && !node.path.contours.is_empty() {
            fields.insert("path".into(), path_summary(node));
        }
        if let Some((_, source)) = id.rsplit_once('/') {
            fields.insert("source_id".into(), json!(source));
        }
        fields.insert("bounds".into(), json!(bounds(self.snapshot, id)));
        if let Some(clip) = self.clips.get(id) {
            fields.insert("clipping".into(), describe_clip(clip));
        }
        if let Some(resolved) = self.resolved(node, detailed) {
            fields.insert("resolved".into(), resolved);
        }

        let mut children = Vec::new();
        let mut omitted = Vec::new();
        for child in self.children(node) {
            let value = depth
                .checked_sub(1)
                .and_then(|depth| self.node(child, depth, false));
            match value {
                Some(value) => children.push(value),
                None => omitted.push(child),
            }
        }
        if !children.is_empty() {
            fields.insert("children".into(), json!(children));
        }
        if !omitted.is_empty() {
            fields.insert("omitted_children".into(), json!(omitted));
        }
        Some(Value::Object(fields))
    }
}

pub fn find(snapshot: &Snapshot, params: Find) -> Result<Value, Fault> {
    if let Some(page) = &params.page_id {
        resolve_page(&snapshot.document, Some(page))?;
    }
    let pages = pages(&snapshot.document);
    let query = params.query.map(|query| query.to_lowercase());
    let limit = params.limit.unwrap_or(100).clamp(1, MAX_NODES);
    let mut matches = snapshot.document.nodes.values().filter(|node| {
        params.kind.is_none_or(|kind| node.kind == kind)
            && params
                .page_id
                .as_deref()
                .is_none_or(|page| pages.get(node.id.as_str()) == Some(&page))
            && params
                .component
                .is_none_or(|component| node.component == component)
            && params
                .master
                .as_ref()
                .is_none_or(|id| node.master.as_ref() == Some(id))
            && query.as_ref().is_none_or(|query| {
                node.name.to_lowercase().contains(query)
                    || node.id.to_lowercase().contains(query)
                    || node.text.to_lowercase().contains(query)
            })
    });
    let nodes: Vec<_> = matches
        .by_ref()
        .take(limit)
        .map(|node| {
            let mut found = json!({
                "id": node.id,
                "name": node.name,
                "kind": node.kind,
                "page_id": pages.get(node.id.as_str()),
                "bounds": bounds(snapshot, &node.id),
            });
            if !node.text.is_empty() {
                found["text"] = json!(node.text);
            }
            if node.component {
                found["component"] = json!(true);
            }
            if let Some(master) = &node.master {
                found["master"] = json!(master);
            }
            found
        })
        .collect();
    Ok(json!({
        "revision": snapshot.document.revision,
        "truncated": matches.next().is_some(),
        "nodes": nodes,
    }))
}

/// Renders a page, a layer or several layers from the same revision, each at every moment asked
/// for. Images are base64 in `png`.
fn capture(
    snapshot: &Snapshot,
    params: Capture,
    request: &mut captures::Request,
) -> Result<Value, Fault> {
    let scale = params.scale;
    if !(0.05..=8.).contains(&scale) {
        return Err(Fault::invalid("scale must be between 0.05 and 8"));
    }
    if !params.node_ids.is_empty() && params.node_id.is_some() {
        return Err(Fault::invalid("give node_id or node_ids, not both"));
    }
    if let Some(options) = params.responsive {
        let Some(id) = params.node_id.as_deref() else {
            return Err(Fault::invalid(
                "Give one frame in node_id for a responsive capture.",
            ));
        };
        if params.user_selection
            || params.numbered
            || params.layout_issues
            || params.at_ms.is_some()
            || params.reduced_motion
        {
            return Err(Fault::invalid(
                "Use responsive with one node_id and optional page_id and scale.",
            ));
        }
        node_page(snapshot, id, params.page_id.as_deref())?;
        return crate::responsive::capture(snapshot, id, scale, options);
    }
    let ids: &[String] = if params.user_selection {
        if !params.node_ids.is_empty() || params.node_id.is_some() {
            return Err(Fault::invalid(
                "give user_selection, node_id or node_ids, not several of them",
            ));
        }
        user_selection(snapshot)?
    } else {
        &params.node_ids
    };
    let several = !ids.is_empty();
    let listed = matches!(params.at_ms, Some(Moments::Several(_)));
    let moments = match params.at_ms {
        None => vec![None],
        Some(Moments::One(ms)) => vec![Some(ms)],
        Some(Moments::Several(all)) => all.into_iter().map(Some).collect(),
    };
    if moments.is_empty() {
        return Err(Fault::invalid("at_ms needs at least one moment"));
    }
    if params.reduced_motion && moments[0].is_none() {
        return Err(Fault::invalid("reduced_motion needs at_ms"));
    }
    if let Some(ms) = moments
        .iter()
        .flatten()
        .find(|ms| !(0. ..=LATEST_MOMENT).contains(*ms))
    {
        return Err(Fault::invalid(format!(
            "at_ms must be from 0 to {LATEST_MOMENT}, not {ms}"
        )));
    }
    let copies = if params.numbered { 2 } else { 1 };
    let count = ids
        .len()
        .max(1)
        .saturating_mul(moments.len())
        .saturating_mul(copies);
    if count > MAX_CAPTURES {
        return Err(Fault::invalid(format!(
            "one request can capture at most {MAX_CAPTURES} images, not {count}; layers and at_ms multiply"
        )));
    }
    let mut views = Vec::new();
    if several {
        for id in ids {
            views.push(View::new(snapshot, params.page_id.as_deref(), Some(id))?);
        }
    } else {
        let id = params.node_id.as_deref();
        views.push(View::new(snapshot, params.page_id.as_deref(), id)?);
    }
    // Several views are always layers of the same scene. A page is captured alone.
    let mut rest = views[0].snapshot.scene.clone();
    if params.reduced_motion {
        rest = Arc::new(rest.with_reduced_motion());
    }
    let scenes: Vec<_> = moments
        .iter()
        .map(|ms| ms.map_or_else(|| rest.clone(), |ms| Arc::new(rest.at(ms))))
        .collect();
    // One area for every moment, so that the pictures line up.
    let area = |view: &View| {
        let areas = scenes.iter().filter_map(|scene| painted(scene, view.id));
        areas.reduce(union).unwrap_or(view.area)
    };
    let stills: Vec<_> = views.iter().map(|view| (view, area(view))).collect();
    let mut pixels = 0u64;
    for (view, area) in &stills {
        let (width, height) = ink_scene::png_size(*area, scale).map_err(Fault::invalid)?;
        pixels += u64::from(width) * u64::from(height) * (scenes.len() * copies) as u64;
        if width > MAX_SIDE || height > MAX_SIDE || pixels > MAX_PIXELS {
            return Err(Fault::invalid(format!(
                "{} would be {width}x{height} pixels, {pixels} in all; choose a smaller scale, or fewer layers or moments",
                view.id.unwrap_or("the page")
            )));
        }
    }
    let mut captures = Vec::new();
    for (view, area) in &stills {
        for (ms, scene) in moments.iter().zip(&scenes) {
            let png = ink_scene::png_of(scene, view.id, *area, scale)
                .map_err(|error| Fault::new("rejected", error))?;
            let mut capture = json!({
                "page_id": view.page,
                "node_id": view.id,
                "bounds": area,
                "scale": scale,
                "png": STANDARD.encode(&png),
            });
            if params.numbered {
                let marked = request.annotate(
                    &mut capture,
                    &png,
                    scene,
                    view,
                    *area,
                    scale,
                    *ms,
                    params.reduced_motion,
                )?;
                capture["numbered_png"] = json!(STANDARD.encode(marked));
            }
            if let Some(ms) = ms {
                capture["at_ms"] = json!(ms);
                if params.reduced_motion {
                    capture["reduced_motion"] = json!(true);
                }
            }
            captures.push(capture);
        }
    }
    let mut result = if several || listed {
        json!({ "captures": captures })
    } else {
        captures.remove(0)
    };
    result["document_id"] = json!(snapshot.document.id);
    result["revision"] = json!(snapshot.document.revision);
    if params.layout_issues {
        result["layout_issues"] = layout_issues(&views);
    }
    Ok(result)
}

/// A frame's exact box, or everything another node or the page paints.
fn painted(scene: &Scene, id: Option<&str>) -> Option<Rect> {
    let Some(id) = id else {
        return scene.extent();
    };
    let item = scene.get(id)?;
    Some(match item.node.kind {
        Kind::Frame if !item.is_tilted() => item.bounds,
        _ => item.reach,
    })
}

fn user_selection(snapshot: &Snapshot) -> Result<&[String], Fault> {
    snapshot
        .presence
        .iter()
        .find(|person| person.human)
        .map(|person| person.selection.as_slice())
        .filter(|selection| !selection.is_empty())
        .ok_or_else(|| Fault {
            revision: Some(snapshot.document.revision),
            ..Fault::new(
                "not_found",
                "the user has nothing selected; give node_id or node_ids, or ask them to select a layer",
            )
        })
}

/// Problems in the captured layers and everything inside them.
fn layout_issues(views: &[View]) -> Value {
    // Several views are always layers of the same scene. A page is captured alone.
    let scene = &views[0].snapshot.scene;
    let captured: HashSet<&str> = views.iter().filter_map(|view| view.id).collect();
    let found = layout::check(scene, |item| {
        if captured.is_empty() {
            item.parent.is_none()
        } else {
            captured.contains(item.node.id.as_str())
        }
    });
    let issues: Vec<_> = found
        .iter()
        .take(MAX_ISSUES)
        .map(|issue| {
            let mut shown = describe_issue(scene, issue);
            if views.len() > 1 {
                shown["capture"] = json!(captured_in(scene, &captured, &issue.id));
            }
            shown
        })
        .collect();
    json!({
        "count": found.len(),
        "truncated": found.len() > issues.len(),
        "issues": issues,
    })
}

fn describe_issue(scene: &Scene, issue: &Issue) -> Value {
    let past = issue.past.or_else(|| {
        let frame = scene.get(issue.by.as_deref()?)?;
        Some(layout::distances(scene.get(&issue.id)?, frame))
    });
    let edges: Map<_, _> = ["top", "right", "bottom", "left"]
        .into_iter()
        .zip(past.unwrap_or_default())
        .map(|(edge, distance)| (edge, (distance * 100.).round() / 100.))
        .filter(|(_, distance)| *distance > 0.)
        .map(|(edge, distance)| (edge.to_owned(), json!(distance)))
        .collect();
    let mut shown = json!({
        "kind": issue.kind,
        "id": issue.id,
        "name": issue.name,
        "edges": edges,
    });
    if let Some(by) = &issue.by {
        shown["by"] = json!(by);
    }
    if let Some(visible) = issue.visible_bounds {
        shown["visible_bounds"] = json!(visible);
    }
    shown
}

/// The nearest captured layer that is or contains `id`.
fn captured_in<'a>(scene: &'a Scene, captured: &HashSet<&str>, id: &'a str) -> Option<&'a str> {
    let mut at = Some(id);
    while let Some(id) = at.filter(|id| !captured.contains(id)) {
        at = scene.get(id)?.parent.as_deref();
    }
    at
}

pub fn svg(snapshot: &Snapshot, params: Svg) -> Result<Value, Fault> {
    let view = View::new(
        snapshot,
        params.page_id.as_deref(),
        params.node_id.as_deref(),
    )?;
    let ids: Vec<_> = view.id.into_iter().collect();
    let made = ink_scene::portable_svg(
        &view.snapshot.document,
        &view.snapshot.scene,
        &ids,
        ink_scene::SvgOptions::default(),
    )
    .map_err(|error| Fault::new("rejected", error))?;
    let svg = made.markup;
    if svg.len() > MAX_SVG {
        return Err(Fault::new(
            "too_large",
            format!("the SVG is {} KiB; export a smaller node", svg.len() / 1024),
        ));
    }
    Ok(json!({
        "document_id": snapshot.document.id,
        "revision": snapshot.document.revision,
        "page_id": view.page,
        "node_id": params.node_id,
        "warnings": made.warnings,
        "svg": svg,
    }))
}

/// What one render shows.
struct View<'a> {
    snapshot: Cow<'a, Snapshot>,
    page: String,
    id: Option<&'a str>,
    /// A frame's exact box, or everything another node or the page paints.
    area: Rect,
}

impl<'a> View<'a> {
    fn new(snapshot: &'a Snapshot, page: Option<&str>, id: Option<&'a str>) -> Result<Self, Fault> {
        if let Some(id) = id {
            let page = node_page(snapshot, id, page)?;
            let area = painted(&snapshot.scene, Some(id)).ok_or_else(|| missing(snapshot, id))?;
            return Ok(Self {
                snapshot: Cow::Borrowed(snapshot),
                page,
                id: Some(id),
                area,
            });
        }
        let page = resolve_page(&snapshot.document, page)?;
        let view = snapshot
            .page(&page)
            .map_err(|error| Fault::new("rejected", error))?;
        let area = painted(&view.scene, None).ok_or_else(|| {
            Fault::new(
                "rejected",
                format!("page '{page}' has nothing visible to render"),
            )
        })?;
        Ok(Self {
            snapshot: Cow::Owned(view),
            page,
            id: None,
            area,
        })
    }
}

/// Changes after `since`, or a fresh tree when the retained history no longer reaches it.
pub fn changes(owner: &Owner, names: &Names, since: u64) -> Result<Value, Fault> {
    let snapshot = &owner.snapshot();
    let revision = snapshot.document.revision;
    let complete = since == revision
        || since < revision
            && snapshot
                .changes
                .first()
                .is_some_and(|first| first.revision <= since + 1);
    if !complete {
        let mut fresh = inspect(snapshot, Inspect::default())?;
        fresh["reset"] = json!(true);
        fresh["since"] = json!(since);
        return Ok(fresh);
    }
    let changes: Vec<_> = snapshot
        .changes
        .iter()
        .filter(|change| change.revision > since)
        .map(|change| describe(owner, names, change))
        .collect();
    Ok(json!({
        "document_id": snapshot.document.id,
        "revision": revision,
        "since": since,
        "reset": false,
        "changes": changes,
    }))
}

/// A change with the document bounds it left behind, including nodes that only moved because of
/// layout or a component edit. Bounds are null for deleted nodes.
pub fn describe(owner: &Owner, names: &Names, change: &Change) -> Value {
    let mut described = json!({
        "revision": change.revision,
        "page_id": change.page_id,
        "author": change.author,
        "author_name": names.of(&change.author),
        "request_id": change.request_id,
        "label": change.label,
        "affected": &change.affected[..change.affected.len().min(MAX_AFFECTED)],
    });
    let mut truncated = change.affected.len() > MAX_AFFECTED;
    if let Some(bounds) = owner.bounds_at(change.revision) {
        truncated |= bounds.len() > MAX_AFFECTED;
        let affected: HashSet<_> = change.affected.iter().collect();
        let (edited, moved): (Vec<_>, Vec<_>) = bounds
            .into_iter()
            .partition(|(id, _)| affected.contains(id));
        let bounds: BTreeMap<_, _> = edited.into_iter().chain(moved).take(MAX_AFFECTED).collect();
        described["bounds"] = json!(bounds);
    }
    if truncated {
        described["truncated"] = json!(true);
    }
    described
}

fn bounds(snapshot: &Snapshot, id: &str) -> Option<Rect> {
    snapshot.scene.get(id).map(|item| item.bounds)
}

fn missing(snapshot: &Snapshot, id: &str) -> Fault {
    let message = format!("node '{id}' does not exist at this revision");
    Fault {
        revision: Some(snapshot.document.revision),
        ..Fault::new("not_found", message)
    }
}

fn path_summary(node: &Node) -> Value {
    let anchors: usize = node.path.contours.iter().map(|c| c.anchors.len()).sum();
    json!({ "contours": node.path.contours.len(), "anchors": anchors, "omitted": true })
}

fn object(node: &Node) -> Map<String, Value> {
    match serde_json::to_value(node) {
        Ok(Value::Object(fields)) => fields,
        _ => unreachable!("a node always serializes to an object"),
    }
}

/// Rewrites widened f32 values so 0.1 is not sent as 0.10000000149011612.
pub fn tidy(value: &mut Value) {
    match value {
        Value::Number(number) if number.is_f64() => {
            let wide = number.as_f64().unwrap_or_default();
            let narrow = wide as f32;
            if f64::from(narrow) == wide {
                let short = narrow.to_string().parse().unwrap_or(wide);
                *value = json!(short);
            }
        }
        Value::Array(items) => items.iter_mut().for_each(tidy),
        Value::Object(fields) => fields.values_mut().for_each(tidy),
        _ => {}
    }
}
