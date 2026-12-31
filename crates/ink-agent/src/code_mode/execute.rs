//! Runs a program: resolves its text, answers its tool calls and reports what happened.

use std::collections::hash_map::DefaultHasher;
use std::collections::{HashMap, VecDeque};
use std::hash::{Hash, Hasher};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use ink_model::Document;
use ink_script::{Call, PRESETS, Refusal, Reply, Request};
use serde::Deserialize;
use serde_json::{Map, Value, json};
use tokio::sync::Mutex as AsyncMutex;
use tokio::time::{Instant, timeout_at};
use uuid::Uuid;

use super::snippets::{Replacement, Snippet, replace};
use super::{Answer, CodeMode, catalog};
use crate::mcp::{self, Bridge};
use crate::scripts::{self, PENDING};
use crate::wire::Fault;

/// Leaves room for the ids of the tools that run afterwards, within the 128 a tool accepts.
pub const LONGEST_ID: usize = 100;
const MAX_CALLS: usize = 24;
const MAX_REPLIES: usize = 16 * 1024 * 1024;
const MAX_ATTACHED: usize = 16;
/// All tool calls of one program together.
const CALL_TIME: Duration = Duration::from_secs(90);
/// Characters of the result and of the log that go back to the agent.
const MAX_RESULT: usize = 60_000;
const MAX_LOG: usize = 12_000;
const MAX_ISSUES: usize = 12;
const MAX_AFFECTED: usize = 40;
const KEPT_ATTEMPTS: usize = 256;
const UNKNOWN: &str = "outcome_unknown";

/// Arguments that belong to one run and not to the program.
const PER_RUN: [&str; 10] = [
    "source",
    "preset",
    "snippet_id",
    "replacements",
    "request_id",
    "task_id",
    "dry_run",
    "preview",
    "base_revision",
    "replaces",
];

#[derive(Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
struct Execute {
    document_id: Option<String>,
    page_id: Option<String>,
    source: Option<String>,
    preset: Option<String>,
    snippet_id: Option<String>,
    replacements: Vec<Replacement>,
    request_id: Option<String>,
    task_id: Option<String>,
    label: Option<String>,
    base_revision: Option<u64>,
    scope: Scope,
    inputs: Map<String, Value>,
    selection: Vec<String>,
    target: Option<String>,
    at: Option<ink_model::Point>,
    dry_run: bool,
    preview: Option<Value>,
    replaces: Option<String>,
    direction: Option<Value>,
}

#[derive(Default, PartialEq, Deserialize)]
#[serde(rename_all = "snake_case")]
enum Scope {
    #[default]
    Page,
    Document,
}

/// What is known about one request id. It outlives a cancelled call, so a retry sends the owner
/// exactly what the first try did and gets the first result.
#[derive(Default)]
struct Attempt {
    fingerprint: Option<u64>,
    inherited_direction: Option<Value>,
    base: Option<u64>,
    replies: Vec<Reply>,
    done: Option<Value>,
    unresolved: bool,
}

#[derive(Default)]
pub struct Attempts {
    kept: Mutex<Kept>,
    /// Keeps two sessions that choose the same request id from making the same layer ids.
    salt: std::sync::OnceLock<String>,
}

#[derive(Default)]
struct Kept {
    slots: HashMap<String, Arc<AsyncMutex<Attempt>>>,
    order: VecDeque<String>,
}

impl Attempts {
    fn slot(&self, request_id: &str) -> Arc<AsyncMutex<Attempt>> {
        let mut kept = self.kept.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(slot) = kept.slots.get(request_id) {
            return slot.clone();
        }
        if kept.order.len() >= KEPT_ATTEMPTS
            && let Some(oldest) = kept.order.pop_front()
        {
            kept.slots.remove(&oldest);
        }
        kept.order.push_back(request_id.into());
        kept.slots.entry(request_id.into()).or_default().clone()
    }

    fn seed(&self, request_id: &str) -> String {
        let salt = self.salt.get_or_init(|| Uuid::new_v4().to_string());
        format!("{salt}:{request_id}")
    }
}

/// How one run of the program ended.
enum Round {
    Call { call: Call, revision: Option<u64> },
    Done(Value),
}

impl CodeMode {
    pub async fn execute(&self, bridge: &Arc<Bridge>, arguments: Value) -> Result<Answer, Fault> {
        if arguments["dry_run"] == true {
            let id = format!("dry-{}", Uuid::new_v4());
            let mut attempt = Attempt::default();
            let mut attached = Vec::new();
            let value = self
                .run(bridge, arguments, &id, &mut attempt, &mut attached)
                .await?;
            return Ok(Answer {
                attached,
                ..value.into()
            });
        }
        let id = arguments["request_id"]
            .as_str()
            .filter(|id| (1..=LONGEST_ID).contains(&id.len()))
            .ok_or_else(|| {
                Fault::invalid(format!(
                    "request_id is required and has 1 to {LONGEST_ID} characters; to only read, set dry_run instead"
                ))
            })?
            .to_owned();
        let slot = self.attempts.slot(&id);
        let mut attempt = slot.lock().await;
        // A receipt can outlive its snippet. Freeze the inherited brief under the attempt lock.
        let mut arguments = arguments;
        if let Some(snippet) = arguments["snippet_id"].as_str() {
            if attempt.fingerprint.is_none() {
                attempt.inherited_direction =
                    self.snippets().get(snippet)?.arguments.remove("direction");
            }
            if arguments["direction"].is_null()
                && let Some(direction) = &attempt.inherited_direction
            {
                arguments["direction"] = direction.clone();
            }
        }
        let mut hasher = DefaultHasher::new();
        arguments.to_string().hash(&mut hasher);
        let fingerprint = Some(hasher.finish());
        let same = attempt.fingerprint == fingerprint;
        if !same && attempt.fingerprint.is_some() {
            return Err(Fault::new(
                "request_id_reused",
                format!(
                    "request_id '{id}' was already used for a different request; use a new one"
                ),
            ));
        }
        if attempt.unresolved {
            return Err(Fault::new(
                UNKNOWN,
                "Inspect the original document before submitting another edit. Ink could not confirm this request.",
            ));
        }
        if let Some(done) = &attempt.done {
            let mut done = done.clone();
            done["replayed"] =
                json!("This is the first result. Nothing ran again, and images are left out.");
            return Ok(done.into());
        }
        attempt.fingerprint = fingerprint;
        let mut attached = Vec::new();
        let result = self
            .run(bridge, arguments, &id, &mut attempt, &mut attached)
            .await;
        match result {
            Ok(value) => {
                attempt.replies.clear();
                attempt.done = Some(value.clone());
                Ok(Answer {
                    attached,
                    ..value.into()
                })
            }
            Err(fault) => {
                // Nothing happened, so the id is free again, unless that is not certain.
                if fault.code == UNKNOWN {
                    attempt.unresolved = true;
                } else {
                    *attempt = Attempt::default();
                }
                Err(fault)
            }
        }
    }

    async fn run(
        &self,
        bridge: &Arc<Bridge>,
        arguments: Value,
        id: &str,
        attempt: &mut Attempt,
        attached: &mut Vec<Value>,
    ) -> Result<Value, Fault> {
        let (source, params, kept) = self.program(arguments)?;
        let result = self
            .finish(bridge, &source, params, id, attempt, attached)
            .await;
        match result {
            Ok(mut value) => {
                if value["dry_run"] == true
                    || value["committed"] == true
                    || value["proposal"].is_object()
                {
                    value["snippet_id"] = json!(self.snippets().keep(&source, kept));
                }
                Ok(value)
            }
            Err(fault) => {
                let snippet = self.snippets().keep(&source, kept);
                Err(explain(fault, &source, &snippet, &bridge.tools()))
            }
        }
    }

    /// The program's text, its arguments, and those to keep with it.
    fn program(&self, arguments: Value) -> Result<(String, Execute, Map<String, Value>), Fault> {
        let given: Execute = super::parse(arguments.clone())?;
        let sources = [&given.source, &given.preset, &given.snippet_id];
        if sources.into_iter().flatten().count() != 1 {
            return Err(Fault::invalid("give one of source, preset and snippet_id"));
        }
        if !given.replacements.is_empty() && given.snippet_id.is_none() {
            return Err(Fault::invalid("replacements need a snippet_id"));
        }
        if given.preview.is_some() && !given.dry_run {
            return Err(Fault::invalid(
                "preview needs dry_run; to see a committed edit, use After(\"capture\", …) or capture",
            ));
        }
        let mut kept = match arguments {
            Value::Object(fields) => fields,
            _ => Map::new(),
        };
        kept.retain(|name, value| !PER_RUN.contains(&name.as_str()) && !value.is_null());

        let source = if let Some(id) = &given.snippet_id {
            let Snippet {
                source, arguments, ..
            } = self.snippets().get(id)?;
            same_place(id, &arguments, &kept)?;
            for (name, value) in arguments {
                kept.entry(name).or_insert(value);
            }
            replace(&source, &given.replacements)?
        } else if let Some(id) = &given.preset {
            let preset = PRESETS.iter().find(|preset| preset.id == id);
            let preset = preset.ok_or_else(|| {
                Fault::new(
                    "not_found",
                    format!("there is no preset '{id}'; see Call(\"list_scripts\")"),
                )
            })?;
            preset.source.to_owned()
        } else {
            given.source.clone().unwrap_or_default()
        };
        let merged: Execute = super::parse(Value::Object(kept.clone()))?;
        let params = Execute {
            task_id: given.task_id,
            dry_run: given.dry_run,
            preview: given.preview,
            base_revision: given.base_revision,
            replaces: given.replaces,
            ..merged
        };
        let unlabelled = params
            .label
            .as_deref()
            .is_none_or(|label| label.trim().is_empty());
        if !params.dry_run && params.document_id.is_some() && unlabelled {
            return Err(Fault::invalid(
                "label is required: a few words that say what changes. To only read, set dry_run instead",
            ));
        }
        if params.document_id.is_none() && (params.page_id.is_some() || params.preview.is_some()) {
            return Err(Fault::invalid("page_id and preview need a document_id"));
        }
        if params.document_id.is_none() && params.task_id.is_some() {
            return Err(Fault::invalid("task_id needs a document_id"));
        }
        Ok((source, params, kept))
    }

    async fn finish(
        &self,
        bridge: &Arc<Bridge>,
        source: &str,
        params: Execute,
        id: &str,
        attempt: &mut Attempt,
        attached: &mut Vec<Value>,
    ) -> Result<Value, Fault> {
        let tools = bridge.tools();
        let deadline = Instant::now() + CALL_TIME;
        let seed = self.attempts.seed(id);
        let document = params.document_id.as_deref();
        let mut size = 0;
        let mut output = loop {
            let round = match document {
                Some(document) => {
                    let request = request(source, &params, id, &seed, attempt);
                    in_document(bridge, document, request, params.dry_run).await?
                }
                None => alone(source, &params, &seed, attempt).await?,
            };
            let (call, revision) = match round {
                Round::Done(output) => break output,
                Round::Call { call, revision } => (call, revision),
            };
            // Every run has to commit on what the first one read.
            attempt.base = attempt.base.or(revision);
            if attempt.replies.len() == MAX_CALLS {
                return Err(Fault::new(
                    "too_many_calls",
                    format!(
                        "a program can use Call at most {MAX_CALLS} times; ask for more at once and filter in the program"
                    ),
                ));
            }
            let mut arguments = call.arguments.clone();
            let outcome = match prepare(&tools, &call.tool, &mut arguments, document, true) {
                Ok(()) => use_tool(bridge, &call.tool, arguments, deadline, attached).await,
                Err(fault) => Err(fault),
            };
            size += outcome.as_ref().map_or(0, |value| value.to_string().len());
            if size > MAX_REPLIES {
                return Err(Fault::new(
                    "too_large",
                    format!(
                        "the results of Call are over 16 MiB together, the last one from {}",
                        call.tool
                    ),
                ));
            }
            let outcome = outcome.map_err(|fault| Refusal {
                code: fault.code,
                message: fault.message,
            });
            attempt.replies.push(Reply { call, outcome });
        };
        let mut result = report(&output, &params, attempt.replies.len());
        attached.extend(mcp::detach(&mut output));
        let after: Vec<Call> = serde_json::from_value(output["after"].clone()).unwrap_or_default();
        if after.is_empty() {
            return Ok(result);
        }
        if params.dry_run {
            let names: Vec<_> = after.iter().map(|call| &call.tool).collect();
            result["after_skipped"] = json!(names);
            return Ok(result);
        }
        let revision = output["change"]["revision"]
            .as_u64()
            .or(output["read_revision"].as_u64());
        let (done, latest) = follow_up(
            bridge,
            &tools,
            after,
            document,
            (id, revision),
            output.get("_ink_generation"),
            attached,
        )
        .await;
        if done
            .as_array()
            .is_some_and(|steps| steps.iter().any(|step| step.get("error").is_some()))
        {
            result["follow_up_failed"] = json!(true);
        }
        result["after"] = done;
        // Comments, undo and other tools add revisions of their own.
        if latest > result["current_revision"].as_u64() {
            result["current_revision"] = json!(latest);
        }
        Ok(result)
    }
}

/// A snippet stays with the document and page it was written for.
fn same_place(
    id: &str,
    before: &Map<String, Value>,
    now: &Map<String, Value>,
) -> Result<(), Fault> {
    let was = before.get("document_id");
    if was.is_some() && now.get("document_id").is_none() {
        return Err(Fault::invalid(format!(
            "give the document_id that {id} is for: {}",
            was.unwrap_or(&Value::Null)
        )));
    }
    for name in ["document_id", "page_id"] {
        if let (was, Some(now)) = (before.get(name), now.get(name))
            && was != Some(now)
            && (was.is_some() || name == "document_id")
        {
            return Err(Fault::invalid(format!(
                "{id} is for {name} {}, not {now}; to use it elsewhere, send its source",
                was.map_or_else(|| "none".into(), Value::to_string)
            )));
        }
    }
    Ok(())
}

/// The owner's `script` request. The same attempt always gives the same request.
fn request(source: &str, params: &Execute, id: &str, seed: &str, attempt: &Attempt) -> Value {
    let mut request = json!({
        "request_id": id,
        "source": source,
        "inputs": params.inputs,
        "selection": params.selection,
        "dry_run": params.dry_run,
        "whole_document": params.scope == Scope::Document,
        "replies": attempt.replies,
        "seed": seed,
    });
    let optional = [
        ("task_id", json!(params.task_id)),
        ("label", json!(params.label)),
        ("page_id", json!(params.page_id)),
        ("target", json!(params.target)),
        ("at", json!(params.at)),
        ("preview", json!(params.preview)),
        ("replaces", json!(params.replaces)),
        ("direction", json!(params.direction)),
        (
            "base_revision",
            json!(params.base_revision.or(attempt.base)),
        ),
    ];
    for (name, value) in optional {
        if !value.is_null() {
            request[name] = value;
        }
    }
    request
}

async fn in_document(
    bridge: &Arc<Bridge>,
    document: &str,
    request: Value,
    repeatable: bool,
) -> Result<Round, Fault> {
    match bridge
        .request(document, "script", request, repeatable)
        .await
    {
        Ok(output) => Ok(Round::Done(output)),
        Err(fault) if fault.code == PENDING => {
            let details = fault.details.unwrap_or_default();
            let call = serde_json::from_value(details["call"].clone()).map_err(Fault::invalid)?;
            Ok(Round::Call {
                call,
                revision: details["read_revision"].as_u64(),
            })
        }
        Err(fault) => Err(fault),
    }
}

/// Runs a program that has no document, only tools.
async fn alone(
    source: &str,
    params: &Execute,
    seed: &str,
    attempt: &Attempt,
) -> Result<Round, Fault> {
    let document = Document::default();
    let page = document.pages.first().map(|page| page.id.clone());
    let mut request = Request::new(&document, &page.unwrap_or_default(), source);
    request.inputs = params.inputs.clone().into_iter().collect();
    request.replies = Some(attempt.replies.clone());
    request.seed = Some(seed.into());
    let output = tokio::task::spawn_blocking(move || ink_script::run(request))
        .await
        .map_err(|_| Fault::new("internal", "the program failed inside ink-mcp"))?
        .map_err(scripts::failed)?;
    if let Some(call) = output.pending {
        return Ok(Round::Call {
            call,
            revision: None,
        });
    }
    if !output.commands.is_empty() {
        return Err(Fault::invalid(
            "a program without a document_id has nothing to edit; give document_id, and page_id when there are several pages",
        ));
    }
    Ok(Round::Done(json!({
        "result": output.result,
        "logs": output.logs,
        "after": output.after,
    })))
}

/// Checks a tool a program named and fills in the arguments the program does not need to give.
fn prepare(
    tools: &[Value],
    name: &str,
    arguments: &mut Value,
    document: Option<&str>,
    now: bool,
) -> Result<(), Fault> {
    let Some(tool) = tools.iter().find(|tool| tool["name"] == name) else {
        let hint = catalog::closest(name, tools)
            .map_or_else(String::new, |known| format!("; did you mean {known}?"));
        return Err(Fault::new(
            "unknown_tool",
            format!("there is no tool '{name}'{hint}"),
        ));
    };
    if now && !catalog::callable(tool) {
        return Err(Fault::new(
            "not_allowed",
            format!(
                "{name} changes something, so a program cannot use it while it runs; line it up with After(\"{name}\", …)"
            ),
        ));
    }
    if arguments.is_null() {
        *arguments = json!({});
    }
    let Some(fields) = arguments.as_object_mut() else {
        return Err(Fault::invalid(format!("{name} takes an object")));
    };
    if let Some(document) = document
        && tool["inputSchema"]["properties"]["document_id"].is_object()
    {
        fields
            .entry("document_id")
            .or_insert_with(|| json!(document));
    }
    Ok(())
}

async fn use_tool(
    bridge: &Arc<Bridge>,
    name: &str,
    arguments: Value,
    deadline: Instant,
    attached: &mut Vec<Value>,
) -> Result<Value, Fault> {
    let numbered = name == "capture" && arguments["numbered"] == true;
    let mut value = timeout_at(deadline, bridge.call(name, arguments))
        .await
        .unwrap_or_else(|_| {
            Err(Fault::new(
                UNKNOWN,
                format!("{name} did not finish in time"),
            ))
        })?;
    let mut files = mcp::detach(&mut value);
    if !files.is_empty() {
        let room = MAX_ATTACHED.saturating_sub(attached.len());
        if numbered && files.len() > room {
            return Err(Fault::invalid(
                "The numbered pairs exceed the attachment limit. Call capture separately.",
            ));
        }
        value["attached"] = json!(files.len().min(room));
        files.truncate(room);
        attached.append(&mut files);
    }
    Ok(value)
}

/// Runs the tools a program lined up, until one fails. The edits before them stay. Also returns
/// the program's document's newest revision, if a tool reported one.
async fn follow_up(
    bridge: &Arc<Bridge>,
    tools: &[Value],
    calls: Vec<Call>,
    document: Option<&str>,
    (id, revision): (&str, Option<u64>),
    generation: Option<&Value>,
    attached: &mut Vec<Value>,
) -> (Value, Option<u64>) {
    let deadline = Instant::now() + CALL_TIME;
    let mut done = Vec::new();
    let mut failed = false;
    let mut latest = None;
    for (
        index,
        Call {
            tool,
            mut arguments,
        },
    ) in calls.into_iter().enumerate()
    {
        if failed {
            done.push(json!({ "tool": tool, "skipped": true }));
            continue;
        }
        let mut here = false;
        let ready = prepare(tools, &tool, &mut arguments, document, false);
        let properties = tools
            .iter()
            .find(|known| known["name"] == tool.as_str())
            .map(|known| &known["inputSchema"]["properties"]);
        if let (Some(properties), Some(fields)) = (properties, arguments.as_object_mut()) {
            if properties["request_id"].is_object() {
                // The same for a retry, so the tool does not act twice.
                fields
                    .entry("request_id")
                    .or_insert_with(|| json!(format!("{id}:after:{index}")));
            }
            here =
                document.is_some() && fields.get("document_id").and_then(Value::as_str) == document;
            if here && let Some(generation) = generation {
                fields.insert("_ink_generation".into(), generation.clone());
            }
            if let Some(revision) = revision.filter(|_| here)
                && properties["base_revision"].is_object()
            {
                fields
                    .entry("base_revision")
                    .or_insert_with(|| json!(revision));
            }
        }
        let result = match ready {
            Ok(()) => use_tool(bridge, &tool, arguments, deadline, attached).await,
            Err(fault) => Err(fault),
        };
        done.push(match result {
            Ok(mut value) => {
                if here {
                    latest = latest.max(value["current_revision"].as_u64());
                }
                if let Some(change) = value.get_mut("change") {
                    *change = brief(change);
                }
                json!({ "tool": tool, "result": value })
            }
            Err(fault) => {
                failed = true;
                json!({ "tool": tool, "error": fault })
            }
        });
    }
    (json!(done), latest)
}

/// What the agent gets to see of a finished run.
fn report(output: &Value, params: &Execute, calls: usize) -> Value {
    let mut report = json!({});
    let mut add = |name: &str, value: Value| {
        let empty = match &value {
            Value::Null => true,
            Value::Array(items) => items.is_empty(),
            _ => false,
        };
        if !empty {
            report[name] = value;
        }
    };
    if params.document_id.is_some() {
        add("document_id", json!(params.document_id));
        for name in [
            "page_id",
            "committed",
            "direction",
            "verification",
            "proposal",
            "commands",
            "read_revision",
            "current_revision",
            "frame",
        ] {
            add(name, output[name].clone());
        }
        add("change", brief(&output["change"]));
        add(
            "reservation_warnings",
            output["reservation_warnings"].clone(),
        );
    }
    if params.dry_run {
        add("dry_run", json!(true));
    }
    if calls > 0 {
        add("calls", json!(calls));
    }
    let result = &output["result"];
    let text = result.to_string();
    if text.len() > MAX_RESULT {
        let start: String = text.chars().take(MAX_RESULT / 10).collect();
        add("result_start", json!(start));
        add(
            "result_too_long",
            json!(format!(
                "The result has {} characters and the limit is {MAX_RESULT}. Return fewer fields, or a slice.",
                text.len()
            )),
        );
    } else {
        add("result", result.clone());
    }
    add("logs", short_log(&output["logs"]));
    let issues = output["layout_issues"]
        .as_array()
        .map_or(&[][..], Vec::as_slice);
    if !issues.is_empty() {
        add(
            "layout_issues",
            json!({
                "new": issues.len(),
                "first": &issues[..issues.len().min(MAX_ISSUES)],
                "note": "This edit caused these. Check() lists all of them.",
            }),
        );
    }
    // Recorded tests that passed until this edit.
    add("tests_failed", output["tests_failed"].clone());
    report
}

/// A change without the bounds of every layer it moved.
fn brief(change: &Value) -> Value {
    if !change.is_object() {
        return change.clone();
    }
    let affected = change["affected"].as_array().map_or(&[][..], Vec::as_slice);
    let mut brief = json!({
        "revision": change["revision"],
        "label": change["label"],
        "affected": &affected[..affected.len().min(MAX_AFFECTED)],
    });
    if affected.len() > MAX_AFFECTED {
        brief["affected_count"] = json!(affected.len());
    }
    brief
}

fn short_log(logs: &Value) -> Value {
    let mut left = MAX_LOG;
    let mut shown = Vec::new();
    let logs = logs.as_array().map_or(&[][..], Vec::as_slice);
    for line in logs {
        let line = line.as_str().unwrap_or_default();
        if line.len() > left {
            shown.push(format!(
                "{} more lines were left out",
                logs.len() - shown.len()
            ));
            break;
        }
        left -= line.len();
        shown.push(line.to_owned());
    }
    json!(shown)
}

/// Adds where the program stopped, what may help and how to send a correction.
fn explain(mut fault: Fault, source: &str, snippet: &str, tools: &[Value]) -> Fault {
    let given = fault
        .details
        .take()
        .map(|details| *details)
        .unwrap_or_default();
    let mut details = json!({ "snippet_id": snippet });
    if let Some(message) = given["message"].as_str() {
        // The combined text repeats the line and the log, which have fields of their own here.
        fault.message = message.into();
    }
    if let Some(line) = given["line"].as_u64() {
        details["line"] = json!(line);
        details["source"] = json!(around(source, line as usize));
    }
    let logs = short_log(&given["logs"]);
    if logs.as_array().is_some_and(|logs| !logs.is_empty()) {
        details["logs"] = logs;
    }
    if let Some(hint) = hint(&fault, tools) {
        details["hint"] = json!(hint);
    }
    fault.details = Some(Box::new(details));
    fault
}

/// The line and its neighbours, numbered.
fn around(source: &str, line: usize) -> Vec<String> {
    source
        .lines()
        .enumerate()
        .map(|(index, text)| (index + 1, text))
        .filter(|(number, _)| number.abs_diff(line) <= 1)
        .map(|(number, text)| {
            let text: String = text.chars().take(200).collect();
            format!("{number}: {text}")
        })
        .collect()
}

fn hint(fault: &Fault, tools: &[Value]) -> Option<String> {
    let message = &fault.message;
    if fault.code == "conflict" {
        return Some(
            "Read the conflicting layers again. If the edit still makes sense, send the snippet with a new request_id."
                .into(),
        );
    }
    if let Some(name) = message.strip_suffix(" is not defined") {
        let name = name.trim_matches(['\'', '"']);
        return Some(match catalog::closest(name, tools) {
            Some(known) => format!("Did you mean {known}? Search for it to see how it works."),
            None => "Search lists the functions a program has.".into(),
        });
    }
    if message.contains("unknown field") || message.contains("unknown variant") {
        return Some(
            "Search for Layer, or for the command's name, to see the exact properties.".into(),
        );
    }
    if message.contains("promise") || message.contains("await") {
        return Some("Remove async and await. Every function returns its result directly.".into());
    }
    matches!(fault.code.as_str(), "script_failed" | "rejected").then(|| {
        "Nothing was changed. Send snippet_id with replacements and a new request_id to correct the program.".into()
    })
}
