//! Draws 3D models as pictures that Ink composites like any other image.
//!
//! - [`Model`] reads a self-contained GLB and refuses what it can't hold safely.
//! - [`View`] is one shot of a model: a camera and its light.
//! - [`Studio`] draws views on its own thread and drops the ones that are out of date.
//!
//! Lengths are in the units of the file, and y points up.

mod load;
mod renderer;
mod studio;
mod view;

pub use load::{Bounds, Model};
pub use renderer::{Picture, Quality, Renderer};
pub use studio::{Order, Studio};
pub use view::{Camera, Light, View};
