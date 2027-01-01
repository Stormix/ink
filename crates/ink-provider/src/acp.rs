//! One ACP v1 agent process and session per conversation.

use std::time::Duration;

use anyhow::{Context, Result, bail, ensure};
use serde_json::{Value, json};
use tokio::time::timeout;

use super::activity::{detail, identifier, title};
use super::{Answer, Ask, Kind, Process, Session, Status, Usage, models::Model};

struct Agent {
    io: Process,
    id: u64,
    sees_images: bool,
}

pub(super) async fn run(session: &mut Session) -> Result<()> {
    let mut agent = Agent {
        io: session.spawn(&session.provider.args, Default::default())?,
        id: 0,
        sees_images: false,
    };
    let id = timeout(Duration::from_secs(60), agent.start(session))
        .await
        .context("ACP setup timed out. Check the command, arguments and sign-in.")??;
    loop {
        let prompt = tokio::select! {
            prompt = session.prompt() => match prompt? {
                Some(prompt) => prompt,
                None => return Ok(()),
            },
            frame = agent.io.read_json() => {
                agent.incoming(&message(frame?)?, None).await?;
                continue;
            }
        };
        ensure!(
            prompt.images.is_empty() || agent.sees_images,
            "This agent can’t read images. Remove them or choose another provider."
        );
        let mut content = vec![json!({"type": "text", "text": prompt.text})];
        content.extend(
            prompt.images.iter().map(
                |image| json!({"type": "image", "mimeType": image.mime, "data": image.base64()}),
            ),
        );
        let params = json!({"sessionId": id, "prompt": content});
        let result = agent
            .request("session/prompt", params, Some(session))
            .await?;
        session.usage(Usage {
            input: result["usage"]["inputTokens"].as_u64(),
            output: result["usage"]["outputTokens"].as_u64(),
            ..Usage::default()
        });
        match result["stopReason"].as_str() {
            Some("end_turn") => session.done()?,
            Some("cancelled") => bail!("The ACP agent cancelled this turn."),
            Some("refusal") => bail!("The ACP agent declined this request."),
            Some("max_tokens" | "max_turn_requests") => {
                bail!("The ACP agent reached its turn limit.")
            }
            _ => bail!("The ACP agent did not confirm the end of this turn."),
        }
    }
}

pub(super) async fn models(io: Process, cwd: &std::path::Path) -> Result<Vec<Model>> {
    let mut agent = Agent {
        io,
        id: 0,
        sees_images: false,
    };
    let setup = agent.setup(cwd, json!([])).await?;
    let mut models = Vec::new();
    if let Some(option) = model_option(&setup) {
        for group in entries(&option["options"]) {
            for entry in std::iter::once(group).chain(entries(&group["options"])) {
                if let Some(id) = entry["value"].as_str() {
                    models.push(Model::named(id, entry["name"].as_str().unwrap_or(id)));
                }
            }
        }
    } else {
        for entry in entries(&setup["models"]["availableModels"]) {
            if let Some(id) = entry["modelId"].as_str() {
                models.push(Model::named(id, entry["name"].as_str().unwrap_or(id)));
            }
        }
    }
    Ok(models)
}

fn model_option(setup: &Value) -> Option<&Value> {
    entries(&setup["configOptions"]).find(|o| o["category"] == "model" && o["type"] == "select")
}

impl Agent {
    async fn setup(&mut self, cwd: &std::path::Path, servers: Value) -> Result<Value> {
        let hello = json!({
            "protocolVersion": 1,
            "clientCapabilities": {},
            "clientInfo": {"name": "ink", "version": env!("CARGO_PKG_VERSION")},
        });
        let agent = self.request("initialize", hello, None).await?;
        ensure!(
            agent["protocolVersion"] == 1,
            "This agent needs to support ACP v1."
        );
        self.sees_images = agent["agentCapabilities"]["promptCapabilities"]["image"] == true;

        let cwd = cwd
            .to_str()
            .context("ACP needs a UTF-8 working directory.")?;
        self.request(
            "session/new",
            json!({"cwd": cwd, "mcpServers": servers}),
            None,
        )
        .await
    }

    async fn start(&mut self, session: &Session) -> Result<String> {
        // ACP v1 requires stdio MCP support even when mcpCapabilities is absent.
        let servers = match &session.canvas {
            Some(canvas) => json!([{
                "name": "ink", "command": canvas.command, "args": canvas.args, "env": [],
            }]),
            None => json!([]),
        };
        let setup = self.setup(session.folder(), servers).await?;
        let id = setup["sessionId"]
            .as_str()
            .filter(|s| !s.is_empty())
            .context("The ACP agent did not return a session ID.")?;
        let model = session.provider.model.trim();
        if !model.is_empty() {
            self.select_model(id, &setup, model).await?;
        }
        Ok(id.to_owned())
    }

    async fn select_model(&mut self, id: &str, setup: &Value, model: &str) -> Result<()> {
        const MISSING: &str =
            "The ACP agent did not offer this model. Choose its default in the model picker.";
        if let Some(option) = model_option(setup) {
            if option["currentValue"] == model {
                return Ok(());
            }
            let offered = entries(&option["options"]).any(|o| {
                o["value"] == model || entries(&o["options"]).any(|item| item["value"] == model)
            });
            ensure!(offered, MISSING);
            let key = option["id"]
                .as_str()
                .context("Missing ACP model option ID.")?;
            let params = json!({"sessionId": id, "configId": key, "value": model});
            let updated = self
                .request("session/set_config_option", params, None)
                .await?;
            ensure!(
                entries(&updated["configOptions"])
                    .any(|o| o["id"] == key && o["currentValue"] == model),
                "The ACP agent did not confirm the selected model."
            );
        } else {
            // Older v1 agents advertise a dedicated model selector.
            let models = &setup["models"];
            if models["currentModelId"] == model {
                return Ok(());
            }
            ensure!(
                entries(&models["availableModels"]).any(|m| m["modelId"] == model),
                MISSING
            );
            let params = json!({"sessionId": id, "modelId": model});
            self.request("session/set_model", params, None).await?;
        }
        Ok(())
    }

    async fn request(
        &mut self,
        method: &str,
        params: Value,
        mut reply: Option<&mut Session>,
    ) -> Result<Value> {
        self.id += 1;
        self.io
            .write_json(&json!({
                "jsonrpc": "2.0", "id": self.id, "method": method, "params": params,
            }))
            .await?;
        loop {
            let next = match reply.as_deref_mut() {
                Some(session) => tokio::select! {
                    biased;
                    Some((id, answer)) = session.answers.recv() => {
                        for (_, request) in session.answered(&id, answer) {
                            self.io.write_json(&permission(&request, answer)).await?;
                        }
                        continue;
                    }
                    frame = self.io.read_json() => frame?,
                },
                None => self.io.read_json().await?,
            };
            let mut frame = message(next)?;
            if frame.get("method").is_some() {
                let target = reply.as_deref_mut().map(|s| (&params["sessionId"], s));
                self.incoming(&frame, target).await?;
                continue;
            }
            ensure!(
                frame["id"] == self.id,
                "Unexpected ACP reply ID during {method}."
            );
            if let Some(error) = frame.get("error") {
                if error["code"] == -32000 {
                    bail!("Sign in to the ACP agent outside Ink, then try again.");
                }
                bail!("The ACP agent rejected {method}. Check its settings and sign-in.");
            }
            ensure!(
                frame["result"].is_object(),
                "Invalid ACP result for {method}."
            );
            return Ok(frame["result"].take());
        }
    }

    async fn incoming(
        &mut self,
        frame: &Value,
        target: Option<(&Value, &mut Session)>,
    ) -> Result<()> {
        let method = frame["method"]
            .as_str()
            .context("Unexpected ACP message.")?;
        if let Some(id) = frame.get("id") {
            ensure!(id.is_string() || id.is_number(), "Invalid ACP request ID.");
            let response = if method == "session/request_permission" {
                if let Some((_, session)) = target {
                    let call = &frame["params"]["toolCall"];
                    let kind = match call["kind"].as_str() {
                        Some("execute") => Kind::Command,
                        Some("edit" | "delete" | "move") => Kind::Files,
                        Some("fetch") => Kind::Page,
                        _ => Kind::Tool(call["title"].as_str().map_or("Tool".into(), title)),
                    };
                    if session.allows(&kind) {
                        return self.io.write_json(&permission(frame, Answer::Once)).await;
                    }
                    let input = match &call["rawInput"] {
                        Value::Null => &call["content"],
                        input => input,
                    };
                    session.ask(Ask::new(&id.to_string(), kind, input), frame.clone());
                    return Ok(());
                }
                json!({"jsonrpc": "2.0", "id": id, "result": {"outcome": {"outcome": "cancelled"}}})
            } else {
                json!({"jsonrpc": "2.0", "id": id, "error": {"code": -32601, "message": "Method not found"}})
            };
            return self.io.write_json(&response).await;
        }

        let params = &frame["params"];
        let update = &params["update"];
        if method == "session/update"
            && let Some((id, session)) = target
            && &params["sessionId"] == id
        {
            match update["sessionUpdate"].as_str() {
                Some("agent_message_chunk") if update["content"]["type"] == "text" => {
                    let text = update["content"]["text"]
                        .as_str()
                        .context("Invalid ACP text chunk.")?;
                    session.text(text)?;
                }
                Some("plan") => session.plan(&update["entries"]),
                Some("tool_call" | "tool_call_update") => tool_call(session, update),
                Some("usage_update") => session.usage(Usage {
                    context_used: update["used"].as_u64(),
                    context_size: update["size"].as_u64(),
                    ..Usage::default()
                }),
                _ => {}
            }
        }
        Ok(())
    }
}

/// Answers a permission request for this one call. Ink remembers [`Answer::Always`] itself, because
/// an agent could keep it longer than the conversation.
fn permission(request: &Value, answer: Answer) -> Value {
    let kind = match answer {
        Answer::Once | Answer::Always => "allow_once",
        Answer::No => "reject_once",
    };
    let option = entries(&request["params"]["options"]).find(|option| option["kind"] == kind);
    let outcome = match option {
        Some(option) => json!({"outcome": "selected", "optionId": option["optionId"]}),
        None => json!({"outcome": "cancelled"}),
    };
    json!({"jsonrpc": "2.0", "id": request["id"], "result": {"outcome": outcome}})
}

fn tool_call(session: &mut Session, update: &Value) {
    let id = &update["toolCallId"];
    let name = update["title"].as_str().map(title);
    let status = Status::parse(&update["status"]);
    let input = &update["rawInput"];
    let output = if update["rawOutput"].is_null() {
        &update["content"]
    } else {
        &update["rawOutput"]
    };
    if matches!(update["kind"].as_str(), Some("agent" | "task"))
        || identifier(id).is_some_and(|id| session.activity.has_agent(id))
    {
        session.agent(id, |run| {
            if let Some(name) = name {
                run.name = name;
            }
            if !input.is_null() {
                run.task = detail(input);
            }
            if !output.is_null() {
                run.output = detail(output);
            }
            run.status = status.unwrap_or(run.status);
        });
    } else {
        session.tool(id, |call| {
            if let Some(name) = name {
                call.name = name;
            }
            if !input.is_null() {
                call.input = detail(input);
            }
            if !output.is_null() {
                call.output = detail(output);
            }
            call.status = status.unwrap_or(call.status);
            call.duration_ms = update["durationMs"].as_u64().or(call.duration_ms);
        });
    }
}

fn message(frame: Option<Value>) -> Result<Value> {
    let frame = frame.context("The ACP agent disconnected. Check its command and sign-in.")?;
    ensure!(
        frame["jsonrpc"] == "2.0"
            && (frame.get("method").is_none()
                || (frame.get("result").is_none() && frame.get("error").is_none())),
        "Expected an ACP JSON-RPC message."
    );
    Ok(frame)
}

fn entries(values: &Value) -> impl Iterator<Item = &Value> {
    values.as_array().into_iter().flatten()
}
