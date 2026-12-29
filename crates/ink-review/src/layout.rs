//! Layout problems in a resolved scene or introduced by an edit.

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
    /// The layer sticks out of a frame, or its grid columns need more room.
    Overflow,
    /// The text needs more room than its box has.
    TextOverflow,
}

/// Problems in the layers that `start` picks and everything inside them, in paint order.
pub fn check(scene: &Scene, start: impl Fn(&Item) -> bool) -> Vec<Issue> {
    inspect(scene, &scene.items.iter().collect::<Vec<_>>(), start)
}

/// `items` holds whole top-level layers, in paint order.
fn inspect(scene: &Scene, items: &[&Item], start: impl Fn(&Item) -> bool) -> Vec<Issue> {
    let clips = Clips::among(scene, items);
    let mut inside = HashSet::new();
    let mut issues = Vec::new();
    for &item in items {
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
        let reached = |frame: Option<&str>| {
            let frame = frame.and_then(|id| scene.get(id));
            frame.is_some_and(|frame| {
                let Some(scroll) = frame.node.design.scroll() else {
                    return false;
                };
                let [across, down] = scroll.axes();
                let [top, right, bottom, left] = past(item, frame).unwrap_or_default();
                top <= 0. && left <= 0. && (across || right <= 0.) && (down || bottom <= 0.)
            })
        };
        if let Some(clip) = clips.get(id).filter(|clip| !reached(Some(&clip.by))) {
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
            && !reached(parent)
            && let Some(past) = past(item, frame)
        {
            issues.push(Issue {
                past: Some(past),
                ..issue(Problem::Overflow, parent)
            });
        }
        let right = item.grid_overflow();
        if right > 0.
            && !item
                .node
                .design
                .scroll()
                .is_some_and(|scroll| scroll.axes()[0])
        {
            issues.push(Issue {
                past: Some([0., right, 0., 0.]),
                ..issue(Problem::Overflow, None)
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
    // Layers that both scenes share have the same problems in both.
    let check = |scene: &Scene, other: &Scene| {
        let items: Vec<_> = scene.changed_items(other).collect();
        inspect(scene, &items, |_| true)
    };
    let known: HashSet<_> = check(before, after)
        .into_iter()
        .map(|issue| (issue.kind, issue.id, issue.by.is_some()))
        .collect();
    let mut issues = check(after, before);
    issues.retain(|issue| !known.contains(&(issue.kind, issue.id.clone(), issue.by.is_some())));
    issues
}
