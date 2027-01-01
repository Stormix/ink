use std::collections::HashMap;
use std::path::PathBuf;
use std::time::Duration;

use anyhow::{Context, Result, anyhow, bail, ensure};
use serde_json::{Value, json};
use uuid::Uuid;

use super::activity::{detail, identifier, title};
use super::{Answer, Ask, Connection, Driver, Kind, Process, Prompt, Session, Status, Usage};

pub(super) async fn run(session: &mut Session) -> Result<()> {
    match session.provider.driver {
        Driver::Codex => run_codex(session).await,
        Driver::Claude => run_claude(session).await,
        Driver::Acp | Driver::T3 => unreachable!(),
    }
}

const UNNAMED: &str = "The provider did not return a conversation ID.";
const UNFINISHED: &str = "The provider stopped before finishing its reply.";

async fn run_codex(session: &mut Session) -> Result<()> {
    while let Some(prompt) = session.prompt().await? {
        let connection = Connection::load(&session.provider)?;
        let resume = session.place.id;
        let args = codex(session, resume, &save(session, &prompt)?, &connection);
        let mut io = session.spawn(&args, connection)?;
        let mut reply = Reply {
            id: resume,
            ..Reply::default()
        };
        io.write(prompt.text.as_bytes()).await?;
        io.close_input();
        while let Some(event) = io.read_json().await? {
            reply.codex(session, &event)?;
        }
        // Codex gives the reason only on its error output.
        io.finish().await.map_err(|error| match resume {
            Some(_) => anyhow!("{error} If this keeps happening, start a new chat."),
            None => error,
        })?;
        ensure!(reply.complete, UNFINISHED);
        reply.id.context(UNNAMED)?;
        session.done()?;
    }
    Ok(())
}

/// How long Claude Code stays open for the next message.
const IDLE: Duration = Duration::from_secs(10 * 60);

/// One program answers message after message, so its MCP servers keep what they remember. After
/// [`IDLE`] the next message starts it again with the same conversation.
async fn run_claude(session: &mut Session) -> Result<()> {
    let mut running: Option<Process> = None;
    loop {
        let prompt = match &mut running {
            Some(io) => tokio::select! {
                biased;
                prompt = session.prompt() => prompt?,
                () = idle(io) => {
                    running = None;
                    continue;
                }
            },
            None => session.prompt().await?,
        };
        let Some(prompt) = prompt else {
            return Ok(());
        };
        let resume = session.place.id;
        let kept = running
            .take()
            .and_then(|mut io| io.is_running().then_some(io));
        let mut io = match kept {
            Some(io) => io,
            None => session.spawn(
                &claude(session, resume),
                Connection::load(&session.provider)?,
            )?,
        };
        let mut reply = Reply {
            id: resume,
            ..Reply::default()
        };
        stream_claude(session, &mut io, &mut reply, prompt).await?;
        reply.id.context(UNNAMED)?;
        running = Some(io);
        session.done()?;
    }
}

/// Returns when `io` should close. Reading keeps it from waiting on a full pipe. Nobody can answer a
/// question between replies.
async fn idle(io: &mut Process) {
    let quiet = async {
        while let Ok(Some(event)) = io.read_json().await {
            if event["type"] == "control_request" {
                break;
            }
        }
    };
    let _ = tokio::time::timeout(IDLE, quiet).await;
}

async fn claude_input(io: &mut Process, content: Value, steer: bool) -> Result<String> {
    let uuid = Uuid::new_v4().to_string();
    let mut message = json!({
        "type":"user", "uuid":uuid, "parent_tool_use_id":null,
        "message":{"role":"user","content":content}
    });
    if steer {
        // "now" interrupts tools already working on the canvas.
        message["priority"] = json!("next");
    }
    io.write_json(&message).await?;
    Ok(uuid)
}

fn accepted(event: &Value, uuid: &str) -> bool {
    (event["type"] == "user" && event["uuid"] == uuid)
        || (event["type"] == "command_lifecycle"
            && event["command_uuid"] == uuid
            && event["state"] == "started")
        || event["user_message_uuid"] == uuid
        || event["user_message_uuids"]
            .as_array()
            .is_some_and(|ids| ids.iter().any(|id| id == uuid))
}

async fn stream_claude(
    session: &mut Session,
    io: &mut Process,
    reply: &mut Reply,
    prompt: Prompt,
) -> Result<()> {
    const UNCONFIRMED: &str =
        "Claude Code didn’t confirm the follow-up. Check the conversation before resending.";
    // --replay-user-messages echoes the base64 images in a single event.
    let replay_bytes = prompt
        .images
        .iter()
        .map(|image| image.data.len().div_ceil(3) * 4)
        .sum();
    claude_input(io, claude_content(prompt), false).await?;
    let mut pending = None;
    let mut steered = false;
    let mut deadline = None;
    loop {
        let next = tokio::select! {
            biased;
            event = async {
                if let Some(at) = deadline {
                    tokio::time::timeout_at(at, io.read_json_with_replay(replay_bytes)).await.context(UNCONFIRMED)?
                } else {
                    io.read_json_with_replay(replay_bytes).await
                }
            } => event?,
            Some(message) = session.steering.recv(), if pending.is_none() => {
                pending = Some(claude_input(io, Value::String(message), true).await?);
                steered = true;
                continue;
            }
            Some((id, answer)) = session.answers.recv() => {
                for (ask, input) in session.answered(&id, answer) {
                    let response = decided(&input, answer != Answer::No);
                    io.write_json(&claude_response(&ask.id, response)).await?;
                }
                continue;
            }
        };
        let event = next.context(if pending.is_some() {
            UNCONFIRMED
        } else {
            "Claude Code stopped before finishing its reply."
        })?;
        if pending.as_ref().is_some_and(|uuid| accepted(&event, uuid)) {
            session.steered();
            pending = None;
            deadline = None;
        }
        match event["type"].as_str() {
            Some("control_request") => {
                if let Some(response) = permission(session, &event) {
                    io.write_json(&response).await?;
                }
                continue;
            }
            Some("control_cancel_request") => {
                if let Some(id) = event["request_id"].as_str() {
                    session.withdraw(id);
                }
                continue;
            }
            _ => {}
        }
        if event["type"] == "result" && event["parent_tool_use_id"].is_null() {
            // Claude can finish the interrupted segment before answering the new input.
            if steered
                && matches!(
                    event["terminal_reason"].as_str(),
                    Some("aborted_streaming" | "aborted_tools")
                )
            {
                steered = false;
                continue;
            }
            if pending.is_some() && event["subtype"] == "success" && event["is_error"] != true {
                deadline = Some(tokio::time::Instant::now() + Duration::from_secs(30));
                continue;
            }
        }
        reply.claude(session, &event)?;
        if reply.complete {
            return Ok(());
        }
    }
}

/// Codex reads images from files. They go away with the conversation's folder.
fn save(session: &Session, prompt: &Prompt) -> Result<Vec<PathBuf>> {
    let save = |image: &super::picture::Encoded| {
        let path = session
            .place
            .scratch()
            .join(format!("{}.{}", Uuid::new_v4(), image.extension));
        std::fs::write(&path, &image.data).context("Couldn’t prepare the image for Codex.")?;
        Ok(path)
    };
    prompt.images.iter().map(save).collect()
}

fn claude_content(prompt: Prompt) -> Value {
    if prompt.images.is_empty() {
        return Value::String(prompt.text);
    }
    let image = |image: &super::picture::Encoded| {
        json!({"type": "image", "source": {
            "type": "base64", "media_type": image.mime, "data": image.base64(),
        }})
    };
    let mut content: Vec<_> = prompt.images.iter().map(image).collect();
    content.push(json!({"type": "text", "text": prompt.text}));
    Value::Array(content)
}

/// For one question without tools, and nothing of the user's own setup.
const CODEX_ALONE: [&str; 13] = [
    "--ignore-user-config",
    "--sandbox",
    "read-only",
    "-c",
    "features.shell_tool=false",
    "-c",
    "features.apps=false",
    "-c",
    "features.plugins=false",
    "-c",
    "features.multi_agent=false",
    "-c",
    "features.multi_agent_v2=false",
];

fn codex(
    session: &Session,
    resume: Option<Uuid>,
    images: &[PathBuf],
    connection: &Connection,
) -> Vec<String> {
    let mut args = Vec::from(["exec", "--json", "--skip-git-repo-check"].map(String::from));
    if session.once {
        args.extend(CODEX_ALONE.map(String::from));
    }
    args.extend_from_slice(&connection.args);
    if let Some(canvas) = &session.canvas {
        // Codex parses values as TOML. Quoted JSON strings and string arrays also work in TOML.
        args.extend([
            "-c".into(),
            format!(
                "mcp_servers.ink={{command={},args={},required=true}}",
                json!(canvas.command),
                json!(canvas.args)
            ),
        ]);
    } else if !session.once {
        // The user's own entry would reach the canvas this chat was not given.
        args.extend([
            "-c".into(),
            "mcp_servers.ink={command=\"ink-mcp\",enabled=false}".into(),
        ]);
    }
    if !session.provider.model.is_empty() {
        args.push(format!("--model={}", session.provider.model));
    }
    if let Some(effort) = session.provider.options.get("reasoningEffort") {
        args.extend(["-c".into(), format!("model_reasoning_effort={effort}")]);
    }
    if let Some(tier @ ("fast" | "ultrafast")) = session
        .provider
        .options
        .get("serviceTier")
        .and_then(Value::as_str)
    {
        args.extend(["-c".into(), format!("service_tier=\"{tier}\"")]);
    }
    if session.once {
        args.push("--ephemeral".into());
    }
    if resume.is_some() {
        args.push("resume".into());
    }
    args.extend(
        images
            .iter()
            .map(|path| format!("--image={}", path.display())),
    );
    if let Some(id) = resume {
        args.push(id.to_string());
    }
    args.push("-".into());
    args
}

const CLAUDE: [&str; 5] = [
    "-p",
    "--output-format",
    "stream-json",
    "--verbose",
    "--include-partial-messages",
];

/// For one question without tools, and nothing of the user's own setup.
pub(super) fn claude_args() -> Vec<String> {
    const ALONE: [&str; 8] = [
        "--tools",
        "",
        "--setting-sources",
        "",
        "--disable-slash-commands",
        "--strict-mcp-config",
        "--permission-mode",
        "dontAsk",
    ];
    CLAUDE.into_iter().chain(ALONE).map(String::from).collect()
}

/// Claude Code's tools that need a screen Ink doesn't have, or work after the reply ended.
const NOT_IN_CHAT: &str =
    "AskUserQuestion,EnterPlanMode,ExitPlanMode,ScheduleWakeup,CronCreate,Monitor";

fn claude(session: &Session, resume: Option<Uuid>) -> Vec<String> {
    let mut args = if session.once {
        claude_args()
    } else {
        let mut args: Vec<_> = CLAUDE.map(String::from).into();
        let mut without = NOT_IN_CHAT.to_owned();
        if session.canvas.is_none() {
            // The user's own entry would reach the canvas this chat was not given.
            without.push_str(",mcp__ink");
        }
        args.extend([
            "--permission-prompt-tool".into(),
            "stdio".into(),
            "--disallowedTools".into(),
            without,
        ]);
        args
    };
    args.extend([
        "--input-format".into(),
        "stream-json".into(),
        "--replay-user-messages".into(),
    ]);
    if let Some(canvas) = &session.canvas {
        // It replaces an entry of the user's with the same name. Without `alwaysLoad`, the agent
        // would have to search for Ink's tools before it sees them.
        let config = json!({"mcpServers": {"ink": {
            "command": canvas.command, "args": canvas.args, "alwaysLoad": true,
        }}});
        args.extend([
            "--mcp-config".into(),
            config.to_string(),
            "--allowedTools".into(),
            "mcp__ink__*".into(),
        ]);
    }
    let options = &session.provider.options;
    if !session.provider.model.is_empty() {
        let window = match options.get("contextWindow").and_then(Value::as_str) {
            Some("1m") => "[1m]",
            _ => "",
        };
        args.push(format!("--model={}{window}", session.provider.model));
    }
    let mut settings = serde_json::Map::new();
    for (option, setting) in [
        ("fastMode", "fastMode"),
        ("thinking", "alwaysThinkingEnabled"),
    ] {
        if let Some(on) = options.get(option).filter(|on| on.is_boolean()) {
            settings.insert(setting.into(), on.clone());
        }
    }
    if let Some(effort) = options.get("effort").and_then(Value::as_str) {
        args.push(format!("--effort={effort}"));
    }
    if !settings.is_empty() {
        args.extend(["--settings".into(), Value::Object(settings).to_string()]);
    }
    if session.once {
        args.push("--no-session-persistence".into());
    }
    if let Some(id) = resume {
        args.extend(["--resume".into(), id.to_string()]);
    }
    args
}

/// Shows the user what Claude Code wants to do. Returns the response when there is nothing to
/// ask.
fn permission(session: &mut Session, event: &Value) -> Option<Value> {
    let id = event["request_id"].as_str()?;
    let request = &event["request"];
    if request["subtype"] != "can_use_tool" {
        return Some(json!({"type": "control_response", "response": {
            "subtype": "error", "request_id": id, "error": "Ink does not support this request.",
        }}));
    }
    let input = &request["input"];
    let kind = Kind::of(request["tool_name"].as_str().unwrap_or("Tool"));
    if session.allows(&kind) {
        return Some(claude_response(id, decided(input, true)));
    }
    session.ask(Ask::new(id, kind, input), input.clone());
    None
}

fn claude_response(id: &str, response: Value) -> Value {
    json!({"type": "control_response", "response": {
        "subtype": "success", "request_id": id, "response": response,
    }})
}

fn decided(input: &Value, allow: bool) -> Value {
    if allow {
        json!({"behavior": "allow", "updatedInput": input})
    } else {
        json!({"behavior": "deny", "message": "The user did not allow this. Continue without it, or say what you need it for."})
    }
}

/// The tool whose program Ink can show while it is written.
const PROGRAM: &str = "mcp__ink__execute";
/// A program longer than this is not drawn before it runs.
const MAX_PROGRAM: usize = 512 * 1024;

#[derive(Default)]
struct Reply {
    id: Option<Uuid>,
    complete: bool,
    wrote: bool,
    streaming: bool,
    /// Claude's last error was about signing in.
    signed_out: bool,
    /// Canvas programs being written in this message: the call and its arguments so far, by the
    /// index of the block.
    writing: HashMap<u64, (String, String)>,
}

impl Reply {
    fn identify(&mut self, session: &mut Session, value: &Value) -> Result<()> {
        let id = value
            .as_str()
            .and_then(|s| Uuid::parse_str(s).ok())
            .context("The provider returned an invalid conversation ID.")?;
        ensure!(
            self.id.is_none_or(|old| old == id),
            "The provider switched conversations."
        );
        self.id = Some(id);
        session.remember(Some(id));
        Ok(())
    }

    fn text(&mut self, session: &mut Session, text: &Value) -> Result<()> {
        if let Some(text) = text.as_str().filter(|s| !s.is_empty()) {
            if self.wrote && !self.streaming {
                session.text("\n\n")?;
            }
            session.text(text)?;
            self.wrote = true;
        }
        Ok(())
    }

    fn codex(&mut self, session: &mut Session, event: &Value) -> Result<()> {
        match event["type"].as_str() {
            Some("thread.started") => {
                self.identify(session, &event["thread_id"])?;
            }
            Some("item.started" | "item.updated" | "item.completed") => {
                let item = &event["item"];
                let finished = event["type"] == "item.completed";
                match item["type"].as_str() {
                    Some("agent_message") if finished => self.text(session, &item["text"])?,
                    Some("todo_list") => session.plan(&item["items"]),
                    Some("collab_tool_call") => codex_agents(session, item),
                    Some("mcp_tool_call" | "command_execution" | "web_search" | "file_change") => {
                        codex_tool(session, item, finished);
                    }
                    _ => {}
                }
            }
            Some("turn.completed") => {
                self.complete = true;
                record_usage(session, event);
            }
            Some("turn.failed") => {
                let reason = event["error"]["message"].as_str().unwrap_or_default();
                bail!(failure(session, reason, reason.contains("sign in again")))
            }
            _ => {}
        }
        Ok(())
    }

    fn claude(&mut self, session: &mut Session, event: &Value) -> Result<()> {
        let parent = &event["parent_tool_use_id"];
        if parent.is_null() && !event["session_id"].is_null() {
            self.identify(session, &event["session_id"])?;
        }
        match event["type"].as_str() {
            Some("system")
                if event["subtype"] == "init" && session.canvas.is_some() && parent.is_null() =>
            {
                if let Some(servers) = event["mcp_servers"].as_array() {
                    ensure!(
                        servers.iter().any(
                            |server| server["name"] == "ink" && server["status"] == "connected"
                        ),
                        "Claude Code could not connect to Ink. Check the Ink MCP adapter."
                    );
                }
            }
            Some("system") if event["subtype"] == "compact_boundary" && parent.is_null() => {
                let metadata = &event["compact_metadata"];
                session.usage(Usage {
                    compacted_from: metadata["pre_tokens"].as_u64(),
                    context_used: metadata["post_tokens"].as_u64(),
                    ..Usage::default()
                });
            }
            Some("system") => claude_task(session, event),
            Some("rate_limit_event") if parent.is_null() => {
                claude_quota(session, &event["rate_limit_info"]);
            }
            Some("assistant") if !event["error"].is_null() && parent.is_null() => {
                self.signed_out = event["error"] == "authentication_failed";
                claude_quota(session, &event["api_error_params"]["rate_limit_info"]);
            }
            Some("stream_event") => {
                let part = &event["event"];
                match part["type"].as_str() {
                    Some("content_block_start") if part["content_block"]["type"] == "tool_use" => {
                        let block = &part["content_block"];
                        claude_call(session, block, parent);
                        if parent.is_null()
                            && block["name"] == PROGRAM
                            && let (Some(index), Some(id)) =
                                (part["index"].as_u64(), identifier(&block["id"]))
                        {
                            self.writing.insert(index, (id.to_owned(), String::new()));
                        }
                    }
                    _ if !parent.is_null() => {}
                    Some("message_start") => {
                        self.streaming = false;
                        self.writing.clear();
                    }
                    Some("content_block_delta") if part["delta"]["type"] == "input_json_delta" => {
                        if let Some((call, text)) = part["index"]
                            .as_u64()
                            .and_then(|index| self.writing.get_mut(&index))
                            && let Some(more) = part["delta"]["partial_json"].as_str()
                            && text.len() + more.len() <= MAX_PROGRAM
                        {
                            text.push_str(more);
                            session.draft(call, text);
                        }
                    }
                    Some("content_block_stop") => {
                        if let Some(index) = part["index"].as_u64() {
                            self.writing.remove(&index);
                        }
                    }
                    Some("content_block_delta") if part["delta"]["type"] == "text_delta" => {
                        self.text(session, &part["delta"]["text"])?;
                        self.streaming = true;
                    }
                    _ => {}
                }
            }
            // Claude repeats streamed text in assistant snapshots and in its final result.
            Some("assistant")
                if event["error"].is_null() && event["message"]["model"] != "<synthetic>" =>
            {
                if let Some(blocks) = event["message"]["content"].as_array() {
                    for block in blocks {
                        match block["type"].as_str() {
                            Some("tool_use") => claude_call(session, block, parent),
                            Some("text") if !parent.is_null() => {
                                session.agent(parent, |run| run.output = detail(&block["text"]));
                            }
                            Some("text") if !self.streaming => {
                                self.text(session, &block["text"])?
                            }
                            _ => {}
                        }
                    }
                }
            }
            Some("user") => {
                if let Some(blocks) = event["message"]["content"].as_array() {
                    for block in blocks.iter().filter(|block| block["type"] == "tool_result") {
                        claude_result(session, block, parent);
                    }
                }
            }
            Some("result") if parent.is_null() => {
                if event["subtype"] != "success" || event["is_error"] == true {
                    let reason = match event["result"].as_str() {
                        Some(text) => text.to_owned(),
                        None => {
                            let errors = event["errors"].as_array().into_iter().flatten();
                            let errors: Vec<_> = errors.filter_map(Value::as_str).collect();
                            errors.join("\n")
                        }
                    };
                    // Claude Code cleans up old conversations. Asking for one again would fail
                    // forever.
                    if reason.contains("No conversation found") {
                        session.remember(None);
                        bail!(
                            "This conversation can’t be continued. Send the message again to start a new one."
                        );
                    }
                    // A rejected API key is also an authentication failure, and signing in doesn't
                    // replace it.
                    let signed_out =
                        self.signed_out && reason.to_ascii_lowercase().contains("login");
                    bail!(failure(session, &reason, signed_out));
                }
                if !self.wrote {
                    self.text(session, &event["result"])?;
                }
                record_usage(session, event);
                self.complete = true;
            }
            _ => {}
        }
        Ok(())
    }
}

fn failure(session: &Session, reason: &str, signed_out: bool) -> String {
    let (program, login, command, variable) = match session.provider.driver {
        Driver::Codex => ("Codex", "Codex", "codex login", "CODEX_HOME"),
        _ => (
            "Claude Code",
            "Claude",
            "claude auth login",
            "CLAUDE_CONFIG_DIR",
        ),
    };
    if signed_out {
        let place = match &session.provider.home {
            Some(home) if home.custom => {
                format!(" with {variable} set to {}", home.path.display())
            }
            _ => String::new(),
        };
        return format!(
            "Your {login} login is missing or expired. Run {command} in a terminal{place}, then retry."
        );
    }
    let reason = detail(&reason.trim().into());
    // `detail` hides the whole text when it quotes a key.
    if reason.is_empty() || reason == "[omitted]" {
        format!("{program} could not finish. Check your model and {login} login.")
    } else {
        reason
    }
}

fn claude_quota(session: &mut Session, info: &Value) {
    session.usage(Usage {
        quota_reset_at: info["resetsAt"].as_u64().filter(|n| *n > 0),
        quota_used_percent: info["utilization"]
            .as_f64()
            .filter(|n| (0.0..=1.0).contains(n))
            .map(|n| (n * 100.0).round() as u8),
        ..Usage::default()
    });
}

fn record_usage(session: &mut Session, event: &Value) {
    let usage = &event["usage"];
    let model = event["modelUsage"]
        .as_object()
        .filter(|models| models.len() == 1)
        .and_then(|models| models.values().next());
    session.usage(Usage {
        input: usage["input_tokens"].as_u64(),
        output: usage["output_tokens"].as_u64(),
        context_used: usage["context_used"].as_u64(),
        context_size: usage["context_window"]
            .as_u64()
            .or_else(|| model.and_then(|m| m["contextWindow"].as_u64())),
        ..Usage::default()
    });
}

fn codex_tool(session: &mut Session, item: &Value, finished: bool) {
    let (name, input, result) = match item["type"].as_str() {
        Some("mcp_tool_call") => (
            item["tool"].as_str().unwrap_or("MCP"),
            &item["arguments"],
            &item["result"],
        ),
        Some("command_execution") => ("Command", &item["command"], &item["aggregated_output"]),
        Some("web_search") => ("Web search", &item["query"], &item["action"]),
        Some("file_change") => ("File change", &item["changes"], &Value::Null),
        _ => return,
    };
    session.tool(&item["id"], |call| {
        call.name = title(name);
        if !input.is_null() {
            call.input = detail(input);
        }
        call.status = if !item["error"].is_null()
            || result["isError"] == true
            || item["exit_code"].as_i64().is_some_and(|code| code != 0)
        {
            Status::Failed
        } else {
            Status::parse(&item["status"]).unwrap_or(if finished {
                Status::Completed
            } else {
                Status::Running
            })
        };
        if !item["error"].is_null() {
            call.output = detail(&item["error"]);
        } else if !result.is_null() {
            call.output = detail(result);
        }
        call.duration_ms = item["duration_ms"].as_u64().or(call.duration_ms);
    });
}

fn codex_agents(session: &mut Session, item: &Value) {
    let Some(receivers) = item["receiver_thread_ids"].as_array() else {
        return;
    };
    let parent = identifier(&item["sender_thread_id"]).filter(|id| session.activity.has_agent(id));
    for id in receivers {
        let Some(key) = identifier(id) else { continue };
        let state = &item["agents_states"][key];
        session.agent(id, |run| {
            if item["tool"] == "spawn_agent" {
                run.parent = parent.map(str::to_owned);
                if !item["prompt"].is_null() {
                    run.task = detail(&item["prompt"]);
                }
            }
            if let Some(name) = state["nickname"].as_str() {
                run.name = title(name);
            }
            if let Some(status) = Status::parse(&state["status"]) {
                run.status = status;
            } else if item["tool"] == "spawn_agent" && item["status"] == "failed" {
                run.status = Status::Failed;
            }
            if !state["message"].is_null() {
                run.output = detail(&state["message"]);
            }
        });
    }
}

fn claude_call(session: &mut Session, block: &Value, parent: &Value) {
    let Some(name) = block["name"].as_str() else {
        return;
    };
    let input = &block["input"];
    if matches!(name, "Agent" | "Task") {
        session.agent(&block["id"], |run| {
            run.parent = identifier(parent).map(str::to_owned);
            if let Some(name) = input["name"]
                .as_str()
                .or_else(|| input["subagent_type"].as_str())
            {
                run.name = title(name);
            }
            if !input["description"].is_null() {
                run.task = detail(&input["description"]);
            } else if !input["prompt"].is_null() {
                run.task = detail(&input["prompt"]);
            }
        });
    } else {
        if name == "TodoWrite" && parent.is_null() {
            session.plan(&input["todos"]);
        }
        session.tool(&block["id"], |call| {
            call.parent = identifier(parent).map(str::to_owned);
            call.name = title(name.strip_prefix("mcp__ink__").unwrap_or(name));
            call.input = detail(input);
        });
    }
}

fn claude_result(session: &mut Session, block: &Value, parent: &Value) {
    let id = &block["tool_use_id"];
    let status = if block["is_error"] == true {
        Status::Failed
    } else {
        Status::Completed
    };
    if identifier(id).is_some_and(|key| session.activity.has_agent(key)) {
        session.agent(id, |run| {
            run.status = status;
            run.output = detail(&block["content"]);
        });
    } else {
        session.tool(id, |call| {
            call.parent = identifier(parent).map(str::to_owned);
            call.status = status;
            call.output = detail(&block["content"]);
            call.duration_ms = block["duration_ms"].as_u64();
        });
    }
    if let Some(call) = identifier(id) {
        session.draft_done(call);
    }
}

fn claude_task(session: &mut Session, event: &Value) {
    let id = &event["tool_use_id"];
    if event["task_type"] != "local_agent"
        && !identifier(id).is_some_and(|key| session.activity.has_agent(key))
    {
        return;
    }
    session.agent(id, |run| {
        if let Some(description) = event["description"].as_str() {
            run.task = title(description);
        }
        if let Some(status) = Status::parse(&event["status"]) {
            run.status = status;
        }
        if !event["summary"].is_null() {
            run.output = detail(&event["summary"]);
        }
    });
}
