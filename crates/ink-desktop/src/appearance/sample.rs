//! Picks a color anywhere on the screen.

#[cfg(not(windows))]
mod missing;
#[cfg(windows)]
mod windows;

#[cfg(not(windows))]
use missing as platform;
#[cfg(windows)]
use windows as platform;

pub use platform::{AVAILABLE, Sampler, start};

#[cfg_attr(not(windows), expect(dead_code))]
pub enum Sample {
    Moved([u8; 3]),
    Picked([u8; 3]),
    Cancelled,
}
