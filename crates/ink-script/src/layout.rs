//! Layout problems a program can check for on the design as it is after its own edits.

use std::collections::HashSet;

use ink_model::{Kind, Rect};
use ink_scene::{Item, Scene};
use serde::{Deserialize, Serialize};

use crate::clip::Clips;

/// Smaller differences come from rounding and font metrics.
const SLACK: f32 = 1.;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Issue {
    pub kind: Problem,
    pub id: String,
    pub name: String,
    /// The clipping ancestor, or the frame the layer sticks out of.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub by: Option<String>,
    /// What is left of a clipped layer.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub visible_bounds: Option<Rect>,
    /// How far it sticks out at the top, right, bottom and left.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub past: Option<[f32; 4]>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Problem {
    /// Nothing of the layer shows.
    Hidden,
    /// A clipping ancestor cuts part of it off.
    Clipped,
    /// It sticks out of a frame that does not clip.
    Overflow,
    /// The text needs more room than its box has.
    TextOverflow,
}

/// Problems in the layers that `start` picks and everything inside them, in paint order.
pub fn check(scene: &Scene, start: impl Fn(&Item) -> bool) -> Vec<Issue> {
    let clips = Clips::new(scene);
    let mut inside = HashSet::new();
    let mut issues = Vec::new();
    for item in &scene.items {
        let id = item.node.id.as_str();
        let parent = item.parent.as_deref();
        if !start(item) && !parent.is_some_and(|parent| inside.contains(parent)) {
            continue;
        }
        inside.insert(id);
        if !item.visible {
            continue;
        }
        let issue = |kind, by: Option<&str>| Issue {
            kind,
            id: id.into(),
            name: item.node.name.clone(),
            by: by.map(str::to_owned),
            visible_bounds: None,
            past: None,
        };
        // What a frame scrolls to doesn't have to fit in it.
        let scrolls = std::iter::successors(parent, |id| scene.get(id)?.parent.as_deref())
            .any(|id| scene.get(id).is_some_and(|frame| frame.node.design.scroll().is_some()));
        if scrolls {
            // Text can still be too large for its own box.
        } else if let Some(clip) = clips.get(id) {
            let kind = if clip.full {
                Problem::Hidden
            } else {
                Problem::Clipped
            };
            issues.push(Issue {
                visible_bounds: clip.visible,
                ..issue(kind, Some(&clip.by))
            });
        } else if let Some(frame) = parent.and_then(|id| scene.get(id))
            && frame.node.kind == Kind::Frame
            && !frame.node.clip
            && let Some(past) = past(item, frame)
        {
            issues.push(Issue {
                past: Some(past),
                ..issue(Problem::Overflow, parent)
            });
        }
        if let Some(text) = &item.text {
            let right = (text.width - item.local.width).max(0.);
            let bottom = (text.height - item.local.height).max(0.);
            if right > SLACK || bottom > SLACK {
                issues.push(Issue {
                    past: Some([0., right, bottom, 0.]),
                    ..issue(Problem::TextOverflow, None)
                });
            }
        }
    }
    issues
}

fn past(item: &Item, frame: &Item) -> Option<[f32; 4]> {
    let past = distances(item, frame);
    past.iter().any(|side| *side > SLACK).then_some(past)
}

/// How far a layer's box reaches past a frame's top, right, bottom and left, in the frame's own
/// coordinates.
pub fn distances(item: &Item, frame: &Item) -> [f32; 4] {
    // The corners include the layer's own rotation.
    let corners = item.corners().map(|corner| frame.to_local(corner));
    let mut past = [0f32; 4];
    for corner in corners {
        past[0] = past[0].max(-corner.y);
        past[1] = past[1].max(corner.x - frame.local.width);
        past[2] = past[2].max(corner.y - frame.local.height);
        past[3] = past[3].max(-corner.x);
    }
    past
}

/// Problems in `after` that `before` did not have.
pub fn added(before: &Scene, after: &Scene) -> Vec<Issue> {
    let known: HashSet<_> = check(before, |_| true)
        .into_iter()
        .map(|issue| (issue.kind, issue.id))
        .collect();
    let mut issues = check(after, |_| true);
    issues.retain(|issue| !known.contains(&(issue.kind, issue.id.clone())));
    issues
}
