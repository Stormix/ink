//! What a moment gives a layer that none of its own fields hold.

/// Turns a layer out of the page, around its middle and in its own space.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Tilt {
    /// Degrees around the line across the layer. Its top goes away from the viewer.
    pub x: f32,
    /// Degrees around the line down the layer. Its right side goes away from the viewer.
    pub y: f32,
    /// How far the viewer is, in the layer's own units. A small distance bends the picture more.
    pub distance: f32,
}

impl Default for Tilt {
    fn default() -> Self {
        Self {
            x: 0.,
            y: 0.,
            distance: 1000.,
        }
    }
}

impl Tilt {
    /// Whether the layer lies flat on the page.
    pub fn is_flat(&self) -> bool {
        self.x % 360. == 0. && self.y % 360. == 0.
    }
}

/// The part of each contour that a stroke draws, in shares of its length.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Drawn {
    pub start: f32,
    pub end: f32,
}

impl Default for Drawn {
    fn default() -> Self {
        Self { start: 0., end: 1. }
    }
}

impl Drawn {
    pub fn is_whole(&self) -> bool {
        self.start <= 0. && self.end >= 1.
    }
}

/// What the animations of a layer come to besides its own fields.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Shown {
    /// The factor its box shows at.
    pub scale: f32,
    /// Set while a track tilts the layer, also when it lies flat at this moment.
    pub tilt: Option<Tilt>,
    /// Set while a track draws the stroke, also when all of it shows at this moment.
    pub drawn: Option<Drawn>,
    /// Whether its path is another one.
    pub reshaped: bool,
    /// Rests at 0. What a route does with it goes straight into the place of the layer.
    pub(super) along: f32,
}

impl Default for Shown {
    fn default() -> Self {
        Self {
            scale: 1.,
            tilt: None,
            drawn: None,
            reshaped: false,
            along: 0.,
        }
    }
}
