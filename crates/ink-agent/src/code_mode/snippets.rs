//! Programs kept for a short while, so an agent can fix or repeat one without sending it again.

use std::collections::VecDeque;

use serde::Deserialize;
use serde_json::{Map, Value, json};

use crate::wire::Fault;

const KEPT: usize = 32;
const KEPT_BYTES: usize = 1024 * 1024;

#[derive(Clone)]
pub struct Snippet {
    pub id: String,
    pub source: String,
    /// The other arguments it ran with, which a later run takes over unless it gives its own.
    pub arguments: Map<String, Value>,
}

#[derive(Default)]
pub struct Snippets {
    kept: VecDeque<Snippet>,
    made: u64,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Replacement {
    old: String,
    new: String,
    #[serde(default)]
    all: bool,
}

impl Snippets {
    /// Returns the id to use next time. A program that is already here keeps its id.
    pub fn keep(&mut self, source: &str, arguments: Map<String, Value>) -> String {
        let same = |known: &Snippet| known.source == source && known.arguments == arguments;
        if let Some(index) = self.kept.iter().position(same) {
            let known = self.kept.remove(index).expect("the index was just found");
            let id = known.id.clone();
            self.kept.push_back(known);
            return id;
        }
        self.made += 1;
        let id = format!("snippet-{}", self.made);
        self.kept.push_back(Snippet {
            id: id.clone(),
            source: source.into(),
            arguments,
        });
        while self.kept.len() > KEPT
            || self.kept.len() > 1 && self.kept.iter().map(size).sum::<usize>() > KEPT_BYTES
        {
            self.kept.pop_front();
        }
        id
    }

    pub fn get(&self, id: &str) -> Result<Snippet, Fault> {
        let found = self.kept.iter().find(|snippet| snippet.id == id);
        found.cloned().ok_or_else(|| {
            Fault::new(
                "snippet_gone",
                format!(
                    "there is no snippet '{id}' in this session; only the last {KEPT} are kept, so send the source again"
                ),
            )
        })
    }

    pub fn list(&self) -> Value {
        let mut list: Vec<_> = self
            .kept
            .iter()
            .map(|snippet| {
                let mut shown = json!({
                    "snippet_id": snippet.id,
                    "lines": snippet.source.lines().count(),
                });
                for name in ["document_id", "page_id", "label"] {
                    if let Some(value) = snippet.arguments.get(name) {
                        shown[name] = value.clone();
                    }
                }
                shown
            })
            .collect();
        list.reverse();
        json!(list)
    }
}

fn size(snippet: &Snippet) -> usize {
    let arguments = snippet.arguments.values();
    snippet.source.len()
        + arguments
            .map(|value| value.to_string().len())
            .sum::<usize>()
}

/// Applies replacements in order. Each has to match exactly once, or say that it means every match.
pub fn replace(source: &str, replacements: &[Replacement]) -> Result<String, Fault> {
    let mut source = source.to_owned();
    for (index, Replacement { old, new, all }) in replacements.iter().enumerate() {
        let number = index + 1;
        if old.is_empty() {
            return Err(Fault::invalid(format!(
                "replacement {number}: old is empty"
            )));
        }
        match source.matches(old.as_str()).count() {
            0 => {
                return Err(Fault::new(
                    "no_match",
                    format!(
                        "replacement {number}: the program does not contain this text; copy it exactly, with its spaces and line breaks"
                    ),
                ));
            }
            1 => {}
            _ if *all => {}
            count => {
                return Err(Fault::new(
                    "no_match",
                    format!(
                        "replacement {number}: this text occurs {count} times; include more of what is around it, or set all"
                    ),
                ));
            }
        }
        source = source.replace(old.as_str(), new);
    }
    Ok(source)
}
