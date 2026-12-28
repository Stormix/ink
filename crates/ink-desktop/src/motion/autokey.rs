//! Automatic keys. While they are on, the page shows the moment under the playhead with its
//! outlines, handles and values, and edits to layers become keys there.

use std::sync::Arc;

use ink_model::{Command, Document, Node, Patch, Rect};
use ink_scene::Scene;
use serde_json::json;

use super::{moment, pause};
use crate::{
    prototype::posing,
    state::{Ink, Shown, patch},
};

/// The page at rest, behind the moment that is shown instead of it.
pub struct Pose {
    pub ms: f64,
    pub scene: Arc<Scene>,
    expanded: Arc<Document>,
}

pub fn is_armed(s: &Ink) -> bool {
    let timeline = &s.ext.motion.timeline;
    timeline.open && timeline.armed && !s.at_home && posing::current(s).is_none()
}

/// The moment that edits go to. There is none while motion plays.
fn wanted(s: &Ink) -> Option<f64> {
    (is_armed(s) && !super::is_running(s)).then(|| super::elapsed(s))
}

fn shown(s: &Ink) -> Option<f64> {
    s.committed().pose.as_ref().map(|pose| pose.ms)
}

/// Keeps the page at the moment under the playhead. True when it had to change.
pub fn follow(s: &mut Ink) -> bool {
    let moved = wanted(s) != shown(s);
    if moved {
        s.reload();
    }
    moved
}

/// Stops motion before an edit, so that its keys have a moment to go to.
pub fn hold(s: &mut Ink) {
    if is_armed(s) && super::is_running(s) {
        pause(s);
        follow(s);
    }
}

/// A new version of the page, at the moment that edits go to.
pub fn pose(s: &Ink, page: Shown) -> Shown {
    match wanted(s) {
        Some(ms) => at(page, ms),
        None => page,
    }
}

/// An edit in progress, at the moment it began at.
pub fn preview(s: &Ink, page: Shown) -> Shown {
    match shown(s) {
        Some(ms) => at(page, ms),
        None => page,
    }
}

fn at(page: Shown, ms: f64) -> Shown {
    let rest = Pose {
        ms,
        scene: page.scene.clone(),
        expanded: page.expanded.clone(),
    };
    let (mut scene, mut expanded) = (page.scene, page.expanded);
    let items = rest.scene.items.iter();
    let moving: Vec<_> = items
        .filter(|item| !item.node.design.motion.is_empty())
        .collect();
    if !moving.is_empty() {
        scene = Arc::new(scene.at(ms));
        let document = Arc::make_mut(&mut expanded);
        for item in moving {
            if let Some(node) = document.nodes.get_mut(&item.node.id) {
                *node = moment::pose(node, item.local, ms).0;
            }
        }
    }
    Shown {
        document: page.document,
        expanded,
        scene,
        pose: Some(rest),
    }
}

/// Turns edits to the layers on screen into keys. Edits that also change the structure of the page
/// go to the layers at rest.
pub fn divert(s: &Ink, commands: Vec<Command>) -> Vec<Command> {
    let Some(pose) = &s.committed().pose else {
        return commands;
    };
    let is_look = |c: &Command| matches!(c, Command::Update { .. } | Command::Override { .. });
    let keyed = commands.iter().all(is_look);
    let mut out = vec![];
    for command in commands {
        let split = target(s, pose, &command).and_then(|(id, node, local, patch)| {
            Some((id, moment::split((node, local), pose.ms, patch, keyed)?))
        });
        let Some((id, split)) = split else {
            out.push(command);
            continue;
        };
        if !split.rest.is_empty() {
            let mut command = command;
            if let Command::Update { patch, .. } | Command::Override { patch, .. } = &mut command {
                *patch = split.rest;
            }
            out.push(command);
        }
        if !split.motion.is_empty() {
            let fields = patch([("design", json!({ "motion": split.motion }))]);
            out.extend(super::own(s, &id, fields));
        }
    }
    out
}

/// The layer at rest that a command changes, and how.
fn target<'a>(
    s: &Ink,
    pose: &'a Pose,
    command: &'a Command,
) -> Option<(String, &'a Node, Rect, &'a Patch)> {
    let (id, patch) = match command {
        Command::Update { id, patch } => (id.clone(), patch),
        Command::Override { id, target, patch } => {
            let master = s.committed().document.nodes.get(id)?.master.as_ref();
            let id = if master == Some(target) {
                id.clone()
            } else {
                format!("{id}/{target}")
            };
            (id, patch)
        }
        _ => return None,
    };
    let local = pose.scene.get(&id)?.local;
    let node = pose.expanded.nodes.get(&id)?;
    Some((id, node, local, patch))
}
