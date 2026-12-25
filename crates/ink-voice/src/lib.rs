//! Speech to text on this computer. Knows nothing about chat, providers or windows.
//!
//! The model runs in `ink-voice-worker`, because native inference can crash or hang and only
//! ending its process stops it. The rules in [`speech`] are adapted from T3 Code, which is MIT
//! licensed. See THIRD-PARTY-NOTICES.md.

mod engine;
pub mod speech;
pub mod wire;

pub use engine::{Engine, Files, Microphone, Problem};

/// Samples per second of the one channel that everything here uses.
pub const RATE: usize = 16_000;
