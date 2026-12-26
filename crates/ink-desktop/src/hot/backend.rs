#![cfg(all(windows, debug_assertions, ink_hot_linked))]

// A single Rust dylib for Ink and Rune exceeds the Windows limit of 65,535 exports.
pub use {ink_agent, ink_pen, ink_provider, ink_voice, rune, rune_update};
