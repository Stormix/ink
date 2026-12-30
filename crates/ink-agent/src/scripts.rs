//! Runs design scripts for agents and commits what they return as an ordinary edit.

use std::collections::BTreeMap;
use std::sync::Arc;

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use image::{ExtendedColorType, ImageEncoder, codecs::png::PngEncoder};
use ink_engine::Engine;
use ink_model::{Batch, Change, Command, Document, Kind, Point};
use ink_owner::Owner;
use ink_script::{Header, InputKind, PRESETS, Reply, Request, ScriptError};
use serde::Deserialize;
use serde_json::{Map, Value, json};

use crate::access;
use crate::direction::{self, Direction, Kept};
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
    task_id: Option<String>,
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
    /// In a chat: the pending proposal this edit takes the place of.
    replaces: Option<String>,
    direction: Option<Direction>,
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
    /// What a committed new design keeps to, for the caller to record.
    pub direction: Option<Kept>,
}

pub fn run(
    owner: &Owner,
    session: &str,
    chat: Option<&Arc<Chat>>,
    params: Run,
) -> Result<Ran, Fault> {
    let source = match (params.source, params.preset) {
        (Some(source), None) => source,
        (None, Some(id)) => preset(&id)?.source.to_owned(),
        _ => return Err(Fault::invalid("give either source or preset")),
    };
    if params.replaces.is_some() && chat.is_none() {
        return Err(Fault::invalid(
            "replaces is only for proposals in Ink's chat",
        ));
    }
    let with_tools = params.replies.is_some();
    // Fails early. A program with tools can be there only to read or comment, so for one of those
    // the check before the commit decides.
    if !params.dry_run && !with_tools && chat.is_none() {
        access::check_edit(owner)?;
    }
    let snapshot = owner.snapshot();
    let document = &snapshot.document;
    let page = resolve_page(document, params.page_id.as_deref())?;
    let mut request = Request::shared(document.clone(), &page, &source);
    request.inputs = params.inputs;
    request.selection = params.selection;
    request.target = params.target;
    request.at = params.at;
    request.globals = params.globals;
    request.whole_document = params.whole_document;
    request.replies = params.replies;
    request.seed = params.seed;
    // Previews have no published scenes. Recorded tests also need the worker's isolated replay.
    let check_commit =
        with_tools && !params.dry_run && chat.is_none() && !ink_script::replay::has_tests(document);
    request.check = with_tools && !check_commit;
    request.unchecked = !params.dry_run && chat.is_none() && !request.check;
    let unchecked = request.unchecked.then(|| request.clone());
    let mut output = ink_script::run(request).map_err(failed)?;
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
            if access::check_edit(owner).is_ok() && output.commands.iter().any(adds_layers) {
                if chat.is_some() {
                    return Err(Fault::new(
                        "draw_on_canvas",
                        "Send the new frame without dry_run and preview. Ink will show a preview and wait for the user's approval.",
                    ));
                }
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
    let mut kept = None;
    if !params.dry_run && count > 0 {
        // The script can run for a while, and the user can change their mind meanwhile.
        access::check_edit(owner)?;
        guard::check(document, session, &output.commands)?;
        kept = direction::check(document, &output.commands, params.direction.as_ref())?;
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
            let (staged, picture) =
                chat.stage(owner, document, &page, batch, params.replaces.as_deref())?;
            preview = Some(STANDARD.encode(picture));
            proposal = Some(chat.direct(staged, kept.take()));
        } else {
            let (applied, scenes) =
                match owner.apply_in_task(&page, batch, params.task_id.as_deref()) {
                    Ok(committed) => committed,
                    Err(failure) => {
                        // The worker did not try the edits. When they are at fault, it knows the line.
                        if failure.conflicts.is_empty()
                            && let Some(mut request) = unchecked
                        {
                            request.unchecked = false;
                            ink_script::run(request).map_err(failed)?;
                        }
                        return Err(failure.into());
                    }
                };
            if check_commit && let Some(scenes) = scenes {
                output.issues = ink_review::layout::added(&scenes.before, &scenes.after);
            }
            change = Some(applied);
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
        result["tests_failed"] = json!(output.tests_failed);
    }
    if let Some(png) = preview {
        result["png"] = json!(png);
    }
    if let Some(proposal) = proposal {
        result["proposal"] = proposal;
    }
    ink_owner::free_later(snapshot);
    Ok(Ran {
        change,
        selection: output
            .selection
            .filter(|_| !params.dry_run && chat.is_none()),
        read: output.read,
        result,
        direction: kept,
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

pub(crate) struct Comparison {
    pub area: ink_model::Rect,
    pub original: Arc<[u8]>,
    pub proposed: Arc<[u8]>,
}

/// The longest side of a proposal's pictures, in pixels.
const PROPOSAL_SIDE: f32 = 768.;

/// Use the same part of the page twice, even if it was empty before the proposal.
pub fn comparison(
    before: &Document,
    after: &Document,
    page: &str,
    targets: &[String],
) -> Result<Comparison, Fault> {
    let (a, b) = (page_scene(before, page)?, page_scene(after, page)?);
    let area = changed_area(&a, &b, targets)?;
    Ok(Comparison {
        area,
        original: draw(&a, area, PROPOSAL_SIDE)?.into(),
        proposed: draw(&b, area, PROPOSAL_SIDE)?.into(),
    })
}

pub(crate) fn page_scene(document: &Document, page: &str) -> Result<ink_scene::Scene, Fault> {
    let page = document.page_view(page).map_err(Fault::invalid)?;
    Ok(ink_scene::resolve(&page))
}

/// The part of the page that shows what happened to `targets` between two scenes.
pub(crate) fn changed_area(
    a: &ink_scene::Scene,
    b: &ink_scene::Scene,
    targets: &[String],
) -> Result<ink_model::Rect, Fault> {
    let mut regions = Vec::new();
    for id in targets {
        let next = b
            .get(id)
            .ok_or_else(|| Fault::invalid("Layer missing from the preview"))?;
        let Some(item) = a.get(id) else {
            regions.push(next.reach);
            continue;
        };
        // Keep the surroundings for layout changes. A stationary frame can fill the preview.
        if (item.node.kind != Kind::Frame || item.bounds != next.bounds)
            && let Some(parent) = &item.parent
            && let (Some(old), Some(new)) = (a.get(parent), b.get(parent))
        {
            regions.extend([old.reach, new.reach]);
        } else {
            regions.extend([item.reach, next.reach]);
        }
    }
    regions
        .into_iter()
        .reduce(crate::space::union)
        .ok_or_else(|| Fault::invalid("No layers to preview"))
}

/// A PNG of `area`, at up to twice its size and `side` pixels along its longer side.
pub(crate) fn draw(
    scene: &ink_scene::Scene,
    area: ink_model::Rect,
    side: f32,
) -> Result<Vec<u8>, Fault> {
    let scale = (side / area.width.max(area.height)).min(2.);
    let span = |position: f32, length: f32| {
        let start = (position * scale).floor();
        let pixels = (position * scale - start + length * scale).ceil().max(1.);
        (start as i32, pixels as u32)
    };
    let (left, width) = span(area.x, area.width);
    let (top, height) = span(area.y, area.height);
    let pixels = ink_scene::tile(scene, scale, [left, top], [width, height])
        .map_err(Fault::invalid)?
        .unwrap_or_else(|| vec![0; (width * height * 4) as usize]);
    let mut png = Vec::new();
    PngEncoder::new(&mut png)
        .write_image(&pixels, width, height, ExtendedColorType::Rgba8)
        .map_err(Fault::invalid)?;
    Ok(png)
}

/// Draws a layer or the page as it would be after `commands`, which are not committed.
pub(crate) fn render(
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
