use serde::{Deserialize, Serialize};
use std::collections::HashSet;

use crate::{DEFAULT_PAGE, Document, Point};

const MAX_COMMENTS: usize = 2000;
const MAX_REPLIES: usize = 500;
const MAX_TEXT: usize = 16 * 1024;
const MAX_REFERENCES: usize = 16;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Variation {
    pub set: String,
    pub source: String,
    pub direction: String,
    pub order: u8,
    #[serde(default)]
    pub stopped: bool,
}

/// A note pinned to a page or a layer. Changes go through `SetDocument`, so they share the
/// document's history.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Comment {
    pub id: String,
    pub page_id: String,
    /// The layer this follows. It may name a layer inside an instance, or one since deleted.
    pub node_id: Option<String>,
    /// Page coordinates, or the layer's own space when `node_id` is set.
    pub position: Point,
    /// The name shown to people.
    pub author: String,
    /// The session that wrote this, which is the only one that may reword it.
    pub session: String,
    pub text: String,
    /// An empty recipient offers this request to any connected agent.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub request_to: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub variation: Option<Variation>,
    pub resolved: bool,
    /// Milliseconds since the Unix epoch.
    pub created_at: u64,
    pub updated_at: u64,
    pub replies: Vec<CommentReply>,
    /// `ink://` links to documents or conversations that give context.
    pub references: Vec<String>,
}

impl Default for Comment {
    fn default() -> Self {
        Self {
            id: String::new(),
            page_id: DEFAULT_PAGE.into(),
            node_id: None,
            position: Point::default(),
            author: String::new(),
            session: String::new(),
            text: String::new(),
            request_to: None,
            variation: None,
            resolved: false,
            created_at: 0,
            updated_at: 0,
            replies: Vec::new(),
            references: Vec::new(),
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct CommentReply {
    pub id: String,
    pub author: String,
    pub session: String,
    pub text: String,
    pub created_at: u64,
    pub updated_at: u64,
}

impl Comment {
    pub fn pending_request(&self) -> bool {
        self.variation.as_ref().is_none_or(|v| !v.stopped)
            && self.request_to.is_some()
            && !self.resolved
            && self
                .replies
                .last()
                .is_none_or(|reply| reply.session == self.session)
    }

    pub fn offered_to(&self, session: &str) -> bool {
        self.pending_request()
            && self
                .request_to
                .as_deref()
                .is_some_and(|to| to.is_empty() || to == session)
    }

    /// The page this appears on, which follows its layer when that moves to another page.
    pub fn page<'a>(&'a self, document: &'a Document) -> &'a str {
        self.node_id
            .as_deref()
            .and_then(|id| document.page_of(id.split('/').next().unwrap_or(id)))
            .unwrap_or(&self.page_id)
    }

    pub fn validate(&self) -> Result<(), String> {
        let fail = |reason: &str| Err(format!("comment '{}' {reason}", self.id));
        if !identifier(&self.id) || !identifier(&self.page_id) {
            return fail("has an invalid id or page");
        }
        if self
            .node_id
            .as_ref()
            .is_some_and(|id| id.is_empty() || id.len() > 4096 || id.contains(char::is_control))
        {
            return fail("is pinned to an invalid layer id");
        }
        let near = |v: f32| v.is_finite() && v.abs() <= 10_000_000.;
        if !near(self.position.x) || !near(self.position.y) {
            return fail("is outside the canvas");
        }
        if !written(&self.author, &self.session, &self.text) {
            return fail("needs an author and 1 to 16384 bytes of text");
        }
        if let Some(to) = &self.request_to
            && (self.node_id.is_none() || (!to.is_empty() && !identifier(to)))
        {
            return fail("needs a layer and a valid request recipient");
        }
        if let Some(v) = &self.variation
            && (!identifier(&v.set)
                || !identifier(&v.source)
                || v.order >= 4
                || v.direction.trim().is_empty()
                || v.direction.len() > MAX_TEXT
                || self.request_to.is_none()
                || self.node_id.as_ref() == Some(&v.source))
        {
            return fail("has an invalid variation");
        }
        if self.references.len() > MAX_REFERENCES
            || self.references.iter().any(|link| {
                !link.starts_with("ink://") || link.len() > 1024 || link.contains(char::is_control)
            })
        {
            return fail("has too many references, or one that is not an ink:// link");
        }
        if self.replies.len() > MAX_REPLIES {
            return fail("has too many replies");
        }
        let mut seen = HashSet::new();
        for reply in &self.replies {
            if !identifier(&reply.id)
                || !seen.insert(&reply.id)
                || !written(&reply.author, &reply.session, &reply.text)
            {
                return fail("has an invalid or repeated reply");
            }
        }
        Ok(())
    }
}

/// Checks every comment. A comment may outlive its layer, but not its page.
pub fn validate_comments(document: &Document) -> Result<(), String> {
    if document.comments.len() > MAX_COMMENTS {
        return Err(format!(
            "a document can hold at most {MAX_COMMENTS} comments"
        ));
    }
    let mut seen = HashSet::new();
    for comment in &document.comments {
        comment.validate()?;
        if !seen.insert(&comment.id) {
            return Err(format!("comment '{}' is repeated", comment.id));
        }
        if !document.has_page(&comment.page_id) {
            return Err(format!("comment '{}' is on a missing page", comment.id));
        }
    }
    Ok(())
}

fn identifier(id: &str) -> bool {
    !id.trim().is_empty() && id.len() <= 256 && !id.contains('/') && !id.contains(char::is_control)
}

fn written(author: &str, session: &str, text: &str) -> bool {
    !author.trim().is_empty()
        && author.len() <= 256
        && session.len() <= 256
        && !text.trim().is_empty()
        && text.len() <= MAX_TEXT
}
