//! A handoff describes one frame at one revision. Its PNG stays separate from the manifest.

mod content;
pub mod report;

pub use content::Content;
use ink_model::{Document, Kind, Theme};
use ink_scene::{
    Scene,
    screenshot::{self, Reference, Settings},
};
use serde::{Deserialize, Serialize};

use crate::lint;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Target {
    pub version: u32,
    pub handoff_id: String,
    pub document: String,
    pub page: String,
    pub frame: String,
    pub revision: u64,
    pub theme: Theme,
    pub viewport: [f32; 2],
    pub settings: Settings,
    pub reference: Reference,
    pub content: Content,
    pub lint: lint::Summary,
}

impl Target {
    pub fn freeze(
        doc: &Document,
        scene: &Scene,
        page: &str,
        frame: &str,
        handoff_id: String,
        mut settings: Settings,
    ) -> Result<(Self, Vec<u8>), String> {
        let item = scene
            .get(frame)
            .filter(|item| {
                item.visible
                    && item.node.kind == Kind::Frame
                    && doc.nodes.contains_key(frame)
                    && doc.page_of(frame) == Some(page)
            })
            .ok_or("Select a visible frame on this page")?;
        settings.scale.get_or_insert(1.);
        let (mut reference, png) =
            screenshot::freeze(scene, frame, &settings).map_err(|error| error.to_string())?;
        let moved = settings.at_ms.map(|ms| scene.at(ms));
        let moment = moved.as_ref().unwrap_or(scene);
        let visible: std::collections::HashSet<_> =
            crate::capture::visible(moment, Some(frame), reference.crop)
                .map(|(item, _, _)| item.node.id.as_str())
                .collect();
        reference
            .layers
            .retain(|layer| visible.contains(layer.node_id.as_str()));
        for layer in &mut reference.layers {
            layer.name = content::public(&layer.name);
            layer.node_id = content::public(&layer.node_id);
        }
        for warning in &mut reference.warnings {
            *warning = content::public(warning);
        }
        let target = Self {
            version: 1,
            handoff_id,
            document: doc.id.clone(),
            page: page.to_owned(),
            frame: frame.to_owned(),
            revision: doc.revision,
            theme: report::resolved_theme(doc, frame),
            viewport: [item.local.width, item.local.height],
            settings,
            reference,
            content: Content::collect(doc, moment, frame)?,
            lint: lint::scene(doc, scene, &[frame.to_owned()]).summary(),
        };
        target.validate()?;
        Ok((target, png))
    }

    pub fn validate(&self) -> Result<(), String> {
        let reference = &self.reference;
        let crop = reference.crop;
        if self.version != 1
            || [&self.document, &self.page, &self.frame, &self.handoff_id]
                .iter()
                .any(|id| id.trim().is_empty() || content::public(id) != id.as_str())
            || self.theme.iter().any(|(axis, value)| {
                axis.trim().is_empty()
                    || value.trim().is_empty()
                    || content::public(axis) != *axis
                    || content::public(value) != *value
            })
            || !self.viewport.into_iter().all(|n| n.is_finite() && n > 0.)
            || !crop.x.is_finite()
            || !crop.y.is_finite()
            || ![crop.width, crop.height]
                .into_iter()
                .all(|n| n.is_finite() && n > 0.)
            || self.settings.scale != Some(reference.scale)
            || !(0.05..=8.).contains(&reference.scale)
            || self
                .settings
                .at_ms
                .is_some_and(|ms| !(0. ..=3_600_000.).contains(&ms))
            || self.settings.ignore.len() > 32
            || reference.width.min(reference.height) == 0
            || reference.width.max(reference.height) > 16_384
            || u64::from(reference.width) * u64::from(reference.height) > report::MAX_PICTURE_PIXELS
            || !reference
                .layers
                .iter()
                .any(|layer| layer.node_id == self.frame)
        {
            return Err("Check the handoff version, frame and comparison settings".into());
        }
        Ok(())
    }

    pub fn current(&self, doc: &Document, scene: &Scene) -> bool {
        if self.document != doc.id
            || doc.page_of(&self.frame) != Some(self.page.as_str())
            || self.theme != report::resolved_theme(doc, &self.frame)
        {
            return false;
        }
        let moved = self.settings.at_ms.map(|ms| scene.at(ms));
        self.content
            .current(doc, moved.as_ref().unwrap_or(scene), &self.frame)
    }

    pub fn summary(&self) -> String {
        use std::fmt::Write;
        let mut summary = self.content.summary();
        let _ = write!(
            summary,
            "\nRevision {} · {} × {} px · {}×",
            self.revision, self.reference.width, self.reference.height, self.reference.scale
        );
        for (axis, value) in &self.theme {
            let _ = write!(summary, "\n{axis} = {value}");
        }
        if let Some(ms) = self.settings.at_ms {
            let _ = write!(summary, "\nTime {ms} ms");
        }
        let _ = write!(summary, "\nLint findings · {}", self.lint.findings);
        for coverage in &self.lint.coverage {
            if let Some(reason) = &coverage.skipped {
                let _ = write!(summary, "\nSkipped {} · {reason}", coverage.check);
            }
        }
        for warning in &self.reference.warnings {
            let _ = write!(summary, "\n{warning}");
        }
        summary
    }
}
