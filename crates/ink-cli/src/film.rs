//! Options of `.export` for files that move.

use anyhow::{Context, Result};
use serde_json::{Value, json};

use crate::commands::Words;

/// The name of a moving format in the `export` tool, by file extension.
pub fn format(extension: &str) -> Option<&'static str> {
    match extension {
        "mp4" => Some("mp4"),
        "webm" => Some("webm"),
        "gif" => Some("gif"),
        "json" => Some("lottie"),
        _ => None,
    }
}

#[derive(Default)]
pub struct Timing([Option<f64>; 3]);

impl Timing {
    const FIELDS: [(&'static str, &'static str); 3] = [
        ("--fps", "fps"),
        ("--start", "start_ms"),
        ("--duration", "duration_ms"),
    ];

    pub fn read(words: &mut Words) -> Result<Self> {
        let mut out = Self::default();
        for (value, (flag, _)) in out.0.iter_mut().zip(Self::FIELDS) {
            let number = words.option(flag)?.map(|text| {
                let number = text.parse::<f64>().ok().filter(|number| number.is_finite());
                number.with_context(|| format!("{flag} needs a number"))
            });
            *value = number.transpose()?;
        }
        Ok(out)
    }

    pub fn write(&self, request: &mut Value) {
        for (value, (_, field)) in self.0.iter().zip(Self::FIELDS) {
            let Some(number) = value else { continue };
            // Frames per second are whole, and JSON keeps 30.0 apart from 30.
            request[field] = if number.fract() == 0. {
                json!(*number as i64)
            } else {
                json!(number)
            };
        }
    }
}

pub fn describe(output: &Value) {
    let number = |field: &str| output[field].as_u64();
    if let (Some(width), Some(height), Some(frames), Some(fps)) = (
        number("width"),
        number("height"),
        number("frames"),
        number("fps"),
    ) {
        let seconds = frames as f64 / fps.max(1) as f64;
        println!("  {width} × {height} pixels, {seconds:.2} seconds, {frames} frames");
    }
}
