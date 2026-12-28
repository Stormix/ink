//! The document's light on the layers that follow it.
//!
//! Layers keep the directions they were given. The light only comes in when something reads the
//! effects to draw or export them, after animations and states have placed the layer.

use crate::{Item, Scene};
use ink_model::{Bevel, DesignSystem, Document, EffectKind, FollowLight, Light, Node, Open};
use tiny_skia::Transform;

/// The part of a design system that a screen laid out on its own still needs to be lit.
pub(crate) fn only(document: &Document) -> DesignSystem {
    DesignSystem {
        light: document.design.light,
        ..DesignSystem::default()
    }
}

/// The light for a layer whose surroundings are put somewhere else by `place`.
pub(crate) fn turned(light: Light, place: Transform) -> Light {
    let [x, y] = light.travel();
    let (x, y) = (place.sx * x + place.kx * y, place.ky * x + place.sy * y);
    Light {
        angle: (-y).atan2(-x).to_degrees(),
        ..light
    }
}

/// Whether the light moves across a layer because it, or something around it, turns.
pub(crate) fn sweeps(scene: &Scene, item: &Item) -> bool {
    let parent = |item: &&Item| item.parent_index.map(|parent| &scene.items[parent]);
    item.light.is_some()
        && std::iter::successors(Some(item), parent).any(|item| {
            let animations = item.node.design.motion.values().filter_map(Open::known);
            animations
                .flat_map(|animation| &animation.tracks)
                .any(|track| track.property.as_str() == "rotation")
        })
}

/// A direction on the page in the space of a layer, one unit long.
fn local(world: Transform, [x, y]: [f32; 2]) -> [f32; 2] {
    let side = (world.sx * world.sy - world.kx * world.ky).signum();
    let own = [
        (world.sy * x - world.kx * y) * side,
        (world.sx * y - world.ky * x) * side,
    ];
    let length = own[0].hypot(own[1]);
    if length > 0. {
        own.map(|part| part / length)
    } else {
        [x, y]
    }
}

impl Item {
    fn lit(&self) -> Option<(Light, FollowLight, [f32; 2])> {
        let (light, follow) = self.light.zip(self.node.appearance.light)?;
        Some((light, follow, local(self.world, light.travel())))
    }

    /// `Node::effects` as the light has them.
    pub(crate) fn effects(&self) -> Vec<EffectKind> {
        let mut effects = self.node.effects();
        if let Some((light, follow, away)) = self.lit() {
            for effect in &mut effects {
                light.light_effect(effect, follow, away);
            }
        }
        effects
    }

    pub(crate) fn has_edges(&self) -> bool {
        self.node.appearance.has_edges_with(self.bevel().as_ref())
    }

    /// The layer's bevel as the light has it.
    pub(crate) fn bevel(&self) -> Option<Bevel> {
        let mut bevel = self.node.appearance.bevel.clone()?;
        if let Some((light, follow, _)) = self.lit() {
            light.light_bevel(&mut bevel, follow);
        }
        Some(bevel)
    }

    /// Gives a copy of this layer's node the directions it is drawn with, for a format that has no
    /// shared light. False when it follows none.
    pub fn settle_light(&self, node: &mut Node) -> bool {
        let Some((light, follow, away)) = self.lit() else {
            return false;
        };
        let own = usize::from(node.shadow.is_some());
        for (index, effect) in node.effect_list().into_iter().enumerate() {
            let mut kind = effect.kind.clone();
            light.light_effect(&mut kind, follow, away);
            if kind == effect.kind {
                continue;
            }
            // A variable would bring the old direction back.
            for part in ["x", "y", "angle"] {
                let property = node.effect_property(index, part);
                node.design.bindings.remove(&property);
            }
            match (index.checked_sub(own), kind) {
                (Some(at), kind) => node.appearance.effects[at].kind = kind,
                (None, EffectKind::DropShadow(cast)) => {
                    if let Some(shadow) = &mut node.shadow {
                        (shadow.x, shadow.y) = (cast.x, cast.y);
                    }
                    node.appearance.shadow.opacity = cast.opacity;
                }
                (None, _) => {}
            }
        }
        if let Some(bevel) = &mut node.appearance.bevel {
            light.light_bevel(bevel, follow);
        }
        node.appearance.light = None;
        true
    }
}
