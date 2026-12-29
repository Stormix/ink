//! Which layers a clipping ancestor cuts off, and what is left of them.

use std::collections::HashMap;

use ink_model::{Point, Rect};
use ink_scene::{
    Item, Scene,
    polygon::{cover, intersect, size},
};

type Polygon = Vec<Point>;

pub struct Clip {
    /// Nothing of the layer's box is left.
    pub full: bool,
    /// The nearest ancestor that hides part of the box.
    pub by: String,
    /// Bounds of what is left, or `None` when it is fully clipped.
    pub visible: Option<Rect>,
}

/// Clipping for one scene, by layer. Boxes are compared exactly, including rotation. Rounded
/// corners, shadows and strokes outside the box are not considered.
pub struct Clips<'a> {
    clips: HashMap<&'a str, Clip>,
    boxes: HashMap<&'a str, Option<Rect>>,
}

impl<'a> Clips<'a> {
    pub fn new(scene: &'a Scene) -> Self {
        Self::among(scene, &scene.items.iter().collect::<Vec<_>>())
    }

    /// Clipping for some top-level layers and everything in them, in paint order.
    pub(crate) fn among(scene: &'a Scene, items: &[&'a Item]) -> Self {
        Self::collect(scene, items, None)
    }

    pub(crate) fn in_crop(scene: &'a Scene, items: &[&'a Item], crop: Rect) -> Self {
        Self::collect(scene, items, Some(crop))
    }

    fn collect(scene: &'a Scene, items: &[&'a Item], crop: Option<Rect>) -> Self {
        let masks = crop.map(|_| scene.mask_windows());
        // What each layer lets its children show. `None` means everything.
        let mut windows: HashMap<&str, Option<Polygon>> = HashMap::new();
        let mut clips = HashMap::new();
        let mut boxes = HashMap::new();
        // Parents come before their children in paint order.
        for &item in items {
            let id = item.node.id.as_str();
            let own = item.corners().to_vec();
            let window = item
                .parent
                .as_deref()
                .and_then(|parent| windows.get(parent).cloned().flatten());
            let left = window
                .as_ref()
                .map_or_else(|| own.clone(), |window| intersect(&own, window));
            let visible = match crop {
                None => cover(&left),
                Some(area) => {
                    let part = cut(&left, area);
                    match masks.as_ref().and_then(|windows| windows.get(id)) {
                        None => cover(&part),
                        Some(mask) => mask.and_then(|rect| cover(&cut(&part, rect))),
                    }
                }
            };
            boxes.insert(id, visible);
            if crop.is_none() && window.is_some() && item.visible {
                let (before, after) = (size(&own), size(&left));
                if left.is_empty() || after < before * 0.9995 {
                    clips.insert(
                        id,
                        Clip {
                            full: left.is_empty(),
                            by: clipper(scene, item, &own),
                            visible,
                        },
                    );
                }
            }
            windows.insert(id, if item.node.clip { Some(left) } else { window });
        }
        Self { clips, boxes }
    }

    pub fn get(&self, id: &str) -> Option<&Clip> {
        self.clips.get(id)
    }

    /// Bounds of the part of a layer's box that shows.
    pub fn visible_box(&self, id: &str) -> Option<Rect> {
        self.boxes.get(id).copied().flatten()
    }
}

fn cut(polygon: &[Point], rect: Rect) -> Polygon {
    let (x, y) = (rect.x, rect.y);
    let (right, bottom) = (x + rect.width, y + rect.height);
    intersect(polygon, &[
        Point { x, y },
        Point { x: right, y },
        Point { x: right, y: bottom },
        Point { x, y: bottom },
    ])
}

fn clipper(scene: &Scene, item: &Item, own: &[Point]) -> String {
    let mut nearest = None;
    let mut parent = item.parent.as_deref().and_then(|id| scene.get(id));
    while let Some(ancestor) = parent {
        if ancestor.node.clip {
            let left = intersect(own, &ancestor.corners());
            if left.is_empty() || size(&left) < size(own) * 0.9995 {
                return ancestor.node.id.clone();
            }
            nearest = nearest.or(Some(ancestor));
        }
        parent = ancestor.parent.as_deref().and_then(|id| scene.get(id));
    }
    nearest.map_or_else(String::new, |ancestor| ancestor.node.id.clone())
}
