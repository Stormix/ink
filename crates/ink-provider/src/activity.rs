use std::collections::HashMap;

use serde_json::Value;

use super::Session;

/// Each event replaces the previous snapshot of that plan, call, run or usage in this turn.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Event {
    Steered,
    Plan(Vec<Step>),
    Tool(ToolCall),
    Agent(AgentRun),
    Usage(Usage),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Step {
    pub text: String,
    pub status: Status,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Status {
    Pending,
    #[default]
    Running,
    Completed,
    Failed,
    Stopped,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ToolCall {
    pub id: String,
    pub parent: Option<String>,
    pub name: String,
    pub input: String,
    pub output: String,
    pub status: Status,
    pub duration_ms: Option<u64>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct AgentRun {
    pub id: String,
    pub parent: Option<String>,
    pub name: String,
    pub task: String,
    pub output: String,
    pub status: Status,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Usage {
    pub input: Option<u64>,
    pub output: Option<u64>,
    /// Only explicit context measurements belong here. Billed tokens can span many requests.
    pub context_used: Option<u64>,
    pub context_size: Option<u64>,
    pub compacted_from: Option<u64>,
    pub quota_used_percent: Option<u8>,
    /// UTC Unix seconds for the reported quota window.
    pub quota_reset_at: Option<u64>,
}

#[derive(Default)]
pub(super) struct Activity {
    calls: HashMap<String, ToolCall>,
    agents: HashMap<String, AgentRun>,
    usage: Usage,
    has_plan: bool,
}

impl Activity {
    pub fn has_content(&self) -> bool {
        self.has_plan || !self.calls.is_empty() || !self.agents.is_empty()
    }

    pub fn has_agent(&self, id: &str) -> bool {
        self.agents.contains_key(id)
    }
}

impl Status {
    pub(super) fn parse(value: &Value) -> Option<Self> {
        match value.as_str()? {
            "pending" | "pending_init" | "queued" => Some(Self::Pending),
            "running" | "in_progress" => Some(Self::Running),
            "completed" | "success" => Some(Self::Completed),
            "failed" | "errored" | "error" | "not_found" => Some(Self::Failed),
            "cancelled" | "stopped" | "interrupted" | "shutdown" => Some(Self::Stopped),
            _ => None,
        }
    }
}

impl Event {
    pub fn same_row(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::Tool(a), Self::Tool(b)) => a.id == b.id,
            (Self::Agent(a), Self::Agent(b)) => a.id == b.id,
            (Self::Plan(_), Self::Plan(_)) | (Self::Usage(_), Self::Usage(_)) => true,
            _ => false,
        }
    }
}

const MAX_ROWS: usize = 128;

impl Session {
    pub(super) fn steered(&self) {
        self.publish(Event::Steered);
    }

    fn publish(&self, event: Event) {
        let mut output = self.output.lock().unwrap();
        let wake = output.events.is_empty() && output.text.is_empty();
        if let Some((_, row)) = output
            .events
            .iter_mut()
            .find(|(_, row)| row.same_row(&event))
        {
            *row = event;
        } else {
            output.events.push((self.bytes, event));
        }
        drop(output);
        if wake {
            (self.wake)();
        }
    }

    pub(super) fn tool(&mut self, id: &Value, update: impl FnOnce(&mut ToolCall)) {
        let Some(id) = identifier(id) else { return };
        let calls = &mut self.activity.calls;
        if calls.len() >= MAX_ROWS && !calls.contains_key(id) {
            return;
        }
        let call = calls.entry(id.to_owned()).or_insert_with(|| ToolCall {
            id: id.to_owned(),
            name: "Tool".into(),
            ..Default::default()
        });
        update(call);
        let event = Event::Tool(call.clone());
        self.publish(event);
    }

    pub(super) fn agent(&mut self, id: &Value, update: impl FnOnce(&mut AgentRun)) {
        let Some(id) = identifier(id) else { return };
        let agents = &mut self.activity.agents;
        if agents.len() >= MAX_ROWS && !agents.contains_key(id) {
            return;
        }
        let run = agents.entry(id.to_owned()).or_insert_with(|| AgentRun {
            id: id.to_owned(),
            name: "Agent".into(),
            ..Default::default()
        });
        update(run);
        let event = Event::Agent(run.clone());
        self.publish(event);
    }

    pub(super) fn plan(&mut self, entries: &Value) {
        let Some(entries) = entries.as_array() else {
            return;
        };
        let steps: Vec<_> = entries
            .iter()
            .filter_map(|entry| {
                let text = entry["content"]
                    .as_str()
                    .or_else(|| entry["text"].as_str())?;
                let status = Status::parse(&entry["status"]).unwrap_or_else(|| {
                    if entry["completed"] == true {
                        Status::Completed
                    } else {
                        Status::Pending
                    }
                });
                Some(Step {
                    text: preview(text, 512),
                    status,
                })
            })
            .take(MAX_ROWS)
            .collect();
        self.activity.has_plan = !steps.is_empty();
        self.publish(Event::Plan(steps));
    }

    pub(super) fn usage(&mut self, measured: Usage) {
        let last = self.activity.usage;
        // A new rate-limit report may describe a different window.
        let quota = if measured.quota_reset_at.is_some() || measured.quota_used_percent.is_some() {
            measured
        } else {
            last
        };
        let usage = Usage {
            input: measured.input.or(last.input),
            output: measured.output.or(last.output),
            context_used: measured.context_used.or(last.context_used),
            context_size: measured.context_size.or(last.context_size),
            compacted_from: measured.compacted_from.or(last.compacted_from),
            quota_reset_at: quota.quota_reset_at,
            quota_used_percent: quota.quota_used_percent,
        };
        if usage != last {
            self.activity.usage = usage;
            self.publish(Event::Usage(usage));
        }
    }
}

pub(super) fn identifier(value: &Value) -> Option<&str> {
    value.as_str().filter(|s| !s.is_empty() && s.len() <= 256)
}

pub(super) fn title(text: &str) -> String {
    preview(text, 160)
}

const DETAIL_BYTES: usize = 4096;

pub(super) fn detail(value: &Value) -> String {
    if value.is_null() {
        return String::new();
    }
    if let Some(text) = value.as_str() {
        return preview(text, DETAIL_BYTES);
    }
    let mut result = String::new();
    render(value, &mut result);
    truncate(&mut result, DETAIL_BYTES);
    result
}

fn truncate(text: &mut String, limit: usize) {
    if text.len() > limit {
        text.truncate(text.floor_char_boundary(limit - '…'.len_utf8()));
        text.push('…');
    }
}

fn sensitive(key: &str) -> bool {
    let key = key.to_ascii_lowercase().replace(['-', '_', ' '], "");
    [
        "password",
        "passwd",
        "secret",
        "token",
        "authorization",
        "cookie",
        "apikey",
        "privatekey",
        "credential",
        "chatgrant",
        "base64",
        "imagedata",
    ]
    .iter()
    .any(|name| key.contains(name))
        || matches!(
            key.as_str(),
            "auth"
                | "grant"
                | "pipe"
                | "onlypipe"
                | "env"
                | "data"
                | "bytes"
                | "image"
                | "images"
                | "headers"
        )
}

fn preview(text: &str, limit: usize) -> String {
    let mut output = text[..text.ceil_char_boundary(text.len().min(limit + 1))].to_owned();
    // Tools also pass JSON, HTTP headers and shell arguments inside ordinary strings.
    let lower = output.to_ascii_lowercase();
    if [
        "data:image",
        "--chat-grant",
        ";base64",
        "bearer ",
        "ivborw0kggo",
        "/9j/",
        "r0lgod",
        "uklgr",
        "ghp_",
        "github_pat_",
        "-----begin ",
    ]
    .iter()
    .any(|prefix| lower.contains(prefix))
        || lower
            .split([':', '=', ' ', '"', '\'', '\n', '\t'])
            .any(|s| s.starts_with("sk-") || (s.starts_with("--") && sensitive(s)))
        || lower.match_indices([':', '=']).any(|(i, _)| {
            let key = lower[..i]
                .trim_end_matches([' ', '"', '\''])
                .rsplit([' ', '"', '\'', '?', '&', '\n', '\t'])
                .next()
                .unwrap_or("");
            sensitive(key)
        })
    {
        return "[omitted]".into();
    }
    truncate(&mut output, limit);
    output
}

// Stop walking large results as soon as the preview fills, without copying binary fields.
fn render(value: &Value, out: &mut String) {
    match value {
        Value::Object(map) => {
            if matches!(
                value["type"].as_str(),
                Some("image" | "image_url" | "base64")
            ) {
                out.push_str("\"[image omitted]\"");
                return;
            }
            if map.contains_key("value")
                && ["name", "key"].iter().any(|key| {
                    value[*key]
                        .as_str()
                        .is_some_and(|s| s.len() > 160 || sensitive(s))
                })
            {
                out.push_str("\"[omitted]\"");
                return;
            }
            out.push('{');
            for (index, (key, value)) in map.iter().enumerate() {
                if out.len() >= DETAIL_BYTES {
                    break;
                }
                if index > 0 {
                    out.push_str(", ");
                }
                out.push_str(&Value::String(title(key)).to_string());
                out.push_str(": ");
                if key.len() > 160 || sensitive(key) {
                    out.push_str("\"[omitted]\"");
                } else {
                    render(value, out);
                }
            }
            out.push('}');
        }
        Value::Array(values) => {
            out.push('[');
            let mut secret_arg = false;
            for (index, value) in values.iter().enumerate() {
                if out.len() >= DETAIL_BYTES {
                    break;
                }
                if index > 0 {
                    out.push_str(", ");
                }
                if secret_arg {
                    out.push_str("\"[omitted]\"");
                } else {
                    render(value, out);
                }
                secret_arg = value
                    .as_str()
                    .is_some_and(|s| s.starts_with('-') && (s.len() > 160 || sensitive(s)));
            }
            out.push(']');
        }
        Value::String(s) => out.push_str(&Value::String(preview(s, DETAIL_BYTES)).to_string()),
        _ => out.push_str(&value.to_string()),
    }
}
