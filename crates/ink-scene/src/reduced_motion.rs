//! Plays the versions that motion styles have for people who ask for less motion.

use crate::Scene;

impl Scene {
    /// Whether an animation in it has a version for less motion.
    pub fn has_reduced_motion(&self) -> bool {
        let mut items = self.items.iter();
        items.any(|item| item.node.design.has_reduced_motion())
    }

    /// The same scene at rest, whose animations play their versions for less motion. Those without
    /// one play as before. It is for playback, since the layers keep no trace of the others.
    pub fn with_reduced_motion(&self) -> Self {
        let mut scene = self.clone();
        for item in &mut scene.items {
            if item.node.design.has_reduced_motion() {
                item.node.design.reduce_motion();
            }
        }
        scene
    }
}
