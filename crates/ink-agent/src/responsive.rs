//! Read-only theme and width comparisons on the caller's snapshot.

use base64::{Engine as _, engine::general_purpose::STANDARD};
use ink_model::{Kind, Theme};
use ink_owner::Snapshot;
use ink_review::responsive;
use serde::Deserialize;
use serde_json::{Value, json};

use crate::wire::Fault;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Responsive {
    widths: Vec<f32>,
    themes: Vec<Theme>,
}

pub(crate) fn capture(
    snapshot: &Snapshot,
    id: &str,
    scale: f32,
    options: Responsive,
) -> Result<Value, Fault> {
    let source = &snapshot.document;
    let page = source
        .page_of(id)
        .ok_or_else(|| Fault::invalid("Unknown frame"))?;
    if !snapshot
        .scene
        .get(id)
        .is_some_and(|item| item.node.kind == Kind::Frame)
    {
        return Err(Fault::invalid("Responsive capture needs a frame"));
    }
    let cells = responsive::compare(
        source,
        id,
        &options.widths,
        &options.themes,
        |_| scale,
        |_, scene, area, scale| ink_scene::png_of(scene, Some(id), area, scale),
    )
    .map_err(Fault::invalid)?;
    let mut captures = Vec::new();
    let mut skipped = Vec::new();
    for (index, cell) in cells.into_iter().enumerate() {
        let mut details = json!({
            "index": index,
            "revision": source.revision,
            "page_id": page,
            "node_id": id,
            "label": responsive::label(cell.width, &cell.theme),
            "width": cell.width,
            "theme": cell.theme,
        });
        match cell.result {
            Ok(view) => {
                details["bounds"] = json!(view.bounds);
                details["scale"] = json!(view.scale);
                details["frame_theme"] = json!(view.frame_theme);
                details["overrides"] = json!(view.overrides);
                details["findings"] = json!(view.report.findings);
                details["coverage"] = json!(view.report.coverage);
                details["png"] = Value::String(STANDARD.encode(view.image));
                captures.push(details);
            }
            Err(reason) => {
                details["reason"] = Value::String(reason);
                skipped.push(details);
            }
        }
    }
    Ok(json!({
        "document_id": source.id,
        "revision": source.revision,
        "captures": captures,
        "skipped": skipped,
    }))
}
