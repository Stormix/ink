//! A private stdio connection to the tab's Ink adapter. T3 only receives tool results.

use std::path::Path;
use std::time::Duration;

use anyhow::{Context, Result, ensure};
use serde_json::{Value, json};
use tokio::time::timeout;

use crate::{Canvas, Process};

const PROTOCOL: &str = "2025-06-18";
const INVALID: &str = "Unexpected reply from the Ink canvas adapter.";
const UNAVAILABLE: &str = "Canvas access for this tab is unavailable. Start a new chat.";
const MAX_TEXT: usize = 32 * 1024;

pub(super) struct Bridge {
    io: Process,
    id: u64,
    document: String,
    pub(super) actions: super::actions::Actions,
    /// The chat can edit, not only inspect.
    pub(super) edits: bool,
}

impl Bridge {
    pub(super) async fn start(canvas: &Canvas, cwd: &Path) -> Result<Self> {
        let (options, rest) = canvas.args.as_chunks::<2>();
        ensure!(rest.is_empty(), UNAVAILABLE);
        let mut grant = None;
        let mut scoped = false;
        let mut edits = false;
        for [key, value] in options {
            match key.as_str() {
                "--only-pipe" if !scoped && !value.is_empty() => scoped = true,
                "--chat-grant" if grant.is_none() && !value.is_empty() => {
                    grant = Some(value.clone());
                }
                "--chat-access" if value == "edit" => edits = true,
                "--pipe" | "--name" | "--workspace" | "--skills" | "--without-skill" => {}
                _ => anyhow::bail!(UNAVAILABLE),
            }
        }
        ensure!(scoped && grant.is_some(), UNAVAILABLE);
        let io = Process::start(&canvas.command, &canvas.args, cwd, grant)
            .context("Couldn’t start the Ink canvas adapter.")?;
        let mut bridge = Self {
            io,
            id: 0,
            document: String::new(),
            actions: Default::default(),
            edits,
        };
        timeout(Duration::from_secs(15), bridge.initialize())
            .await
            .context("The Ink canvas adapter took too long to start.")??;
        Ok(bridge)
    }

    async fn initialize(&mut self) -> Result<()> {
        let init = self
            .request(
                "initialize",
                json!({
                    "protocolVersion": PROTOCOL,
                    "capabilities": {},
                    "clientInfo": {"name": "Ink chat", "version": env!("CARGO_PKG_VERSION")}
                }),
            )
            .await?;
        ensure!(
            init["protocolVersion"] == PROTOCOL && init["serverInfo"]["name"] == "ink",
            INVALID
        );
        self.io
            .write_json(&json!({"jsonrpc":"2.0", "method":"notifications/initialized"}))
            .await?;

        // A scoped adapter must resolve exactly one owner before any script can run.
        let list = self.tool("get_state", json!({})).await?;
        let state: Value = serde_json::from_str(&list).context(INVALID)?;
        let documents = state["documents"].as_array().context(UNAVAILABLE)?;
        ensure!(
            documents.len() == 1 && documents[0]["ambiguous"] != true,
            UNAVAILABLE
        );
        self.document = documents[0]["document_id"]
            .as_str()
            .filter(|id| !id.is_empty())
            .context(UNAVAILABLE)?
            .to_owned();
        Ok(())
    }

    pub(super) async fn call(&mut self, name: &str, mut args: Value) -> Result<String> {
        ensure!(
            matches!(name, "get_state" | "search" | "execute" | "read_skill"),
            "This tool is unavailable in Ink chat."
        );
        ensure!(args.is_object(), "Ink tool arguments must be an object.");
        if matches!(name, "get_state" | "execute") {
            ensure!(
                args["document_id"].is_null() || args["document_id"] == self.document,
                "This chat can only use the original Ink document."
            );
            args["document_id"] = json!(self.document);
        }
        let mut text = timeout(Duration::from_secs(95), self.tool(name, args))
            .await
            .context("The Ink canvas tool timed out. Check the tab before retrying.")??;
        if name == "execute" {
            if let Ok(result) = serde_json::from_str::<Value>(&text) {
                if result["committed"] == true {
                    self.actions.inspected = result["change"]["revision"].as_u64();
                } else if result["dry_run"] == true {
                    self.actions.inspected = result["read_revision"].as_u64();
                }
            }
        }
        if name == "get_state" {
            let mut state: Value = serde_json::from_str(&text).context(INVALID)?;
            if let Some(revision) = state["revision"].as_u64() {
                self.actions.inspected = Some(revision);
            }
            let fields = state.as_object_mut().context(INVALID)?;
            for key in ["file", "copy_folders", "libraries", "library_files"] {
                fields.remove(key);
            }
            text = state.to_string();
        }
        if text.len() > MAX_TEXT {
            const NOTE: &str = "\n[Ink truncated this result. Request fewer fields.]";
            text.truncate(text.floor_char_boundary(MAX_TEXT - NOTE.len()));
            text.push_str(NOTE);
        }
        Ok(text)
    }

    async fn tool(&mut self, name: &str, arguments: Value) -> Result<String> {
        let response = self
            .request("tools/call", json!({"name":name, "arguments":arguments}))
            .await?;
        // Ink puts the result or a recoverable tool error first, followed by any binary attachments.
        let item = &response["content"][0];
        ensure!(item["type"] == "text", INVALID);
        Ok(item["text"].as_str().context(INVALID)?.to_owned())
    }

    async fn request(&mut self, method: &str, params: Value) -> Result<Value> {
        self.id += 1;
        self.io
            .write_json(&json!({
                "jsonrpc":"2.0", "id":self.id, "method":method, "params":params
            }))
            .await?;
        loop {
            let mut frame = self.io.read_json().await?.context(UNAVAILABLE)?;
            ensure!(frame["jsonrpc"] == "2.0", INVALID);
            if frame.get("id").is_none() && frame["method"].is_string() {
                continue;
            }
            ensure!(
                frame["id"] == self.id
                    && frame.get("method").is_none()
                    && frame.get("error").is_none()
                    && frame["result"].is_object(),
                INVALID
            );
            return Ok(frame["result"].take());
        }
    }
}
