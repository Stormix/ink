//! Checks GLSL an agent wrote and draws it on its own, without touching the document.

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use ink_model::{Document, Mix, Node, Paint, Rect, Shader, ShaderDetail, ShaderValue, Source};
use serde::Deserialize;
use serde_json::{Map, Value, json};

use crate::shader_proof::{self, Place};
use crate::{shader_costs, wire::Fault};

const DRAFT: &str = "draft";
pub const MAX_SIDE: f32 = 1024.;
pub const MAX_MOMENTS: usize = 8;
/// An hour, in milliseconds.
const LATEST: f64 = 3_600_000.;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Check {
    code: String,
    #[serde(default)]
    uniforms: Map<String, Value>,
    /// Asset ids in channel order.
    #[serde(default)]
    images: Vec<Option<String>>,
    #[serde(default)]
    detail: ShaderDetail,
    preview: Option<Preview>,
    /// Draws it where it will be used and returns the edit that puts it there.
    layer: Option<Place>,
}

#[derive(Deserialize)]
#[serde(default, deny_unknown_fields)]
struct Preview {
    width: f32,
    height: f32,
    at_ms: Vec<f64>,
}

impl Default for Preview {
    fn default() -> Self {
        Self {
            width: 320.,
            height: 180.,
            at_ms: vec![0.],
        }
    }
}

/// Source that does not run is an answer, not a failed call, so a program can read the reason.
pub fn check(document: &Document, params: Check) -> Result<Value, Fault> {
    let Check {
        code,
        uniforms,
        images,
        detail,
        preview,
        layer,
    } = params;
    if let Some(moments) = layer.as_ref().and_then(|layer| layer.at_ms.as_deref()) {
        check_moments("layer", moments)?;
    }
    if images.len() > ink_model::MAX_SHADER_IMAGES {
        return Err(Fault::invalid(format!(
            "a shader can have up to {} images",
            ink_model::MAX_SHADER_IMAGES
        )));
    }
    if let Some(id) = images
        .iter()
        .flatten()
        .find(|id| !document.assets.contains_key(*id))
    {
        return Err(Fault::new(
            "not_found",
            format!("there is no image asset '{id}'"),
        ));
    }
    let mut shader = Shader::from_glsl(&code);
    for (name, value) in uniforms {
        shader.set_uniform(&name, value);
    }
    shader.images = images;
    shader.detail = detail;
    let program = match ink_scene::check_shader(&shader) {
        Ok(program) => program,
        Err(fault) => {
            return Ok(json!({
                "ok": false,
                "error": {
                    "message": fault.message,
                    "line": fault.line,
                    "source": fault.line.map(|line| around(&code, line)),
                },
            }));
        }
    };
    let mut reads: Vec<_> = [
        "uLayer",
        "uBackdrop",
        "iChannel0",
        "iChannel1",
        "iChannel2",
        "iChannel3",
    ]
    .into_iter()
    .enumerate()
    .filter_map(|(slot, name)| program.uses_sampler(slot as u8).then_some(name))
    .collect();
    if program.uses_edge() {
        reads.push("uEdge");
    }
    let mut result = json!({
        "ok": true,
        "animated": program.animated(),
        "work_per_pixel": program.cost(),
        "reads": reads,
        "controls": shader.controls().into_iter().map(|control| {
            let mut shown = match control.value {
                ShaderValue::Number { value, min, max, step } => {
                    json!({ "type": "number", "value": value, "min": min, "max": max, "step": step })
                }
                ShaderValue::Switch(on) => json!({ "type": "switch", "value": on }),
                ShaderValue::Color(color) => json!({ "type": "color", "value": color }),
                ShaderValue::Point(point) => json!({ "type": "point", "value": point }),
            };
            shown["name"] = json!(control.name);
            shown["label"] = json!(control.label);
            shown
        }).collect::<Vec<_>>(),
        "shader": { "pen": shader.pen_ref(), "images": shader.images },
    });
    let size = preview
        .as_ref()
        .map(|preview| [preview.width, preview.height]);
    let size = size.unwrap_or_else(|| [Preview::default().width, Preview::default().height]);
    result["cost"] = shader_costs::describe(&program.cost_on(detail, size));
    result["details"] = shader_costs::details(&shader, size);
    if detail != ShaderDetail::Full {
        result["shader"]["detail"] = json!(detail);
    }
    let mut captures = Vec::new();
    if let Some(place) = layer {
        let (patch, proof) = shader_proof::try_on(document, &place, shader.clone())?;
        // The patch already has the shader.
        if let Some(fields) = result.as_object_mut() {
            fields.remove("shader");
        }
        result["patch"] = json!(patch);
        result["proof"] = proof.describe();
        result["proof"]["node_id"] = json!(place.node_id);
        result["proof"]["revision"] = json!(document.revision);
        captures.push(json!({
            "kind": "contact_sheet",
            "cells": proof.cells,
            "png": STANDARD.encode(&proof.sheet),
        }));
    }
    if let Some(preview) = preview {
        let (frames, measured) = draw(document, shader, &preview)?;
        captures.extend(frames);
        result["cost"]["measured"] = measured;
    }
    if !captures.is_empty() {
        result["captures"] = json!(captures);
    }
    Ok(result)
}

/// The line at fault and its neighbours, numbered like the lines of a failed script.
fn around(code: &str, line: usize) -> Vec<String> {
    let first = line.saturating_sub(2);
    code.lines()
        .enumerate()
        .skip(first)
        .take(line + 1 - first)
        .map(|(index, text)| {
            let text: String = text.chars().take(200).collect();
            format!("{}: {text}", index + 1)
        })
        .collect()
}

fn check_moments(name: &str, moments: &[f64]) -> Result<(), Fault> {
    if moments.is_empty() || moments.len() > MAX_MOMENTS {
        return Err(Fault::invalid(format!(
            "{name}.at_ms takes 1 to {MAX_MOMENTS} moments"
        )));
    }
    if moments.iter().any(|ms| !(0. ..=LATEST).contains(ms)) {
        return Err(Fault::invalid(format!(
            "{name}.at_ms must be from 0 to {LATEST}"
        )));
    }
    Ok(())
}

/// The pictures, and the time they took.
fn draw(document: &Document, shader: Shader, preview: &Preview) -> Result<(Vec<Value>, Value), Fault> {
    let Preview {
        width,
        height,
        at_ms,
    } = preview;
    if ![width, height]
        .iter()
        .all(|side| (1. ..=MAX_SIDE).contains(*side))
    {
        return Err(Fault::invalid(format!(
            "preview width and height must be from 1 to {MAX_SIDE}"
        )));
    }
    check_moments("preview", at_ms)?;
    let mut draft = Document::default();
    draft.assets = document
        .assets
        .iter()
        .filter(|(id, _)| shader.images.iter().flatten().any(|used| used == *id))
        .map(|(id, asset)| (id.clone(), asset.clone()))
        .collect();
    let mut node = Node {
        id: DRAFT.into(),
        width: *width,
        height: *height,
        ..Node::default()
    };
    node.appearance.fills = vec![Paint::new(
        Source::Shader {
            shader: shader.clone(),
        },
        Mix::default(),
    )];
    draft.roots.push(DRAFT.into());
    draft.nodes.insert(DRAFT.into(), node);
    let scene = ink_scene::resolve(&draft);
    let area = Rect {
        x: 0.,
        y: 0.,
        width: *width,
        height: *height,
    };
    let captures = at_ms
        .iter()
        .map(|ms| {
            let png = ink_scene::png_of(&scene.at(*ms), Some(DRAFT), area, 1.)
                .map_err(|error| Fault::new("rejected", error))?;
            Ok(json!({ "at_ms": ms, "png": STANDARD.encode(png) }))
        })
        .collect::<Result<Vec<_>, Fault>>()?;
    let cost = scene.shader_cost(DRAFT, &shader);
    let measured = cost.map(|cost| shader_costs::describe(&cost)["measured"].take());
    Ok((captures, measured.unwrap_or_default()))
}
