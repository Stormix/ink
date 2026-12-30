//! Draws 3D models as pictures that Ink composites like any other image.
//!
//! - [`Model`] reads a self-contained GLB and refuses what it can't hold safely.
//! - [`View`] is one shot of a model: a camera and its light.
//! - [`draw`] turns a view into pixels, on the processor when there is no GPU for it.
//!
//! Lengths are in the units of the file, and y points up.

mod artwork;
mod load;
mod pose;
mod renderer;
mod shared;
mod view;

pub use artwork::{Artwork, Print};
pub use load::{Bounds, Model, Slot, clips, outline, slots};
pub use pose::{Clip, Pose};
pub use renderer::{Look, Picture, Quality};
pub use shared::draw;
pub use view::{Camera, Light, View};
