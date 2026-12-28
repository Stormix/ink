//! The layers an export draws, and the part of the page they need.

use super::clock::Clock;
use crate::{Scene, geometry};
use ink_model::{Kind, Rect};
use std::{collections::HashSet, sync::Arc};

/// Moments looked at to find how far loose layers move.
const LOOKS: u32 = 90;

/// A scene with some layers, what is in them and what is around them. The rest of a page would only
/// make every moment slower.
pub(super) fn carve(scene: &Scene, roots: &[usize]) -> (Scene, Vec<usize>) {
    let count = scene.items.len();
    let mut keep = vec![false; count];
    for root in roots {
        keep[*root] = true;
    }
    // Children come after their parent.
    for index in 0..count {
        keep[index] |= scene.items[index].parent_index.is_some_and(|at| keep[at]);
    }
    let mut around = vec![false; count];
    for root in roots {
        let mut parent = scene.items[*root].parent_index;
        while let Some(index) = parent.filter(|index| !around[*index]) {
            around[index] = true;
            parent = scene.items[index].parent_index;
        }
    }
    let mut place = vec![None; count];
    let mut items = Vec::new();
    for (index, item) in scene.items.iter().enumerate() {
        if keep[index] || around[index] {
            place[index] = Some(items.len());
            items.push(item.clone());
        }
    }
    let mut used = HashSet::new();
    for item in &mut items {
        item.parent_index = item.parent_index.and_then(|index| place[index]);
        item.children = item.children.iter().filter_map(|at| place[*at]).collect();
        if item.visible {
            used.extend(item.node.images().map(str::to_owned));
        }
    }
    let index = items.iter().enumerate();
    let index = index.map(|(at, item)| (item.node.id.clone(), at)).collect();
    let videos = scene.videos.iter().filter(|id| used.contains(*id));
    let carved = Scene {
        index,
        expanded: None,
        images: scene.images.clone(),
        videos: videos.cloned().collect(),
        shaders: scene.shaders.clone(),
        patterns: scene.patterns.clone(),
        depth: scene.depth,
        layouts: Arc::default(),
        items,
        ..Scene::default()
    };
    let roots = roots.iter().filter_map(|root| place[*root]).collect();
    (carved, roots)
}

/// A frame that stays where it is keeps its box. Anything else needs room to move.
pub(super) fn over_time(scene: &Scene, roots: &[usize], rest: Rect, clock: &Clock) -> Rect {
    let is_still = |root: &usize| {
        scene.items[*root].node.kind == Kind::Frame
            && std::iter::successors(Some(*root), |at| scene.items[*at].parent_index)
                .all(|at| scene.items[at].node.design.motion.is_empty())
    };
    if super::clock::animations(scene).next().is_none() || roots.iter().all(is_still) {
        return rest;
    }
    let areas = clock.some(LOOKS).filter_map(|frame| {
        let scene = scene.at(clock.ms(frame));
        let shown = roots.iter().map(|root| &scene.items[*root]);
        let areas = shown.map(|item| {
            if item.node.kind == Kind::Frame && !item.is_tilted() {
                item.bounds
            } else {
                item.reach
            }
        });
        areas.reduce(geometry::union)
    });
    let area = areas.reduce(geometry::union);
    area.filter(|area| area.width > 0. && area.height > 0.)
        .unwrap_or(rest)
}
