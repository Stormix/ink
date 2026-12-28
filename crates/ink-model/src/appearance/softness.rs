//! Blurs with a direction: a radius that changes across a layer, and motion blur.

use super::{BlurEffect, offset, size, unit};
use serde::{Deserialize, Serialize};

/// Makes a blur change from one radius to another along a line across the layer's box. The blur's
/// own `radius` is where it ends, so readers that only know that one still blur the layer.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct ProgressiveBlur {
    /// The radius up to `from`.
    pub start: f32,
    /// Which way it changes, in degrees clockwise from the right of the layer.
    pub angle: f32,
    /// Where the change begins and ends. 0 and 1 are the opposite corners of the box that a line at
    /// this angle touches first and last.
    pub from: f32,
    pub to: f32,
}

impl Default for ProgressiveBlur {
    fn default() -> Self {
        Self {
            start: 0.,
            angle: 90.,
            from: 0.,
            to: 1.,
        }
    }
}

impl BlurEffect {
    /// The same blur everywhere.
    pub fn even(radius: f32) -> Self {
        Self {
            radius,
            progressive: None,
        }
    }

    /// How the radius changes, if it does.
    pub fn ramp(&self) -> Option<ProgressiveBlur> {
        self.progressive.filter(|ramp| ramp.start != self.radius)
    }

    /// The largest radius anywhere in the layer.
    pub fn widest(&self) -> f32 {
        self.ramp()
            .map_or(self.radius, |ramp| ramp.start.max(self.radius))
    }

    pub(super) fn is_valid(&self) -> bool {
        size(self.radius)
            && self.progressive.is_none_or(|ramp| {
                size(ramp.start)
                    && offset(ramp.angle)
                    && unit(ramp.from)
                    && unit(ramp.to)
                    && ramp.from <= ramp.to
            })
    }

    pub fn scale(&mut self, by: f32) {
        self.radius *= by;
        if let Some(ramp) = &mut self.progressive {
            ramp.start *= by;
        }
    }
}

/// Smears the finished layer along a line, as if it moved while a shutter was open.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct MotionBlur {
    pub visible: bool,
    /// How far the layer moves. Half of it shows on each side.
    pub length: f32,
    /// Degrees clockwise from the right of the layer.
    pub angle: f32,
}

impl Default for MotionBlur {
    fn default() -> Self {
        Self {
            visible: true,
            length: 24.,
            angle: 0.,
        }
    }
}

impl MotionBlur {
    pub fn shows(&self) -> bool {
        self.visible && self.length > 0.
    }

    pub(super) fn validate(&self) -> Result<(), String> {
        if size(self.length) && offset(self.angle) {
            Ok(())
        } else {
            Err("invalid motion blur".into())
        }
    }
}
