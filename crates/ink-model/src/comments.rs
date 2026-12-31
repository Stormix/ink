use serde::{Deserialize, Serialize};
use std::collections::HashSet;

use crate::{DEFAULT_PAGE, Document, Point};

const MAX_COMMENTS: usize = 2000;
const MAX_REPLIES: usize = 500;
const MAX_TEXT: usize = 16 * 1024;
const MAX_REFERENCES: usize = 16;
const MAX_FOLLOWERS: usize = 2000;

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

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Decision {
    pub rationale: String,
    pub source: Option<String>,
    pub guidance: bool,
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
    #[serde(skip_serializing_if = "Option::is_none")]
    pub decision: Option<Decision>,
    /// On a design direction, the other frames that keep to it. They may since be deleted.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub followed_by: Vec<String>,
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
            decision: None,
            followed_by: Vec::new(),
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
    /// How the text of a comment that gives a frame its design direction begins.
    pub const DIRECTION: &str = "Direction: ";

    /// Whether this gives its layer a design direction, resolved or not. People can write one too.
    pub fn is_direction(&self) -> bool {
        self.text.starts_with(Self::DIRECTION)
            && self.decision.is_none()
            && self.node_id.is_some()
            && self.request_to.is_none()
            && self.variation.is_none()
    }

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
        if let Some(d) = &self.decision
            && (self.session != "human"
                || !self.resolved
                || self.request_to.is_some()
                || self.variation.is_some()
                || !self.references.is_empty()
                || !self.replies.is_empty()
                || d.source.as_deref().is_some_and(|id| !identifier(id))
                || d.rationale.trim().is_empty()
                || d.rationale.len() > MAX_TEXT)
        {
            return fail("needs a designer’s decision and reason (up to 16384 bytes each)");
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
        if self.followed_by.len() > MAX_FOLLOWERS
            || self.followed_by.iter().any(|id| !identifier(id))
        {
            return fail("has too many followers, or an invalid one");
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

/// What the text of a direction says.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Brief {
    pub idea: String,
    pub audience: String,
    pub outline: Vec<String>,
    pub system: String,
}

const AUDIENCE: &str = "For: ";
const SYSTEM: &str = "System: ";

impl Brief {
    pub fn write(&self) -> String {
        let mut text = format!("{}{}", Comment::DIRECTION, self.idea);
        if !self.audience.is_empty() {
            text.push_str(&format!("\n{AUDIENCE}{}", self.audience));
        }
        for (index, line) in self.outline.iter().enumerate() {
            text.push_str(&format!("\n{}. {line}", index + 1));
        }
        if !self.system.is_empty() {
            text.push_str(&format!("\n{SYSTEM}{}", self.system));
        }
        text
    }

    /// Lines that a person added belong to the part before them.
    pub fn read(text: &str) -> Self {
        #[derive(PartialEq, PartialOrd)]
        enum At {
            Idea,
            Audience,
            Outline,
            System,
        }
        let text = text.strip_prefix(Comment::DIRECTION).unwrap_or(text);
        let mut lines = text.lines();
        let mut brief = Self {
            idea: lines.next().unwrap_or_default().trim().to_owned(),
            ..Self::default()
        };
        let mut at = At::Idea;
        for line in lines {
            let step = format!("{}. ", brief.outline.len() + 1);
            if at < At::Audience
                && let Some(rest) = line.strip_prefix(AUDIENCE)
            {
                at = At::Audience;
                brief.audience = rest.to_owned();
            } else if at < At::System
                && let Some(rest) = line.strip_prefix(&step)
            {
                at = At::Outline;
                brief.outline.push(rest.to_owned());
            } else if at < At::System
                && let Some(rest) = line.strip_prefix(SYSTEM)
            {
                at = At::System;
                brief.system = rest.to_owned();
            } else {
                let part = match at {
                    At::Idea => &mut brief.idea,
                    At::Audience => &mut brief.audience,
                    At::Outline => brief.outline.last_mut().expect("a step came first"),
                    At::System => &mut brief.system,
                };
                part.push('\n');
                part.push_str(line);
            }
        }
        brief
    }
}

impl Document {
    /// Open comments that give a layer its direction.
    pub fn directions(&self) -> impl Iterator<Item = &Comment> {
        self.comments.iter().filter(|comment| {
            !comment.resolved
                && comment.is_direction()
                && comment
                    .node_id
                    .as_ref()
                    .is_some_and(|id| self.nodes.contains_key(id))
        })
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
