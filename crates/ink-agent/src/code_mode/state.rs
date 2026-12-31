//! The short summary that `get_state` returns.

use std::sync::Arc;

use serde::Deserialize;
use serde_json::{Value, json};

use crate::mcp::Bridge;
use crate::wire::Fault;

const MOST_COMPONENTS: usize = 60;
const MOST_LAYERS: usize = 80;
const MOST_CHANGES: usize = 5;

#[derive(Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Params {
    document_id: Option<String>,
    page_id: Option<String>,
    focus: Option<String>,
}

pub async fn read(bridge: &Arc<Bridge>, params: Params) -> Result<Value, Fault> {
    let Some(id) = params.document_id else {
        if params.page_id.is_some() || params.focus.is_some() {
            return Err(Fault::invalid("page_id and focus need a document_id"));
        }
        let mut state = bridge.call("list_documents", json!({})).await?;
        state["also_available"] = bridge.extras(&state["documents"]);
        return Ok(state);
    };
    let request = json!({"document_id": id, "include_outline": true, "page_id":params.page_id, "focus":params.focus});
    let mut info = match bridge.call("get_document", request).await {
        Ok(info) => info,
        Err(e)
            if params.focus.is_none()
                && e.code == "invalid_params"
                && e.message.contains("unknown field") =>
        {
            legacy(bridge, &id, params.page_id.as_deref()).await?
        }
        Err(e) => return Err(e),
    };
    if params.focus.is_some() {
        info.as_object_mut().unwrap().remove("your_session");
        return Ok(info);
    }
    let pages = info["pages"].as_array().cloned().unwrap_or_default();
    let mut state = json!({
        "document_id": id,
        "name": info["name"],
        "file": info["file"],
        "revision": info["revision"],
        "you_can": info["you_can"],
        "verification": info["verification"],
        "edit_access": info["edit_access"],
        "notes_waiting": info["notes_waiting"],
        "requests_waiting": info["requests_waiting"],
        "request_id_prefix": info["request_id_prefix"],
        "open_comments": info["open_comments"],
        "directions": info["directions"],
        "design_guidance": info["design_guidance"],
        "node_count": info["node_count"],
        "pages": pages
            .iter()
            .map(|page| json!({
                "id": page["id"],
                "name": page["name"],
                "top_level_layers": page["roots"].as_array().map_or(0, Vec::len),
            }))
            .collect::<Vec<_>>(),
        "participants": people(&info),
        "reservations": info["reservations"],
        "components": components(&info),
        "variables": keys(&info["design"]["variables"]),
        "styles": keys(&info["design"]["styles"]),
        "recipes": recipes(&info),
        "motion_styles": keys(&info["design"]["motion_styles"]),
        "themes": info["design"]["themes"],
        "light": info["design"]["light"],
        "libraries": libraries(&info),
        "library_files": info["library_files"],
        "design_issues": info["design_issues"],
        "slides": info["slides"].as_array().map_or(0, Vec::len),
        "copy_folders": info["copy_folders"],
        "recent_changes": info["recent_changes"]
            .as_array()
            .into_iter()
            .flatten()
            .take(MOST_CHANGES)
            .map(|change| json!({ "revision": change["revision"], "label": change["label"], "yours": change["author"] == info["your_session"] }))
            .collect::<Vec<_>>(),
    });
    let page = params.page_id.or_else(|| match pages.as_slice() {
        [only] => only["id"].as_str().map(str::to_owned),
        _ => None,
    });
    if let Some(page) = page {
        let tree = info["outline_tree"].take();
        state["outline"] = outline(&page, &tree);
    }
    drop_empty(&mut state);
    Ok(state)
}

// Older document owners need two reads. Never label an outline with another revision.
async fn legacy(bridge: &Arc<Bridge>, id: &str, page: Option<&str>) -> Result<Value, Fault> {
    for _ in 0..2 {
        let mut info = bridge
            .call("get_document", json!({"document_id":id}))
            .await?;
        let Some(page) = page.or_else(|| match info["pages"].as_array()?.as_slice() {
            [only] => only["id"].as_str(),
            _ => None,
        }) else {
            return Ok(info);
        };
        let tree = bridge
            .call(
                "inspect",
                json!({"document_id": id,"page_id":page,"depth":1,"limit":400}),
            )
            .await?;
        if tree["revision"] == info["revision"] {
            info["outline_tree"] = tree;
            return Ok(info);
        }
    }
    Err(Fault::new(
        "conflict",
        "The page changed while Ink read it. Read the page again.",
    ))
}

fn people(info: &Value) -> Vec<Value> {
    let everyone = info["presence"].as_array().into_iter().flatten();
    everyone
        .map(|person| {
            let mut shown = json!({
                "name": person["name"],
                "page_id": person["page_id"],
                "selection": person["selection"],
                "request": person["request"],
            });
            if person["human"] == true {
                shown["human"] = json!(true);
            }
            if person["session"] == info["your_session"] {
                shown["you"] = json!(true);
            }
            drop_empty(&mut shown);
            shown
        })
        .collect()
}

fn components(info: &Value) -> Value {
    let all = info["components"].as_array().map_or(&[][..], Vec::as_slice);
    let shown: Vec<_> = all
        .iter()
        .take(MOST_COMPONENTS)
        .map(|component| {
            json!({
                "id": component["id"],
                "name": component["name"],
                "instances": component["instances"].as_array().map_or(0, Vec::len),
            })
        })
        .collect();
    if all.len() > shown.len() {
        return json!({ "count": all.len(), "first": shown, "more": "Call(\"find_components\", { query })" });
    }
    json!(shown)
}

fn libraries(info: &Value) -> Vec<Value> {
    let links = info["design"]["libraries"]
        .as_object()
        .into_iter()
        .flatten();
    links
        .map(|(id, link)| json!({ "id": id, "name": link["name"], "source": link["source"] }))
        .collect()
}

fn recipes(info: &Value) -> Vec<Value> {
    let recipes = info["design"]["recipes"].as_object().into_iter().flatten();
    recipes
        .map(|(_, recipe)| json!({ "name": recipe["name"], "parts": recipe["parts"] }))
        .collect()
}

fn keys(map: &Value) -> Vec<&String> {
    map.as_object()
        .map(|map| map.keys().collect())
        .unwrap_or_default()
}

/// The page's top-level layers and their direct children, without properties.
fn outline(page: &str, tree: &Value) -> Value {
    let mut layers = Vec::new();
    let mut left_out = 0;
    let mut stack: Vec<(&Value, usize)> = tree["nodes"]
        .as_array()
        .into_iter()
        .flatten()
        .rev()
        .map(|node| (node, 0))
        .collect();
    while let Some((node, depth)) = stack.pop() {
        let children = node["children"].as_array().map_or(&[][..], Vec::as_slice);
        stack.extend(children.iter().rev().map(|child| (child, depth + 1)));
        if layers.len() == MOST_LAYERS {
            left_out += 1;
            continue;
        }
        let mut layer = json!({
            "id": node["id"],
            "name": node["name"],
            "kind": node["kind"],
            "bounds": node["bounds"],
        });
        if depth > 0 {
            layer["depth"] = json!(depth);
        }
        let deeper = node["omitted_children"].as_array().map_or(0, Vec::len);
        if deeper > 0 {
            layer["children"] = json!(deeper);
        }
        layers.push(layer);
    }
    json!({
        "page_id": page,
        "layers": layers,
        "left_out": left_out,
        "clipped": tree["clipped"]["partial"],
        "hidden_by_clipping": tree["clipped"]["full"],
    })
}

/// Leaves out what has nothing to say, so a small document gets a small answer.
fn drop_empty(value: &mut Value) {
    if let Some(fields) = value.as_object_mut() {
        fields.retain(|_, value| match value {
            Value::Null => false,
            Value::Array(items) => !items.is_empty(),
            Value::Object(fields) => !fields.is_empty(),
            _ => true,
        });
    }
}
