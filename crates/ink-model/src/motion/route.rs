//! A path that an animation takes its layer along.

use super::*;
use curves::Chain;

/// The middle of the layer follows the first contour, which starts wherever the layer rests: a path
/// from 0, 0 leaves from its own place. Units and directions are those of the layer's parent.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Route {
    /// SVG path data.
    pub d: Outline,
    /// Turns the layer with the path. It lies flat where the path runs to the right.
    #[serde(default, skip_serializing_if = "is_default")]
    pub turn: bool,
}

/// How far a route takes a layer from its place, and how much it turns it, in degrees.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Stray {
    pub x: f32,
    pub y: f32,
    pub turn: f32,
}

impl Route {
    /// Where the layer is after a share of the length. A closed path goes round, and an open one
    /// ends at its ends.
    pub fn at(&self, share: f32) -> Option<Stray> {
        let mut contours = self.d.path().contours.iter().map(Chain::of);
        let chain = contours.find(|chain| chain.length() > 1e-6)?;
        let share = f64::from(share);
        let share = if chain.closed && !(0. ..=1.).contains(&share) {
            share.rem_euclid(1.)
        } else {
            share.clamp(0., 1.)
        };
        let (index, t) = chain.at(&chain.shares(), share);
        let curve = &chain.curves[index];
        let [x, y] = curve.place(t);
        let turn = if self.turn {
            let [across, down] = curve.heading(t);
            down.atan2(across).to_degrees()
        } else {
            0.
        };
        Some(Stray {
            x: x as f32,
            y: y as f32,
            turn: turn as f32,
        })
    }

    pub(super) fn check(&self) -> Result<(), String> {
        match self.at(0.) {
            Some(_) => Ok(()),
            None => Err("needs a path with a length".into()),
        }
    }
}
