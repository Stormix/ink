//! One light for the whole document, and which effects of a layer take their direction from it.

use super::{Bevel, EffectKind, ShadowEffect, offset, unit};
use serde::{Deserialize, Serialize};

/// Lowest and highest place of the light. Past them shadows get endless or disappear.
pub const LIGHT_HEIGHTS: [f32; 2] = [10., 80.];

/// Kept in `DesignSystem::light`. It stays where it is on the screen when a layer turns.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Light {
    /// Where the light comes from, in degrees clockwise from the right, like `Glass::angle`.
    pub angle: f32,
    /// Degrees above the design. Shadows are as long as their layers say at 45.
    pub height: f32,
    /// Dims every effect that follows the light, from 0 to 1.
    pub strength: f32,
}

impl Default for Light {
    fn default() -> Self {
        Self {
            angle: 225.,
            height: 45.,
            strength: 1.,
        }
    }
}

/// The kinds of effects on a layer that follow the light. The others keep their own direction.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct FollowLight {
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub drop_shadow: bool,
    /// Rims made of inner shadows.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub inner_shadow: bool,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub bevel: bool,
    /// The lit rim of glass.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub glass: bool,
}

impl FollowLight {
    pub fn is_empty(self) -> bool {
        self == Self::default()
    }
}

impl Light {
    pub(crate) fn validate(&self) -> Result<(), String> {
        let [lowest, highest] = LIGHT_HEIGHTS;
        if offset(self.angle) && (lowest..=highest).contains(&self.height) && unit(self.strength) {
            Ok(())
        } else {
            Err(format!(
                "The light needs an angle, a height from {lowest} to {highest} and a strength from 0 to 1"
            ))
        }
    }

    /// The way the light goes across the screen, one unit long.
    pub fn travel(&self) -> [f32; 2] {
        let (sin, cos) = self.angle.to_radians().sin_cos();
        [-cos, -sin]
    }

    /// Lights an effect if its kind follows. `away` is `travel` in the layer's own space.
    pub fn light_effect(&self, kind: &mut EffectKind, follow: FollowLight, away: [f32; 2]) {
        match kind {
            EffectKind::DropShadow(shadow) if follow.drop_shadow => {
                self.cast(shadow, away, 1.);
            }
            EffectKind::InnerShadow(shadow) if follow.inner_shadow => {
                // One that points up or left shades the far side and not the lit one.
                let is_far = shadow.y < 0. || shadow.y == 0. && shadow.x < 0.;
                self.cast(shadow, away, if is_far { -1. } else { 1. });
            }
            EffectKind::Glass(glass) if follow.glass => {
                glass.angle = self.angle;
                glass.light *= self.strength;
            }
            _ => {}
        }
    }

    pub fn light_bevel(&self, bevel: &mut Bevel, follow: FollowLight) {
        if follow.bevel {
            bevel.angle = self.angle;
            bevel.light *= self.strength;
        }
    }

    fn cast(&self, shadow: &mut ShadowEffect, [x, y]: [f32; 2], side: f32) {
        let stretch = (90. - self.height).to_radians().tan();
        let length = shadow.x.hypot(shadow.y) * stretch * side;
        (shadow.x, shadow.y) = (x * length, y * length);
        shadow.opacity *= self.strength;
    }
}
