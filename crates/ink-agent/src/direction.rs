//! A new design starts with a direction, which Ink pins to its frame as a comment.

use std::time::{SystemTime, UNIX_EPOCH};

use ink_model::{Batch, Command, Comment, Document, Failure, Kind, Patch, Point};
use ink_owner::Owner;
use serde::Deserialize;
use serde_json::{Value, json};
use uuid::Uuid;

use crate::wire::Fault;

pub const NEEDED: &str = "direction_needed";
/// How a comment that records a direction begins. People can write one on a frame too.
const MARK: &str = "Direction: ";
const LONGEST: usize = 4000;
const MOST_LISTED: usize = 12;
const ATTEMPTS: usize = 8;

/// What an agent sends with an edit that starts a new design. A harness's bridge sends it with
/// every edit, empty when the agent gave none, and that is what turns the check on.
#[derive(Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Direction {
    follows: Option<String>,
    audience: String,
    idea: String,
    outline: Vec<String>,
    system: String,
}

/// What a new design keeps to.
pub enum Kept {
    /// A direction to pin to this frame.
    New { frame: String, text: String },
    /// The comment of a direction recorded earlier.
    Recorded(String),
}

/// Fails when `commands` start a new design without a direction. `None` when they start none, or
/// when nobody asked for the check.
pub fn check(
    document: &Document,
    commands: &[Command],
    given: Option<&Direction>,
) -> Result<Option<Kept>, Fault> {
    let Some(given) = given else {
        return Ok(None);
    };
    let Some(frame) = commands
        .iter()
        .find_map(|command| new_design(document, command))
    else {
        return Ok(None);
    };
    if let Some(id) = &given.follows {
        return match recorded(document).find(|comment| &comment.id == id) {
            Some(_) => Ok(Some(Kept::Recorded(id.clone()))),
            None => Err(Fault::invalid(format!(
                "there is no recorded direction '{id}'; the document summary lists them in directions"
            ))),
        };
    }
    let outline: Vec<_> = given
        .outline
        .iter()
        .map(|line| line.trim())
        .filter(|line| !line.is_empty())
        .collect();
    let (idea, audience) = (given.idea.trim(), given.audience.trim());
    if idea.is_empty() || audience.is_empty() || outline.is_empty() {
        return Err(Fault {
            details: Some(Box::new(json!({ "directions": list(document) }))),
            ..Fault::new(
                NEEDED,
                "This edit adds a top-level frame, which starts a new design, so it needs a direction. Nothing was changed. Send it again with direction: { audience, idea, outline }, or with direction: { follows } and the id of a recorded direction to keep to that one. read_skill with skill ink:ink-design and a task returns the guides for choosing one. Edits inside existing frames need no direction.",
            )
        });
    }
    let mut text = format!("{MARK}{idea}\nFor: {audience}");
    for (index, line) in outline.iter().enumerate() {
        text.push_str(&format!("\n{}. {line}", index + 1));
    }
    let system = given.system.trim();
    if !system.is_empty() {
        text.push_str(&format!("\nSystem: {system}"));
    }
    if text.len() > LONGEST {
        return Err(Fault::invalid(format!(
            "the direction is {} characters; keep it under {LONGEST}",
            text.len()
        )));
    }
    // Stating the same direction for each frame of a set must not pin it to every one.
    if let Some(same) = recorded(document).find(|comment| comment.text == text) {
        return Ok(Some(Kept::Recorded(same.id.clone())));
    }
    Ok(Some(Kept::New {
        frame: frame.into(),
        text,
    }))
}

/// The top-level frame a command adds. A component is a part of a design, not a new one.
fn new_design<'a>(document: &Document, command: &'a Command) -> Option<&'a str> {
    let design = |node: &ink_model::Node| node.kind == Kind::Frame && !node.component;
    match command {
        Command::Create {
            node, parent: None, ..
        } if design(node) => Some(&node.id),
        Command::Duplicate { id, new_id, .. }
            if document.roots.contains(id) && document.nodes.get(id).is_some_and(design) =>
        {
            Some(new_id)
        }
        _ => None,
    }
}

/// Open comments that give a layer its direction.
fn recorded(document: &Document) -> impl Iterator<Item = &Comment> {
    document.comments.iter().filter(|comment| {
        !comment.resolved
            && comment.text.starts_with(MARK)
            && comment
                .node_id
                .as_ref()
                .is_some_and(|id| document.nodes.contains_key(id))
    })
}

/// The recorded directions as an agent reads them, newest first.
pub fn list(document: &Document) -> Vec<Value> {
    let mut found: Vec<_> = recorded(document).collect();
    found.sort_by_key(|comment| std::cmp::Reverse(comment.created_at));
    found
        .into_iter()
        .take(MOST_LISTED)
        .map(|comment| {
            let frame = comment
                .node_id
                .as_ref()
                .and_then(|id| document.nodes.get(id));
            json!({
                "id": comment.id,
                "node_id": comment.node_id,
                "frame": frame.map(|node| &node.name),
                "by": comment.author,
                "text": comment.text,
            })
        })
        .collect()
}

/// Records what a committed edit keeps to, and says so for the agent. The edit stands when the
/// comment fails.
pub fn record(owner: &Owner, session: &str, author: &str, kept: Kept) -> Value {
    match kept {
        Kept::Recorded(id) => json!({ "follows": id }),
        Kept::New { frame, text } => match pin(owner, session, author, &frame, &text) {
            Ok(id) => json!({ "id": id, "pinned_to": frame }),
            Err(fault) => json!({ "not_recorded": fault.message }),
        },
    }
}

/// Pins a direction to its frame. Comments are one property of the document, so when somebody
/// changes another comment first, this one is added on top of theirs.
pub fn pin(
    owner: &Owner,
    session: &str,
    author: &str,
    frame: &str,
    text: &str,
) -> Result<String, Fault> {
    let id = Uuid::new_v4().to_string();
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |time| time.as_millis() as u64);
    let mut attempt = 0;
    loop {
        attempt += 1;
        let snapshot = owner.snapshot();
        let place = snapshot
            .scene
            .get(frame)
            .zip(snapshot.document.page_of(frame));
        let Some((item, page)) = place else {
            return Err(Fault::new("rejected", "the new frame is not on a page"));
        };
        let comment = Comment {
            id: id.clone(),
            page_id: page.into(),
            node_id: Some(frame.into()),
            position: Point {
                x: item.local.width,
                y: 0.,
            },
            author: author.into(),
            session: session.into(),
            text: text.into(),
            created_at: now,
            updated_at: now,
            ..Comment::default()
        };
        comment.validate().map_err(Fault::invalid)?;
        let mut comments = snapshot.document.comments.clone();
        comments.push(comment);
        let mut patch = Patch::new();
        patch.insert("comments".into(), json!(comments));
        let batch = Batch {
            // An author of its own keeps the agent's next undo on the design, not on this pin.
            author: format!("{session}-direction"),
            request_id: format!("{id}#{attempt}"),
            base_revision: snapshot.document.revision,
            label: "Record direction".into(),
            commands: vec![Command::SetDocument { patch }],
        };
        match owner.apply_on(page, batch) {
            Ok(_) => return Ok(id),
            Err(Failure { conflicts, .. }) if !conflicts.is_empty() && attempt < ATTEMPTS => {}
            Err(failure) => return Err(failure.into()),
        }
    }
}
