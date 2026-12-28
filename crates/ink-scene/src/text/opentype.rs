//! What the font behind a style offers.

use super::{Fonts, styled::face};
use ink_model::SpanStyle;
use skrifa::{FontRef, MetadataProvider, raw::TableProvider};
use std::collections::BTreeSet;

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
