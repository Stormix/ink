//! Short claims on frames, so that agents can stay out of each other's way.
//!
//! A claim is advice. It never stops an edit, is never saved and says nothing about the user, who
//! can always edit. The server keeps the claims and shows them in each agent's presence.

use std::collections::{BTreeMap, HashSet};
use std::time::{Duration, Instant};

use ink_model::{Change, Document, Kind};
use ink_owner::Snapshot;
use serde::Deserialize;
use serde_json::{Value, json};

use crate::credit::Names;
use crate::read;
use crate::wire::Fault;

pub const SHORTEST: u64 = 10;
pub const LONGEST: u64 = 900;
pub const USUAL: u64 = 300;
/// For one agent in one document.
const MOST: usize = 16;
/// Layers one warning lists.
const MAX_LAYERS: usize = 20;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Reserve {
    node_id: String,
    #[serde(default = "usual")]
    seconds: u64,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Renew {
    node_id: Option<String>,
    #[serde(default = "usual")]
    seconds: u64,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Release {
    node_id: Option<String>,
}

fn usual() -> u64 {
    USUAL
}

struct Claim {
    frame: String,
    session: String,
    until: Instant,
}

#[derive(Default)]
pub struct Reservations(Vec<Claim>);

impl Reservations {
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// Drops claims that ran out and claims on frames that are gone.
    pub fn settle(&mut self, document: &Document) {
        let now = Instant::now();
        self.0
            .retain(|claim| claim.until > now && is_frame(document, &claim.frame));
    }

    pub fn leave(&mut self, session: &str) {
        self.0.retain(|claim| claim.session != session);
    }

    pub fn frames_of(&self, session: &str) -> Vec<String> {
        let own = self.0.iter().filter(|claim| claim.session == session);
        own.map(|claim| claim.frame.clone()).collect()
    }

    /// Frames other agents hold, with who holds each.
    pub fn of_others(&self, session: &str) -> BTreeMap<String, String> {
        let others = self.0.iter().filter(|claim| claim.session != session);
        others
            .map(|claim| (claim.frame.clone(), claim.session.clone()))
            .collect()
    }

    pub fn list(&self, snapshot: &Snapshot, names: &Names, session: &str) -> Vec<Value> {
        let claims = self.0.iter();
        claims
            .map(|claim| describe(claim, snapshot, names, session))
            .collect()
    }

    /// Claims a frame, or extends the agent's own claim on it.
    pub fn reserve(
        &mut self,
        snapshot: &Snapshot,
        names: &Names,
        session: &str,
        params: Reserve,
    ) -> Result<Value, Fault> {
        let until = deadline(params.seconds)?;
        let frame = params.node_id;
        read::node_page(snapshot, &frame, None)?;
        let document = &snapshot.document;
        if !is_frame(document, &frame) {
            return Err(Fault::invalid(format!(
                "node '{frame}' is not a frame; reserve the frame it is in"
            )));
        }
        let inside = subtree(document, &frame);
        let rival = self.0.iter().find(|claim| {
            claim.session != session
                && (inside.contains(claim.frame.as_str())
                    || subtree(document, &claim.frame).contains(frame.as_str()))
        });
        if let Some(rival) = rival {
            let held = describe(rival, snapshot, names, session);
            return Err(Fault {
                revision: Some(document.revision),
                details: Some(Box::new(json!({ "reservation": held }))),
                ..Fault::new(
                    "reserved",
                    format!(
                        "{} reserved frame '{}' for another {} seconds; work somewhere else, or wait until it is released",
                        names.of(&rival.session),
                        rival.frame,
                        left(rival),
                    ),
                )
            });
        }
        let known = self
            .0
            .iter()
            .position(|claim| claim.session == session && claim.frame == frame);
        let index = match known {
            Some(index) => {
                self.0[index].until = until;
                index
            }
            None => {
                if self.frames_of(session).len() == MOST {
                    return Err(Fault::new(
                        "rejected",
                        format!("you already hold {MOST} frames; release one first"),
                    ));
                }
                self.0.push(Claim {
                    frame,
                    session: session.into(),
                    until,
                });
                self.0.len() - 1
            }
        };
        Ok(json!({ "reservation": describe(&self.0[index], snapshot, names, session) }))
    }

    /// Extends claims the agent still holds. One that ran out may belong to someone else by now.
    pub fn renew(
        &mut self,
        snapshot: &Snapshot,
        names: &Names,
        session: &str,
        params: Renew,
    ) -> Result<Value, Fault> {
        let until = deadline(params.seconds)?;
        let wanted = params.node_id.as_deref();
        let mut renewed = Vec::new();
        for claim in &mut self.0 {
            if claim.session == session && wanted.is_none_or(|id| id == claim.frame) {
                claim.until = until;
                renewed.push(describe(claim, snapshot, names, session));
            }
        }
        if renewed.is_empty() {
            return Err(Fault::new(
                "not_reserved",
                "you hold no such reservation; it may have expired. Read the frame again, then use reserve_frame",
            ));
        }
        Ok(json!({ "reservations": renewed }))
    }

    /// Gives up claims. Releasing one that already ended succeeds with an empty list.
    pub fn release(&mut self, session: &str, params: Release) -> Result<Value, Fault> {
        let wanted = params.node_id.as_deref();
        let matches = |claim: &Claim| wanted.is_none_or(|id| id == claim.frame);
        if wanted.is_some()
            && self
                .0
                .iter()
                .any(|claim| claim.session != session && matches(claim))
        {
            return Err(Fault::new(
                "not_yours",
                "another agent holds this reservation; only they can release it",
            ));
        }
        let mut released = Vec::new();
        self.0.retain(|claim| {
            let ends = claim.session == session && matches(claim);
            if ends {
                released.push(claim.frame.clone());
            }
            !ends
        });
        Ok(json!({ "released": released }))
    }
}

/// What a change touched inside `frames`, which other agents hold. `documents` are the ones before
/// and after it, because a deleted layer is only in the first and a new one only in the second.
pub fn overlaps(
    frames: &BTreeMap<String, String>,
    documents: [&Document; 2],
    change: &Change,
    names: &Names,
) -> Vec<Value> {
    frames
        .iter()
        .filter_map(|(frame, session)| {
            let inside = documents.map(|document| subtree(document, frame));
            let touched: Vec<_> = change
                .affected
                .iter()
                .filter(|id| {
                    let authored = id.split('/').next().unwrap_or(id);
                    inside.iter().any(|layers| layers.contains(authored))
                })
                .collect();
            if touched.is_empty() {
                return None;
            }
            let holder = names.of(session);
            Some(json!({
                "node_id": frame,
                "reserved_by": holder,
                "layers": &touched[..touched.len().min(MAX_LAYERS)],
                "layer_count": touched.len(),
                "message": format!(
                    "Your edit was applied, but it changed frame '{frame}', which {holder} reserved. Work somewhere else, or undo it if the user did not ask for it."
                ),
            }))
        })
        .collect()
}

fn deadline(seconds: u64) -> Result<Instant, Fault> {
    if !(SHORTEST..=LONGEST).contains(&seconds) {
        return Err(Fault::invalid(format!(
            "seconds must be between {SHORTEST} and {LONGEST}"
        )));
    }
    Ok(Instant::now() + Duration::from_secs(seconds))
}

fn left(claim: &Claim) -> u64 {
    let left = claim.until.saturating_duration_since(Instant::now());
    left.as_millis().div_ceil(1000) as u64
}

fn describe(claim: &Claim, snapshot: &Snapshot, names: &Names, session: &str) -> Value {
    let node = snapshot.document.nodes.get(&claim.frame);
    json!({
        "node_id": claim.frame,
        "name": node.map(|node| &node.name),
        "page_id": snapshot.document.page_of(&claim.frame),
        "reserved_by": names.of(&claim.session),
        "session": claim.session,
        "yours": claim.session == session,
        "expires_in_seconds": left(claim),
    })
}

/// Sticky notes are frames too, but nobody designs in one.
fn is_frame(document: &Document, id: &str) -> bool {
    let node = document.nodes.get(id);
    node.is_some_and(|node| node.kind == Kind::Frame && node.shape.note.is_none())
}

/// A layer and everything in it. Empty when the document does not have it.
fn subtree<'a>(document: &'a Document, id: &str) -> HashSet<&'a str> {
    let mut found = HashSet::new();
    let mut stack: Vec<_> = document.nodes.get_key_value(id).into_iter().collect();
    while let Some((id, node)) = stack.pop() {
        if found.insert(id.as_str()) {
            let children = node.children.iter();
            stack.extend(children.filter_map(|child| document.nodes.get_key_value(child)));
        }
    }
    found
}
