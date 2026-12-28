//! What a program says about reduced motion, as the document stores it.

use ink_model::{Animation, AtRest, Command, Document, Open, ReducedMotion};
use serde::Deserialize;

#[derive(Deserialize)]
#[serde(
    untagged,
    expecting = "reduced must be same, still, no_movement or an animation with tracks and ms"
)]
pub enum Reduction {
    Named(Named),
    Animation(Animation),
}

#[derive(Clone, Copy, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Named {
    Same,
    Still,
    NoMovement,
}

impl Reduction {
    pub fn plan(self, doc: &Document, name: &str) -> Result<Vec<Command>, String> {
        let reduced = match self {
            Self::Animation(animation) => Some(ReducedMotion::Animation(animation)),
            Self::Named(Named::Same) => None,
            Self::Named(Named::Still) => Some(ReducedMotion::Rest(AtRest::Still)),
            Self::Named(Named::NoMovement) => {
                let style = doc.design.motion_styles.get(name).and_then(Open::known);
                let calm = style.and_then(|style| style.animation.without_movement());
                if style.is_some() && calm.is_none() {
                    return Err(format!(
                        "{name} only moves, so nothing is left without movement. Use still"
                    ));
                }
                calm.map(ReducedMotion::Animation)
            }
        };
        doc.reduce_motion_style(name, reduced)
    }
}
