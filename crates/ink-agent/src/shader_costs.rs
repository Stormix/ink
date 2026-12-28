//! What each shader on a layer costs, for `list_shader_costs` and `check_shader`.

use ink_model::{EffectKind, Node, Rect, Shader, ShaderDetail, Source};
use ink_owner::Snapshot;
use ink_scene::ShaderCost;
use serde::Deserialize;
use serde_json::{Value, json};

use crate::read;
use crate::wire::Fault;

/// Document units along each side of the part that `measure` draws.
const DRAWN: f32 = 1024.;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct List {
    node_id: String,
    page_id: Option<String>,
    /// Draw the layer now, so that every shader that shows has a time.
    #[serde(default)]
    measure: bool,
}

pub fn list(snapshot: &Snapshot, params: &List) -> Result<Value, Fault> {
    let List {
        node_id,
        page_id,
        measure,
    } = params;
    read::node_page(snapshot, node_id, page_id.as_deref())?;
    let scene = &snapshot.scene;
    let item = scene
        .get(node_id)
        .ok_or_else(|| Fault::new("not_found", format!("node '{node_id}' has no artwork")))?;
    let shaders = shaders(&item.node);
    if *measure && !shaders.is_empty() && item.visible {
        let area = Rect {
            width: item.reach.width.min(DRAWN),
            height: item.reach.height.min(DRAWN),
            ..item.reach
        };
        ink_scene::png_of(scene, Some(node_id), area, 1.)
            .map_err(|error| Fault::new("rejected", error))?;
    }
    let shaders: Vec<_> = shaders
        .into_iter()
        .map(|(path, visible, shader)| {
            let mut entry = json!({
                "path": path,
                "name": shader.preset().map(|preset| preset.name),
                "visible": visible,
                "detail": shader.detail,
            });
            match scene.shader_cost(node_id, shader) {
                Some(cost) => {
                    entry["cost"] = describe(&cost);
                    entry["details"] = details(shader, [item.local.width, item.local.height]);
                }
                None => {
                    let fault = ink_scene::check_shader(shader).err();
                    entry["error"] = json!(fault.map(|fault| fault.message));
                }
            }
            entry
        })
        .collect();
    Ok(json!({
        "node_id": node_id,
        "revision": snapshot.document.revision,
        "width": item.local.width,
        "height": item.local.height,
        "shaders": shaders,
    }))
}

/// Every shader of a layer, with where its fields are and whether it shows.
fn shaders(node: &Node) -> Vec<(String, bool, &Shader)> {
    let look = &node.appearance;
    let mut found = vec![];
    for (list, paints) in [
        ("fills", &look.fills),
        ("stroke.paints", &look.stroke.paints),
    ] {
        for (index, paint) in paints.iter().enumerate() {
            if let Source::Shader { shader } = &paint.source {
                let path = format!("appearance.{list}.{index}.source.shader");
                found.push((path, paint.visible && paint.opacity > 0., shader));
            }
        }
    }
    for (index, effect) in look.effects.iter().enumerate() {
        if let EffectKind::Shader(shader) = &effect.kind {
            let path = format!("appearance.effects.{index}.kind");
            found.push((path, effect.visible && shader.opacity > 0., shader));
        }
    }
    found
}

pub fn describe(cost: &ShaderCost) -> Value {
    let estimate = &cost.estimate;
    json!({
        "estimate": {
            "level": estimate.level.name(),
            "work_per_sample": estimate.work_per_sample,
            "work_per_pixel": estimate.work_per_pixel,
            "canvas_step": estimate.canvas_step,
        },
        "measured": cost.measured.map(|timing| json!({
            "samples": timing.samples,
            "ns_per_sample": timing.nanos_per_sample,
            "layer_ms": timing.layer_ms,
        })),
    })
}

/// The estimate at every detail, to compare before choosing one.
pub fn details(shader: &Shader, size: [f32; 2]) -> Value {
    let Ok(program) = ink_scene::check_shader(shader) else {
        return Value::Null;
    };
    ShaderDetail::ALL
        .into_iter()
        .map(|detail| {
            let estimate = program.cost_on(detail, size).estimate;
            json!({
                "detail": detail,
                "level": estimate.level.name(),
                "work_per_pixel": estimate.work_per_pixel,
                "canvas_step": estimate.canvas_step,
            })
        })
        .collect()
}
