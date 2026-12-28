//! Design system edits that touch several layers at once, offered as single operations.

use ink_model::design::{css, tokens};
use ink_model::{Batch, Change, Command, Usage};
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

/// The document's variables, themes and styles as a design token file.
pub fn tokens(snapshot: &Snapshot) -> Value {
    json!({
        "document_id": snapshot.document.id,
        "revision": snapshot.document.revision,
        "json": tokens::export(&snapshot.document),
    })
}

const ONE_OF: &str = "give one of variable, style, motion_style, component and recipe";

#[derive(Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Uses {
    variable: Option<String>,
    style: Option<String>,
    motion_style: Option<String>,
    component: Option<String>,
    recipe: Option<String>,
    limit: Option<usize>,
}

/// The layers that used a recipe last, with the state of each part.
fn recipe_uses(snapshot: &Snapshot, wanted: &str, limit: usize) -> Result<Value, Fault> {
    let document = &snapshot.document;
    let missing = |error: String| Fault::new("not_found", error);
    let (id, recipe) = document.design.recipe(wanted).map_err(missing)?;
    let layers = document.recipe_uses(id).map_err(missing)?;
    let expanded = document.expanded().map_err(missing)?;
    let shown: Vec<_> = layers
        .iter()
        .take(limit)
        .map(|layer| {
            let node = expanded.nodes.get(layer);
            let status = node.and_then(|node| document.recipe_status(node));
            let state = status.as_ref().map(|status| status.state());
            let parts = status.map(|status| status.parts);
            json!({ "node_id": layer, "state": state, "parts": parts })
        })
        .collect();
    Ok(json!({
        "recipe": recipe.name,
        "id": id,
        "nodes": layers.len(),
        "uses": shown,
        "truncated": layers.len() > limit,
        "document_id": document.id,
        "revision": document.revision,
    }))
}

/// Where a variable, a style, a component or a recipe is used, or how often each is.
pub fn uses(snapshot: &Snapshot, params: &Uses) -> Result<Value, Fault> {
    let document = &snapshot.document;
    let design = &document.design;
    let limit = params.limit.unwrap_or(200).clamp(1, 2000);
    let missing = |what: &str, name: &str| {
        Err(Fault::new(
            "not_found",
            format!("there is no {what} '{name}'"),
        ))
    };
    if let Some(recipe) = &params.recipe {
        if params.motion_style.is_some() || params.variable.is_some() || params.style.is_some() || params.component.is_some() {
            return Err(Fault::invalid(
                "give one of variable, style, component and recipe",
            ));
        }
        return recipe_uses(snapshot, recipe, limit);
    }
    if let Some(name) = &params.motion_style {
        if params.variable.is_some() || params.style.is_some() || params.component.is_some() {
            return Err(Fault::invalid(ONE_OF));
        }
        if !design.motion_styles.contains_key(name) {
            return missing("motion style", name);
        }
        let nodes = document.motion_style_uses(name);
        return Ok(json!({
            "motion_style": name,
            "nodes": nodes.len(),
            "node_ids": nodes.iter().take(limit).collect::<Vec<_>>(),
            "truncated": nodes.len() > limit,
            "document_id": document.id,
            "revision": document.revision,
        }));
    }
    let mut result = match (&params.variable, &params.style, &params.component) {
        (Some(name), None, None) => {
            if !design.variables.contains_key(name) {
                return missing("variable", name);
            }
            let reach = document.variable_reach(name);
            let places = |places: &[(String, String)]| -> Vec<Value> {
                let places = places.iter().take(limit);
                places
                    .map(|(id, property)| json!({ "node_id": id, "property": property }))
                    .collect()
            };
            json!({
                "variable": name,
                "nodes": reach.layers().len(),
                "direct": places(&reach.direct),
                "through_others": places(&reach.indirect),
                "variables": reach.variables,
                "styles": reach.styles,
                "truncated": reach.direct.len().max(reach.indirect.len()) > limit,
            })
        }
        (None, Some(name), None) => {
            if !design.styles.contains_key(name) {
                return missing("style", name);
            }
            let nodes = document.style_uses(name);
            json!({
                "style": name,
                "nodes": nodes.len(),
                "node_ids": nodes.iter().take(limit).collect::<Vec<_>>(),
                "truncated": nodes.len() > limit,
            })
        }
        (None, None, Some(id)) => {
            if !document.nodes.get(id).is_some_and(|node| node.component) {
                return missing("component", id);
            }
            let instances = document.instances_of(id);
            let shown = instances.iter().take(limit);
            let shown: Vec<_> = shown
                .map(|(id, name, inside)| json!({ "node_id": id, "name": name, "in": inside }))
                .collect();
            json!({
                "component": id,
                "nodes": instances.len(),
                "instances": shown,
                "truncated": instances.len() > limit,
            })
        }
        (None, None, None) => {
            let usage = Usage::of(document);
            let variables = design.variables.keys();
            let variables: Map<_, _> = variables
                .map(|name| (name.clone(), json!(usage.reach(name).layers().len())))
                .collect();
            let styles = design.styles.keys();
            let styles: Map<_, _> = styles
                .map(|name| (name.clone(), json!(usage.style_layers(name).len())))
                .collect();
            let recipes = design.recipes.iter();
            let recipes: Map<_, _> = recipes
                .map(|(id, recipe)| {
                    let nodes = document.recipe_uses(id).map_or(0, |layers| layers.len());
                    (recipe.name.clone(), json!(nodes))
                })
                .collect();
            json!({
                "nodes_by_variable": variables,
                "nodes_by_style": styles,
                "nodes_by_recipe": recipes,
            })
        }
        _ => {
            return Err(Fault::invalid(
                "give one of variable, style, component and recipe",
            ));
        }
    };
    result["document_id"] = json!(document.id);
    result["revision"] = json!(document.revision);
    Ok(result)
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
                "properties": document.nodes.get(&hit.id).map(|node| &node.design.properties),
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
