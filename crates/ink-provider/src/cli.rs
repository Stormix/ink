use anyhow::{Context, Result, bail, ensure};
use serde_json::{Value, json};
use uuid::Uuid;

use super::{Driver, Session};

pub(super) async fn run(session: &mut Session) -> Result<()> {
    let mut resume = None;
    while let Some(prompt) = session.prompt().await {
        let args = match session.provider.driver {
            Driver::Codex => codex(session, resume),
            Driver::Claude => claude(session, resume),
            Driver::Acp | Driver::T3 => unreachable!(),
        };
        let mut io = session.spawn(&args)?;
        io.write(prompt.as_bytes()).await?;
        io.close_input();

        let mut reply = Reply {
            id: resume,
            ..Reply::default()
        };
        while let Some(event) = io.read_json().await? {
            match session.provider.driver {
                Driver::Codex => reply.codex(session, &event)?,
                Driver::Claude => reply.claude(session, &event)?,
                Driver::Acp | Driver::T3 => unreachable!(),
            }
        }
        io.finish().await?;
        ensure!(
            reply.complete,
            "The provider stopped before finishing its reply."
        );
        resume = Some(
            reply
                .id
                .context("The provider did not return a conversation ID.")?,
        );
        session.done()?;
    }
    Ok(())
}

fn codex(session: &Session, resume: Option<Uuid>) -> Vec<String> {
    let mut args = Vec::from(
        [
            "exec",
            "--json",
            "--skip-git-repo-check",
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
        ]
        .map(String::from),
    );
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
    }
    if !session.provider.model.is_empty() {
        args.push(format!("--model={}", session.provider.model));
    }
    if let Some(id) = resume {
        args.extend(["resume".into(), id.to_string()]);
    }
    args.push("-".into());
    args
}

fn claude(session: &Session, resume: Option<Uuid>) -> Vec<String> {
    let mut args = Vec::from(
        [
            "-p",
            "--output-format",
            "stream-json",
            "--verbose",
            "--include-partial-messages",
            "--tools",
            "",
            "--setting-sources",
            "",
            "--disable-slash-commands",
            "--strict-mcp-config",
            "--permission-mode",
            "dontAsk",
        ]
        .map(String::from),
    );
    if let Some(canvas) = &session.canvas {
        let config =
            json!({"mcpServers": {"ink": {"command": canvas.command, "args": canvas.args}}});
        args.extend([
            "--mcp-config".into(),
            config.to_string(),
            "--allowedTools".into(),
            "mcp__ink__*".into(),
        ]);
    }
    if !session.provider.model.is_empty() {
        args.push(format!("--model={}", session.provider.model));
    }
    if let Some(id) = resume {
        args.extend(["--resume".into(), id.to_string()]);
    }
    args
}

#[derive(Default)]
struct Reply {
    id: Option<Uuid>,
    complete: bool,
    wrote: bool,
    streaming: bool,
}

impl Reply {
    fn identify(&mut self, value: &Value) -> Result<()> {
        let id = value
            .as_str()
            .and_then(|s| Uuid::parse_str(s).ok())
            .context("The provider returned an invalid conversation ID.")?;
        ensure!(
            self.id.is_none_or(|old| old == id),
            "The provider switched conversations."
        );
        self.id = Some(id);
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
            Some("thread.started") => self.identify(&event["thread_id"])?,
            Some("item.completed") if event["item"]["type"] == "agent_message" => {
                self.text(session, &event["item"]["text"])?;
            }
            Some("turn.completed") => self.complete = true,
            Some("turn.failed") => {
                bail!("Codex could not finish. Check your model and Codex login.")
            }
            _ => {}
        }
        Ok(())
    }

    fn claude(&mut self, session: &mut Session, event: &Value) -> Result<()> {
        if !event["parent_tool_use_id"].is_null() {
            return Ok(());
        }
        if !event["session_id"].is_null() {
            self.identify(&event["session_id"])?;
        }
        match event["type"].as_str() {
            Some("system") if event["subtype"] == "init" && session.canvas.is_some() => {
                if let Some(servers) = event["mcp_servers"].as_array() {
                    ensure!(
                        servers.iter().any(
                            |server| server["name"] == "ink" && server["status"] == "connected"
                        ),
                        "Claude Code could not connect to Ink. Check the Ink MCP adapter."
                    );
                }
            }
            Some("stream_event") => {
                let part = &event["event"];
                match part["type"].as_str() {
                    Some("message_start") => self.streaming = false,
                    Some("content_block_delta") if part["delta"]["type"] == "text_delta" => {
                        self.text(session, &part["delta"]["text"])?;
                        self.streaming = true;
                    }
                    _ => {}
                }
            }
            // Claude repeats streamed text in assistant snapshots and in its final result.
            Some("assistant")
                if !self.streaming
                    && event["error"].is_null()
                    && event["message"]["model"] != "<synthetic>" =>
            {
                if let Some(blocks) = event["message"]["content"].as_array() {
                    for block in blocks.iter().filter(|block| block["type"] == "text") {
                        self.text(session, &block["text"])?;
                    }
                }
            }
            Some("result") => {
                ensure!(
                    event["subtype"] == "success" && event["is_error"] != true,
                    "Claude Code could not finish. Check your model and Claude login."
                );
                if !self.wrote {
                    self.text(session, &event["result"])?;
                }
                self.complete = true;
            }
            _ => {}
        }
        Ok(())
    }
}
