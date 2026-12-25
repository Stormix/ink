//! A prototype as one HTML file that works in a browser.

use crate::Scene;
use ink_model::Document;

pub struct Clickable {
    pub html: String,
    /// What works differently in the file, or not at all.
    pub warnings: Vec<String>,
}

/// Writes a frame and every screen it can lead to.
pub fn clickable(_document: &Document, _scene: &Scene, _start: &str) -> Result<Clickable, String> {
    Err("Not built yet".into())
}
