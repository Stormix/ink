//! Compares a layer with a screenshot of a running app. The picture stays on this computer: the
//! answer has numbers and places, and images only when the request asks for them.

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use ink_owner::Snapshot;
use ink_scene::screenshot::{self, Comparison, Patch, Problem, Settings, Shot};
use serde::Deserialize;
use serde_json::{Value, json};

use crate::read::{LATEST_MOMENT, node_page};
use crate::wire::Fault;

/// Of a screenshot file.
pub const MAX_BYTES: u64 = 24 * 1024 * 1024;
const MAX_IGNORED: usize = 32;
/// In a comparison that returns pictures.
const MAX_SHOWN: u64 = 16_777_216;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Compare {
    page_id: Option<String>,
    pub node_id: String,
    /// The screenshot file as base64. The bridge fills it in for a file name.
    data: String,
    at_ms: Option<f64>,
    scale: Option<f32>,
    left: Option<u32>,
    top: Option<u32>,
    background: Option<String>,
    #[serde(default)]
    tolerance: u8,
    #[serde(default)]
    ignore: Vec<Patch>,
    #[serde(default)]
    pictures: bool,
}

pub fn compare(snapshot: &Snapshot, params: Compare) -> Result<Value, Fault> {
    let page = node_page(snapshot, &params.node_id, params.page_id.as_deref())?;
    if let Some(ms) = params.at_ms
        && !(0. ..=LATEST_MOMENT).contains(&ms)
    {
        return Err(Fault::invalid(format!(
            "at_ms must be from 0 to {LATEST_MOMENT}, not {ms}"
        )));
    }
    if params.ignore.len() > MAX_IGNORED {
        return Err(Fault::invalid(format!(
            "ignore can have at most {MAX_IGNORED} areas"
        )));
    }
    if params.data.len() as u64 > MAX_BYTES.div_ceil(3) * 4 {
        return Err(too_large());
    }
    let bytes = STANDARD
        .decode(&params.data)
        .map_err(|_| Fault::invalid("data must be the screenshot file as base64"))?;
    let shot = Shot::read(&bytes).map_err(|error| Fault::new("rejected", error))?;
    let settings = Settings {
        at_ms: params.at_ms,
        scale: params.scale,
        origin: (params.left.is_some() || params.top.is_some())
            .then(|| [params.left.unwrap_or(0), params.top.unwrap_or(0)]),
        background: match &params.background {
            Some(color) => crate::export::rgb(color)?,
            None => Settings::default().background,
        },
        tolerance: params.tolerance,
        ignore: params.ignore,
    };
    let made = screenshot::compare(&snapshot.scene, &params.node_id, &shot, &settings)
        .map_err(|problem| refused(snapshot, &problem))?;
    let mut result = json!({
        "document_id": snapshot.document.id,
        "revision": snapshot.document.revision,
        "page_id": page,
        "node_id": params.node_id,
        "at_ms": settings.at_ms,
        "matches": made.matches(),
        "width": made.width,
        "height": made.height,
        "scale": made.scale,
        "left": made.origin[0],
        "top": made.origin[1],
        "tolerance": settings.tolerance,
        "metrics": made.metrics,
        "regions": made.regions,
        "regions_omitted": made.region_count - made.regions.len(),
        "warnings": made.warnings,
    });
    if params.pictures {
        if u64::from(made.width) * u64::from(made.height) > MAX_SHOWN {
            return Err(Fault::new(
                "too_large",
                "pictures work up to 16 million pixels; leave them out or compare a smaller layer",
            ));
        }
        result["captures"] = pictures(&made)?;
    }
    Ok(result)
}

pub fn too_large() -> Fault {
    Fault::new(
        "too_large",
        format!("a screenshot can be {} MiB", MAX_BYTES / 1024 / 1024),
    )
}

fn refused(snapshot: &Snapshot, problem: &Problem) -> Fault {
    let (code, advice, details) = match problem {
        Problem::NoMoment => ("time_required", "; pass it as at_ms", None),
        Problem::Size {
            screenshot,
            design,
            scale,
            ..
        } => (
            "size_mismatch",
            "; nothing is resized, so take the screenshot at the size of the layer, or pass scale, left and top for the part of it that shows the layer",
            Some(json!({ "screenshot": screenshot, "design": design, "scale": scale })),
        ),
        Problem::Other(_) => ("rejected", "", None),
    };
    Fault {
        revision: Some(snapshot.document.revision),
        details: details.map(Box::new),
        ..Fault::new(code, format!("{problem}{advice}"))
    }
}

fn pictures(made: &Comparison) -> Result<Value, Fault> {
    let heatmap = made.heatmap();
    let all = [
        ("design", &made.design),
        ("screenshot", &made.app),
        ("differences", &made.heat),
        ("heatmap", &heatmap),
    ];
    all.into_iter()
        .map(|(name, rgba)| {
            let png = made
                .png(rgba)
                .map_err(|error| Fault::new("internal", error))?;
            Ok(json!({ "name": name, "png": STANDARD.encode(png) }))
        })
        .collect::<Result<Vec<_>, Fault>>()
        .map(Value::from)
}
