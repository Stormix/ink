//! Runs design scripts for agents and commits what they return as an ordinary edit.

use std::collections::BTreeMap;
use std::sync::Arc;

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use ink_engine::Engine;
use ink_model::{Batch, Change, Command, Document, Kind, Point};
use ink_owner::Owner;
use ink_script::{Header, InputKind, PRESETS, Reply, Request, ScriptError};
use serde::Deserialize;
use serde_json::{Map, Value, json};

use crate::access::Access;
use crate::guard;
use crate::read::resolve_page;
use crate::server::Chat;
use crate::wire::Fault;

/// The same limits as a capture.
const MAX_SIDE: f32 = 8192.;
const MAX_PIXELS: f32 = 32_000_000.;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Run {
    pub request_id: String,
    #[serde(default)]
    label: String,
    page_id: Option<String>,
    source: Option<String>,
    preset: Option<String>,
    #[serde(default)]
    inputs: BTreeMap<String, Value>,
    #[serde(default)]
    selection: Vec<String>,
    target: Option<String>,
    at: Option<Point>,
    #[serde(default)]
    globals: Map<String, Value>,
    #[serde(default)]
    dry_run: bool,
    /// The revision to commit on. By default the one the script reads.
    base_revision: Option<u64>,
    #[serde(default)]
    whole_document: bool,
    /// Answers to the script's tool calls, which also turns those calls on.
    replies: Option<Vec<Reply>>,
    seed: Option<String>,
    /// With `dry_run`: a picture of what the edits would make.
    preview: Option<Preview>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Preview {
    /// Default: the frame the script made, or else the page.
    node_id: Option<String>,
    scale: Option<f32>,
}

/// The script called a tool that only the bridge can run. `details` has the call and the revision
/// the script read. This is an error so that no receipt is kept for a run that is not finished.
pub const PENDING: &str = "tool_call_pending";

#[derive(Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct List {
    /// Return the source of this preset.
    id: Option<String>,
}

pub fn list(params: List) -> Result<Value, Fault> {
    if let Some(id) = params.id {
        let preset = preset(&id)?;
        return Ok(json!({ "id": id, "name": preset.name, "source": preset.source }));
    }
    let scripts: Vec<_> = PRESETS
        .iter()
        .map(|preset| {
            let header = Header::parse(preset.source).ok();
            json!({
                "id": preset.id,
                "name": preset.name,
                "category": preset.category,
                "description": header.as_ref().map(|header| &header.description),
                "inputs": header.as_ref().map(inputs),
            })
        })
        .collect();
    Ok(json!({ "scripts": scripts }))
}

fn preset(id: &str) -> Result<&'static ink_script::Preset, Fault> {
    PRESETS
        .iter()
        .find(|preset| preset.id == id)
        .ok_or_else(|| Fault::new("not_found", format!("there is no preset '{id}'")))
}

fn inputs(header: &Header) -> Vec<Value> {
    header
        .inputs
        .iter()
        .map(|input| {
            let mut described = match &input.kind {
                InputKind::Number { min, max, step } => {
                    let bound = |value: &f64| value.is_finite().then_some(*value);
                    json!({ "type": "number", "min": bound(min), "max": bound(max), "step": bound(step) })
                }
                InputKind::String => json!({ "type": "string" }),
                InputKind::Boolean => json!({ "type": "boolean" }),
                InputKind::Color => json!({ "type": "color" }),
                InputKind::Enum(options) => json!({ "type": "enum", "options": options }),
                InputKind::Ref => json!({ "type": "component_id" }),
            };
            described["name"] = json!(input.name);
            described["default"] = input.default.clone();
            described
        })
        .collect()
}

pub struct Ran {
    /// The commit, if there was one.
    pub change: Option<Change>,
    pub selection: Option<Vec<String>>,
    /// Layers the script looked at.
    pub read: Vec<String>,
    /// What the agent gets back.
    pub result: Value,
}

pub fn run(
    owner: &Owner,
    access: &Access,
    session: &str,
    chat: Option<&Arc<Chat>>,
    params: Run,
) -> Result<Ran, Fault> {
    let source = match (params.source, params.preset) {
        (Some(source), None) => source,
        (None, Some(id)) => preset(&id)?.source.to_owned(),
        _ => return Err(Fault::invalid("give either source or preset")),
    };
    let with_tools = params.replies.is_some();
    // Fails early. A program with tools can be there only to read or comment, so for one of those
    // the check before the commit decides.
    if !params.dry_run && !with_tools && chat.is_none() {
        access.check_edit(session)?;
    }
    let snapshot = owner.snapshot();
    let document = &snapshot.document;
    let page = resolve_page(document, params.page_id.as_deref())?;
    let mut request = Request::new(document, &page, &source);
    request.inputs = params.inputs;
    request.selection = params.selection;
    request.target = params.target;
    request.at = params.at;
    request.globals = params.globals;
    request.whole_document = params.whole_document;
    request.replies = params.replies;
    request.seed = params.seed;
    request.check = with_tools;
    let output = ink_script::run(request).map_err(failed)?;
    if let Some(call) = output.pending {
        return Err(Fault {
            details: Some(Box::new(
                json!({ "call": call, "read_revision": document.revision }),
            )),
            ..Fault::new(PENDING, "the script is waiting for a tool")
        });
    }
    let count = output.commands.len();
    if let Some(chat) = chat {
        chat.check_script(&output.commands, &output.after)?;
    }
    let mut preview = None;
    if params.dry_run {
        guard::check(document, session, &output.commands)?;
        if let Some(wanted) = params.preview {
            if access.check_edit(session).is_ok() && output.commands.iter().any(adds_layers) {
                return Err(Fault::new(
                    "draw_on_canvas",
                    "the user cannot see a preview, so new layers go straight on the canvas; send this without dry_run and preview, then capture it. Only agents the user limits to review can preview new layers",
                ));
            }
            let node = wanted.node_id.or_else(|| output.frame.clone());
            let scale = wanted.scale.unwrap_or(1.);
            preview = Some(render(document, &page, &output.commands, node, scale)?);
        }
    }
    let mut change = None;
    let mut proposal = None;
    if !params.dry_run && count > 0 {
        // The script can run for a while, and the user can change their mind meanwhile.
        access.check_edit(session)?;
        guard::check(document, session, &output.commands)?;
        let batch = Batch {
            author: session.into(),
            request_id: params.request_id,
            base_revision: params.base_revision.unwrap_or(document.revision),
            label: if params.label.is_empty() {
                "Run script".into()
            } else {
                params.label
            },
            commands: output.commands,
        };
        if let Some(chat) = chat {
            proposal = Some(chat.stage(document, &page, batch)?);
        } else {
            change = Some(owner.apply_on(&page, batch)?);
        }
    }
    let mut result = json!({
        "commands": count,
        "committed": change.is_some(),
        "result": output.result,
        "logs": output.logs,
        "frame": output.frame,
        "globals": output.globals,
        "read_revision": document.revision,
    });
    if with_tools {
        result["page_id"] = json!(page);
        result["after"] = json!(output.after);
        result["layout_issues"] = json!(output.issues);
    }
    if let Some(png) = preview {
        result["png"] = json!(png);
    }
    if let Some(proposal) = proposal {
        result["proposal"] = proposal;
    }
    Ok(Ran {
        change,
        selection: output
            .selection
            .filter(|_| !params.dry_run && chat.is_none()),
        read: output.read,
        result,
    })
}

fn adds_layers(command: &Command) -> bool {
    matches!(
        command,
        Command::Create { .. } | Command::Duplicate { .. } | Command::Instantiate { .. }
    )
}

pub fn failed(error: ScriptError) -> Fault {
    let mut message = error.to_string();
    if !error.logs.is_empty() {
        message = format!("{message}\nLog:\n{}", error.logs.join("\n"));
    }
    Fault {
        details: Some(Box::new(json!(error))),
        ..Fault::new("script_failed", message)
    }
}

/// Show the same layers at the same scale in both states. Include their parent for context.
pub fn comparison(
    before: &Document,
    after: &Document,
    page: &str,
    targets: &[String],
) -> Result<(Vec<u8>, Vec<u8>), Fault> {
    let view = |document: &Document| {
        let page = document.page_view(page).map_err(Fault::invalid)?;
        Ok::<_, Fault>(ink_scene::resolve(&page))
    };
    let (a, b) = (view(before)?, view(after)?);
    let layers = targets
        .iter()
        .map(|id| {
            let item = a
                .get(id)
                .ok_or_else(|| Fault::invalid("Layer missing from the preview"))?;
            // Keep the surroundings for layout changes. A stationary frame can fill the preview.
            if item.node.kind == Kind::Frame
                && b.get(id).is_some_and(|next| next.bounds == item.bounds)
            {
                Ok::<_, Fault>(id.as_str())
            } else {
                Ok(item.parent.as_deref().unwrap_or(id))
            }
        })
        .collect::<Result<Vec<_>, _>>()?;
    let format = ink_scene::ImageFormat::Png;
    let size =
        |scene| ink_scene::picture_size(scene, &layers, format, 0.05).map_err(Fault::invalid);
    let (w, h) = size(&a)?;
    let (x, y) = size(&b)?;
    let scale = (0.05 * 768. / w.max(h).max(x).max(y) as f32).min(2.);
    let draw = |scene| {
        ink_scene::picture(scene, &layers, format, scale)
            .map(|p| p.bytes)
            .map_err(Fault::invalid)
    };
    Ok((draw(&a)?, draw(&b)?))
}

/// Draws a layer or the page as it would be after `commands`, which are not committed.
fn render(
    document: &Document,
    page: &str,
    commands: &[Command],
    node: Option<String>,
    scale: f32,
) -> Result<String, Fault> {
    let rejected = |error: String| Fault::new("rejected", format!("no preview: {error}"));
    if !(0.05..=4.).contains(&scale) {
        return Err(Fault::invalid("preview.scale must be between 0.05 and 4"));
    }
    let mut engine = Engine::new(document.clone()).map_err(rejected)?;
    if !commands.is_empty() {
        engine.apply_on(
            page,
            Batch {
                author: "preview".into(),
                request_id: "preview".into(),
                base_revision: document.revision,
                label: String::new(),
                commands: commands.to_vec(),
            },
        )?;
    }
    let view = match &node {
        Some(_) => engine.document().clone(),
        None => engine.document().page_view(page).map_err(rejected)?,
    };
    let scene = ink_scene::resolve(&view);
    if let Some(id) = node.as_deref().filter(|id| scene.get(id).is_none()) {
        return Err(Fault::new(
            "not_found",
            format!("no preview: node '{id}' does not exist after these edits"),
        ));
    }
    let area = match node.as_deref().and_then(|id| scene.get(id)) {
        Some(item) if item.node.kind == Kind::Frame => Some(item.bounds),
        Some(item) => Some(item.reach),
        None => scene.extent(),
    };
    let area = area.unwrap_or_default();
    let (width, height) = (area.width * scale, area.height * scale);
    if width.max(height) > MAX_SIDE || width * height > MAX_PIXELS {
        return Err(Fault::invalid(format!(
            "the preview would be {width:.0}x{height:.0} pixels; choose a smaller preview.scale or one node_id"
        )));
    }
    let png = ink_scene::png(&view, &scene, node.as_deref(), scale).map_err(rejected)?;
    Ok(STANDARD.encode(png))
}
