//! Draws a scene in pieces, and finds the parts of it an edit changed.

use crate::{Item, Scene, geometry, paint};
use ink_model::Rect;
use std::{sync::Arc, thread};
use tiny_skia::Transform;

/// More separate areas than this are not worth keeping apart.
const MOST_AREAS: usize = 32;
/// Threads that compare two scenes, and the fewest layers worth starting one for.
const COMPARERS: usize = 4;
const LEAST_SHARE: usize = 2048;

/// Draws a block of the grid of pixels that starts at the world's origin, as straight RGBA rows.
/// Blocks that touch line up exactly. `None` when nothing in the block leaves a mark.
pub fn tile(
    scene: &Scene,
    scale: f32,
    [left, top]: [i32; 2],
    [width, height]: [u32; 2],
) -> Result<Option<Vec<u8>>, String> {
    let area = Rect {
        x: left as f32 / scale,
        y: top as f32 / scale,
        width: width as f32 / scale,
        height: height as f32 / scale,
    };
    paint::pixels(area, scale, f64::round)?;
    let roots: Vec<_> = (0..scene.items.len())
        .filter(|index| {
            let item = &scene.items[*index];
            item.parent_index.is_none() && geometry::intersect(item.reach, area).is_some()
        })
        .collect();
    if roots.is_empty() {
        return Ok(None);
    }
    // Whole pixel offsets, which dividing by the scale and multiplying again would lose.
    let map = Transform::from_row(scale, 0., 0., scale, -left as f32, -top as f32);
    let pixmap = paint::render_at(scene, &roots, area, map, width, height)?;
    let marked = pixmap.data().iter().any(|byte| *byte != 0);
    Ok(marked.then(|| pixmap.take_demultiplied()))
}

impl Scene {
    /// World areas to draw again to turn `old` into this scene. `None` means all of it.
    pub fn damage(&self, old: &Self) -> Option<Vec<Rect>> {
        // Most edits leave every layer where it was in the list, which saves looking each one up.
        let mut found = 0;
        let mut pairs = Vec::with_capacity(self.items.len());
        for (index, item) in self.items.iter().enumerate() {
            let before = match old.items.get(index) {
                Some(before) if before.node.id == item.node.id => Some(before),
                _ => old.get(&item.node.id),
            };
            found += usize::from(before.is_some());
            pairs.push((item, before));
        }
        let gone: Vec<_> = if found == old.items.len() {
            vec![]
        } else {
            let gone = |item: &&Item| !self.index.contains_key(&item.node.id);
            old.items.iter().filter(gone).collect()
        };
        // Layers on the page itself have no parent to show that their order changed.
        let order = pairs
            .iter()
            .filter(|(item, _)| item.parent_index.is_none())
            .filter_map(|(_, before)| before.map(|before| &before.node.id));
        let old_order = old
            .items
            .iter()
            .filter(|item| item.parent_index.is_none() && self.index.contains_key(&item.node.id));
        if !order.eq(old_order.map(|item| &item.node.id)) {
            return None;
        }
        let same_picture = |asset: &str| match (self.images.get(asset), old.images.get(asset)) {
            (Some(new), Some(old)) => Arc::ptr_eq(new, old),
            (None, None) => true,
            _ => false,
        };
        let mut areas = Areas::default();
        let differs = |(item, before): &(&Item, Option<&Item>)| {
            !before.is_some_and(|before| {
                item.looks_like(before) && item.node.images().all(same_picture)
            })
        };
        // Reading every layer of two large scenes takes long enough to share out.
        let share = pairs.len().div_ceil(COMPARERS).max(LEAST_SHARE);
        let changed: Vec<_> = thread::scope(|scope| {
            let parts: Vec<_> = pairs
                .chunks(share)
                .map(|part| scope.spawn(move || part.iter().filter(|pair| differs(pair)).collect()))
                .collect();
            parts
                .into_iter()
                .flat_map(|part| -> Vec<&(&Item, Option<&Item>)> {
                    part.join()
                        .unwrap_or_else(|panic| std::panic::resume_unwind(panic))
                })
                .collect()
        });
        for (item, before) in changed {
            areas.spread(self, item);
            if let Some(before) = before {
                areas.spread(old, before);
            }
        }
        for item in gone {
            areas.spread(old, item);
        }
        // What is behind these shows through them, blurred. They come in paint order, so one sees
        // what an earlier one spread.
        for item in &self.items {
            if item.visible && paint::is_frosted(&item.node) {
                let near = geometry::grow(item.reach, paint::backdrop_margin(&item.node));
                if areas
                    .0
                    .iter()
                    .any(|area| geometry::intersect(*area, near).is_some())
                {
                    areas.spread(self, item);
                }
            }
        }
        Some(areas.0)
    }
}

impl Item {
    fn looks_like(&self, other: &Self) -> bool {
        self.visible == other.visible
            && self.parent == other.parent
            && self.local == other.local
            && self.world == other.world
            && self.reach == other.reach
            && self.overflows == other.overflows
            && (self.node == other.node || self.node.artwork() == other.node.artwork())
            && match (&self.text, &other.text) {
                (Some(new), Some(old)) if Arc::ptr_eq(new, old) => true,
                (Some(new), Some(old)) => new.outline == old.outline,
                (new, old) => new.is_none() && old.is_none(),
            }
    }
}

#[derive(Default)]
struct Areas(Vec<Rect>);

impl Areas {
    /// Adds what a layer covers. A parent's effects are made from everything in it.
    fn spread(&mut self, scene: &Scene, item: &Item) {
        if !item.visible {
            return;
        }
        self.add(item.reach);
        let mut next = item.parent_index;
        while let Some(index) = next {
            let parent = &scene.items[index];
            if !parent.node.effects().is_empty() {
                self.add(parent.reach);
            }
            next = parent.parent_index;
        }
    }

    fn add(&mut self, area: Rect) {
        let mut area = area;
        while let Some(at) = self
            .0
            .iter()
            .position(|other| geometry::intersect(*other, area).is_some())
        {
            area = geometry::union(area, self.0.swap_remove(at));
        }
        if self.0.len() == MOST_AREAS {
            area = self.0.drain(..).fold(area, geometry::union);
        }
        self.0.push(area);
    }
}
