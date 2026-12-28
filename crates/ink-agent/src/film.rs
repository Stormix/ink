//! Exports that move. They are drawn beside other requests, one at a time, and stop when the
//! program that asked for one leaves.

use std::sync::Mutex;
use std::time::Duration;

use ink_owner::Snapshot;
use ink_scene::film::{Cancel, FilmError, FilmFormat, FilmLimits, FilmOptions, film};

use crate::wire::Fault;

/// Less than the app allows, since the whole file is returned as data.
const LIMITS: FilmLimits = FilmLimits {
    frames: 1800,
    pixels: 4_000_000_000,
    bytes: super::export::MAX_BYTES as u64,
    time: Duration::from_secs(5 * 60),
};

static DRAWING: Mutex<()> = Mutex::new(());

/// Cancels when it is dropped, as the request it belongs to is when its client leaves.
#[derive(Default)]
pub struct Stop(pub Cancel);

impl Drop for Stop {
    fn drop(&mut self) {
        self.0.cancel();
    }
}

/// When a moving export starts, how long it is and how often it changes.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Timing {
    pub fps: Option<u32>,
    pub start_ms: Option<f64>,
    pub duration_ms: Option<f64>,
}

pub struct Made {
    pub bytes: Vec<u8>,
    pub warnings: Vec<String>,
    /// Pixels wide and tall, frames, and frames per second.
    pub size: [u32; 4],
}

pub fn export(
    snapshot: &Snapshot,
    page: &str,
    ids: &[&str],
    look: (FilmFormat, f32, Option<[u8; 3]>),
    timing: Timing,
    cancel: &Cancel,
) -> Result<Made, Fault> {
    let Ok(_drawing) = DRAWING.try_lock() else {
        return Err(Fault::new(
            "busy",
            "another moving export is being drawn; try again when it is done",
        ));
    };
    let (format, scale, background) = look;
    let standard = FilmOptions::default();
    let options = FilmOptions {
        format,
        scale,
        fps: timing.fps.unwrap_or(match format {
            FilmFormat::Gif => 25,
            _ => standard.fps,
        }),
        start_ms: timing.start_ms.unwrap_or(0.),
        duration_ms: timing.duration_ms,
        background,
    };
    let view = snapshot
        .page(page)
        .map_err(|error| Fault::new("rejected", error))?;
    let made = film(
        &view.document,
        &view.scene,
        ids,
        &options,
        &LIMITS,
        cancel,
        &|_, _| {},
    );
    let made = made.map_err(|error| {
        let code = match error {
            FilmError::Cancelled => "cancelled",
            FilmError::TooLarge(_) => "too_large",
            FilmError::Failed(_) => "rejected",
        };
        Fault::new(code, error.to_string())
    })?;
    let bytes = made.file.read().map_err(|error| {
        Fault::new(
            "internal",
            format!("the finished file is unreadable: {error}"),
        )
    })?;
    let plan = made.plan;
    Ok(Made {
        bytes,
        warnings: made.warnings,
        size: [plan.width, plan.height, plan.frames, plan.fps],
    })
}
