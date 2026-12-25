use ink_engine::Engine;
use ink_model::{Batch, Change, Kind};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use tear_host::{Failure, expect_eq};

use crate::{scenario::Scenario, support::*};

#[derive(Serialize, Deserialize)]
pub enum Action {
    Read(usize),
    Set { agent: usize, field: usize },
    SetBoth(usize),
    Retry(usize),
    ReuseId(usize),
}

const AUTHORS: [&str; 2] = ["A", "B"];
const FIELDS: [&str; 2] = ["x", "y"];

pub struct Fields {
    engine: Engine,
    read: [u64; 2],
    changed: [u64; 2],
    position: [f32; 2],
    receipts: [Option<(Batch, Change)>; 2],
    revision: u64,
}

impl Scenario for Fields {
    const ID: &'static str = "ink-fields";
    type Action = Action;

    fn open() -> Result<Self, Failure> {
        Ok(Self {
            engine: start(vec![create("card", Kind::Rectangle, None)])?,
            read: [1; 2],
            changed: [1; 2],
            position: [0.; 2],
            receipts: [None, None],
            revision: 1,
        })
    }

    fn choices(&self) -> Vec<Action> {
        let mut choices = Vec::new();
        for agent in 0..2 {
            if self.read[agent] != self.revision {
                choices.push(Action::Read(agent));
            }
            for field in 0..2 {
                choices.push(Action::Set { agent, field });
            }
            choices.push(Action::SetBoth(agent));
            if self.receipts[agent].is_some() {
                choices.extend([Action::Retry(agent), Action::ReuseId(agent)]);
            }
        }
        choices
    }

    fn apply(&mut self, action: Action, step: usize) -> Result<&'static str, Failure> {
        let (agent, fields): (_, &[usize]) = match action {
            Action::Read(agent) => {
                self.read[agent] = self.engine.document().revision;
                return Ok("refresh");
            }
            Action::Retry(agent) | Action::ReuseId(agent) => {
                let (request, receipt) = self.receipts[agent].as_ref().unwrap();
                let mut request = request.clone();
                if matches!(action, Action::ReuseId(_)) {
                    request.commands.push(update("card", "name", "collision"));
                    reject(&mut self.engine, request, false)?;
                    return Ok("id collision");
                }
                let reply = self
                    .engine
                    .apply(request)
                    .map_err(|e| Failure::assert("retry", e.to_string()))?;
                expect_eq!("original-receipt", reply, receipt);
                return Ok("retry");
            }
            Action::Set { agent, field } => (agent, &[field]),
            Action::SetBoth(agent) => (agent, &[0, 1]),
        };
        let base = self.read[agent];
        let value = step as f32;
        let commands = fields
            .iter()
            .map(|&i| update("card", FIELDS[i], value))
            .collect();
        let request = batch(AUTHORS[agent], step, base, commands);
        if fields.iter().any(|&i| self.changed[i] > base) {
            reject(&mut self.engine, request, true)?;
            return Ok(if fields.len() == 2 {
                "atomic conflict"
            } else {
                "field conflict"
            });
        }
        let stale = base < self.revision;
        let change = commit(&mut self.engine, request.clone())?;
        self.receipts[agent] = Some((request, change));
        self.revision += 1;
        for &i in fields {
            self.position[i] = value;
            self.changed[i] = self.revision;
        }
        Ok(if stale { "merged stale field" } else { "move" })
    }

    fn observe(&self) -> Value {
        let doc = self.engine.document();
        let card = &doc.nodes["card"];
        json!({"revision": doc.revision, "x": card.x, "y": card.y, "reads": self.read})
    }

    fn check(&self) -> Result<(), Failure> {
        let doc = self.engine.document();
        let card = &doc.nodes["card"];
        expect_eq!("card-position", [card.x, card.y], self.position);
        expect_eq!("card-name", card.name, "card");
        expect_eq!("revision", doc.revision, self.revision);
        expect_eq!(
            "history-count",
            self.engine.history().count(),
            self.revision
        );
        expect_eq!(
            "event-count",
            self.engine.changes_since(0).unwrap().len(),
            self.revision
        );
        Ok(())
    }
}
