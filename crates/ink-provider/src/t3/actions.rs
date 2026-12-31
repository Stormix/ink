//! Each T3 run can submit one action. Keep its inspected base on redelivery.
use anyhow::{Result, ensure};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::VecDeque;

pub(super) fn schema() -> Value {
    json!({
        "type":"object", "required":["action"], "additionalProperties":false,
        "properties":{
            "action":{"type":"string","enum":["reply","get_state","search","read_skill","execute"]},
            "message":{"type":"string","description":"Markdown answer for reply"},
            "query":{"type":"string","description":"API keywords for search"},
            "skill":{"type":"string","description":"Skill ID for read_skill"},
            "file":{"type":"string","description":"File of that skill for read_skill"},
            "focus":{"type":"string"},
            "base_revision":{"type":"integer","minimum":0},
            "direction":{"type":"object","additionalProperties":false,"properties":{
                "audience":{"type":"string"},"idea":{"type":"string"},"system":{"type":"string"},
                "outline":{"type":"array","items":{"type":"string"}},"follows":{"type":"string"}
            }},
            "source":{"type":"string","description":"Ink JavaScript for execute"},
            "label":{"type":"string","description":"Short edit label for execute"},
            "page_id":{"type":"string"},
            "scope":{"type":"string","enum":["page","document"],"description":"For execute. Default page"},
            "replaces":{"type":"string","description":"For execute: id of the pending proposal this edit takes the place of"},
            "dry_run":{"type":"boolean"}
        }
    })
}

#[derive(Default, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub(super) enum Scope {
    #[default]
    Page,
    Document,
}

#[derive(Deserialize)]
#[serde(tag = "action", rename_all = "snake_case", deny_unknown_fields)]
pub(super) enum Action {
    Reply {
        message: String,
    },
    GetState {
        page_id: Option<String>,
        focus: Option<String>,
    },
    Search {
        query: String,
    },
    ReadSkill {
        skill: String,
        file: String,
    },
    Execute {
        source: String,
        label: String,
        page_id: Option<String>,
        #[serde(default)]
        scope: Scope,
        replaces: Option<String>,
        base_revision: Option<u64>,
        direction: Option<Value>,
        #[serde(default)]
        dry_run: bool,
    },
}

#[derive(Default)]
pub(super) struct Actions {
    pub inspected: Option<u64>,
    runs: VecDeque<(String, Option<u64>)>,
}

impl Actions {
    pub fn request(&mut self, action: Action, run_id: &str) -> Result<(&'static str, Value)> {
        let (tool, args) = match action {
            Action::Reply { .. } => unreachable!(),
            Action::GetState { page_id, focus } => {
                ("get_state", json!({ "page_id":page_id, "focus":focus }))
            }
            Action::Search { query } => ("search", json!({ "query":query })),
            Action::ReadSkill { skill, file } => {
                ("read_skill", json!({ "skill":skill, "file":file }))
            }
            Action::Execute {
                source,
                label,
                page_id,
                scope,
                replaces,
                base_revision,
                direction,
                dry_run,
            } => {
                ensure!(
                    !label.trim().is_empty(),
                    "The Ink request needs an edit label."
                );
                ("execute", {
                    use sha2::{Digest, Sha256};
                    // One submitted action per T3 run. A redelivery keeps the same receipt key.
                    let id = format!("t3-{:x}", Sha256::digest(run_id.as_bytes()));
                    let base = if let Some((_, base)) = self.runs.iter().find(|(key, _)| key == &id)
                    {
                        *base
                    } else {
                        if self.runs.len() >= 256 {
                            self.runs.pop_front();
                        }
                        self.runs.push_back((id.clone(), self.inspected));
                        self.inspected
                    };
                    json!({ "request_id": id, "base_revision":base_revision.or(base), "direction":direction, "source":source, "label":label, "page_id":page_id, "scope":scope, "replaces":replaces, "dry_run":dry_run })
                })
            }
        };
        Ok((tool, args))
    }
}
