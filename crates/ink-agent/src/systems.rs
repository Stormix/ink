//! Design system edits that touch several layers at once, offered as single operations.

use ink_model::design::css;
use ink_model::{Batch, Change, Command};
use ink_owner::{Owner, Snapshot};
use ink_script::design::{Operation, Plan};
use serde::Deserialize;
use serde_json::{Map, Value, json};

use crate::guard;
use crate::read::{node_page, resolve_page};
use crate::wire::Fault;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Edit {
    base_revision: u64,
    request_id: String,
    #[serde(default)]
    label: String,
    page_id: Option<String>,
    operation: Operation,
}

/// Returns the commit and anything the operation could not carry over.
pub fn edit(
    owner: &Owner,
    session: &str,
    params: Edit,
) -> Result<(Change, Map<String, Value>), Fault> {
    let snapshot = owner.snapshot();
    let document = &snapshot.document;
    let page = match params.operation.layer() {
        Some(id) => node_page(&snapshot, id, params.page_id.as_deref())?,
        // The rest changes the whole document, so the page only says where it is reported.
        None => match params.page_id.as_deref() {
            Some(page) => resolve_page(document, Some(page))?,
            None => document
                .pages
                .first()
                .map(|page| page.id.clone())
                .unwrap_or_default(),
        },
    };
    let label = if params.label.is_empty() {
        params.operation.label().into()
    } else {
        params.label
    };
    let whole = params.operation.reaches_every_page();
    let Plan {
        mut commands,
        page: own_page,
        report,
    } = params
        .operation
        .plan(document, &snapshot.scene)
        .map_err(|error| Fault::new("rejected", error))?;
    let page = own_page.unwrap_or(page);
    if commands.is_empty() {
        return Err(Fault::new("rejected", "this would change nothing"));
    }
    guard::check(document, session, &commands)?;
    let scoped = |command: &Command| matches!(command, Command::DocumentScope);
    if whole && !commands.iter().any(scoped) {
        commands.insert(0, Command::DocumentScope);
    }
    // Built from the newest document but committed on the caller's revision, so anything that
    // changed in between is reported as a conflict.
    let change = owner.apply_on(
        &page,
        Batch {
            author: session.into(),
            request_id: params.request_id,
            base_revision: params.base_revision,
            label,
            commands,
        },
    )?;
    Ok((change, report))
}

/// The document's variables and themes as a stylesheet.
pub fn css(snapshot: &Snapshot) -> Value {
    json!({
        "document_id": snapshot.document.id,
        "revision": snapshot.document.revision,
        "css": css::export(&snapshot.document),
    })
}

#[derive(Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Components {
    query: String,
    limit: Option<usize>,
}

/// Components by name, family or library, with the slots each one has.
pub fn components(snapshot: &Snapshot, params: Components) -> Result<Value, Fault> {
    let document = &snapshot.document;
    let limit = params.limit.unwrap_or(50).clamp(1, 500);
    let hits = document.search_components(&params.query);
    let found: Vec<_> = hits
        .iter()
        .take(limit)
        .map(|hit| {
            let mut slots = Vec::new();
            let mut stack = vec![hit.id.as_str()];
            while let Some(node) = stack.pop().and_then(|id| document.nodes.get(id)) {
                if let Some(slot) = &node.design.slot {
                    slots.push(json!({ "target": node.id, "name": slot.name, "suggestions": slot.suggestions }));
                }
                stack.extend(node.children.iter().rev().map(String::as_str));
            }
            let family = document.family_of(&hit.id).map(|(id, family)| {
                json!({
                    "id": id,
                    "name": family.name,
                    "properties": family.properties,
                    "values": family.variants.get(&hit.id),
                })
            });
            json!({
                "id": hit.id,
                "name": hit.name,
                "page_id": document.page_of(&hit.id),
                "library": hit.library,
                "family": family,
                "slots": slots,
            })
        })
        .collect();
    Ok(json!({
        "document_id": document.id,
        "revision": document.revision,
        "truncated": hits.len() > limit,
        "components": found,
    }))
}
