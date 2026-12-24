//! Sticky notes the user sent to a harness.

use std::collections::HashMap;

use ink_model::{NoteStatus, Rect};
use ink_owner::Snapshot;
use serde::Deserialize;
use serde_json::{Value, json};

use crate::read::{pages, resolve_page};
use crate::wire::Fault;

const NEAR: f32 = 48.;
const MAX_NEARBY: usize = 12;

#[derive(Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct List {
    page_id: Option<String>,
    status: Option<NoteStatus>,
    /// Includes notes addressed to other agents.
    everyone: bool,
}

pub fn list(snapshot: &Snapshot, session: &str, params: List) -> Result<Value, Fault> {
    let document = &snapshot.document;
    if let Some(page) = &params.page_id {
        resolve_page(document, Some(page))?;
    }
    let status = params.status.unwrap_or(NoteStatus::Sent);
    let pages = pages(document);
    let mut notes = Vec::new();
    for node in document.nodes.values() {
        let Some(note) = &node.shape.note else {
            continue;
        };
        if note.status != status || !(params.everyone || note.to.is_empty() || note.to == session) {
            continue;
        }
        let page = pages.get(node.id.as_str()).copied();
        if params.page_id.is_some() && params.page_id.as_deref() != page {
            continue;
        }
        let text: Vec<_> = node
            .children
            .iter()
            .filter_map(|id| document.nodes.get(id))
            .map(|child| child.text.as_str())
            .filter(|text| !text.is_empty())
            .collect();
        let bounds = snapshot.scene.get(&node.id).map(|item| item.bounds);
        notes.push(json!({
            "id": node.id,
            "page_id": page,
            "status": note.status,
            "to": note.to,
            "text": text.join("\n"),
            "bounds": bounds,
            "nearby": bounds.map(|bounds| nearby(snapshot, &pages, &node.id, bounds)),
        }));
    }
    Ok(json!({
        "document_id": document.id,
        "revision": document.revision,
        "notes": notes,
    }))
}

/// How many notes wait for this session.
pub fn waiting(snapshot: &Snapshot, session: &str) -> usize {
    snapshot
        .document
        .nodes
        .values()
        .filter_map(|node| node.shape.note.as_ref())
        .filter(|note| {
            note.status == NoteStatus::Sent && (note.to.is_empty() || note.to == session)
        })
        .count()
}

/// Layers beside or under a note, closest first. A parent counts only by its own box.
fn nearby(
    snapshot: &Snapshot,
    pages: &HashMap<&str, &str>,
    note: &str,
    bounds: Rect,
) -> Vec<Value> {
    let mut found: Vec<_> = snapshot
        .scene
        .items
        .iter()
        .filter(|item| item.visible && !item.node.id.contains('/'))
        .filter(|item| item.node.id != note && item.parent.as_deref() != Some(note))
        .filter(|item| item.node.shape.note.is_none())
        .map(|item| (gap(bounds, item.bounds), item))
        .filter(|(gap, _)| *gap <= NEAR)
        .filter(|(_, item)| pages.get(item.node.id.as_str()) == pages.get(note))
        .collect();
    // Among layers at the same distance, the smaller one says more about what the note means.
    let size = |bounds: Rect| bounds.width * bounds.height;
    found.sort_by(|(a, x), (b, y)| {
        a.total_cmp(b)
            .then(size(x.bounds).total_cmp(&size(y.bounds)))
    });
    found
        .into_iter()
        .take(MAX_NEARBY)
        .map(|(gap, item)| {
            json!({ "id": item.node.id, "name": item.node.name, "distance": gap.max(0.) })
        })
        .collect()
}

fn gap(a: Rect, b: Rect) -> f32 {
    let x = (b.x - a.x - a.width).max(a.x - b.x - b.width).max(0.);
    let y = (b.y - a.y - a.height).max(a.y - b.y - b.height).max(0.);
    x.hypot(y)
}
