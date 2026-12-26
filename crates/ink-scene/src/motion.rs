//! Puts layers where their animations have them at one moment, without laying anything out again.

use crate::{Scene, geometry, measure_reach};
use ink_model::Animated;

impl Scene {
    pub fn has_motion(&self) -> bool {
        self.items
            .iter()
            .any(|item| !item.node.design.motion.is_empty())
    }

    /// Whether a layer still moves this many milliseconds after everything began.
    pub fn is_moving(&self, ms: f64) -> bool {
        self.items.iter().any(|item| item.node.design.is_moving(ms))
    }

    /// The scene this many milliseconds after every animation in it began. It is for drawing: the
    /// scene it comes from still has the places people can click and edit.
    pub fn at(&self, ms: f64) -> Self {
        let mut scene = self.clone();
        let mut stale = vec![false; scene.items.len()];
        for index in 0..scene.items.len() {
            let item = &scene.items[index];
            let parent = item.parent_index;
            let tween = item.node.design.tween(ms);
            if tween.is_none() && !parent.is_some_and(|parent| stale[parent]) {
                continue;
            }
            stale[index] = true;
            let base = parent.map(|parent| scene.items[parent].world);
            let item = &mut scene.items[index];
            let mut scale = 1.;
            if let Some(tween) = tween {
                let (local, node) = (&mut item.local, &mut item.node);
                local.x = tween.of(Animated::X, local.x);
                local.y = tween.of(Animated::Y, local.y);
                node.rotation = tween.of(Animated::Rotation, node.rotation);
                node.opacity = tween.of(Animated::Opacity, node.opacity).clamp(0., 1.);
                scale = tween.of(Animated::Scale, 1.).max(0.);
                if scale < 1e-4 {
                    // Nothing shows, and a transform that flattens everything can't be undone.
                    (scale, node.opacity) = (1., 0.);
                }
            }
            let (x, y) = (item.local.width / 2., item.local.height / 2.);
            let mut placed = item.placement();
            if scale != 1. {
                placed = placed
                    .pre_translate(x, y)
                    .pre_scale(scale, scale)
                    .pre_translate(-x, -y);
            }
            item.world = base.unwrap_or_default().pre_concat(placed);
            item.bounds = geometry::cover(item.world, item.frame());
        }
        // Children come after their parent, so walking backwards sees them first.
        for index in (0..scene.items.len()).rev() {
            if stale[index] {
                measure_reach(&mut scene.items, index);
                if let Some(parent) = scene.items[index].parent_index {
                    stale[parent] = true;
                }
            }
        }
        scene
    }
}
