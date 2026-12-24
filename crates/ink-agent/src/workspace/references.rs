//! Conversations and closed designs the user shared by name.

use std::fs::{self, File};
use std::io::{BufReader, Read as _};
use std::path::PathBuf;

use anyhow::{Context, Result, ensure};
use ink_model::Document;
use ink_owner::Owner;
use serde::Deserialize;
use serde_json::{Map, Value, json};

use crate::read::{self, Inspect};
use crate::wire::Fault;

const SCHEME: &str = "ink://reference/";
const MAX_CONVERSATION: u64 = 64 * 1024 * 1024;
const MAX_DESIGN: u64 = 256 * 1024 * 1024;
const MAX_MESSAGES: usize = 200;
const MAX_CHARS: usize = 100_000;

pub struct References(Vec<Reference>);

struct Reference {
    name: String,
    path: PathBuf,
    kind: Kind,
}

#[derive(Clone, Copy, PartialEq)]
enum Kind {
    Conversation,
    Design,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Read {
    reference: String,
    after: Option<usize>,
    latest: Option<usize>,
    limit: Option<usize>,
    query: Option<String>,
    max_chars: Option<usize>,
    page_id: Option<String>,
    node_ids: Option<Vec<String>>,
    depth: Option<usize>,
}

struct Message {
    role: String,
    text: String,
    time: Option<Value>,
}

impl References {
    pub fn new(files: Vec<(String, PathBuf)>) -> Result<Self> {
        let mut references: Vec<Reference> = Vec::new();
        for (name, path) in files {
            ensure!(
                name.len() <= 100
                    && !name.contains(['/', '\\'])
                    && !name.contains(char::is_control),
                "reference names are up to 100 characters without slashes"
            );
            ensure!(
                references.iter().all(|known| known.name != name),
                "two references are called {name}"
            );
            let path = path
                .canonicalize()
                .with_context(|| format!("reference {} is not available", path.display()))?;
            ensure!(path.is_file(), "reference {} is not a file", path.display());
            let extension = path
                .extension()
                .map(|extension| extension.to_string_lossy().to_lowercase());
            let kind = match extension.as_deref() {
                Some("ink") => Kind::Design,
                Some("jsonl" | "json" | "md" | "txt") => Kind::Conversation,
                _ => anyhow::bail!(
                    "{} is not a reference Ink can read; use .ink, .jsonl, .json, .md or .txt",
                    path.display()
                ),
            };
            references.push(Reference { name, path, kind });
        }
        Ok(Self(references))
    }

    pub fn list(&self) -> Value {
        let references: Vec<_> = self
            .0
            .iter()
            .map(|reference| {
                json!({
                    "reference": format!("{SCHEME}{}", reference.name),
                    "name": reference.name,
                    "kind": match reference.kind {
                        Kind::Conversation => "conversation",
                        Kind::Design => "design",
                    },
                    "available": reference.path.is_file(),
                })
            })
            .collect();
        let mut result = json!({ "references": references });
        if self.0.is_empty() {
            result["hint"] = json!(
                "Nothing is shared by name. The user can add --reference NAME=FILE to the ink-mcp command."
            );
        }
        result
    }

    pub fn read(&self, params: Read) -> Result<Value, Fault> {
        let name = params
            .reference
            .strip_prefix(SCHEME)
            .unwrap_or(&params.reference);
        let reference = self
            .0
            .iter()
            .find(|known| known.name == name)
            .ok_or_else(|| {
                Fault::new(
                    "not_found",
                    format!("'{name}' is not shared with this harness; call list_references"),
                )
            })?;
        // A file replaced by a link since the start is not the file the user named.
        if reference.path.canonicalize().ok().as_ref() != Some(&reference.path) {
            return Err(Fault::new(
                "unreadable",
                format!("'{name}' has moved or is no longer available"),
            ));
        }
        let mut result = match reference.kind {
            Kind::Conversation => conversation(reference, &params)?,
            Kind::Design => design(reference, params)?,
        };
        result["reference"] = json!(format!("{SCHEME}{}", reference.name));
        Ok(result)
    }
}

fn unreadable(name: &str) -> Fault {
    Fault::new("unreadable", format!("'{name}' could not be read"))
}

fn conversation(reference: &Reference, params: &Read) -> Result<Value, Fault> {
    if params.page_id.is_some() || params.node_ids.is_some() || params.depth.is_some() {
        return Err(Fault::invalid(
            "page_id, node_ids and depth only apply to designs",
        ));
    }
    if params.after.is_some() && params.latest.is_some() {
        return Err(Fault::invalid("give after or latest, not both"));
    }
    let mut bytes = Vec::new();
    File::open(&reference.path)
        .and_then(|file| file.take(MAX_CONVERSATION + 1).read_to_end(&mut bytes))
        .map_err(|_| unreadable(&reference.name))?;
    if bytes.len() as u64 > MAX_CONVERSATION {
        return Err(Fault::new(
            "too_large",
            "the conversation is larger than 64 MiB",
        ));
    }
    // A conversation still being written can end in the middle of a character.
    let text = String::from_utf8_lossy(&bytes);
    let messages = messages(&reference.path.to_string_lossy(), &text);
    let query = params.query.as_ref().map(|query| query.to_lowercase());
    let matching: Vec<_> = messages
        .iter()
        .enumerate()
        .filter(|(_, message)| {
            query
                .as_ref()
                .is_none_or(|query| message.text.to_lowercase().contains(query))
        })
        .collect();
    let limit = params.limit.unwrap_or(50).clamp(1, MAX_MESSAGES);
    let most = params.max_chars.unwrap_or(4000).clamp(1, MAX_CHARS);
    let start = match (params.after, params.latest) {
        (Some(after), _) => matching.partition_point(|(index, _)| *index <= after),
        (_, Some(latest)) => matching.len().saturating_sub(latest.clamp(1, limit)),
        _ => 0,
    };
    let shown: Vec<_> = matching[start..]
        .iter()
        .take(limit)
        .map(|(index, message)| {
            let text: String = message.text.chars().take(most).collect();
            let mut shown = json!({ "index": index, "role": message.role, "text": text });
            if text.len() < message.text.len() {
                shown["cut_off"] = json!(true);
            }
            if let Some(time) = &message.time {
                shown["time"] = time.clone();
            }
            shown
        })
        .collect();
    Ok(json!({
        "kind": "conversation",
        "total": messages.len(),
        "matching": matching.len(),
        "truncated": start + shown.len() < matching.len(),
        "messages": shown,
    }))
}

fn messages(path: &str, text: &str) -> Vec<Message> {
    let lower = path.to_lowercase();
    if lower.ends_with(".jsonl") {
        return text
            .lines()
            .filter_map(|line| message(&serde_json::from_str(line).ok()?))
            .collect();
    }
    if lower.ends_with(".json")
        && let Ok(value) = serde_json::from_str::<Value>(text)
    {
        let list = value
            .as_array()
            .or_else(|| value["messages"].as_array())
            .or_else(|| value["conversation"].as_array());
        return list.into_iter().flatten().filter_map(message).collect();
    }
    sections(text)
}

/// Understands plain role and content objects, and ones wrapped in `message` or `payload` like
/// the transcripts of common harnesses. Tool calls, reasoning and system prompts are left out.
fn message(value: &Value) -> Option<Message> {
    let fields = [value, &value["message"], &value["payload"]]
        .into_iter()
        .filter_map(Value::as_object)
        .find(|fields| fields.contains_key("role") && fields.contains_key("content"))?;
    let role = fields["role"].as_str()?;
    if !matches!(role, "user" | "assistant" | "human" | "model") {
        return None;
    }
    let text = match &fields["content"] {
        Value::String(text) => text.clone(),
        Value::Array(parts) => parts
            .iter()
            .filter_map(Value::as_object)
            .filter_map(part)
            .collect::<Vec<_>>()
            .join("\n"),
        _ => return None,
    };
    let time = ["timestamp", "created_at", "time"]
        .into_iter()
        .find_map(|key| value.get(key).or_else(|| fields.get(key)))
        .filter(|time| time.is_string() || time.is_number());
    (!text.trim().is_empty()).then(|| Message {
        role: role.into(),
        text,
        time: time.cloned(),
    })
}

fn part(part: &Map<String, Value>) -> Option<&str> {
    let kind = part.get("type").and_then(Value::as_str).unwrap_or("text");
    matches!(kind, "text" | "input_text" | "output_text")
        .then(|| part.get("text")?.as_str())
        .flatten()
}

/// Splits a written transcript at its headings, or keeps it as numbered blocks of paragraphs.
fn sections(text: &str) -> Vec<Message> {
    let mut messages: Vec<Message> = Vec::new();
    let mut role = "text".to_owned();
    let mut body = String::new();
    let mut fenced = false;
    let mut finish = |role: &str, body: &mut String| {
        let text = std::mem::take(body);
        if !text.trim().is_empty() {
            messages.push(Message {
                role: role.into(),
                text: text.trim().into(),
                time: None,
            });
        }
    };
    for line in text.lines() {
        fenced ^= line.trim_start().starts_with("```");
        if !fenced && line.starts_with('#') {
            let title = line.trim_start_matches('#').trim();
            finish(&role, &mut body);
            role = title.chars().take(100).collect();
            continue;
        }
        if !fenced && line.trim().is_empty() && body.len() > 4000 {
            finish(&role, &mut body);
            continue;
        }
        body.push_str(line);
        body.push('\n');
    }
    finish(&role, &mut body);
    messages
}

fn design(reference: &Reference, params: Read) -> Result<Value, Fault> {
    if params.after.is_some()
        || params.latest.is_some()
        || params.query.is_some()
        || params.max_chars.is_some()
    {
        return Err(Fault::invalid(
            "after, latest, query and max_chars only apply to conversations",
        ));
    }
    let failed = |_| unreadable(&reference.name);
    if fs::metadata(&reference.path).map_err(failed)?.len() > MAX_DESIGN {
        return Err(Fault::new("too_large", "the design is larger than 256 MiB"));
    }
    let file = File::open(&reference.path).map_err(failed)?;
    let document: Document =
        serde_json::from_reader(BufReader::new(file)).map_err(|_| unreadable(&reference.name))?;
    let snapshot = Owner::new(document)
        .map_err(|_| Fault::new("unreadable", "the design file is damaged"))?
        .snapshot();
    let mut result = read::inspect(
        &snapshot,
        Inspect::of(params.page_id, params.node_ids, params.depth, params.limit),
    )?;
    let summary = read::document(&snapshot, None);
    for key in ["name", "pages", "components", "design"] {
        result[key] = summary[key].clone();
    }
    result["kind"] = json!("design");
    result["read_only"] = json!(true);
    Ok(result)
}
