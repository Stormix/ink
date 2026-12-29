//! What the font behind a style offers.

use super::{Fonts, styled::face};
use ink_model::{Node, SpanStyle};
use skrifa::{FontRef, MetadataProvider, raw::TableProvider};
use std::collections::BTreeSet;

/// OpenType proportions in em units, independent of the preview size.
#[derive(Clone, Copy, Debug, Default)]
pub struct FaceMetrics {
    pub x_height: Option<f32>,
    pub average_width: Option<f32>,
    pub monospace: bool,
    pub serif: Option<bool>,
}

impl Fonts {
    pub fn metrics(&self, family: &str) -> Option<FaceMetrics> {
        if !self.has(family) {
            return None;
        }
        let node = Node {
            font_family: family.into(),
            ..Node::default()
        };
        let (data, index) = face(&mut self.shaper().fonts, &node.text_style())?;
        let font = FontRef::from_index(data.as_ref(), index).ok()?;
        let metrics = font.metrics(
            skrifa::instance::Size::new(1.),
            skrifa::instance::LocationRef::default(),
        );
        let serif = font.os2().ok().and_then(|table| match table.panose_10() {
            [2, 2..=10, ..] => Some(true),
            [2, 11..=15, ..] => Some(false),
            _ => None,
        });
        Some(FaceMetrics {
            x_height: metrics.x_height.filter(|v| *v > 0.),
            average_width: metrics.average_width.filter(|v| *v > 0.),
            monospace: metrics.is_monospace,
            serif,
        })
    }
}

/// A setting of a variable font.
#[derive(Clone, Debug, PartialEq)]
pub struct Axis {
    pub tag: String,
    /// The font's own name for it.
    pub name: String,
    pub least: f32,
    pub most: f32,
    /// Its value when nothing sets it.
    pub usual: f32,
}

impl Fonts {
    /// The axes of the font that a style asks for first, in the font's order.
    pub fn axes(&self, style: &SpanStyle) -> Vec<Axis> {
        let face = face(&mut self.shaper().fonts, style);
        let Some((data, index)) = face else {
            return vec![];
        };
        let Ok(font) = FontRef::from_index(data.as_ref(), index) else {
            return vec![];
        };
        let axes = font.axes();
        axes.iter()
            .filter(|axis| !axis.is_hidden() && axis.min_value() < axis.max_value())
            .map(|axis| {
                let tag = axis.tag().to_string();
                let name = font.localized_strings(axis.name_id()).english_or_first();
                Axis {
                    name: name.map_or_else(|| tag.clone(), |name| name.chars().collect()),
                    tag,
                    least: axis.min_value(),
                    most: axis.max_value(),
                    usual: axis.default_value(),
                }
            })
            .collect()
    }

    /// Tags of the substitutions the font behind a style has, such as `tnum`.
    pub fn features(&self, style: &SpanStyle) -> BTreeSet<String> {
        let face = face(&mut self.shaper().fonts, style);
        let Some((data, index)) = face else {
            return BTreeSet::new();
        };
        let font = FontRef::from_index(data.as_ref(), index);
        let list = font.and_then(|font| font.gsub()?.feature_list());
        list.map_or_else(
            |_| BTreeSet::new(),
            |list| {
                let records = list.feature_records().iter();
                records
                    .map(|record| record.feature_tag().to_string())
                    .collect()
            },
        )
    }
}
