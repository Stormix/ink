//! Where layers are, whatever groups they are in.
//!
//! Figma always fits a group to its layers, and Ink does not. The same picture can therefore have
//! other coordinates on each side, and only the place within the frame around the groups compares.

use crate::place;
use ink_model::{Direction, Document, Kind, Node, Patch};
use kurbo::{Affine, Rect};
use serde_json::json;
use std::collections::{BTreeMap, BTreeSet};

pub struct Tree<'a> {
    pub document: &'a Document,
    parents: BTreeMap<&'a str, &'a str>,
}

impl<'a> Tree<'a> {
    pub fn new(document: &'a Document) -> Self {
        let mut parents = BTreeMap::new();
        for node in document.nodes.values() {
            parents.extend(node.children.iter().map(|id| (id.as_str(), &*node.id)));
        }
        Self { document, parents }
    }

    pub fn node(&self, id: &str) -> Option<&'a Node> {
        self.document.nodes.get(id)
    }

    pub fn parent(&self, id: &str) -> Option<&'a str> {
        self.parents.get(id).copied()
    }

    pub fn group_around(&self, id: &str) -> Option<&'a Node> {
        let parent = self.node(self.parent(id)?)?;
        (parent.kind == Kind::Group).then_some(parent)
    }

    /// Maps what is directly in `id` into the frame or page around its groups.
    pub fn space(&self, id: &str) -> Affine {
        let mut space = self.node(id).map_or(Affine::IDENTITY, place::space);
        let mut at = id;
        while let Some(group) = self.group_around(at) {
            space = place::space(group) * space;
            at = &group.id;
        }
        space
    }

    /// A group that is in no other, with everything in it, outermost first.
    fn family(&self, group: &'a Node) -> Vec<&'a Node> {
        let mut found = vec![group];
        let mut at = 0;
        while let Some(node) = found.get(at).copied() {
            if node.kind == Kind::Group {
                found.extend(node.children.iter().filter_map(|id| self.node(id)));
            }
            at += 1;
        }
        found
    }

    /// Whether a layout decides where a layer is.
    pub fn flows(&self, id: &str) -> bool {
        let around = self.parent(id).and_then(|parent| self.node(parent));
        let is_arranged = around.is_some_and(|node| node.layout.direction != Direction::Free);
        is_arranged && self.node(id).is_some_and(|node| !node.flow.absolute)
    }

    /// Whether someone put a layer elsewhere in `now`, whatever its group did to its coordinates.
    pub fn is_moved(&self, now: &Self, id: &str) -> bool {
        let Some((_, own)) = self.node(id).zip(now.node(id)) else {
            return false;
        };
        if own.kind == Kind::Group {
            return own.children.iter().any(|child| self.is_moved(now, child));
        }
        if now.flows(id) {
            return false;
        }
        // A layout can move a whole group, and only what happened in there is someone's work.
        let mut group = now.group_around(id);
        while let Some(around) = group {
            if now.flows(&around.id) {
                let within = |tree: &Self| tree.space(&around.id).inverse() * tree.space(id);
                return !same_space(within(self), within(now));
            }
            group = now.group_around(&around.id);
        }
        !same_space(self.space(id), now.space(id))
    }

    pub fn families(&self) -> impl Iterator<Item = Vec<&'a Node>> + '_ {
        let groups = self.document.nodes.values();
        groups
            .filter(|node| node.kind == Kind::Group && self.group_around(&node.id).is_none())
            .map(|group| self.family(group))
    }
}

fn close(a: f64, b: f64) -> bool {
    (a - b).abs() <= 2e-3 + 1e-6 * a.abs().max(b.abs())
}

pub fn same_space(a: Affine, b: Affine) -> bool {
    a.as_coeffs()
        .into_iter()
        .zip(b.as_coeffs())
        .all(|(a, b)| close(a, b))
}

pub fn same_size(a: &Node, b: &Node) -> bool {
    close(a.width.into(), b.width.into()) && close(a.height.into(), b.height.into())
}

pub fn same_place(a: &Node, b: &Node) -> bool {
    same_size(a, b) && same_space(place::space(a), place::space(b))
}

fn put(node: &mut Node, to: Affine) {
    let bounds = Rect::new(0., 0., node.width.into(), node.height.into());
    place::place(node, to, bounds);
}

fn fields(node: &Node) -> Patch {
    let place = json!({ "x": node.x, "y": node.y, "width": node.width, "height": node.height,
        "rotation": node.rotation, "flip_x": node.flip_x, "flip_y": node.flip_y });
    match place {
        serde_json::Value::Object(fields) => fields,
        _ => Patch::new(),
    }
}

/// New coordinates for groups, and layers in them, that are elsewhere in Ink's terms. The ones
/// that are the same everywhere are not in here.
pub fn moved(before: &Document, after: &Document, here: &Document) -> BTreeMap<String, Patch> {
    let [old, new, own] = [before, after, here].map(Tree::new);
    let mut out = BTreeMap::new();
    for family in new.families() {
        let is_same = |node: &&Node| match (old.node(&node.id), own.node(&node.id)) {
            (Some(last), Some(own)) => same_place(last, own),
            // A new layer has no other place yet.
            (None, None) => true,
            _ => false,
        };
        if family.iter().all(is_same) {
            continue;
        }
        // Groups that moved as a whole take along what is in them.
        let mut carried = BTreeSet::new();
        for node in family {
            let id = node.id.as_str();
            if new
                .group_around(id)
                .is_some_and(|group| carried.contains(&group.id))
            {
                carried.insert(node.id.clone());
                out.insert(node.id.clone(), Patch::new());
                continue;
            }
            // Where the group around it is does not change here, or it would be carried.
            let around = new.group_around(id).map_or(Affine::IDENTITY, |group| {
                if own.node(&group.id).is_some() {
                    own.space(&group.id)
                } else {
                    new.space(&group.id)
                }
            });
            let stays_in = old.parent(id) == new.parent(id) && own.parent(id) == new.parent(id);
            let (last, here) = (old.node(id), own.node(id));
            if let (Some(last), Some(here), Kind::Group, true) = (last, here, node.kind, stays_in) {
                let by = new.space(id) * old.space(id).inverse();
                let inside = new.family(node).into_iter().skip(1);
                let is_rigid = last.children == node.children
                    && inside.into_iter().all(|child| {
                        old.node(&child.id).is_some_and(|last| {
                            same_size(last, child)
                                && last.children == child.children
                                && same_space(new.space(&child.id), by * old.space(&child.id))
                        })
                    });
                let mut patch = Patch::new();
                if is_rigid && !same_space(by, Affine::IDENTITY) {
                    let mut to = here.clone();
                    put(&mut to, around.inverse() * by * own.space(id));
                    patch = fields(&to);
                    carried.insert(node.id.clone());
                }
                out.insert(node.id.clone(), patch);
                continue;
            }
            // Someone in Ink put the layer elsewhere, where Figma's place for it means nothing.
            if let (Some(last), Some(here)) = (last, here)
                && old.parent(id) == new.parent(id)
                && own.parent(id) != new.parent(id)
            {
                let mut patch = Patch::new();
                if node.kind != Kind::Group && !same_size(last, node) && !same_size(here, node) {
                    patch.insert("width".into(), json!(node.width));
                    patch.insert("height".into(), json!(node.height));
                }
                out.insert(node.id.clone(), patch);
                continue;
            }
            let is_still = last.is_some_and(|last| {
                same_size(last, node) && same_space(new.space(id), old.space(id))
            });
            let mut to = here.unwrap_or(node).clone();
            if is_still && stays_in {
                out.insert(node.id.clone(), Patch::new());
                continue;
            }
            if last.is_none_or(|last| !same_size(last, node)) {
                (to.width, to.height) = (node.width, node.height);
            }
            let space = if is_still && here.is_some() {
                own.space(id)
            } else {
                new.space(id)
            };
            put(&mut to, around.inverse() * space);
            let is_there = here.is_some_and(|here| same_place(here, &to));
            let patch = if is_there { Patch::new() } else { fields(&to) };
            out.insert(node.id.clone(), patch);
        }
    }
    out
}
