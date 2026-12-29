//! A comparison describes one submitted image. Only a fresh comparison with the owner's
//! reference can verify a handoff.

use super::Target;
use ink_model::{ColorSpace, Document, Rect, Theme};
use ink_scene::screenshot::{self, Comparison, Metrics, Patch, Region, Settings, Shot};
use serde::{Deserialize, Serialize};

const VERSION: u32 = 1;
pub const MAX_SCREENSHOT_BYTES: u64 = 24 << 20;
pub const MAX_PICTURE_PIXELS: u64 = 16_777_216;

pub fn resolved_theme(doc: &Document, frame: &str) -> Theme {
    if !doc.nodes.contains_key(frame)
        && frame.contains('/')
        && let Ok(expanded) = doc.expanded()
    {
        return expanded.theme_at(frame);
    }
    doc.theme_at(frame)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Status {
    Pass,
    Fail,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Difference {
    pub node: Option<String>,
    pub label: String,
    pub detail: String,
}

impl From<&Region> for Difference {
    fn from(region: &Region) -> Self {
        let Patch {
            x,
            y,
            width,
            height,
        } = region.area;
        Self {
            node: Some(region.node_id.clone()),
            label: region.name.clone(),
            detail: format!(
                "{} pixels in {width} × {height} px at {x}, {y}, off by up to {}",
                region.different_pixels, region.largest
            ),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Report {
    pub version: u32,
    #[serde(deserialize_with = "Deserialize::deserialize")]
    pub handoff_id: Option<String>,
    pub document: String,
    pub page: String,
    pub frame: String,
    pub revision: u64,
    pub theme: Theme,
    #[serde(deserialize_with = "Deserialize::deserialize")]
    pub viewport: Option<[f32; 2]>,
    pub crop: Rect,
    #[serde(deserialize_with = "Deserialize::deserialize")]
    pub space: Option<ColorSpace>,
    #[serde(deserialize_with = "Deserialize::deserialize")]
    pub at_ms: Option<f64>,
    pub width: u32,
    pub height: u32,
    pub scale: f32,
    /// An explicit origin of (0, 0) allows a larger screenshot. An absent one requires an exact fit.
    pub partial: bool,
    pub left: u32,
    pub top: u32,
    pub background: [u8; 3],
    pub tolerance: u8,
    pub ignore: Vec<Patch>,
    pub status: Status,
    pub raw: u64,
    pub differences: Vec<Difference>,
    pub metrics: Metrics,
    pub regions: Vec<Region>,
    pub regions_omitted: usize,
    pub warnings: Vec<String>,
}

impl Report {
    pub fn live(
        doc: &Document,
        page: String,
        frame: String,
        settings: &Settings,
        made: &Comparison,
    ) -> Self {
        Self::new(
            &doc.id,
            page,
            doc.revision,
            resolved_theme(doc, &frame),
            frame,
            settings,
            made,
        )
    }

    pub fn frozen(target: &Target, made: &Comparison) -> Self {
        Self {
            handoff_id: Some(target.handoff_id.clone()),
            viewport: Some(target.viewport),
            ..Self::new(
                &target.document,
                target.page.clone(),
                target.revision,
                target.theme.clone(),
                target.frame.clone(),
                &target.settings,
                made,
            )
        }
    }

    fn new(
        document: &str,
        page: String,
        revision: u64,
        theme: Theme,
        frame: String,
        settings: &Settings,
        made: &Comparison,
    ) -> Self {
        Self {
            version: VERSION,
            handoff_id: None,
            document: document.into(),
            page,
            frame,
            revision,
            theme,
            viewport: None,
            crop: made.crop,
            space: made.space,
            at_ms: settings.at_ms,
            width: made.width,
            height: made.height,
            scale: made.scale,
            partial: settings.origin.is_some(),
            left: made.origin[0],
            top: made.origin[1],
            background: settings.background,
            tolerance: settings.tolerance,
            ignore: settings.ignore.clone(),
            status: if made.matches() {
                Status::Pass
            } else {
                Status::Fail
            },
            raw: made.metrics.inexact_pixels,
            differences: made.regions.iter().map(Difference::from).collect(),
            metrics: made.metrics,
            regions: made.regions.clone(),
            regions_omitted: made.region_count - made.regions.len(),
            warnings: made.warnings.clone(),
        }
    }

    pub fn validate(&self) -> Result<(), String> {
        let pixels = u64::from(self.width) * u64::from(self.height);
        let m = &self.metrics;
        if self.version != VERSION {
            return Err("Choose a version 1 comparison report".into());
        }
        if self.document.is_empty()
            || self.page.is_empty()
            || self.frame.is_empty()
            || self
                .handoff_id
                .as_ref()
                .is_some_and(|id| id.trim().is_empty())
            || self.handoff_id.is_some() != self.viewport.is_some()
            || self.theme.len() > 64
            || self.theme.iter().any(|(axis, value)| {
                [axis, value]
                    .iter()
                    .any(|name| name.trim().is_empty() || name.len() > 256)
            })
            || self
                .viewport
                .is_some_and(|v| v.iter().any(|n| !n.is_finite() || *n <= 0.))
            || self.at_ms.is_some_and(|ms| !ms.is_finite() || ms < 0.)
            || !(0.05..=8.).contains(&self.scale)
            || (!self.partial && (self.left != 0 || self.top != 0))
            || self.ignore.len() > 32
            || pixels == 0
            || pixels > 32_000_000
            || self.width.max(self.height) > 16_384
            || self.crop.width <= 0.
            || self.crop.height <= 0.
        {
            return Err("Check the frame and settings in the comparison report".into());
        }
        if m.compared_pixels.checked_add(m.ignored_pixels) != Some(pixels)
            || m.different_pixels > m.inexact_pixels
            || m.inexact_pixels > m.compared_pixels
            || self.raw != m.inexact_pixels
            || self.regions.len() > 20
            || self.differences.len() != self.regions.len()
            || self
                .differences
                .iter()
                .any(|d| d.label.len() > 512 || d.detail.len() > 4096)
        {
            return Err("Check the pixel counts and layers in the comparison report".into());
        }
        Ok(())
    }

    /// Rebuild the result using only the local handoff and original screenshot. The submitted
    /// status, counts, layer hints and preview images are never evidence of a match.
    pub fn recompute(
        &self,
        target: &Target,
        png: &[u8],
        screenshot: &[u8],
    ) -> Result<Comparison, String> {
        self.validate()?;
        let reference = &target.reference;
        let settings = &target.settings;
        if self.handoff_id.as_deref() != Some(target.handoff_id.as_str())
            || self.document != target.document
            || self.page != target.page
            || self.frame != target.frame
            || self.revision != target.revision
            || self.theme != target.theme
            || self.viewport != Some(target.viewport)
            || self.crop != reference.crop
            || self.space != reference.space
            || self.width != reference.width
            || self.height != reference.height
            || self.scale != reference.scale
            || self.at_ms != settings.at_ms
            || self.partial != settings.origin.is_some()
            || [self.left, self.top] != settings.origin.unwrap_or_default()
            || self.background != settings.background
            || self.tolerance != settings.tolerance
            || self.ignore != settings.ignore
        {
            return Err(
                "Choose the report for this handoff with the same theme and comparison settings"
                    .into(),
            );
        }
        compare(target, png, screenshot)
    }
}

pub fn compare(target: &Target, png: &[u8], screenshot: &[u8]) -> Result<Comparison, String> {
    target.validate()?;
    if screenshot.len() as u64 > MAX_SCREENSHOT_BYTES {
        return Err("Use a screenshot up to 24 MiB".into());
    }
    let shot = Shot::read(screenshot)?;
    let made = screenshot::compare_frozen(&target.reference, png, &shot, &target.settings)
        .map_err(|error| error.to_string())?;
    if made.metrics.compared_pixels == 0 {
        return Err("The ignored areas cover the whole frame. Ask for a handoff with some pixels to compare".into());
    }
    Ok(made)
}
