//! Pinned comments, edited as ordinary document changes.

use std::time::{SystemTime, UNIX_EPOCH};

use ink_model::{Batch, Change, Command, Comment, CommentReply, Failure, Patch, Point, Presence};
use ink_owner::{EditPermit, Owner, Snapshot};
use serde::Deserialize;
use serde_json::{Value, json};
use uuid::Uuid;

use crate::read::{node_page, resolve_page};
use crate::wire::Fault;

const ATTEMPTS: usize = 8;
const MAX_LISTED: usize = 500;

#[derive(Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct List {
    page_id: Option<String>,
    node_id: Option<String>,
    comment_id: Option<String>,
    resolved: Option<bool>,
    available: bool,
    limit: Option<usize>,
}

#[derive(Deserialize)]
#[serde(tag = "action", rename_all = "snake_case", deny_unknown_fields)]
pub enum Edit {
    Add {
        page_id: Option<String>,
        node_id: Option<String>,
        position: Option<Point>,
        text: String,
        #[serde(default)]
        references: Vec<String>,
    },
    Reply {
        comment_id: String,
        text: String,
    },
    Edit {
        comment_id: String,
        reply_id: Option<String>,
        text: Option<String>,
        references: Option<Vec<String>>,
    },
    Resolve {
        comment_id: String,
    },
    Reopen {
        comment_id: String,
    },
    Move {
        comment_id: String,
        page_id: Option<String>,
        node_id: Option<String>,
        position: Option<Point>,
    },
    Delete {
        comment_id: String,
        reply_id: Option<String>,
    },
}

fn holder<'a>(snapshot: &'a Snapshot, comment: &Comment) -> Option<&'a Presence> {
    snapshot
        .presence
        .iter()
        .find(|p| p.request.as_ref() == Some(&comment.id) && comment.offered_to(&p.session))
}

fn available(
    snapshot: &Snapshot,
    session: &str,
    comment: &Comment,
    editor: Option<&EditPermit>,
) -> bool {
    (comment.variation.is_none()
        || editor.is_some_and(|p| p.variation().is_none_or(|id| id == comment.id)))
        && comment.offered_to(session)
        && holder(snapshot, comment).is_none()
        && comment
            .node_id
            .as_deref()
            .is_some_and(|id| snapshot.scene.get(id).is_some())
}

pub fn waiting(snapshot: &Snapshot, session: &str, editor: Option<&EditPermit>) -> usize {
    snapshot
        .document
        .comments
        .iter()
        .filter(|c| available(snapshot, session, c, editor))
        .count()
}

pub fn list(
    snapshot: &Snapshot,
    session: &str,
    params: List,
    editor: Option<&EditPermit>,
) -> Result<Value, Fault> {
    let document = &snapshot.document;
    if let Some(page) = &params.page_id {
        resolve_page(document, Some(page))?;
    }
    let mut matches = document.comments.iter().filter(|comment| {
        params
            .page_id
            .as_ref()
            .is_none_or(|page| comment.page(document) == page)
            && params
                .node_id
                .as_ref()
                .is_none_or(|node| comment.node_id.as_ref() == Some(node))
            && params
                .comment_id
                .as_ref()
                .is_none_or(|id| &comment.id == id)
            && params.resolved.is_none_or(|done| comment.resolved == done)
            && (!params.available || available(snapshot, session, comment, editor))
    });
    let limit = params.limit.unwrap_or(100).clamp(1, MAX_LISTED);
    let comments: Vec<_> = matches
        .by_ref()
        .take(limit)
        .map(|comment| describe(snapshot, session, comment, editor))
        .collect();
    if let (Some(id), true) = (&params.comment_id, comments.is_empty()) {
        return Err(missing(snapshot, id));
    }
    Ok(json!({
        "document_id": document.id,
        "revision": document.revision,
        "truncated": matches.next().is_some(),
        "comments": comments,
    }))
}

fn describe(
    snapshot: &Snapshot,
    session: &str,
    comment: &Comment,
    editor: Option<&EditPermit>,
) -> Value {
    let item = comment
        .node_id
        .as_deref()
        .and_then(|id| snapshot.scene.get(id));
    let position = match (&comment.node_id, item) {
        (None, _) => Some(comment.position),
        (Some(_), Some(item)) => Some(item.to_world(comment.position)),
        (Some(_), None) => None,
    };
    let replies: Vec<_> = comment
        .replies
        .iter()
        .map(|reply| {
            json!({
                "id": reply.id,
                "author": reply.author,
                "yours": reply.session == session,
                "text": reply.text,
                "created_at": reply.created_at,
                "updated_at": reply.updated_at,
            })
        })
        .collect();
    let mut result = json!({
        "id": comment.id,
        "page_id": comment.page(&snapshot.document),
        "node_id": comment.node_id,
        "layer_missing": comment.node_id.is_some() && item.is_none(),
        "position": position,
        "author": comment.author,
        "yours": comment.session == session,
        "text": comment.text,
        "resolved": comment.resolved,
        "created_at": comment.created_at,
        "updated_at": comment.updated_at,
        "references": comment.references,
        "replies": replies,
    });
    if let Some(decision) = &comment.decision {
        result["decision"] = json!(decision);
    }
    if let Some(v) = &comment.variation {
        result["variation"] = json!(v);
    }
    if let Some(to) = &comment.request_to {
        let held = holder(snapshot, comment);
        result["request"] = json!({
            "to": to,
            "available": available(snapshot, session, comment, editor),
            "taken_by": held.map(|p| &p.name),
            "yours": held.is_some_and(|p| p.session == session),
        });
    }
    result
}

/// Commits one comment edit. Comments are one property of the document, so when somebody else
/// changes another comment first, the edit is rebuilt on top of theirs.
pub fn edit(
    owner: &Owner,
    who: &Presence,
    request_id: &str,
    edit: &Edit,
) -> Result<(Change, Value), Fault> {
    let fresh = Uuid::new_v4().to_string();
    let mut attempt = 0;
    loop {
        attempt += 1;
        let snapshot = owner.snapshot();
        let mut comments = snapshot.document.comments.clone();
        let (page, id, label) = perform(&snapshot, &mut comments, who, &fresh, edit)?;
        let mut patch = Patch::new();
        patch.insert("comments".into(), json!(comments));
        let batch = Batch {
            author: who.session.clone(),
            request_id: if attempt == 1 {
                request_id.into()
            } else {
                format!("{request_id}#{attempt}")
            },
            base_revision: snapshot.document.revision,
            label: label.into(),
            commands: vec![Command::SetDocument { patch }],
        };
        let result = if let Edit::Reply { comment_id, .. } = edit {
            owner.apply_reply(&page, batch, comment_id)
        } else {
            owner.apply_on(&page, batch)
        };
        match result {
            Ok(change) => {
                let after = owner.snapshot();
                let comment = after
                    .document
                    .comments
                    .iter()
                    .find(|comment| comment.id == id)
                    .map(|comment| describe(&after, &who.session, comment, owner.edit_permit()));
                return Ok((change, json!({ "id": id, "comment": comment })));
            }
            Err(Failure { conflicts, .. }) if !conflicts.is_empty() && attempt < ATTEMPTS => {}
            Err(failure) => return Err(failure.into()),
        }
    }
}

fn perform(
    snapshot: &Snapshot,
    comments: &mut Vec<Comment>,
    who: &Presence,
    fresh: &str,
    edit: &Edit,
) -> Result<(String, String, &'static str), Fault> {
    let now = now();
    let document = &snapshot.document;
    let at = |comments: &[Comment], id: &str| {
        let index = comments
            .iter()
            .position(|comment| comment.id == id)
            .ok_or_else(|| missing(snapshot, id))?;
        if comments[index].decision.is_some() {
            return Err(Fault::new(
                "not_yours",
                "Only the designer can change design memory.",
            ));
        }
        Ok(index)
    };
    let own = |session: &str| {
        if session == who.session {
            Ok(())
        } else {
            Err(Fault::new(
                "not_yours",
                "only its author can reword or delete this; reply to it or resolve it instead",
            ))
        }
    };
    // Every action works on a comment that is still there, and reports the page it is on.
    let (index, label) = match edit {
        Edit::Add {
            page_id,
            node_id,
            position,
            text,
            references,
        } => {
            let (page, position) =
                pin(snapshot, page_id.as_deref(), node_id.as_deref(), *position)?;
            comments.push(Comment {
                id: fresh.into(),
                page_id: page,
                node_id: node_id.clone(),
                position,
                author: who.name.clone(),
                session: who.session.clone(),
                text: text.clone(),
                created_at: now,
                updated_at: now,
                references: references.clone(),
                ..Comment::default()
            });
            (comments.len() - 1, "Add comment")
        }
        Edit::Reply { comment_id, text } => {
            let index = at(comments, comment_id)?;
            let comment = &comments[index];
            if comment.request_to.is_some()
                && holder(snapshot, comment).is_none_or(|p| p.session != who.session)
            {
                return Err(Fault::new(
                    "not_yours",
                    "take the request with set_presence before replying",
                ));
            }
            comments[index].replies.push(CommentReply {
                id: fresh.into(),
                author: who.name.clone(),
                session: who.session.clone(),
                text: text.clone(),
                created_at: now,
                updated_at: now,
            });
            (index, "Reply to comment")
        }
        Edit::Edit {
            comment_id,
            reply_id,
            text,
            references,
        } => {
            if text.is_none() && references.is_none() {
                return Err(Fault::invalid("give the new text or references"));
            }
            let index = at(comments, comment_id)?;
            let comment = &mut comments[index];
            if let Some(id) = reply_id {
                let (Some(text), None) = (text, references) else {
                    return Err(Fault::invalid("a reply only has text"));
                };
                let reply = comment
                    .replies
                    .iter_mut()
                    .find(|reply| &reply.id == id)
                    .ok_or_else(|| missing(snapshot, id))?;
                own(&reply.session)?;
                reply.text = text.clone();
                reply.updated_at = now;
            } else {
                own(&comment.session)?;
                if let Some(text) = text {
                    comment.text = text.clone();
                }
                if let Some(references) = references {
                    comment.references = references.clone();
                }
                comment.updated_at = now;
            }
            (index, "Edit comment")
        }
        Edit::Resolve { comment_id } | Edit::Reopen { comment_id } => {
            let index = at(comments, comment_id)?;
            if comments[index].request_to.is_some() {
                return Err(Fault::new(
                    "not_allowed",
                    "leave the request for the user to review",
                ));
            }
            let done = matches!(edit, Edit::Resolve { .. });
            if comments[index].resolved != done {
                comments[index].resolved = done;
                comments[index].updated_at = now;
            }
            (
                index,
                if done {
                    "Resolve comment"
                } else {
                    "Reopen comment"
                },
            )
        }
        Edit::Move {
            comment_id,
            page_id,
            node_id,
            position,
        } => {
            let index = at(comments, comment_id)?;
            if comments[index].request_to.is_some() {
                return Err(Fault::new(
                    "not_allowed",
                    "only the user can move a request",
                ));
            }
            let (page, position) =
                pin(snapshot, page_id.as_deref(), node_id.as_deref(), *position)?;
            let comment = &mut comments[index];
            comment.page_id = page;
            comment.node_id = node_id.clone();
            comment.position = position;
            comment.updated_at = now;
            (index, "Move comment")
        }
        Edit::Delete {
            comment_id,
            reply_id,
        } => {
            let index = at(comments, comment_id)?;
            if let Some(id) = reply_id {
                let replies = &mut comments[index].replies;
                let reply = replies
                    .iter()
                    .position(|reply| &reply.id == id)
                    .ok_or_else(|| missing(snapshot, id))?;
                own(&replies[reply].session)?;
                replies.remove(reply);
                (index, "Delete reply")
            } else {
                own(&comments[index].session)?;
                if comments[index]
                    .replies
                    .iter()
                    .any(|reply| reply.session != who.session)
                {
                    return Err(Fault::new(
                        "not_yours",
                        "others replied to this comment; resolve it instead",
                    ));
                }
                let comment = comments.remove(index);
                let page = comment.page(document).to_owned();
                return Ok((page, comment.id, "Delete comment"));
            }
        }
    };
    let comment = &comments[index];
    comment.validate().map_err(Fault::invalid)?;
    Ok((comment.page(document).to_owned(), comment.id.clone(), label))
}

/// Turns page coordinates into the stored position. A layer's pin defaults to its top right.
fn pin(
    snapshot: &Snapshot,
    page: Option<&str>,
    node: Option<&str>,
    position: Option<Point>,
) -> Result<(String, Point), Fault> {
    let Some(node) = node else {
        let page = resolve_page(&snapshot.document, page)?;
        let position =
            position.ok_or_else(|| Fault::invalid("give a position, a node_id or both"))?;
        return Ok((page, position));
    };
    let page = node_page(snapshot, node, page)?;
    let item = snapshot.scene.get(node).ok_or_else(|| {
        Fault::new(
            "rejected",
            format!("node '{node}' has no place on the page"),
        )
    })?;
    let position = position.map_or(
        Point {
            x: item.local.width,
            y: 0.,
        },
        |position| item.to_local(position),
    );
    Ok((page, position))
}

fn missing(snapshot: &Snapshot, id: &str) -> Fault {
    Fault {
        revision: Some(snapshot.document.revision),
        ..Fault::new("not_found", format!("comment '{id}' does not exist"))
    }
}

pub(crate) fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |time| time.as_millis() as u64)
}
