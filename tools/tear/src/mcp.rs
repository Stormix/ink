mod captures;
mod frame;
mod operations;
mod scoped_grants;
mod somna;
mod tasks;
mod web;

use std::io::{BufRead, BufReader, Write};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::mpsc::{self, Receiver};
use std::time::{Duration, Instant};

use ink_agent::{
    Access, ChatAccess, ChatGrant, Level, Naming, Server,
    mcp::{Options, Surface},
};
use ink_model::DEFAULT_PAGE;
use ink_owner::Owner;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use tear_host::{Failure, expect_eq};

use crate::{scenario::Scenario, support::blank};

pub fn bridge(group: String) -> Result<(), String> {
    let mut args = std::env::args().skip(2).peekable();
    let surface = if args.next_if(|arg| arg == "--code").is_some() {
        Surface::Code
    } else {
        Surface::Granular
    };
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()
        .map_err(|e| e.to_string())?;
    let result = runtime.block_on(ink_agent::mcp::run(Options {
        group,
        only_pipe: args.next(),
        chat_grant: args.nth(1),
        chat_edits: args.any(|arg| arg == "edit"),
        surface,
        ..Options::default()
    }));
    runtime.shutdown_background();
    result.map_err(|e| e.to_string())
}

fn transport(e: impl std::fmt::Display) -> Failure {
    Failure::assert("mcp-transport", e.to_string())
}

/// What a request that adds a top-level frame has to state.
fn direction(idea: &str) -> Value {
    json!({"audience":"Commuters at the quay", "idea":idea, "outline":["Departure and route"]})
}

fn pinned(owner: &Owner, frame: &str) -> Option<String> {
    let document = owner.snapshot().document;
    let mut comments = document.comments.iter();
    comments
        .find(|c| c.node_id.as_deref() == Some(frame) && c.text.starts_with("Direction: "))
        .map(|c| c.id.clone())
}

/// The frames that follow the direction stated on `frame`.
fn followers(owner: &Owner, frame: &str) -> Vec<String> {
    let id = pinned(owner, frame);
    let document = owner.snapshot().document;
    let mut comments = document.comments.iter();
    comments
        .find(|c| Some(&c.id) == id.as_ref())
        .map(|c| c.followed_by.clone())
        .unwrap_or_default()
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
    fn open(
        group: &str,
        name: &str,
        only_pipe: Option<&str>,
        grant: Option<&ChatGrant>,
    ) -> Result<Self, Failure> {
        Self::connect(group, name, only_pipe, grant, false)
    }

    fn code(
        group: &str,
        name: &str,
        only_pipe: &str,
        grant: Option<&ChatGrant>,
    ) -> Result<Self, Failure> {
        Self::connect(group, name, Some(only_pipe), grant, true)
    }

    fn connect(
        group: &str,
        name: &str,
        only_pipe: Option<&str>,
        grant: Option<&ChatGrant>,
        code: bool,
    ) -> Result<Self, Failure> {
        let mut child = Command::new(std::env::current_exe().map_err(transport)?)
            .arg(format!("--mcp={group}"))
            .args(code.then_some("--code"))
            .args(only_pipe)
            .args(grant.map(ChatGrant::args).unwrap_or_default())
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
        if code {
            return Ok(client);
        }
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
        // Only a hang guard. A call took over 10 seconds on a slow CI machine.
        let deadline = Instant::now() + Duration::from_secs(30);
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
        self.tool(name, args)
    }

    fn tool(&mut self, name: &str, args: Value) -> Result<Value, Failure> {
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
    Variations,
    Undo(usize),
    Review(usize),
}

pub struct Clients {
    clients: [Client; 2],
    group: String,
    server: Server,
    owner: Owner,
    access: Access,
    revision: u64,
    name: String,
    last_edit: Option<(usize, String)>,
    receipts: [Option<(Value, Value)>; 2],
}

fn check_scope(group: &str, [external, scoped]: &mut [Client; 2]) -> Result<(), Failure> {
    let mut doc = blank();
    doc.id = "other".into();
    let other = Owner::new(doc).map_err(transport)?;
    let _server = ink_agent::serve(other.clone(), group).map_err(transport)?;
    let all = external.tool("list_documents", json!({}))?;
    let one = scoped.tool("list_documents", json!({}))?;
    expect_eq!(
        "group-discovery",
        all["documents"].as_array().map(Vec::len),
        Some(2)
    );
    expect_eq!(
        "one-tab",
        one["documents"].as_array().map(Vec::len),
        Some(1)
    );
    expect_eq!(
        "originating-tab",
        one["documents"][0]["document_id"],
        "board"
    );
    let listed = &one["documents"][0];
    let full = scoped.call("get_document", json!({}))?;
    expect_eq!(
        "index-pages",
        listed["pages"],
        json!([{"id": DEFAULT_PAGE, "name": "Page 1"}])
    );
    expect_eq!("index-revision", listed["revision"], full["revision"]);
    expect_eq!(
        "index-participants",
        listed["participants"].as_u64(),
        full["presence"].as_array().map(|v| v.len() as u64)
    );
    let denied = scoped.tool("get_document", json!({"document_id":"other"}))?;
    expect_eq!("other-tab-unavailable", denied["error"]["code"], "not_open");
    let present = other.snapshot().presence;
    expect_eq!("only-external-connected", present.len(), 1);
    expect_eq!("external-session", present[0].session, external.session);
    expect_eq!("external-takes-requests", present[0].accepts_requests, true);
    Ok(())
}

fn check_names(server: &Server, owner: &Owner, clients: &mut [Client; 2]) -> Result<(), Failure> {
    let [a, b] = clients;
    let ids = [a.session.clone(), b.session.clone()];
    let names = || {
        let snapshot = owner.snapshot();
        ids.each_ref().map(|id| {
            snapshot
                .presence
                .iter()
                .find(|p| &p.session == id)
                .map(|p| p.name.clone())
                .unwrap_or_default()
        })
    };
    server.set_naming(Naming::new("You, Pixel, pixel, Plum, Glyph", true));
    expect_eq!("different-initials", names(), ["Pixel", "Glyph"]);
    a.call("set_presence", json!({"name":"Glyph"}))?;
    expect_eq!("no-duplicate-names", names(), ["Glyph 2", "Glyph"]);
    server.rename(&a.session, "Header");
    a.call("set_presence", json!({"name":"Footer"}))?;
    expect_eq!("manual-name-wins", names(), ["Header", "Glyph"]);
    server.set_naming(Naming::new("Nova", false));
    let denied = b.call("set_presence", json!({"name":"Body"}))?;
    expect_eq!(
        "self-naming-disabled",
        denied["error"]["code"],
        "not_allowed"
    );
    expect_eq!("style-changed", names(), ["Header", "Nova"]);
    server.rename(&a.session, "");
    expect_eq!("exhausted-pool", names(), ["Nova 2", "Nova"]);
    server.set_naming(Naming::default());
    expect_eq!("restore-agent-choice", names(), ["Footer", "B"]);
    a.call("set_presence", json!({"name":null}))?;
    expect_eq!("restore-client-name", names(), ["A", "B"]);
    expect_eq!("naming-does-not-edit", owner.revision(), 0);
    Ok(())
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
        let mut clients = [
            Client::open(&group, "A", None, None)?,
            Client::open(&group, "B", Some(server.pipe()), None)?,
        ];
        expect_eq!(
            "different-sessions",
            clients[0].session == clients[1].session,
            false
        );
        check_scope(&group, &mut clients)?;
        check_names(&server, &owner, &mut clients)?;
        operations::check(&group, &server, &mut clients[0])?;
        web::check(&group, &server)?;
        frame::check(&group)?;
        captures::check(&group)?;
        somna::check(&group)?;
        Ok(Self {
            clients,
            group,
            server,
            owner,
            access,
            revision: 0,
            name: "Page 1".into(),
            last_edit: None,
            receipts: [None, None],
        })
    }

    fn choices(&self) -> Vec<Action> {
        if self.revision == 0 {
            return vec![Action::Variations];
        }
        let mut choices = vec![Action::Race];
        for i in 0..2 {
            choices.extend([Action::Rename(i), Action::Review(i)]);
            if self.revision > 0 && self.name != "Page 1" {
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
            Action::Variations => {
                self.variations()?;
                self.lint()?;
                self.proposals()?;
                self.new_frames()?;
                self.shared_additions()?;
                self.alternatives()?;
                self.pricing()?;
                self.direct_edits()?;
                self.task_undo()?;
                self.revision = self.owner.revision();
                return Ok("parallel variations");
            }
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

impl Clients {
    fn lint(&self) -> Result<(), Failure> {
        use crate::support::{batch, create, update};
        use ink_model::Kind;

        let group = format!("{}-lint", self.group);
        let owner = Owner::new(blank()).map_err(transport)?;
        owner
            .apply(batch(
                "user",
                1,
                0,
                vec![
                    create("card", Kind::Frame, None),
                    update("card", "clip", false),
                    update("card", "width", 100),
                    update("card", "height", 100),
                    create("title", Kind::Rectangle, Some("card")),
                    update("title", "width", 100),
                    update("title", "height", 20),
                    update("title", "x", 2),
                    create("other", Kind::Rectangle, Some("card")),
                    update("other", "width", 100),
                    update("other", "height", 20),
                    update("other", "x", 7),
                    update("other", "y", 50),
                ],
            ))
            .map_err(transport)?;
        let access = Access::default();
        let server =
            ink_agent::serve_with(owner.clone(), &group, access.clone()).map_err(transport)?;
        let connect =
            |grant: Option<&ChatGrant>| Client::open(&group, "Review", Some(server.pipe()), grant);
        let mut reader = connect(None)?;
        access.set_level(&reader.session, Level::Review);
        let live = reader.call("lint", json!({}))?;
        expect_eq!("lint-live-revision", live["revision"], 1);
        expect_eq!(
            "lint-coverage",
            live["coverage"].as_array().is_some_and(|c| !c.is_empty()),
            true
        );
        let overflow = |report: &Value, id: &str, status: &str| {
            report["findings"].as_array().is_some_and(|items| {
                items.iter().any(|finding| {
                    finding["rule"] == "layout.overflow"
                        && finding["id"] == id
                        && finding["status"] == status
                })
            })
        };
        expect_eq!(
            "lint-live-warning",
            overflow(&live, "title", "existing"),
            true
        );
        let scoped = reader.call("lint", json!({"roots":["title"], "starts":["card"]}))?;
        expect_eq!(
            "lint-one-layer",
            overflow(&scoped, "title", "existing"),
            true
        );
        expect_eq!(
            "lint-outside-scope",
            overflow(&scoped, "other", "existing"),
            false
        );
        expect_eq!(
            "lint-no-unknown-root",
            reader.call("lint", json!({"roots":["missing"]}))?["error"]["code"],
            "not_found"
        );
        expect_eq!(
            "lint-no-writes",
            reader.call("lint", json!({"apply":true}))?["error"]["code"],
            "invalid_params"
        );
        let plan = server.chat(ChatAccess::Plan, "Planner");
        let mut code = Client::code(&group, "Plan", server.pipe(), Some(&plan))?;
        let call = json!({"dry_run":true,"source":"return Call('lint')"});
        let via_code = code.call("execute", call.clone())?;
        expect_eq!(
            "lint-plan-call",
            overflow(&via_code["result"], "title", "existing"),
            true
        );
        expect_eq!(
            "lint-plan-coverage",
            via_code["result"]["coverage"],
            live["coverage"]
        );

        let grant = server.chat(ChatAccess::AskToEdit, "Pixel");
        let mut client = connect(Some(&grant))?;
        let proposal = |request: &str, x: i32, replaces: Option<&str>| {
            json!({"request_id":request,"label":"Move title","replaces":replaces,
                "source":format!("Update('title', {{ x: {x} }})")})
        };
        let receipt = client.call("run_script", proposal("first", 40, None))?;
        let first = grant
            .take_proposals()
            .pop()
            .ok_or_else(|| transport(&receipt))?;
        let version = &receipt["proposal"]["version"];
        let read = json!({"proposal":first.id,"proposal_version":version});
        let staged = client.call("lint", read.clone())?;
        expect_eq!(
            "lint-proposal",
            overflow(&staged, "title", "worsened"),
            true
        );
        expect_eq!(
            "lint-keeps-old-warning",
            overflow(&staged, "other", "existing"),
            true
        );
        expect_eq!(
            "lint-desktop-findings",
            staged["findings"],
            json!(first.lint.findings)
        );
        expect_eq!(
            "lint-desktop-coverage",
            staged["coverage"],
            json!(first.lint.coverage)
        );
        expect_eq!(
            "lint-private",
            reader.call("lint", read.clone())?["error"]["code"],
            "invalid_params"
        );
        let review = server.review_chat("Review", &first).map_err(transport)?;
        let mut reviewer = connect(Some(&review))?;
        expect_eq!(
            "lint-review-chat",
            reviewer.call("lint", json!({}))?,
            staged
        );
        let mut code = Client::code(&group, "Review", server.pipe(), Some(&review))?;
        let via_code = code.call("execute", call)?;
        expect_eq!(
            "lint-review-call",
            overflow(&via_code["result"], "title", "worsened"),
            true
        );
        expect_eq!(
            "lint-review-version",
            via_code["result"]["proposal_version"],
            staged["proposal_version"]
        );

        let retry = proposal("retry", 20, Some(&first.id));
        let second = client.call("run_script", retry.clone())?;
        expect_eq!("lint-retry-once", client.call("run_script", retry)?, second);
        expect_eq!("lint-same-proposal", second["proposal"]["id"], first.id);
        expect_eq!(
            "lint-new-version",
            &second["proposal"]["version"] != version,
            true
        );
        expect_eq!(
            "lint-old-version",
            client.call("lint", read)?["error"]["code"],
            "not_pending"
        );
        expect_eq!(
            "lint-old-review",
            reviewer.call("lint", json!({}))?["error"]["code"],
            "not_pending"
        );
        let revised = client.call("lint", json!({"proposal":first.id}))?;
        expect_eq!(
            "lint-original-baseline",
            overflow(&revised, "title", "worsened"),
            true
        );
        expect_eq!(
            "lint-preview-private",
            reader.call("lint", json!({}))?,
            live
        );
        expect_eq!("lint-preserves-revision", owner.revision(), 1);
        owner
            .apply(batch(
                "user",
                2,
                1,
                vec![update("other", "name", "Changed")],
            ))
            .map_err(transport)?;
        expect_eq!(
            "lint-base-changed",
            client.call("lint", json!({"proposal":first.id}))?["error"]["code"],
            "conflict"
        );
        expect_eq!(
            "lint-retry-base-changed",
            client.call("run_script", proposal("late", 12, Some(&first.id)))?["error"]["code"],
            "conflict"
        );
        expect_eq!("lint-stale-no-write", owner.revision(), 2);
        Ok(())
    }

    fn new_frames(&self) -> Result<(), Failure> {
        use crate::support::{create, update};
        use ink_model::{Fill, Kind};

        let group = format!("{}-frames", self.group);
        let owner = Owner::new(blank()).map_err(transport)?;
        let server = ink_agent::serve(owner.clone(), &group).map_err(transport)?;
        let grant = server.chat(ChatAccess::AskToEdit, "Pixel");
        let connect =
            |grant: &ChatGrant| Client::open(&group, "Chat", Some(server.pipe()), Some(grant));
        let mut client = connect(&grant)?;
        let request = |id: &str, frame: &str, x: i32| {
            let child = format!("{frame}-art");
            json!({
                "request_id": id, "base_revision":owner.revision(), "label":"New card",
                "direction": direction(frame),
                "commands":[
                    create(frame, Kind::Frame, None),
                    update(frame, "x", x),
                    update(frame, "name", "Card"),
                    create(&child, Kind::Rectangle, Some(frame)),
                    update(&child, "fill", json!(Fill::Solid { color:"#0047FF".into() }))
                ]
            })
        };
        let stage = |client: &mut Client, request: Value| {
            let revision = owner.revision();
            let receipt = client.call("apply", request)?;
            expect_eq!("new-frame-staged", receipt["committed"], false);
            expect_eq!("new-frame-awaits-approval", owner.revision(), revision);
            let mut proposals = grant.take_proposals();
            expect_eq!("one-frame-proposal", proposals.len(), 1);
            Ok::<_, Failure>(proposals.pop().unwrap())
        };
        let mut bare = request("bare", "cover", 0);
        bare["direction"] = Value::Null;
        expect_eq!(
            "new-design-needs-direction",
            client.call("apply", bare)?["error"]["code"],
            "direction_needed"
        );
        let first = stage(&mut client, request("first", "cover", 0))?;
        expect_eq!(
            "direction-in-the-conversation",
            grant
                .take_calls()
                .iter()
                .any(|call| call.name == "direction"),
            true
        );
        expect_eq!("frame-target", first.targets, ["cover"]);
        expect_eq!("frame-name", first.names, ["Card"]);
        expect_eq!(
            "blank-canvas",
            owner.snapshot().document.nodes.is_empty(),
            true
        );
        expect_eq!(
            "blank-before",
            first.original.starts_with(b"\x89PNG\r\n\x1a\n"),
            true
        );
        expect_eq!(
            "frame-after",
            first.proposed.starts_with(b"\x89PNG\r\n\x1a\n"),
            true
        );
        expect_eq!(
            "aligned-frame-previews",
            first.original.get(16..24),
            first.proposed.get(16..24)
        );
        expect_eq!("visible-frame", first.original != first.proposed, true);
        let review = server.review_chat("Contrast", &first).map_err(transport)?;
        let mut reviewer = connect(&review)?;
        let inspect = json!({"node_ids":["cover-art"]});
        expect_eq!(
            "review-new-child",
            reviewer.call("inspect", inspect)?["nodes"][0]["name"],
            "cover-art"
        );
        expect_eq!(
            "read-only-no-frame",
            reviewer.call("apply", request("review", "extra", 280))?["error"]["code"],
            "not_allowed"
        );
        let second = stage(&mut client, request("beside", "side", 0))?;
        expect_eq!(
            "independent-frames",
            first.new_frames && second.new_frames,
            true
        );
        expect_eq!(
            "separate-previews",
            second.area.x >= first.area.x + first.area.width,
            true
        );
        expect_eq!(
            "no-pin-before-approval",
            pinned(&owner, "cover"),
            None::<String>
        );
        first.apply().map_err(transport)?;
        let followed = pinned(&owner, "cover");
        expect_eq!("accepted-direction-pinned", followed.is_some(), true);
        expect_eq!("second-needs-review", second.valid(), false);
        expect_eq!("cannot-rebase-frame", second.apply().is_err(), true);
        let before = owner.snapshot().document;
        expect_eq!(
            "frame-and-content",
            before.nodes["cover"].children,
            ["cover-art"]
        );
        let nested = json!({"request_id":"nested","base_revision":before.revision,
            "commands":[create("extra", Kind::Rectangle, Some("cover"))]});
        let nested = stage(&mut client, nested)?;
        expect_eq!("insert-in-existing", nested.targets, ["cover"]);
        expect_eq!("insert-is-an-edit", nested.new_frames, false);
        nested.decline().map_err(transport)?;
        let gone = json!({"request_id":"gone","base_revision":before.revision,
            "commands":[{"op":"delete","id":"cover"}]});
        expect_eq!(
            "no-top-level-delete",
            client.call("apply", gone)?["error"]["code"],
            "not_allowed"
        );
        let second = stage(&mut client, request("beside-again", "side", 0))?;
        expect_eq!("fresh-frame-base", second.revision, before.revision);
        let revision = second.apply().map_err(transport)?;
        let after = owner.snapshot().document;
        expect_eq!("new-frame-alongside", after.roots, ["cover", "side"]);
        expect_eq!("accepted-at-preview", after.nodes["side"].x, second.area.x);
        expect_eq!(
            "original-frame-preserved",
            after.nodes["cover"],
            before.nodes["cover"]
        );
        owner
            .undo("user", "undo-frame", Some(revision), true)
            .map_err(transport)?;
        let undone = owner.snapshot().document;
        expect_eq!("undo-frame-and-contents", undone.nodes, before.nodes);
        expect_eq!("undo-frame-roots", undone.roots, before.roots);
        let mut another = request("reject", "skip", 280);
        another["direction"] = json!({ "follows": followed });
        let rejected = stage(&mut client, another)?;
        rejected.decline().map_err(transport)?;
        expect_eq!(
            "declined-does-not-follow",
            followers(&owner, "cover").is_empty(),
            true
        );
        expect_eq!("rejected-not-pending", rejected.valid(), false);
        expect_eq!("reject-no-revision", owner.revision(), undone.revision);
        let blocked = stage(&mut client, request("blocked", "draft", 280))?;
        expect_eq!("rejected-space-free", blocked.area, rejected.area);
        owner
            .apply(crate::support::batch(
                "user",
                1,
                owner.revision(),
                vec![
                    create("manual", Kind::Frame, None),
                    update("manual", "x", blocked.area.x),
                ],
            ))
            .map_err(transport)?;
        expect_eq!("occupied-after-review", blocked.apply().is_err(), true);
        expect_eq!(
            "preserve-manual",
            owner.snapshot().document.roots,
            ["cover", "manual"]
        );
        Ok(())
    }

    fn shared_additions(&self) -> Result<(), Failure> {
        use crate::support::{create, update};
        use ink_agent::{Addition, AdditionKind};
        use ink_model::Kind;

        let group = format!("{}-shared", self.group);
        let owner = Owner::new(blank()).map_err(transport)?;
        let server = ink_agent::serve(owner.clone(), &group).map_err(transport)?;
        let grant = server.chat(ChatAccess::AskToEdit, "Pixel");
        let mut client = Client::open(&group, "Chat", Some(server.pipe()), Some(&grant))?;
        let request = |id: &str, color: &str| {
            json!({
                "request_id": id, "base_revision": owner.revision(), "label": "Card",
                "direction": direction("A card on the ground color"),
                "commands": [
                    {"op":"set_document","patch":{"design":{"variables":{"color/ground":{
                        "kind":"color","values":[{"value":color}]}}}}},
                    create(id, Kind::Frame, None),
                    update(id, "design", json!({"bindings":{"fill":"color/ground"}})),
                ]
            })
        };
        let ground = |owner: &Owner| {
            let document = owner.snapshot().document;
            document
                .design
                .variables
                .get("color/ground")
                .map(|v| json!(v.values[0].value))
        };
        let stage = |client: &mut Client, request: Value| {
            let receipt = client.call("apply", request)?;
            expect_eq!("shared-staged", receipt["committed"], false);
            Ok::<_, Failure>(grant.take_proposals().pop().expect("staged"))
        };
        let blue = stage(&mut client, request("blue", "#0047FF"))?;
        let red = stage(&mut client, request("red", "#C8102E"))?;
        expect_eq!(
            "lists-the-variable",
            blue.adds
                == [Addition {
                    name: "color/ground".into(),
                    kind: AdditionKind::Color(Some("#0047FF".into())),
                }],
            true
        );
        expect_eq!("staged-adds-nothing", ground(&owner).is_none(), true);
        let revision = blue.apply().map_err(transport)?;
        expect_eq!(
            "adds-with-the-frame",
            ground(&owner),
            Some(json!("#0047FF"))
        );
        expect_eq!("same-name-other-value", red.apply().is_err(), true);
        expect_eq!("keeps-the-first", ground(&owner), Some(json!("#0047FF")));
        expect_eq!(
            "no-change-to-shared",
            client.call("apply", request("green", "#007A33"))?["error"]["code"],
            "not_allowed"
        );
        let again = stage(&mut client, request("again", "#0047FF"))?;
        expect_eq!("reuses-same-value", again.adds.is_empty(), true);
        again.decline().map_err(transport)?;
        owner
            .undo("user", "undo-shared", Some(revision), true)
            .map_err(transport)?;
        expect_eq!("undo-together", ground(&owner).is_none(), true);
        expect_eq!(
            "undo-the-frame",
            owner.snapshot().document.nodes.is_empty(),
            true
        );

        let run = |id: &str, x: i32, replaces: Option<&str>| {
            let source = format!(
                "Insert(ink.page, {{ kind: 'frame', name: '{id}', x: {x}, width: 80, height: 80, fill: '#0047FF' }});"
            );
            json!({"request_id":id, "label":id, "source":source, "replaces":replaces,
                "direction":direction(id)})
        };
        let receipt = client.call("run_script", run("draft", 0, None))?;
        let draft = grant.take_proposals().pop().expect("draft");
        expect_eq!("draft-id", receipt["proposal"]["id"], draft.id);
        let preview = client.call(
            "capture",
            json!({"proposal":draft.id, "node_id":draft.targets[0], "numbered":true}),
        )?;
        expect_eq!(
            "preview-layer",
            preview["legend"][0]["id"],
            draft.targets[0]
        );
        let review = server.review_chat("Review", &draft).map_err(transport)?;
        let mut reviewer = Client::code(&group, "Review", server.pipe(), Some(&review))?;
        let shot = reviewer.call(
            "capture",
            json!({"node_id":draft.targets[0], "numbered":true}),
        )?;
        expect_eq!("review-image", shot["capture_id"].is_string(), true);
        let reviewed = draft.review(&draft.targets).map_err(transport)?;
        client.call("run_script", run("better", 0, Some(&draft.id)))?;
        let better = grant.take_proposals().pop().expect("replacement");
        expect_eq!("same-draft", better.id, draft.id);
        let old_review = reviewer.call(
            "capture",
            json!({"query":{"kind":"pick","capture_id":shot["capture_id"],"x":10,"y":10}}),
        )?;
        expect_eq!(
            "replaced-review-image",
            old_review["error"]["code"],
            "stale_capture"
        );
        let expired = client.call(
            "capture",
            json!({"proposal":better.id, "query":{
                "kind":"pick","capture_id":preview["capture_id"],"x":10,"y":10
            }}),
        )?;
        expect_eq!(
            "replaced-capture",
            expired["error"]["code"],
            "stale_capture"
        );
        expect_eq!("same-place", better.area, draft.area);
        expect_eq!("replaced-is-over", draft.valid(), false);
        expect_eq!("cannot-accept-replaced", draft.apply().is_err(), true);
        expect_eq!(
            "cannot-take-replaced",
            draft.apply_review(&reviewed).is_err(),
            true
        );
        expect_eq!(
            "cannot-mix-versions",
            better.apply_review(&reviewed).is_err(),
            true
        );
        expect_eq!("replacement-pending", better.valid(), true);
        better.apply().map_err(transport)?;
        let nodes = owner.snapshot().document.nodes.clone();
        expect_eq!("one-frame", nodes.len(), 1);
        expect_eq!(
            "the-better-one",
            nodes.values().all(|node| node.name == "better"),
            true
        );
        expect_eq!(
            "decided-is-final",
            client.call("run_script", run("late", 0, Some(&draft.id)))?["error"]["code"],
            "not_pending"
        );
        Ok(())
    }

    fn alternatives(&self) -> Result<(), Failure> {
        let group = format!("{}-options", self.group);
        let owner = Owner::new(blank()).map_err(transport)?;
        let server = ink_agent::serve(owner.clone(), &group).map_err(transport)?;
        let art = server.chat(ChatAccess::AskToEdit, "Art");
        let copy = server.chat(ChatAccess::AskToEdit, "Copy");
        let mut a = Client::code(&group, "Art", server.pipe(), Some(&art))?;
        let mut b = Client::code(&group, "Copy", server.pipe(), Some(&copy))?;
        let design = |id: &str| json!({"request_id":id,"label":"Pricing","direction":direction(id),"source":"Insert(ink.page,{kind:'frame',name:'Pricing',width:320,height:200})"});
        let first = a.call("execute", design("first"))?;
        let one = art
            .take_proposals()
            .pop()
            .ok_or_else(|| transport(&first))?;
        let mut again = json!({"request_id":"second","snippet_id":first["snippet_id"]});
        let second = a.call("execute", again.clone())?;
        let two = art
            .take_proposals()
            .pop()
            .ok_or_else(|| transport(&second))?;
        again["direction"] = direction("first");
        expect_eq!(
            "equivalent-inherited-direction",
            a.call("execute", again.clone())?["replayed"].is_string(),
            true
        );
        again["direction"] = direction("Other");
        expect_eq!(
            "inherited-direction-in-receipt",
            a.call("execute", again)?["error"]["code"],
            "request_id_reused"
        );
        let third = b.call("execute", design("third"))?;
        let three = copy
            .take_proposals()
            .pop()
            .ok_or_else(|| transport(&third))?;
        let mut reviewers = Vec::new();
        for p in [&one, &two, &three] {
            let grant = server.review_chat("Review", p).map_err(transport)?;
            let mut reader = Client::code(&group, "Review", server.pipe(), Some(&grant))?;
            let focus = reader.call("get_state", json!({"focus":p.targets[0]}))?;
            expect_eq!("one-preview-per-review", focus["root"], p.targets[0]);
            expect_eq!(
                "review-grant-read-only",
                focus["you_can"],
                "review only (inspect only)"
            );
            let lint = reader.call(
                "execute",
                json!({"dry_run":true,"source":"return Call('lint')"}),
            )?;
            expect_eq!(
                "versioned-lint",
                lint["result"]["proposal_version"],
                p.version.to_string()
            );
            reviewers.push((grant, reader));
        }
        let mut replacement = design("replacement");
        replacement["replaces"] = json!(one.id);
        let receipt = a.call("execute", replacement)?;
        let fresh = art
            .take_proposals()
            .pop()
            .ok_or_else(|| transport(&receipt))?;
        two.decline().map_err(transport)?;
        for (review, client) in &mut reviewers[..2] {
            expect_eq!(
                "expired-review-cannot-read",
                client.call("get_state", json!({}))?["error"]["code"],
                "stale_capture"
            );
            review.revoke();
        }
        expect_eq!("third-still-current", three.valid(), true);
        expect_eq!(
            "replacement-needs-fresh-review",
            one.version != fresh.version && fresh.valid(),
            true
        );
        expect_eq!("review-does-not-commit", owner.revision(), 0);
        Ok(())
    }

    fn pricing(&self) -> Result<(), Failure> {
        use crate::support::{batch, create, update};
        use ink_model::Kind;
        let group = format!("{}-pricing", self.group);
        let owner = Owner::new(blank()).map_err(transport)?;
        let mut commands = Vec::new();
        for n in 0..82 {
            let id = format!("existing-{n}");
            commands.push(create(&id, Kind::Frame, None));
            commands.push(ink_model::Command::MakeComponent { id });
        }
        commands.push(ink_model::Command::Instantiate {
            master: "existing-81".into(),
            id: "late-instance".into(),
            parent: None,
            x: 0.,
            y: 0.,
        });
        commands.push(create("pricing", Kind::Frame, None));
        for id in ["starter", "pro", "business"] {
            commands.push(create(id, Kind::Frame, Some("pricing")));
            for (field, copy) in [("cta", "Start free trial"), ("price", "$10")] {
                let key = format!("{id}-{field}");
                commands.push(create(&key, Kind::Text, Some(id)));
                commands.push(update(&key, "text", copy));
            }
        }
        owner
            .apply(batch("user", 1, 0, commands))
            .map_err(transport)?;
        let server = ink_agent::serve(owner.clone(), &group).map_err(transport)?;
        let grant = server.chat(ChatAccess::Edit, "Pixel");
        let mut code = Client::code(&group, "Pixel", server.pipe(), Some(&grant))?;
        let late = code.call("get_state", json!({"focus":"late-instance"}))?;
        expect_eq!(
            "late-instance-master",
            late["layers"][0]["master"],
            "existing-81"
        );
        let state = code.rpc(
            "tools/call",
            json!({"name":"get_state","arguments":{"document_id":"board","focus":"pro-cta"}}),
        )?;
        let focus: Value = serde_json::from_str(state["content"][0]["text"].as_str().unwrap_or(""))
            .map_err(transport)?;
        expect_eq!("structured-matches-text", state["structuredContent"], focus);
        expect_eq!("late-focus", focus["root"], "pricing");
        expect_eq!("late-ancestor", focus["layers"][1]["id"], "pro");
        owner
            .apply(batch(
                "user",
                2,
                1,
                vec![update("pro-price", "text", "$19")],
            ))
            .map_err(transport)?;
        let mut edit = json!({"request_id":"shorten","base_revision":focus["revision"],"label":"Shorten Pro CTA","source":"Update('pro-cta',{text:'Try free'}); After('capture',{node_id:'missing'}); After('undo',{})"});
        let result = code.call("execute", edit.clone())?;
        expect_eq!("pricing-edit", result["change"]["revision"], 3);
        expect_eq!("missing-follow-up", result["follow_up_failed"], true);
        expect_eq!("skip-later-write", result["after"][1]["skipped"], true);
        let replay = code.call("execute", edit.clone())?;
        expect_eq!("dropped-reply", replay["replayed"].is_string(), true);
        edit["direction"] = direction("Different");
        expect_eq!(
            "same-id-new-brief",
            code.call("execute", edit)?["error"]["code"],
            "request_id_reused"
        );
        expect_eq!("pricing-once", owner.revision(), 3);
        let doc = owner.snapshot().document;
        expect_eq!("three-cards", doc.nodes["pricing"].children.len(), 3);
        expect_eq!(
            "only-pro",
            doc.nodes["starter-cta"].text,
            "Start free trial"
        );
        expect_eq!("price-preserved", doc.nodes["pro-price"].text, "$19");
        expect_eq!("shorter", doc.nodes["pro-cta"].text, "Try free");
        let shot = code.call("capture", json!({"node_id":"pricing"}))?;
        expect_eq!("pricing-fresh", shot["verification"][0]["captured"], 3);
        owner
            .apply(batch(
                "user",
                3,
                3,
                vec![create("separate", Kind::Frame, None)],
            ))
            .map_err(transport)?;
        let preserved = code.call("get_state", json!({"focus":"pro-cta"}))?;
        expect_eq!(
            "another-frame-keeps-proof",
            preserved["verification"][0]["captured"],
            3
        );
        owner
            .apply(batch("user", 4, 4, vec![update("pro-price", "x", 13)]))
            .map_err(transport)?;
        let stale = code.call("get_state", json!({"focus":"pro-cta"}))?;
        expect_eq!(
            "pro-needs-new-proof",
            stale["verification"][0]["stale"],
            true
        );
        let fresh = code.call("capture", json!({"node_id":"pricing"}))?;
        expect_eq!("pricing-rechecked", fresh["verification"][0]["captured"], 5);
        let undo = code.call(
            "execute",
            json!({"request_id":"undo-cta","label":"Undo CTA edit","source":"After('undo',{})"}),
        )?;
        if undo["after"][0]["result"]["change"]["revision"].is_null() {
            return Err(transport(undo));
        }
        expect_eq!(
            "pricing-undo",
            owner.snapshot().document.nodes["pro-cta"].text,
            "Start free trial"
        );
        expect_eq!(
            "undo-preserves-price",
            owner.snapshot().document.nodes["pro-price"].text,
            "$19"
        );
        expect_eq!("undo-confirmed", undo["after"][0]["error"].is_null(), true);
        Ok(())
    }

    fn direct_edits(&self) -> Result<(), Failure> {
        use crate::support::create;
        use ink_model::Kind;

        let group = format!("{}-direct", self.group);
        let owner = Owner::new(blank()).map_err(transport)?;
        let server = ink_agent::serve(owner.clone(), &group).map_err(transport)?;
        let grant = server.chat(ChatAccess::Edit, "Pixel");
        let mut client = Client::open(&group, "Chat", Some(server.pipe()), Some(&grant))?;
        let add = |id: &str, direction: Value| {
            json!({"request_id":id, "base_revision":owner.revision(), "label":"Add a frame",
                "direction":direction, "commands":[create(id, Kind::Frame, None)]})
        };
        expect_eq!(
            "direct-role",
            client.call("get_document", json!({}))?["you_can"],
            "edit"
        );
        expect_eq!(
            "direct-design-needs-direction",
            client.call("apply", add("bare", Value::Null))?["error"]["code"],
            "direction_needed"
        );
        expect_eq!("refused-changes-nothing", owner.revision(), 0);
        let result = client.call("apply", add("cover", direction("A ticket")))?;
        expect_eq!("commits-at-once", result["change"]["revision"], 1);
        expect_eq!("edit-root", result["verification"][0]["root"], "cover");
        let focus = client.call("get_document", json!({"focus":"cover"}))?;
        expect_eq!("focus-root", focus["root"], "cover");
        expect_eq!("no-page-scan", focus.get("nodes").is_none(), true);
        let shot = client.call("capture", json!({"node_id":"cover"}))?;
        expect_eq!(
            "fresh-capture",
            shot["verification"][0]["captured"],
            json!(owner.revision())
        );
        expect_eq!(
            "image-is-not-review",
            shot["verification"][0]["reviewed"],
            false
        );
        let seen = json!({"reviewed":{"node_id":"cover","revision":owner.revision()}});
        expect_eq!(
            "review-ack",
            client.call("set_presence", seen.clone())?["verification"][0]["reviewed"],
            true
        );
        let id = pinned(&owner, "cover");
        expect_eq!("direction-pinned", id.is_some(), true);
        expect_eq!("direction-returned", result["direction"]["id"], json!(id));
        expect_eq!(
            "direction-listed",
            client.call("get_document", json!({}))?["directions"][0]["id"],
            json!(id)
        );
        expect_eq!(
            "nothing-to-approve",
            grant.take_proposals().is_empty(),
            true
        );
        expect_eq!(
            "listed-in-the-conversation",
            grant.take_calls().iter().any(|call| call.name == "apply"),
            true
        );
        client.call("undo", json!({"request_id":"undo"}))?;
        expect_eq!(
            "undo-invalidates-review",
            client.call("set_presence", seen)?["error"]["code"],
            "conflict"
        );
        expect_eq!(
            "undoes-its-own",
            owner.snapshot().document.nodes.is_empty(),
            true
        );
        expect_eq!(
            "no-direction-without-its-frame",
            client.call("apply", add("orphan", json!({ "follows": id })))?["error"]["code"],
            "invalid_params"
        );
        client.call("apply", add("deck", direction("A deck")))?;
        let id = pinned(&owner, "deck");
        let again = client.call("apply", add("deck-2", json!({ "follows": id })))?;
        expect_eq!("follows-recorded", again["direction"]["follows"], json!(id));
        expect_eq!(
            "one-pin-for-the-design",
            pinned(&owner, "deck-2"),
            None::<String>
        );
        expect_eq!("follower-recorded", followers(&owner, "deck"), ["deck-2"]);
        let mut pair = add("deck-3", json!({ "follows": id }));
        pair["commands"] = json!([
            create("deck-3", Kind::Frame, None),
            create("deck-4", Kind::Frame, None)
        ]);
        client.call("apply", pair)?;
        expect_eq!(
            "every-new-frame-follows",
            followers(&owner, "deck"),
            ["deck-2", "deck-3", "deck-4"]
        );
        client.call("undo", json!({"request_id":"undo-pair"}))?;
        expect_eq!(
            "undo-takes-the-frames-first",
            owner.snapshot().document.nodes.contains_key("deck-3"),
            false
        );
        let revision = owner.revision();
        grant.revoke();
        expect_eq!(
            "stopped-cannot-edit",
            client.call("apply", add("late", direction("Late")))?["error"]["code"],
            "not_allowed"
        );
        expect_eq!("stopped-changes-nothing", owner.revision(), revision);
        Ok(())
    }

    fn proposals(&mut self) -> Result<(), Failure> {
        use crate::support::{batch, update};
        let owner = &self.owner;
        let server = &self.server;
        let connect =
            |grant: &ChatGrant| Client::open(&self.group, "Chat", Some(server.pipe()), Some(grant));
        let edit = |id: &str| {
            json!({
                "request_id": id, "base_revision":owner.revision(), "label":"Cobalt cover",
                "commands":[{"op":"update","id":"neighbor","patch":{
                    "name":"Cover","fill":ink_model::Fill::Solid { color:"#0047FF".into() }
                }}]
            })
        };
        let before = owner.revision();
        let plan = server.chat(ChatAccess::Plan, "Planner");
        let mut planner = connect(&plan)?;
        expect_eq!(
            "plan-cannot-write",
            planner.call("apply", edit("plan"))?["error"]["code"],
            "not_allowed"
        );
        let grant = server.chat(ChatAccess::AskToEdit, "Pixel");
        let mut client = connect(&grant)?;
        expect_eq!("chat-session", client.session, grant.session());
        expect_eq!(
            "chat-excluded-from-requests",
            owner
                .snapshot()
                .presence
                .iter()
                .find(|p| p.session == client.session)
                .map(|p| p.accepts_requests),
            Some(false)
        );
        expect_eq!(
            "no-chat-undo",
            client.call("undo", json!({"request_id":"undo"}))?["error"]["code"],
            "not_allowed"
        );
        expect_eq!(
            "no-chat-page-edits",
            client.call("apply", rename(500, before, "Bad"))?["error"]["code"],
            "not_allowed"
        );
        let stage = |client: &mut Client, id: &str| {
            let request = edit(id);
            let receipt = client.call("apply", request.clone())?;
            expect_eq!("staged-only", receipt["committed"], false);
            expect_eq!("retry-proposal", client.call("apply", request)?, receipt);
            let mut proposals = grant.take_proposals();
            expect_eq!("single-proposal", proposals.len(), 1);
            let proposal = proposals.pop().unwrap();
            expect_eq!("proposal-id", receipt["proposal"]["id"], proposal.id);
            Ok::<_, Failure>(proposal)
        };
        let proposal = stage(&mut client, "cover")?;
        expect_eq!("proposal-author", proposal.author, "Pixel");
        expect_eq!("proposal-revision", proposal.revision, before);
        expect_eq!(
            "proposal-images",
            proposal.original != proposal.proposed,
            true
        );
        expect_eq!("staging-does-not-edit", owner.revision(), before);
        let review = server
            .review_chat("Contrast", &proposal)
            .map_err(transport)?;
        let mut reviewer = connect(&review)?;
        let inspect = json!({"node_ids":["neighbor"]});
        expect_eq!(
            "review-proposed",
            reviewer.call("inspect", inspect.clone())?["nodes"][0]["name"],
            "Cover"
        );
        expect_eq!(
            "plan-live",
            planner.call("inspect", inspect)?["nodes"][0]["name"],
            "neighbor"
        );
        expect_eq!(
            "review-cannot-write",
            reviewer.call("apply", edit("review"))?["error"]["code"],
            "not_allowed"
        );
        let unrelated = json!({"request_id":"title","base_revision":before,
            "commands":[update("child", "name", "Title")]});
        let result = self.clients[0].call("apply", unrelated)?;
        expect_eq!("external-live", result["change"]["revision"], before + 1);
        expect_eq!("old-review-expires", proposal.valid(), false);
        expect_eq!(
            "review-chat-needs-new-base",
            reviewer.call("lint", json!({}))?["error"]["code"],
            "conflict"
        );
        expect_eq!("cannot-rebase-edit", proposal.apply().is_err(), true);
        expect_eq!("stale-edit-no-write", owner.revision(), before + 1);
        let proposal = stage(&mut client, "cover-again")?;
        expect_eq!("fresh-edit-base", proposal.revision, before + 1);
        drop(client);
        let revision = proposal.apply().map_err(transport)?;
        expect_eq!("apply-after-exit", revision, before + 2);
        expect_eq!(
            "duplicate-approval",
            proposal.clone().apply().is_err(),
            true
        );
        expect_eq!(
            "reviewed-edit",
            owner.snapshot().document.nodes["neighbor"].name,
            "Cover"
        );
        owner
            .apply(batch(
                "user",
                101,
                revision,
                vec![update("source", "name", "Later")],
            ))
            .map_err(transport)?;
        owner
            .undo("user", "restore-cover", Some(revision), true)
            .map_err(transport)?;
        let snapshot = owner.snapshot();
        expect_eq!(
            "restore-only-cover",
            snapshot.document.nodes["neighbor"].name,
            "neighbor"
        );
        expect_eq!("keep-title", snapshot.document.nodes["child"].name, "Title");
        expect_eq!(
            "keep-later",
            snapshot.document.nodes["source"].name,
            "Later"
        );
        let mut client = connect(&grant)?;
        let mut pair = edit("pair");
        pair["commands"]
            .as_array_mut()
            .unwrap()
            .push(json!(update("child", "name", "Subtitle")));
        let staged = client.call("apply", pair)?;
        expect_eq!("pair-staged", staged["committed"], false);
        let pair = grant
            .take_proposals()
            .pop()
            .ok_or_else(|| transport("missing pair"))?;
        let picked = ["neighbor".to_string()];
        let old = pair.review(&picked).map_err(transport)?;
        owner
            .apply(batch(
                "user",
                103,
                owner.revision(),
                vec![update("source", "name", "Mine")],
            ))
            .map_err(transport)?;
        expect_eq!("pair-outdated", pair.apply_review(&old).is_err(), true);
        let refreshed = pair.review(&picked).map_err(transport)?;
        expect_eq!(
            "pair-new-base",
            refreshed.preview().before().revision,
            owner.revision()
        );
        expect_eq!(
            "pair-new-pictures",
            refreshed.original != refreshed.proposed,
            true
        );
        owner
            .apply(batch(
                "user",
                104,
                owner.revision(),
                vec![update("child", "name", "My title")],
            ))
            .map_err(transport)?;
        let changes = pair.changes().map_err(transport)?;
        expect_eq!(
            "pair-one-stale",
            changes
                .layers()
                .filter(|row| !row.conflicts.is_empty())
                .map(|row| row.id.as_str())
                .collect::<Vec<_>>(),
            ["child"]
        );
        expect_eq!(
            "pair-conflict",
            pair.review(&["child".into()]).is_err(),
            true
        );
        expect_eq!("pair-raced", pair.apply_review(&refreshed).is_err(), true);
        let approved = pair.review(&picked).map_err(transport)?;
        let expected = approved.preview().after();
        let revision = pair.apply_review(&approved).map_err(transport)?;
        expect_eq!(
            "pair-exact-preview",
            owner.snapshot().document.as_ref(),
            expected.as_ref()
        );
        expect_eq!(
            "pair-agent-credit",
            owner.history().last().unwrap().author,
            grant.session()
        );
        expect_eq!("pair-once", pair.apply_review(&approved).is_err(), true);
        owner
            .undo("user", "restore-pair", Some(revision), true)
            .map_err(transport)?;
        let restored = owner.snapshot().document;
        expect_eq!("pair-unselected", restored.nodes["child"].name, "My title");
        expect_eq!("pair-unrelated", restored.nodes["source"].name, "Mine");
        expect_eq!("pair-restored", restored.nodes["neighbor"].name, "neighbor");
        let stale = stage(&mut client, "stale")?;
        owner
            .apply(batch(
                "user",
                102,
                owner.revision(),
                vec![update("neighbor", "x", 141)],
            ))
            .map_err(transport)?;
        let last = owner.revision();
        expect_eq!("different-field-stale", stale.apply().is_err(), true);
        let declined = stage(&mut client, "decline")?;
        declined.decline().map_err(transport)?;
        expect_eq!("declined", declined.apply().is_err(), true);
        let kept = stage(&mut client, "keep-mine")?;
        let old = kept.review(&picked).map_err(transport)?;
        let undo = kept.decline_with_undo().map_err(transport)?;
        expect_eq!("keep-mine-not-pending", kept.valid(), false);
        expect_eq!(
            "keep-mine-cannot-review",
            kept.review(&picked).is_err(),
            true
        );
        expect_eq!("keep-mine-no-write", owner.revision(), last);
        let reopened = undo.restore().map_err(transport)?;
        expect_eq!("undo-decline-same-proposal", reopened.id, kept.id);
        expect_eq!("undo-decline-pending", reopened.valid(), true);
        expect_eq!("undo-decline-no-write", owner.revision(), last);
        expect_eq!("undo-decline-old-handle", kept.apply().is_err(), true);
        expect_eq!(
            "undo-decline-old-approval",
            reopened.apply_review(&old).is_err(),
            true
        );
        reopened.review(&picked).map_err(transport)?;
        let revoked_undo = reopened.decline_with_undo().map_err(transport)?;
        let revoked = stage(&mut client, "revoke")?;
        let approval = revoked.review(&picked).map_err(transport)?;
        self.access.set_level(grant.session(), Level::Review);
        expect_eq!(
            "limited-chat-reports-review",
            client.call("get_document", json!({}))?["you_can"],
            "review only (limited by Agents)"
        );
        expect_eq!(
            "limited-chat-cannot-propose",
            client.call("apply", edit("limited"))?["error"]["code"].is_string(),
            true
        );
        expect_eq!(
            "limited-chat-can-lint",
            client.call("lint", json!({}))?["revision"],
            owner.revision()
        );
        self.access.set_override(grant.session(), None);
        expect_eq!(
            "undo-decline-revoked",
            revoked_undo.restore().is_err(),
            true
        );
        expect_eq!(
            "inherited-chat-reports-proposals",
            client.call("get_document", json!({}))?["you_can"]
                .as_str()
                .is_some_and(|role| role.starts_with("ask to edit")),
            true
        );
        expect_eq!("permission-lost", revoked.apply().is_err(), true);
        expect_eq!(
            "subset-permission-lost",
            revoked.apply_review(&approval).is_err(),
            true
        );
        let stopped = stage(&mut client, "stop")?;
        let stopped_undo = stage(&mut client, "stop-undo")?
            .decline_with_undo()
            .map_err(transport)?;
        grant.revoke();
        expect_eq!(
            "undo-decline-stopped",
            stopped_undo.restore().is_err(),
            true
        );
        expect_eq!("stop-pending", stopped.apply().is_err(), true);
        expect_eq!(
            "late-write",
            client.call("apply", edit("late"))?["error"]["code"],
            "not_allowed"
        );
        expect_eq!("rejected-edits-atomic", owner.revision(), last);
        Ok(())
    }

    fn variations(&mut self) -> Result<(), Failure> {
        use crate::support::{batch, create, update};
        use ink_model::{Command as Edit, Comment, Kind, Patch, Variation};
        let owner = &self.owner;
        owner
            .apply(batch(
                "user",
                0,
                0,
                vec![
                    create("source", Kind::Frame, None),
                    create("child", Kind::Text, Some("source")),
                    create("neighbor", Kind::Frame, None),
                    update("neighbor", "x", 140),
                ],
            ))
            .map_err(transport)?;
        let offsets = ink_agent::variation_offsets(&owner.snapshot(), "source", 2).unwrap();
        expect_eq!("row-below", offsets[0].y, 140.);
        let mut comments = vec![];
        let mut commands = vec![];
        for (i, offset) in offsets.into_iter().enumerate() {
            let id = format!("copy-{i}");
            commands.push(Edit::Duplicate {
                id: "source".into(),
                new_id: id.clone(),
                offset,
            });
            comments.push(Comment {
                id: format!("pin-{i}"),
                page_id: DEFAULT_PAGE.into(),
                node_id: Some(id),
                author: "Designer".into(),
                session: "user".into(),
                text: "Change this copy".into(),
                request_to: Some(String::new()),
                variation: Some(Variation {
                    set: "set".into(),
                    source: "source".into(),
                    direction: "Layout".into(),
                    order: i as u8,
                    stopped: false,
                }),
                ..Default::default()
            });
        }
        let pins = |comments: &[Comment]| Edit::SetDocument {
            patch: Patch::from_iter([("comments".into(), json!(comments))]),
        };
        commands.push(pins(&comments));
        owner
            .apply_current(DEFAULT_PAGE, batch("user", 1, 1, commands), None)
            .map_err(transport)?;
        expect_eq!("variation-count", owner.snapshot().document.roots.len(), 4);
        owner
            .undo("user", "remove-set", Some(2), true)
            .map_err(transport)?;
        expect_eq!("undo-pins", owner.snapshot().document.comments.len(), 0);
        owner
            .redo("user", "restore-set", Some(2), true)
            .map_err(transport)?;
        scoped_grants::check(&self.group, &owner.snapshot().document)?;
        let [a, b] = &mut self.clients;
        let take = |c: &mut Client, i: usize| {
            c.call("set_presence", json!({"request":format!("pin-{i}")}))
        };
        self.access.set_level(&a.session, Level::Review);
        expect_eq!(
            "variation-review",
            take(a, 0)?["error"]["code"],
            "not_allowed"
        );
        self.access.set_level(&a.session, Level::Edit);
        let prefix = |v: Value| {
            v["request_id_prefix"]
                .as_str()
                .map(str::to_owned)
                .ok_or_else(|| transport(v))
        };
        let left = prefix(take(a, 0)?)?;
        expect_eq!("exclusive", take(b, 0)?["error"]["code"], "not_yours");
        let right = prefix(take(b, 1)?)?;
        let base = owner.revision();
        let change = |key: &str, id: &str| {
            json!({"request_id":format!("{key}{id}"),"base_revision":base,
            "commands":[{"op":"update","id":id,"patch":{"name":"Changed"}}]})
        };
        for id in ["source", "child", "copy-1"] {
            expect_eq!(
                "outside-variation",
                a.call("apply", change(&left, id))?.get("error").is_some(),
                true
            );
        }
        let cross = json!({"request_id":format!("{left}move"),"base_revision":base,
            "commands":[{"op":"update","id":"copy-0","patch":{"name":"Bad"}},
                {"op":"reparent","id":"child","parent":"copy-0"}]});
        expect_eq!(
            "cross-boundary",
            a.call("apply", cross)?.get("error").is_some(),
            true
        );
        expect_eq!("atomic-scope", owner.revision(), base);
        let edits = [change(&left, "copy-0"), change(&right, "copy-1")];
        let (one, two) = std::thread::scope(|scope| {
            let first = scope.spawn(|| a.call("apply", edits[0].clone()));
            let second = b.call("apply", edits[1].clone());
            (first.join().unwrap(), second)
        });
        let receipt = one?;
        let second = two?;
        if owner.revision() != base + 2 {
            return Err(transport(json!([receipt, second])));
        }
        expect_eq!(
            "original-intact",
            owner.snapshot().document.nodes["source"].name,
            "source"
        );
        let reply = |key: &str, i: usize| json!({"request_id":format!("{key}reply"),"action":"reply","comment_id":format!("pin-{i}"),"text":"Ready"});
        let answer = a.call("comment", reply(&left, 0))?;
        expect_eq!("variation-reply", answer["comment_id"], "pin-0");
        expect_eq!(
            "replay-after-release",
            a.call("apply", edits[0].clone())?,
            receipt
        );
        self.access.set_level(&b.session, Level::Review);
        self.access.set_level(&b.session, Level::Edit);
        expect_eq!(
            "late-reply",
            b.call("comment", reply(&right, 1))?.get("error").is_some(),
            true
        );
        let fresh = prefix(take(a, 1)?)?;
        let mut pins_now = owner.snapshot().document.comments.clone();
        pins_now[1].request_to = Some(b.session.clone());
        owner
            .apply(batch("user", 2, owner.revision(), vec![pins(&pins_now)]))
            .map_err(transport)?;
        let last = prefix(take(b, 1)?)?;
        expect_eq!(
            "reassigned",
            a.call("comment", reply(&fresh, 1))?.get("error").is_some(),
            true
        );
        pins_now[1].variation.as_mut().unwrap().stopped = true;
        owner
            .apply(batch("user", 3, owner.revision(), vec![pins(&pins_now)]))
            .map_err(transport)?;
        expect_eq!(
            "stopped",
            b.call("comment", reply(&last, 1))?.get("error").is_some(),
            true
        );
        pins_now[1].resolved = true;
        let discard = batch(
            "user",
            4,
            owner.revision(),
            vec![
                Edit::Delete {
                    id: "copy-1".into(),
                },
                pins(&pins_now),
            ],
        );
        owner
            .apply_current(DEFAULT_PAGE, discard, Some("pin-1"))
            .map_err(transport)?;
        let discarded = owner.revision();
        owner
            .apply(batch(
                "user",
                5,
                discarded,
                vec![update("source", "name", "Still editing")],
            ))
            .map_err(transport)?;
        owner
            .undo("user", "undo-discard", Some(discarded), true)
            .map_err(transport)?;
        let snap = owner.snapshot();
        expect_eq!(
            "restored-copy",
            snap.document.nodes["copy-1"].name,
            "Changed"
        );
        expect_eq!(
            "keep-source-edit",
            snap.document.nodes["source"].name,
            "Still editing"
        );
        expect_eq!(
            "no-revived-claim",
            snap.presence.iter().all(|p| p.request.is_none()),
            true
        );
        Ok(())
    }
}
