//! Path operations and icons for agents.

use ink_model::{Batch, Change, Command, Kind, Patch};
use ink_owner::Owner;
use ink_paths::{Operation, operate};
use serde::Deserialize;
use serde_json::{Value, json};

use crate::read::{node_page, resolve_page};
use crate::wire::Fault;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EditPath {
    base_revision: u64,
    request_id: String,
    #[serde(default)]
    label: String,
    page_id: Option<String>,
    node_id: String,
    operations: Vec<Operation>,
}

pub fn edit_path(owner: &Owner, session: &str, params: EditPath) -> Result<Change, Fault> {
    if params.operations.is_empty() {
        return Err(Fault::invalid("operations must not be empty"));
    }
    let snapshot = owner.snapshot();
    let id = &params.node_id;
    let page = node_page(&snapshot, id, params.page_id.as_deref())?;
    let node = snapshot
        .document
        .nodes
        .get(id)
        .or_else(|| Some(&snapshot.scene.get(id)?.node))
        .filter(|node| !node.path.contours.is_empty())
        .ok_or_else(|| Fault::new("rejected", format!("'{id}' is not a path")))?;
    // This reads the newest path but commits on the caller's revision, so if the path changed in
    // between, the engine reports the conflict.
    let mut path = node.path.clone();
    for (index, operation) in params.operations.iter().enumerate() {
        path = operate(&path, operation)
            .map_err(|error| Fault::new("rejected", format!("Operation {}: {error}", index + 1)))?
            .path;
    }
    // Text without a curve is still text.
    let command = if path.contours.is_empty() && node.kind != Kind::Text {
        Command::Delete { id: id.clone() }
    } else {
        let mut patch = Patch::new();
        patch.insert("path".into(), json!(path));
        Command::Update {
            id: id.clone(),
            patch,
        }
    };
    commit(
        owner,
        session,
        &page,
        (params.base_revision, params.request_id),
        label(params.label, "Edit path"),
        command,
    )
}

#[derive(Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct SearchIcons {
    query: String,
    library: Option<String>,
    limit: Option<usize>,
}

pub fn search_icons(params: SearchIcons) -> Result<Value, Fault> {
    let library = params.library.as_deref();
    let catalog = ink_owner::icons::catalog();
    let known = |id: &str| catalog.libraries().any(|library| library.id == id);
    if library.is_some_and(|id| !known(id)) {
        return Err(Fault::new("not_found", "there is no such icon library"));
    }
    let limit = params.limit.unwrap_or(30).clamp(1, 200);
    let found: Vec<_> = catalog
        .search(&params.query, library, limit)
        .into_iter()
        .map(|icon| json!({ "library": icon.library.id, "name": icon.name, "tags": icon.tags }))
        .collect();
    let libraries: Vec<_> = catalog
        .libraries()
        .map(|library| {
            json!({
                "id": library.id,
                "name": library.name,
                "license": library.license,
                "url": library.url,
                "drawn_with": if library.stroke.is_some() { "stroke" } else { "fill" },
            })
        })
        .collect();
    Ok(json!({ "icons": found, "libraries": libraries }))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct InsertIcon {
    base_revision: u64,
    request_id: String,
    #[serde(default)]
    label: String,
    page_id: Option<String>,
    library: String,
    name: String,
    id: String,
    parent: Option<String>,
    index: Option<usize>,
    #[serde(default)]
    x: f32,
    #[serde(default)]
    y: f32,
    #[serde(default = "icon_size")]
    size: f32,
    #[serde(default = "icon_color")]
    color: String,
}

fn icon_size() -> f32 {
    24.
}

fn icon_color() -> String {
    "#18181B".into()
}

pub fn insert_icon(owner: &Owner, session: &str, params: InsertIcon) -> Result<Change, Fault> {
    let snapshot = owner.snapshot();
    let page = match &params.parent {
        Some(parent) => node_page(&snapshot, parent, params.page_id.as_deref())?,
        None => resolve_page(&snapshot.document, params.page_id.as_deref())?,
    };
    let catalog = ink_owner::icons::catalog();
    let icon = catalog.find(&params.library, &params.name).ok_or_else(|| {
        Fault::new(
            "not_found",
            format!(
                "there is no icon '{}' in '{}'; call search_icons",
                params.name, params.library
            ),
        )
    })?;
    if !(1.0..=4096.).contains(&params.size) {
        return Err(Fault::invalid("size must be between 1 and 4096"));
    }
    let color = ink_model::parse_color(&params.color)
        .ok_or_else(|| Fault::invalid(format!("'{}' is not a color", params.color)))?;
    let mut node = icon
        .node(params.id, params.size, &color)
        .map_err(|error| Fault::new("rejected", error))?;
    (node.x, node.y) = (params.x, params.y);
    node.page_id = page.clone();
    commit(
        owner,
        session,
        &page,
        (params.base_revision, params.request_id),
        label(params.label, "Insert icon"),
        Command::Create {
            node,
            parent: params.parent,
            index: params.index,
        },
    )
}

fn label(given: String, fallback: &str) -> String {
    if given.is_empty() {
        fallback.into()
    } else {
        given
    }
}

fn commit(
    owner: &Owner,
    session: &str,
    page: &str,
    (base_revision, request_id): (u64, String),
    label: String,
    command: Command,
) -> Result<Change, Fault> {
    Ok(owner.apply_on(
        page,
        Batch {
            author: session.into(),
            request_id,
            base_revision,
            label,
            commands: vec![command],
        },
    )?)
}
