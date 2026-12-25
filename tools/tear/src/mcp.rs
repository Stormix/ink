use std::io::{BufRead, BufReader, Write};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::mpsc::{self, Receiver};
use std::time::{Duration, Instant};

use ink_agent::{
    Access, Level, Server,
    mcp::{Options, Surface},
};
use ink_model::DEFAULT_PAGE;
use ink_owner::Owner;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use tear_host::{Failure, expect_eq};

use crate::{scenario::Scenario, support::blank};

pub fn bridge(group: String) -> Result<(), String> {
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()
        .map_err(|e| e.to_string())?;
    let result = runtime.block_on(ink_agent::mcp::run(Options {
        group,
        surface: Surface::Granular,
        ..Options::default()
    }));
    runtime.shutdown_background();
    result.map_err(|e| e.to_string())
}

fn transport(e: impl std::fmt::Display) -> Failure {
    Failure::assert("mcp-transport", e.to_string())
}

struct Client {
    child: Child,
    input: ChildStdin,
    output: Receiver<Value>,
    id: u64,
    session: String,
}

impl Drop for Client {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

impl Client {
    fn open(group: &str, name: &str) -> Result<Self, Failure> {
        let mut child = Command::new(std::env::current_exe().map_err(transport)?)
            .arg(format!("--mcp={group}"))
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .map_err(transport)?;
        let stdout = child.stdout.take().unwrap();
        let (sender, output) = mpsc::channel();
        std::thread::spawn(move || {
            for line in BufReader::new(stdout).lines().map_while(Result::ok) {
                let Ok(message) = serde_json::from_str(&line) else {
                    break;
                };
                if sender.send(message).is_err() {
                    break;
                }
            }
        });
        let mut client = Self {
            input: child.stdin.take().unwrap(),
            child,
            output,
            id: 0,
            session: String::new(),
        };
        let hello = client.rpc("initialize", json!({
            "protocolVersion":"2025-06-18", "capabilities":{}, "clientInfo":{"name":name,"version":"1"}
        }))?;
        expect_eq!("mcp-initialize", hello["protocolVersion"], "2025-06-18");
        writeln!(
            client.input,
            "{}",
            json!({"jsonrpc":"2.0","method":"notifications/initialized"})
        )
        .map_err(transport)?;
        let info = client.call("get_document", json!({}))?;
        client.session = info["your_session"]
            .as_str()
            .ok_or_else(|| transport(&info))?
            .to_owned();
        Ok(client)
    }

    fn rpc(&mut self, method: &str, params: Value) -> Result<Value, Failure> {
        self.id += 1;
        writeln!(
            self.input,
            "{}",
            json!({"jsonrpc":"2.0", "id":self.id, "method":method, "params":params})
        )
        .map_err(transport)?;
        let deadline = Instant::now() + Duration::from_secs(10);
        loop {
            let mut message = self
                .output
                .recv_timeout(deadline.saturating_duration_since(Instant::now()))
                .map_err(transport)?;
            if message["id"] != self.id {
                continue;
            }
            if let Some(error) = message.get("error") {
                return Err(transport(error));
            }
            return Ok(message["result"].take());
        }
    }

    fn call(&mut self, name: &str, mut args: Value) -> Result<Value, Failure> {
        args["document_id"] = json!("board");
        let body = self.rpc("tools/call", json!({"name":name,"arguments":args}))?;
        let text = body["content"][0]["text"]
            .as_str()
            .ok_or_else(|| transport(&body))?;
        serde_json::from_str(text).map_err(transport)
    }
}

#[derive(Serialize, Deserialize)]
pub enum Action {
    Rename(usize),
    Stale(usize),
    Retry(usize),
    Race,
    Undo(usize),
    Review(usize),
}

pub struct Clients {
    clients: [Client; 2],
    _server: Server,
    owner: Owner,
    access: Access,
    revision: u64,
    name: String,
    last_edit: Option<(usize, String)>,
    receipts: [Option<(Value, Value)>; 2],
}

fn rename(id: usize, base: u64, name: &str) -> Value {
    json!({"request_id":format!("r-{id}"),"base_revision":base,"label":"Rename",
        "commands":[{"op":"rename_page","id":DEFAULT_PAGE,"name":name}]})
}

impl Scenario for Clients {
    const ID: &'static str = "ink-mcp";
    type Action = Action;

    fn open() -> Result<Self, Failure> {
        let folder = tempfile::tempdir().map_err(transport)?;
        let group = format!(
            "tear-{}-{}",
            std::process::id(),
            folder
                .path()
                .file_name()
                .unwrap()
                .to_string_lossy()
                .trim_start_matches('.')
        );
        let owner = Owner::new(blank()).map_err(transport)?;
        let access = Access::default();
        let server =
            ink_agent::serve_with(owner.clone(), &group, access.clone()).map_err(transport)?;
        let clients = [Client::open(&group, "A")?, Client::open(&group, "B")?];
        expect_eq!(
            "different-sessions",
            clients[0].session == clients[1].session,
            false
        );
        Ok(Self {
            clients,
            _server: server,
            owner,
            access,
            revision: 0,
            name: "Page 1".into(),
            last_edit: None,
            receipts: [None, None],
        })
    }

    fn choices(&self) -> Vec<Action> {
        let mut choices = vec![Action::Race];
        for i in 0..2 {
            choices.extend([Action::Rename(i), Action::Review(i)]);
            if self.revision > 0 {
                choices.push(Action::Stale(i));
            }
            if self.receipts[i].is_some() {
                choices.push(Action::Retry(i));
            }
            if self.last_edit.is_some() {
                choices.push(Action::Undo(i));
            }
        }
        choices
    }

    fn apply(&mut self, action: Action, step: usize) -> Result<&'static str, Failure> {
        let before = self.revision;
        let name = format!("Page-{step}");
        let args = rename(step, before, &name);
        let label = match action {
            Action::Rename(i) => {
                let result = self.clients[i].call("apply", args.clone())?;
                self.revision += 1;
                expect_eq!("mcp-commit", result["change"]["revision"], self.revision);
                expect_eq!(
                    "mcp-author",
                    result["change"]["author"],
                    self.clients[i].session
                );
                self.receipts[i] = Some((args, result));
                self.last_edit = Some((i, std::mem::replace(&mut self.name, name)));
                "rename"
            }
            Action::Race => {
                // Both write the same value so either winner leaves the same replay state.
                let [left, right] = &mut self.clients;
                let (a, b) = std::thread::scope(|s| {
                    let request = args.clone();
                    let a = s.spawn(move || left.call("apply", request));
                    let b = right.call("apply", args);
                    (a.join().unwrap(), b)
                });
                let replies = [a?, b?];
                self.revision += 1;
                expect_eq!(
                    "race-one-commit",
                    replies
                        .iter()
                        .filter(|r| r["change"]["revision"] == self.revision)
                        .count(),
                    1
                );
                expect_eq!(
                    "race-one-conflict",
                    replies
                        .iter()
                        .filter(|r| r["error"]["code"] == "conflict")
                        .count(),
                    1
                );
                self.name = name;
                self.last_edit = None;
                "competing requests"
            }
            Action::Stale(i) => {
                let result = self.clients[i].call("apply", rename(step, before - 1, &name))?;
                expect_eq!("stale-request", result["error"]["code"], "conflict");
                "stale"
            }
            Action::Retry(i) => {
                let (request, first) = self.receipts[i].as_ref().unwrap();
                let result = self.clients[i].call("apply", request.clone())?;
                expect_eq!("mcp-retry", result, first);
                "retry"
            }
            Action::Undo(i) => {
                let (author, previous) = self.last_edit.as_ref().unwrap();
                let result = self.clients[i].call(
                    "undo",
                    json!({"target":before,"request_id":format!("undo-{step}")}),
                )?;
                if *author == i {
                    self.revision += 1;
                    expect_eq!("undo-revision", result["change"]["revision"], self.revision);
                    self.name = previous.clone();
                    self.last_edit = None;
                    "undo"
                } else {
                    expect_eq!("foreign-undo", result.get("error").is_some(), true);
                    "foreign undo refused"
                }
            }
            Action::Review(i) => {
                self.access
                    .set_level(&self.clients[i].session, Level::Review);
                let result = self.clients[i].call("apply", args)?;
                self.access.set_level(&self.clients[i].session, Level::Edit);
                expect_eq!("review-only", result["error"]["code"], "not_allowed");
                "review refused"
            }
        };
        for client in &mut self.clients {
            let info = client.call("get_document", json!({}))?;
            expect_eq!("client-revision", info["revision"], self.revision);
            expect_eq!("client-page", info["pages"][0]["name"], self.name);
            let log = client.call("get_changes", json!({"since":before}))?;
            expect_eq!("published-revision", log["revision"], self.revision);
            expect_eq!(
                "changes-once",
                log["changes"].as_array().map(Vec::len),
                Some(self.revision - before)
            );
        }
        Ok(label)
    }

    fn observe(&self) -> Value {
        let doc = self.owner.snapshot().document;
        json!({"revision":doc.revision,"pages":doc.pages})
    }

    fn check(&self) -> Result<(), Failure> {
        let doc = self.owner.snapshot().document;
        expect_eq!("owner-page", doc.pages[0].name, self.name);
        expect_eq!("owner-revision", doc.revision, self.revision);
        Ok(())
    }
}
