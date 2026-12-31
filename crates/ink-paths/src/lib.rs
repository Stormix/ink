//! Vector path editing, SVG path data and boolean operations.
//!
//! Handles are absolute and share the coordinate space of their anchors. Filled paths use the
//! non-zero rule unless their node says even-odd, and boolean results wind holes against their
//! outlines so either rule agrees.

mod boolean;
mod cleanup;
mod convert;
mod edit;
mod freehand;
mod geometry;
pub mod icons;
mod live;
mod operation;
mod shape;
mod smooth;
mod svg;
mod track;

pub use boolean::{boolean, union_paths};
pub use convert::{from_bez, to_bez};
pub use edit::{edit, insert_edits};
pub use freehand::freehand;
pub use geometry::{Nearest, bounds, nearest, refit, reverse, scale, translate};
pub use live::{Operand, combine, flatten, placed_box};
pub use operation::{Operation, Outcome, PointRef, operate};
pub use shape::{
    arc, curves, fit_radii, from_view, outline, outlined, polygon, radii, sized, to_view,
};
pub use smooth::{eases, smooth_box};
pub use svg::{parse, to_svg};
pub use track::{Spot, Track, guide};
