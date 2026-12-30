//! A bounded projection of authored layers. The document remains the source of every patch.

use std::collections::BTreeMap;

use ink_model::{Command, Direction, Kind, Node, Patch};
use ink_owner::Snapshot;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::wire::Fault;

const MAX_BYTES: usize = 24 * 1024;
const MAX_LINES: usize = 200;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Read {
    page_id: Option<String>,
    node_id: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Preview {
    page_id: Option<String>,
    node_id: String,
    base_revision: u64,
    before: String,
    after: String,
    scale: Option<f32>,
}

#[derive(Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
struct Spacing {
    direction: Direction,
    gap: f32,
    padding: [f32; 4],
}

#[derive(Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
struct Line {
    id: String,
    name: String,
    kind: Kind,
    #[serde(rename = "box")]
    rect: [f32; 4],
    #[serde(skip_serializing_if = "Option::is_none")]
    text: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    layout: Option<Spacing>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    bindings: BTreeMap<String, String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    assets: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    master: Option<String>,
}

fn resolved<'a>(snapshot: &'a Snapshot, node: &'a Node) -> &'a Node {
    snapshot.scene.get(&node.id).map_or(node, |item| &item.node)
}

fn line(snapshot: &Snapshot, node: &Node) -> Line {
    let shown = resolved(snapshot, node);
    let layout = &shown.layout;
    Line {
        id: node.id.clone(),
        name: node.name.clone(),
        kind: node.kind,
        rect: [node.x, node.y, node.width, node.height],
        text: (node.kind == Kind::Text).then(|| shown.text.clone()),
        layout: (node.kind != Kind::Instance && layout.direction != Direction::Free).then_some(
            Spacing {
                direction: layout.direction,
                gap: layout.gap,
                padding: layout.padding,
            },
        ),
        bindings: node.design.bindings.clone(),
        assets: node.images().map(str::to_owned).collect(),
        master: node.master.clone(),
    }
}

fn frame_page(snapshot: &Snapshot, id: &str, page: Option<&str>) -> Result<String, Fault> {
    let page = super::node_page(snapshot, id, page)?;
    if snapshot
        .document
        .nodes
        .get(id)
        .is_none_or(|node| node.kind != Kind::Frame)
    {
        return Err(Fault::invalid("Choose one frame outside an instance."));
    }
    Ok(page)
}

fn parent<'a>(snapshot: &'a Snapshot, id: &str) -> Option<&'a str> {
    snapshot.scene.get(id)?.parent.as_deref()
}

fn context(snapshot: &Snapshot, id: &str, page: &str) -> Value {
    let document = &snapshot.document;
    let parent = parent(snapshot, id).and_then(|id| document.nodes.get(id));
    let siblings = parent.map_or(&document.roots, |node| &node.children);
    let summary =
        |node: &Node| json!({ "id": node.id, "name": node.name, "children": node.children.len() });
    let nodes = siblings.iter().filter_map(|key| document.nodes.get(key));
    let mut same_page = nodes.filter(|node| parent.is_some() || node.page_id == page);
    let previous = same_page.by_ref().take_while(|node| node.id != id).last();
    json!({
        "parent": parent.map(summary),
        "previous": previous.map(summary),
        "next": same_page.next().map(summary),
    })
}

pub(crate) fn read(snapshot: &Snapshot, params: Read) -> Result<Value, Fault> {
    let id = match params.node_id.as_deref() {
        Some(id) => id,
        None => {
            let [id] = super::user_selection(snapshot)? else {
                return Err(Fault::invalid("Select a single frame or pass node_id."));
            };
            id.as_str()
        }
    };
    let page = frame_page(snapshot, id, params.page_id.as_deref())?;
    let mut source = String::new();
    let mut truncated = false;
    let mut work = vec![(id, 0usize)];
    let mut count = 0;
    while let Some((key, depth)) = work.pop() {
        let node = &snapshot.document.nodes[key];
        let row = serde_json::to_string(&line(snapshot, node)).map_err(Fault::invalid)?;
        if count == MAX_LINES || source.len() + depth * 2 + row.len() + 1 > MAX_BYTES {
            truncated = true;
            break;
        }
        source.push_str(&"  ".repeat(depth));
        source.push_str(&row);
        source.push('\n');
        count += 1;
        if node.kind != Kind::Instance {
            work.extend(
                node.children
                    .iter()
                    .take(MAX_LINES + 1 - count)
                    .rev()
                    .map(|child| (child.as_str(), depth + 1)),
            );
        }
    }
    Ok(json!({
        "node_id": id, "page_id": page, "revision": snapshot.document.revision,
        "base_revision": snapshot.document.revision,
        "source": source, "truncated": truncated, "context": context(snapshot, id, &page),
    }))
}

fn parse(source: &str) -> Result<BTreeMap<String, Line>, Fault> {
    if source.len() > MAX_BYTES {
        return Err(Fault::invalid("Send only the lines you want to change."));
    }
    let mut lines = BTreeMap::new();
    for (index, row) in source.lines().enumerate() {
        if row.trim().is_empty() {
            continue;
        }
        let layer: Line = serde_json::from_str(row)
            .map_err(|error| Fault::invalid(format!("Line {}: {error}", index + 1)))?;
        if lines.len() == MAX_LINES || lines.insert(layer.id.clone(), layer).is_some() {
            return Err(Fault::invalid("Send at most 200 lines, one per layer id."));
        }
    }
    Ok(lines)
}

fn changes(
    snapshot: &Snapshot,
    node: &Node,
    mut old: Line,
    new: Line,
) -> Result<Vec<Command>, Fault> {
    let unsupported = || {
        Fault::invalid(
            "Only text, gap, padding and their bindings or a fill binding can change. Instances stay collapsed.",
        )
    };
    if node.kind == Kind::Instance {
        return Err(unsupported());
    }
    let mut patch = Patch::new();
    let mut commands = Vec::new();
    for (path, name) in &new.bindings {
        if old.bindings.get(path) == Some(name) {
            continue;
        }
        let direct_edit = match path.as_str() {
            "fill" => false,
            "text" if node.kind == Kind::Text => old.text != new.text,
            "layout.gap" | "layout.padding" => {
                let (Some(a), Some(b)) = (&old.layout, &new.layout) else {
                    return Err(unsupported());
                };
                if path == "layout.gap" {
                    a.gap != b.gap
                } else {
                    a.padding != b.padding
                }
            }
            _ => return Err(unsupported()),
        };
        if direct_edit {
            return Err(Fault::invalid(format!(
                "Choose either a value or a variable for {path}."
            )));
        }
        let edits = snapshot
            .document
            .bind(&node.id, path, Some(name))
            .map_err(Fault::invalid)?;
        if edits
            .iter()
            .any(|edit| !matches!(edit, Command::Update { id, .. } if id == &node.id))
        {
            return Err(Fault::invalid(
                "This binding affects other layers. Use edit_design.",
            ));
        }
        commands.extend(edits);
    }
    old.bindings = new.bindings.clone();
    if let (Some(before), Some(after)) = (&mut old.text, &new.text)
        && before != after
    {
        patch.insert("text".into(), json!(after));
        before.clone_from(after);
    }
    if let (Some(before), Some(after)) = (&mut old.layout, &new.layout)
        && (before.gap != after.gap || before.padding != after.padding)
    {
        // Update replaces the entire layout, including grid tracks not printed in the source.
        let mut layout = resolved(snapshot, node).layout.clone();
        layout.gap = after.gap;
        layout.padding = after.padding;
        patch.insert("layout".into(), json!(layout));
        before.gap = after.gap;
        before.padding = after.padding;
    }
    if old != new {
        return Err(unsupported());
    }
    if !patch.is_empty() {
        commands.insert(
            0,
            Command::Update {
                id: node.id.clone(),
                patch,
            },
        );
    }
    Ok(commands)
}

pub(crate) fn preview(snapshot: &Snapshot, session: &str, params: Preview) -> Result<Value, Fault> {
    let frame = &params.node_id;
    let page = frame_page(snapshot, frame, params.page_id.as_deref())?;
    let revision = snapshot.document.revision;
    if params.base_revision > revision {
        return Err(Fault::invalid(
            "This revision is newer than the document. Call read_frame again.",
        ));
    }
    let mut original = parse(&params.before)?;
    let mut commands = Vec::new();
    for (id, new) in parse(&params.after)? {
        let old = original
            .remove(&id)
            .ok_or_else(|| Fault::invalid(format!("Missing original line for '{id}'.")))?;
        if old == new {
            continue;
        }
        let inside = std::iter::successors(Some(id.as_str()), |key| parent(snapshot, key))
            .any(|key| key == frame);
        let node = snapshot
            .document
            .nodes
            .get(&id)
            .filter(|_| inside)
            .ok_or_else(|| {
                Fault::invalid(format!(
                    "'{id}' is outside this frame. Read the frame again."
                ))
            })?;
        if old != line(snapshot, node) {
            return Err(Fault {
                revision: Some(revision),
                ..Fault::new(
                    "conflict",
                    format!("'{id}' changed. Call read_frame again."),
                )
            });
        }
        commands.extend(changes(snapshot, node, old, new)?);
    }
    crate::guard::check(&snapshot.document, session, &commands)?;
    let png = crate::scripts::render(
        &snapshot.document,
        &page,
        &commands,
        Some(frame.clone()),
        params.scale.unwrap_or(1.),
    )?;
    Ok(json!({
        "node_id": frame, "page_id": page, "base_revision": params.base_revision,
        "revision": revision, "commands": commands, "committed": false, "png": png,
    }))
}
