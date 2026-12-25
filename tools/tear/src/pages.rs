use ink_engine::Engine;
use ink_model::{Batch, Change, Command, Document, Page};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use tear_host::{Choice, Failure, Host, HostCtx, Hosts, Sent, Test, TestInfo, World, expect_eq};

const AGENTS: [&str; 2] = ["A", "B"];
const PAGES: [&str; 2] = ["left", "right"];
const BUG: &str = "retry-as-new-edit";

#[derive(Serialize, Deserialize)]
enum Request {
    Apply(Batch),
    Retry(Batch),
    Undo {
        author: String,
        id: String,
        target: u64,
    },
    Redo {
        author: String,
        id: String,
        target: u64,
    },
}

struct Ink;

impl Host for Ink {
    type App = Engine;
    type Action = Request;
    type Reply = Result<Change, ink_model::Failure>;
    type Snap = Value;

    fn open(&self, _: &HostCtx) -> Result<Engine, Failure> {
        let document = Document {
            id: "board".into(),
            pages: PAGES
                .map(|id| Page {
                    id: id.into(),
                    name: id.into(),
                })
                .into(),
            ..Document::default()
        };
        Engine::new(document).map_err(|e| Failure::assert("open", e))
    }

    fn act(
        &self,
        engine: &mut Engine,
        request: Request,
        ctx: &HostCtx,
    ) -> Result<Self::Reply, Failure> {
        Ok(match request {
            Request::Retry(mut batch) if ctx.bug.as_deref() == Some(BUG) => {
                batch.request_id.push_str("-again");
                engine.apply_on(PAGES[0], batch)
            }
            Request::Apply(batch) | Request::Retry(batch) => engine.apply_on(PAGES[0], batch),
            Request::Undo { author, id, target } => engine.undo(&author, &id, Some(target), false),
            Request::Redo { author, id, target } => engine.redo(&author, &id, Some(target), false),
        })
    }

    fn observe(&self, engine: &Engine, _: &HostCtx) -> Option<Value> {
        let doc = engine.document();
        Some(serde_json::json!({ "revision": doc.revision, "pages": doc.pages }))
    }
}

#[derive(Serialize, Deserialize)]
pub(crate) enum Action {
    Read(usize),
    Rename { agent: usize, page: usize },
    InvalidBatch(usize),
    Retry(usize),
    Undo { agent: usize, edit: usize },
    Redo { agent: usize, edit: usize },
}

#[derive(Serialize)]
struct Edit {
    revision: u64,
    agent: usize,
    page: usize,
    before: String,
    after: String,
    undone: bool,
}

#[derive(Serialize)]
pub(crate) struct Model {
    revision: u64,
    names: [String; 2],
    changed: [u64; 2],
    read: [u64; 2],
    edits: Vec<Edit>,
    receipts: [Option<(Batch, Value)>; 2],
    outcome: &'static str,
}

impl Model {
    fn commit(&mut self, page: usize, name: String) {
        self.revision += 1;
        self.changed[page] = self.revision;
        self.names[page] = name;
    }
}

pub(crate) struct Collaboration;

impl Test for Collaboration {
    type State = Model;
    type Action = Action;

    fn info(&self) -> TestInfo {
        TestInfo {
            id: "ink-edits".into(),
            description: Some("Two agents rename pages, retry requests and reverse edits".into()),
            max_steps: Some(32),
            bug: Some(BUG.into()),
            hosts: vec!["ink".into()],
            services: None,
            concurrency: None,
            allow_pending: None,
            processes: None,
            cover: None,
        }
    }

    fn hosts(&self) -> Hosts {
        Hosts::new().host("ink", Ink)
    }

    fn state(&self) -> Model {
        Model {
            revision: 0,
            names: PAGES.map(String::from),
            changed: [0; 2],
            read: [0; 2],
            edits: vec![],
            receipts: [None, None],
            outcome: "open",
        }
    }

    fn choices(&self, w: &World<'_, Model>) -> Vec<Choice<Action>> {
        let mut choices = Vec::new();
        for agent in 0..AGENTS.len() {
            if w.state.read[agent] < w.state.revision {
                choices.push(Choice::exact(Action::Read(agent)).weight(4));
            }
            for page in 0..PAGES.len() {
                choices.push(Choice::exact(Action::Rename { agent, page }).weight(2));
            }
            choices.push(Choice::exact(Action::InvalidBatch(agent)));
            if w.state.receipts[agent].is_some() {
                choices.push(Choice::exact(Action::Retry(agent)).weight(2));
            }
            for owner in 0..AGENTS.len() {
                let edits = &w.state.edits;
                if let Some(edit) = edits.iter().rposition(|e| e.agent == owner && !e.undone) {
                    choices.push(Choice::exact(Action::Undo { agent, edit }));
                }
                if let Some(edit) = edits.iter().rposition(|e| e.agent == owner && e.undone) {
                    choices.push(Choice::exact(Action::Redo { agent, edit }));
                }
            }
        }
        choices
    }

    fn act(&self, w: &mut World<'_, Model>, action: Action) -> Result<(), Failure> {
        let id = format!("request-{}", w.step);
        let request = match action {
            Action::Read(agent) => {
                w.state.read[agent] = w.app::<Engine>("ink").document().revision;
                w.state.outcome = "read";
                return Ok(());
            }
            Action::Retry(agent) => {
                let (batch, _) = w.state.receipts[agent].as_ref().unwrap();
                Request::Retry(batch.clone())
            }
            Action::Rename { agent, .. } | Action::InvalidBatch(agent) => {
                let (page, base_revision) = match action {
                    Action::Rename { page, .. } => (page, w.state.read[agent]),
                    _ => (0, w.state.revision),
                };
                let mut commands = vec![Command::RenamePage {
                    id: PAGES[page].into(),
                    name: format!("draft-{}", w.step),
                }];
                if matches!(action, Action::InvalidBatch(_)) {
                    commands.push(Command::RenamePage {
                        id: "missing".into(),
                        name: "invalid".into(),
                    });
                }
                Request::Apply(Batch {
                    author: AGENTS[agent].into(),
                    request_id: id,
                    base_revision,
                    label: "Rename".into(),
                    commands,
                })
            }
            Action::Undo { agent, edit } => Request::Undo {
                author: AGENTS[agent].into(),
                id,
                target: w.state.edits[edit].revision,
            },
            Action::Redo { agent, edit } => Request::Redo {
                author: AGENTS[agent].into(),
                id,
                target: w.state.edits[edit].revision,
            },
        };
        w.send("ink", request);
        Ok(())
    }

    fn reply(&self, w: &mut World<'_, Model>, sent: &Sent, reply: Value) -> Result<(), Failure> {
        let result: Result<Change, ink_model::Failure> = serde_json::from_value(reply.clone())
            .map_err(|e| Failure::assert("receipt", e.to_string()))?;
        let model = &mut *w.state;
        let request = sent.decode::<Request>()?;
        let (author, id) = match request {
            Request::Retry(batch) => {
                let agent = AGENTS.iter().position(|a| *a == batch.author).unwrap();
                let (_, original) = model.receipts[agent].as_ref().unwrap();
                expect_eq!("retry-receipt", reply, *original);
                model.outcome = "retry";
                return Ok(());
            }
            Request::Apply(batch) => {
                if batch.commands.len() > 1 {
                    expect_eq!("reject-invalid", result.is_err(), true);
                    model.outcome = "invalid batch";
                    return Ok(());
                }
                let Command::RenamePage { id, name } = &batch.commands[0] else {
                    unreachable!()
                };
                let page = PAGES.iter().position(|p| p == id).unwrap();
                if model.changed[page] > batch.base_revision {
                    model.outcome = "stale conflict";
                    return expect_conflict(result);
                }
                model.outcome = if batch.base_revision < model.revision {
                    "independent stale edit"
                } else {
                    "rename"
                };
                let agent = AGENTS.iter().position(|a| *a == batch.author).unwrap();
                model.edits.push(Edit {
                    revision: model.revision + 1,
                    agent,
                    page,
                    before: model.names[page].clone(),
                    after: name.clone(),
                    undone: false,
                });
                model.commit(page, name.clone());
                model.receipts[agent] = Some((batch.clone(), reply));
                (batch.author, batch.request_id)
            }
            Request::Undo {
                ref author,
                ref id,
                target,
            }
            | Request::Redo {
                ref author,
                ref id,
                target,
            } => {
                let edit = model
                    .edits
                    .iter_mut()
                    .find(|e| e.revision == target)
                    .unwrap();
                if AGENTS[edit.agent] != author {
                    expect_eq!("author-ownership", result.is_err(), true);
                    model.outcome = "foreign history";
                    return Ok(());
                }
                let undo = matches!(request, Request::Undo { .. });
                let (from, to) = if undo {
                    (&edit.after, &edit.before)
                } else {
                    (&edit.before, &edit.after)
                };
                // Every rename has a unique name, so equality identifies the exact edit being reversed.
                if model.names[edit.page] != *from {
                    model.outcome = "dependent history";
                    return expect_conflict(result);
                }
                edit.undone = undo;
                let (page, name) = (edit.page, to.clone());
                model.commit(page, name);
                model.outcome = if undo { "undo" } else { "redo" };
                (author.clone(), id.clone())
            }
        };
        let change = result.map_err(|e| Failure::assert("expected-commit", e.to_string()))?;
        expect_eq!("receipt-revision", change.revision, model.revision);
        expect_eq!("receipt-author", change.author, author);
        expect_eq!("receipt-id", change.request_id, id);
        Ok(())
    }

    fn check(&self, w: &World<'_, Model>) -> Result<(), Failure> {
        let engine = w.app::<Engine>("ink");
        let doc = engine.document();
        let model = &*w.state;
        expect_eq!("revision", doc.revision, model.revision);
        let pages = PAGES
            .map(String::from)
            .into_iter()
            .zip(&model.names)
            .map(|(id, name)| Page {
                id,
                name: name.clone(),
            })
            .collect::<Vec<_>>();
        expect_eq!("pages", doc.pages, pages);
        let history: Vec<_> = engine
            .history()
            .map(|e| (e.revision, e.author, e.undone))
            .collect();
        let expected: Vec<_> = model
            .edits
            .iter()
            .map(|e| (e.revision, AGENTS[e.agent].to_owned(), e.undone))
            .collect();
        expect_eq!("history", history, expected);
        w.collect(model.outcome);
        Ok(())
    }
}

fn expect_conflict(result: Result<Change, ink_model::Failure>) -> Result<(), Failure> {
    match result {
        Err(e) if !e.conflicts.is_empty() => Ok(()),
        other => Err(Failure::assert(
            "conflict",
            format!("expected conflict, got {other:?}"),
        )),
    }
}
