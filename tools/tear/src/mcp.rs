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
                self.chats_that_inspect()?;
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
        expect_eq!("lint-preserves-revision", owner.revision(), 1);
        Ok(())
    }

    /// A chat without edit access reads the design and changes nothing, whatever it tries.
    fn chats_that_inspect(&self) -> Result<(), Failure> {
        let (owner, server) = (&self.owner, &self.server);
        let before = owner.snapshot().document;
        for (access, role) in [
            (ChatAccess::Plan, "plan (inspect only)"),
            (ChatAccess::ReviewOnly, "review only (inspect only)"),
        ] {
            let grant = server.chat(access, "Reader");
            let mut client = Client::open(&self.group, "Chat", Some(server.pipe()), Some(&grant))?;
            expect_eq!(
                "reader-role",
                client.call("get_document", json!({}))?["you_can"],
                role
            );
            let read = client.call("inspect", json!({"node_ids":["neighbor"]}))?;
            expect_eq!("reader-reads", read["nodes"][0]["name"], "neighbor");
            let edit = json!({"request_id":"edit", "base_revision":before.revision,
                "commands":[crate::support::update("neighbor", "name", "Cover")]});
            let script = json!({"request_id":"script", "label":"Rename",
                "source":"Update('neighbor', { name: 'Cover' })"});
            for (tool, arguments) in [
                ("apply", edit),
                ("run_script", script),
                ("undo", json!({"request_id":"undo"})),
            ] {
                expect_eq!(
                    "reader-cannot-write",
                    client.call(tool, arguments)?["error"]["code"],
                    "not_allowed"
                );
            }
        }
        expect_eq!("readers-change-nothing", owner.snapshot().document, before);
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
