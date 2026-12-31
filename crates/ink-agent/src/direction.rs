//! A new design starts with a direction, which Ink pins to its frame as a comment.

use ink_model::{Batch, Brief, Command, Comment, Document, Failure, Kind, Patch, Point};
use ink_owner::{Owner, Snapshot};
use serde::Deserialize;
use serde_json::{Value, json};
use uuid::Uuid;

use crate::{comments::now, wire::Fault};

pub const NEEDED: &str = "direction_needed";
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
    /// A direction to pin to `frame`. The edit's other new frames follow it.
    New {
        frame: String,
        followers: Vec<String>,
        text: String,
    },
    /// The comment of a direction recorded earlier, and the new frames that follow it.
    Recorded { id: String, frames: Vec<String> },
}

impl Kept {
    pub(crate) fn selected(self, layers: &[String]) -> Option<Self> {
        match self {
            Self::New {
                frame,
                followers,
                text,
            } => {
                let mut frames = std::iter::once(frame)
                    .chain(followers)
                    .filter(|id| layers.contains(id));
                Some(Self::New {
                    frame: frames.next()?,
                    followers: frames.collect(),
                    text,
                })
            }
            Self::Recorded { id, mut frames } => {
                frames.retain(|frame| layers.contains(frame));
                (!frames.is_empty()).then_some(Self::Recorded { id, frames })
            }
        }
    }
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
    let mut frames: Vec<String> = commands
        .iter()
        .filter_map(|command| new_design(document, command))
        .map(str::to_owned)
        .collect();
    if frames.is_empty() {
        return Ok(None);
    }
    if let Some(id) = &given.follows {
        return match document.directions().find(|comment| &comment.id == id) {
            Some(_) => Ok(Some(Kept::Recorded {
                id: id.clone(),
                frames,
            })),
            None => Err(Fault::invalid(format!(
                "there is no recorded direction '{id}'; the document summary lists them in directions"
            ))),
        };
    }
    let brief = Brief {
        idea: given.idea.trim().into(),
        audience: given.audience.trim().into(),
        outline: given
            .outline
            .iter()
            .map(|line| line.trim())
            .filter(|line| !line.is_empty())
            .map(str::to_owned)
            .collect(),
        system: given.system.trim().into(),
    };
    if brief.idea.is_empty() || brief.audience.is_empty() || brief.outline.is_empty() {
        return Err(Fault {
            details: Some(Box::new(json!({ "directions": list(document) }))),
            ..Fault::new(
                NEEDED,
                "This edit adds a top-level frame, which starts a new design, so it needs a direction. Nothing was changed. Send it again with direction: { audience, idea, outline }, or with direction: { follows } and the id of a recorded direction to keep to that one. read_skill with skill ink:ink-design and a task returns the guides for choosing one. Edits inside existing frames need no direction.",
            )
        });
    }
    let text = brief.write();
    if text.len() > LONGEST {
        return Err(Fault::invalid(format!(
            "the direction is {} characters; keep it under {LONGEST}",
            text.len()
        )));
    }
    // Stating the same direction for each frame of a set must not pin it to every one.
    if let Some(same) = document.directions().find(|comment| comment.text == text) {
        return Ok(Some(Kept::Recorded {
            id: same.id.clone(),
            frames,
        }));
    }
    let frame = frames.remove(0);
    Ok(Some(Kept::New {
        frame,
        followers: frames,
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

pub fn guidance(document: &Document) -> Vec<Value> {
    let mut notes: Vec<_> = document
        .comments
        .iter()
        .filter_map(|c| {
            let d = c.decision.as_ref()?;
            (d.guidance
                && c.node_id
                    .as_ref()
                    .is_none_or(|id| document.nodes.contains_key(id)))
            .then_some((c, d))
        })
        .collect();
    notes.sort_by_key(|(c, _)| std::cmp::Reverse(c.updated_at));
    notes
        .into_iter()
        .take(MOST_LISTED)
        .map(|(c, d)| {
            json!({
                "id": c.id, "node_id": c.node_id, "page_id": c.page(document),
                "decision": c.text, "rationale": d.rationale
            })
        })
        .collect()
}

/// The recorded directions as an agent reads them, newest first.
pub fn list(document: &Document) -> Vec<Value> {
    let mut found: Vec<_> = document.directions().collect();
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
        Kept::Recorded { id, frames } => match follow(owner, session, &id, &frames) {
            Ok(()) => json!({ "follows": id }),
            Err(fault) => json!({ "follows": id, "not_recorded": fault.message }),
        },
        Kept::New {
            frame,
            followers,
            text,
        } => match pin(owner, session, author, &frame, &followers, &text) {
            Ok(id) => json!({ "id": id, "pinned_to": frame }),
            Err(fault) => json!({ "not_recorded": fault.message }),
        },
    }
}

/// Pins a direction to its frame.
fn pin(
    owner: &Owner,
    session: &str,
    author: &str,
    frame: &str,
    followers: &[String],
    text: &str,
) -> Result<String, Fault> {
    let id = Uuid::new_v4().to_string();
    let now = now();
    amend(
        owner,
        session,
        frame,
        "Record direction",
        |snapshot, page, comments| {
            let item = snapshot.scene.get(frame).ok_or_else(lost)?;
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
                followed_by: followers.to_vec(),
                created_at: now,
                updated_at: now,
                ..Comment::default()
            };
            comment.validate().map_err(Fault::invalid)?;
            comments.push(comment);
            Ok(true)
        },
    )?;
    Ok(id)
}

/// Notes on a recorded direction that these frames keep to it.
fn follow(owner: &Owner, session: &str, id: &str, frames: &[String]) -> Result<(), Fault> {
    let Some(first) = frames.first() else {
        return Ok(());
    };
    let now = now();
    amend(
        owner,
        session,
        first,
        "Follow direction",
        |_, _, comments| {
            let comment = comments
                .iter_mut()
                .find(|comment| comment.id == id)
                .ok_or_else(|| Fault::new("rejected", "the direction was deleted"))?;
            let before = comment.followed_by.len();
            for frame in frames {
                if comment.node_id.as_ref() != Some(frame) && !comment.followed_by.contains(frame) {
                    comment.followed_by.push(frame.clone());
                }
            }
            if comment.followed_by.len() == before {
                return Ok(false);
            }
            comment.updated_at = now;
            comment.validate().map_err(Fault::invalid)?;
            Ok(true)
        },
    )
}

fn lost() -> Fault {
    Fault::new("rejected", "the new frame is not on a page")
}

/// Commits a change to the comments, unless `edit` finds nothing to do. They are one property of the document, so when somebody
/// changes another comment first, this change is made again on top of theirs.
fn amend(
    owner: &Owner,
    session: &str,
    frame: &str,
    label: &str,
    edit: impl Fn(&Snapshot, &str, &mut Vec<Comment>) -> Result<bool, Fault>,
) -> Result<(), Fault> {
    let request = Uuid::new_v4();
    let mut attempt = 0;
    loop {
        attempt += 1;
        let snapshot = owner.snapshot();
        let page = snapshot.document.page_of(frame).ok_or_else(lost)?;
        let mut comments = snapshot.document.comments.clone();
        if !edit(&snapshot, page, &mut comments)? {
            return Ok(());
        }
        let mut patch = Patch::new();
        patch.insert("comments".into(), json!(comments));
        let batch = Batch {
            // An author of its own keeps the agent's next undo on the design, not on this pin.
            author: format!("{session}-direction"),
            request_id: format!("{request}#{attempt}"),
            base_revision: snapshot.document.revision,
            label: label.into(),
            commands: vec![Command::SetDocument { patch }],
        };
        match owner.apply_on(page, batch) {
            Ok(_) => return Ok(()),
            Err(Failure { conflicts, .. }) if !conflicts.is_empty() && attempt < ATTEMPTS => {}
            Err(failure) => return Err(failure.into()),
        }
    }
}
