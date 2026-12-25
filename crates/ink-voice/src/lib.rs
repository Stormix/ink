//! Speech to text on this computer. Knows nothing about chat, providers or windows.
//!
//! The model runs in `ink-voice-worker`, because native inference can crash or hang and only
//! ending its process stops it. The rules in [`speech`], [`draft`] and [`words`] are adapted from
//! T3 Code, which is MIT licensed. See THIRD-PARTY-NOTICES.md.
//!
//! The app that uses this does the downloading, so there is no network code here.

pub mod draft;
mod engine;
pub mod models;
pub mod speech;
pub mod wire;
pub mod words;

pub use engine::{Engine, Files, Microphone, Problem};
pub use wire::Style;

/// Samples per second of the one channel that everything here uses.
pub const RATE: usize = 16_000;
