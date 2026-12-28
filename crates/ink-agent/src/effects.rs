//! Shader fills and effects as code for the web, React Native, SwiftUI and Android.

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use ink_model::{SHADER_PRESETS, Shader};
use ink_owner::Snapshot;
use ink_scene::{
    EffectCode, EffectList, EffectPlace, EffectSource, EffectTarget, effect_code, effect_places,
};
use serde::Deserialize;
use serde_json::{Map, Value, json};

use crate::read::node_page;
use crate::wire::Fault;

const MAX_SIDE: f32 = 100_000.;

#[derive(Clone, Copy, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
enum List {
    Fill,
    Stroke,
    Effect,
}

impl From<List> for EffectList {
    fn from(list: List) -> Self {
        match list {
            List::Fill => Self::Fill,
            List::Stroke => Self::Stroke,
            List::Effect => Self::Effect,
        }
    }
}

#[derive(Clone, Copy, Deserialize)]
#[serde(deny_unknown_fields)]
struct Place {
    list: List,
    number: usize,
}

#[derive(Clone, Copy, Default, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
enum Output {
    #[default]
    Zip,
    Files,
    Check,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Export {
    page_id: Option<String>,
    node_id: Option<String>,
    place: Option<Place>,
    preset: Option<String>,
    width: Option<f32>,
    height: Option<f32>,
    #[serde(default)]
    uniforms: Map<String, Value>,
    #[serde(default)]
    targets: Vec<String>,
    #[serde(default)]
    output: Output,
}

/// An effect that has no code is an answer, not a failed call, so a program can read why.
pub fn export(snapshot: &Snapshot, params: Export) -> Result<Value, Fault> {
    let targets = targets(&params.targets)?;
    let mut source = match (&params.node_id, &params.preset) {
        (Some(id), None) => on_layer(snapshot, id, &params)?,
        (None, Some(id)) => preset(id)?,
        _ => return Err(Fault::invalid("give either node_id or preset")),
    };
    for (side, given) in source.size.iter_mut().zip([params.width, params.height]) {
        *side = given.unwrap_or(*side);
        if !(1. ..=MAX_SIDE).contains(side) {
            return Err(Fault::invalid(format!(
                "width and height must be from 1 to {MAX_SIDE}"
            )));
        }
    }
    adjust(&mut source.shader, params.uniforms)?;
    let about = json!({
        "document_id": snapshot.document.id,
        "revision": snapshot.document.revision,
        "name": source.name,
        "targets": targets.iter().map(|target| target.id()).collect::<Vec<_>>(),
    });
    Ok(match effect_code(&source, &targets) {
        Ok(code) => made(about, &code, params.output),
        Err(problems) => {
            let mut result = about;
            result["ok"] = json!(false);
            result["problems"] = json!(problems);
            result
        }
    })
}

fn targets(ids: &[String]) -> Result<Vec<EffectTarget>, Fault> {
    if ids.is_empty() {
        return Ok(EffectTarget::ALL.to_vec());
    }
    let known = EffectTarget::ALL.map(EffectTarget::id).join(", ");
    ids.iter()
        .map(|id| {
            EffectTarget::from_id(id).ok_or_else(|| {
                Fault::invalid(format!("there is no target '{id}'; choose from {known}"))
            })
        })
        .collect()
}

fn preset(id: &str) -> Result<EffectSource, Fault> {
    let preset = SHADER_PRESETS.iter().find(|preset| preset.id == id);
    let preset = preset.ok_or_else(|| {
        let known: Vec<_> = SHADER_PRESETS.iter().map(|preset| preset.id).collect();
        Fault::new(
            "not_found",
            format!(
                "there is no preset '{id}'; choose from {}",
                known.join(", ")
            ),
        )
    })?;
    Ok(EffectSource::new(
        preset.name,
        preset.shader(),
        [320., 180.],
    ))
}

fn on_layer(snapshot: &Snapshot, id: &str, params: &Export) -> Result<EffectSource, Fault> {
    let page = node_page(snapshot, id, params.page_id.as_deref())?;
    let view = snapshot
        .page(&page)
        .map_err(|error| Fault::new("rejected", error))?;
    let item = view.scene.get(id);
    let item = item.ok_or_else(|| Fault::new("not_found", format!("node '{id}' isn't drawn")))?;
    let places = effect_places(&item.node);
    let place = match params.place {
        Some(Place { list, number }) => places
            .iter()
            .find(|place| place.list == EffectList::from(list) && place.number == number),
        None => {
            let shown: Vec<_> = places.iter().filter(|place| place.visible).collect();
            match shown[..] {
                [only] => Some(only),
                _ => places.first().filter(|_| places.len() == 1),
            }
        }
    };
    let place = place.ok_or_else(|| {
        Fault::invalid(if places.is_empty() {
            format!("node '{id}' has no shader")
        } else {
            format!("choose a place on node '{id}': {}", described(&places))
        })
    })?;
    Ok(EffectSource::of(item, place))
}

fn described(places: &[EffectPlace<'_>]) -> String {
    let each = places
        .iter()
        .map(|place| format!("{} {}", place.list.id(), place.number));
    each.collect::<Vec<_>>().join(", ")
}

fn adjust(shader: &mut Shader, uniforms: Map<String, Value>) -> Result<(), Fault> {
    if uniforms.is_empty() {
        return Ok(());
    }
    let known: Vec<_> = shader
        .controls()
        .into_iter()
        .map(|control| control.name)
        .collect();
    for (name, value) in uniforms {
        if !known.contains(&name) {
            return Err(Fault::invalid(format!(
                "the shader has no setting '{name}'; it has {}",
                known.join(", ")
            )));
        }
        shader.set_uniform(&name, value);
    }
    Ok(())
}

fn made(mut result: Value, code: &EffectCode, output: Output) -> Value {
    result["ok"] = json!(true);
    result["folder"] = json!(code.slug);
    result["warnings"] = json!(code.warnings);
    result["settings"] = code.settings.iter().map(|setting| setting.json()).collect();
    result["files"] = match output {
        Output::Files => code
            .files
            .iter()
            .map(|file| json!({ "path": file.path, "text": file.text }))
            .collect(),
        Output::Zip | Output::Check => code.files.iter().map(|file| json!(file.path)).collect(),
    };
    if output == Output::Zip {
        let bytes = code.zip();
        result["mime"] = json!("application/zip");
        result["extension"] = json!("zip");
        result["bytes"] = json!(bytes.len());
        result["data"] = json!(STANDARD.encode(bytes));
    }
    result
}
