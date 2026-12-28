//! Contrast, flashing and reduced motion of layers that move. The checks run beside other requests,
//! one at a time, and stop when the program that asked leaves.

use std::sync::Mutex;
use std::time::Duration;

use ink_owner::Snapshot;
use ink_scene::film::checks::{
    ABOUT, CheckLimits, CheckOptions, Finding, Level, MOST_MOMENTS, Measured, check_motion,
};
use ink_scene::film::{Cancel, FilmError};
use serde::Deserialize;
use serde_json::{Value, json};

use crate::read::{node_page, resolve_page};
use crate::wire::Fault;

/// Less than the app allows, since a harness waits for the answer.
const LIMITS: CheckLimits = CheckLimits {
    texts: 60,
    frames: 1800,
    places: 12,
    findings: 40,
    time: Duration::from_secs(45),
};
pub const MOST: usize = MOST_MOMENTS;

static CHECKING: Mutex<()> = Mutex::new(());

#[derive(Clone, Copy, Deserialize, PartialEq)]
#[serde(rename_all = "snake_case")]
enum Check {
    Contrast,
    Flashing,
    ReducedMotion,
}

#[derive(Clone, Copy, Default, Deserialize)]
#[serde(rename_all = "lowercase")]
enum Asked {
    #[default]
    Aa,
    Aaa,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CheckMotion {
    page_id: Option<String>,
    #[serde(default)]
    node_ids: Vec<String>,
    checks: Option<Vec<Check>>,
    #[serde(default)]
    level: Asked,
    #[serde(default)]
    at_ms: Vec<f64>,
    #[serde(default)]
    start_ms: f64,
    duration_ms: Option<f64>,
    fps: Option<u32>,
    background: Option<String>,
}

pub fn check(snapshot: &Snapshot, params: CheckMotion, cancel: &Cancel) -> Result<Value, Fault> {
    let CheckMotion {
        page_id,
        node_ids,
        checks,
        level,
        at_ms,
        start_ms,
        duration_ms,
        fps,
        background,
    } = params;
    let wants = |check| checks.as_ref().is_none_or(|checks| checks.contains(&check));
    let options = CheckOptions {
        contrast: wants(Check::Contrast),
        flashing: wants(Check::Flashing),
        reduced_motion: wants(Check::ReducedMotion),
        level: match level {
            Asked::Aa => Level::Aa,
            Asked::Aaa => Level::Aaa,
        },
        start_ms,
        duration_ms,
        at_ms,
        fps,
        background: match background {
            Some(color) => crate::export::rgb(&color)?,
            None => CheckOptions::default().background,
        },
    };
    let page = match node_ids.first() {
        Some(first) => {
            let page = node_page(snapshot, first, page_id.as_deref())?;
            for id in &node_ids[1..] {
                node_page(snapshot, id, Some(&page))?;
            }
            page
        }
        None => resolve_page(&snapshot.document, page_id.as_deref())?,
    };
    let Ok(_checking) = CHECKING.try_lock() else {
        return Err(Fault::new(
            "busy",
            "another motion check is running; try again when it is done",
        ));
    };
    let view = snapshot
        .page(&page)
        .map_err(|error| Fault::new("rejected", error))?;
    let ids: Vec<&str> = node_ids.iter().map(String::as_str).collect();
    let report = check_motion(
        &view.document,
        &view.scene,
        &ids,
        &options,
        &LIMITS,
        cancel,
        &|_, _| {},
    );
    let report = report.map_err(|error| {
        let code = match error {
            FilmError::Cancelled => "cancelled",
            FilmError::TooLarge(_) => "too_large",
            FilmError::Failed(_) => "rejected",
        };
        Fault::new(code, error.to_string())
    })?;
    Ok(json!({
        "document_id": snapshot.document.id,
        "revision": snapshot.document.revision,
        "page_id": page,
        "node_ids": node_ids,
        "moves": report.moves,
        "findings": report.findings.iter().map(finding).collect::<Vec<_>>(),
        "looked_at": {
            "start_ms": report.start_ms,
            "end_ms": report.end_ms,
            "texts": report.texts,
            "contrast_at_ms": report.contrast_at,
            "flash_frames": report.flash_frames,
            "flash_fps": report.flash_fps,
        },
        "not_checked": report.skipped,
        "about": ABOUT,
    }))
}

fn finding(found: &Finding) -> Value {
    let measured = match found.measured {
        Measured::Contrast {
            ratio,
            needed,
            below,
            text,
            behind,
        } => json!({
            "ratio": rounded(ratio),
            "needed": rounded(needed),
            "share_below": rounded(below),
            "text_color": hex(text),
            "behind_color": hex(behind),
        }),
        Measured::Flashes { count, share, area } => json!({
            "flashes_per_second": count,
            "share_of_window": rounded(share),
            "area": area,
        }),
        Measured::Motion { ms } => json!({ "runs_ms": ms, "forever": ms.is_none() }),
        Measured::Hidden => Value::Null,
    };
    let layers = found
        .layers
        .iter()
        .map(|layer| json!({ "id": layer.id, "name": layer.name, "role": layer.role.name() }));
    let mut told = json!({
        "check": found.issue.check(),
        "issue": found.issue.name(),
        "severity": if found.is_warning { "warning" } else { "note" },
        "title": found.title,
        "detail": found.detail,
        "advice": found.advice,
        "layers": layers.collect::<Vec<_>>(),
        "from_ms": found.from_ms.round(),
        "to_ms": found.to_ms.round(),
        "worst_ms": found.worst_ms.round(),
    });
    if !measured.is_null() {
        told["measured"] = measured;
    }
    told
}

/// Two decimals, rounded down so that a ratio that misses never reads as one that doesn't.
fn rounded(value: f32) -> f64 {
    (f64::from(value) * 100. + 1e-3).floor() / 100.
}

fn hex([r, g, b]: [u8; 3]) -> String {
    format!("#{r:02X}{g:02X}{b:02X}")
}
