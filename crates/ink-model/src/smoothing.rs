//! Rounded corners that ease into their sides, like those of a phone.

use serde::{Deserialize, Deserializer};

/// Files leave out corners that do not ease, so they stay the same as before the setting existed
/// and older versions of Ink can open them.
pub(crate) fn is_off(smoothing: &f32) -> bool {
    *smoothing == 0.
}

/// Reads `null` as off, so that a patch can remove smoothing like any other part of a shape.
pub(crate) fn read<'de, D: Deserializer<'de>>(from: D) -> Result<f32, D::Error> {
    Ok(Option::deserialize(from)?.unwrap_or_default())
}

pub(crate) fn validate(smoothing: f32) -> Result<(), String> {
    if (0.0..=1.0).contains(&smoothing) {
        Ok(())
    } else {
        Err("corner smoothing goes from 0 to 1".into())
    }
}
