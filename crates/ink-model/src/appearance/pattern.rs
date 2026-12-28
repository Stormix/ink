//! Paints made of copies of another layer.
//!
//! The copies follow the layer they come from. `Paint::source` shows in their place when that layer
//! is gone, has no size, or would end up inside itself.

use super::{Appearance, Paint, offset};
use crate::{Document, Node, Patch, Point};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::HashSet;

pub const PATTERN_SCALES: std::ops::RangeInclusive<f32> = 0.01..=100.;

/// Repeats a layer over what a paint covers, from the top left corner of the painted layer's box.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Pattern {
    /// The layer to repeat, on any page. One inside an instance goes by its expanded path. It shows
    /// as it is on its page, with its own rotation and opacity, also when it is hidden there.
    pub layer: String,
    pub tiling: Tiling,
    /// Room between copies across and down, in document units. Below zero they overlap.
    pub spacing: Point,
    /// Moves all copies, in document units.
    pub offset: Point,
    /// Size of a copy, where 1 is the size of the layer.
    pub scale: f32,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Tiling {
    /// Straight rows and columns.
    #[default]
    Grid,
    /// Every other row moves by half a step.
    Brick,
    /// Like bricks, with rows close enough for hexagons with a point at the top to interlock and
    /// circles to touch.
    Hexagon,
}

impl Tiling {
    pub const ALL: [Self; 3] = [Self::Grid, Self::Brick, Self::Hexagon];
}

impl Default for Pattern {
    fn default() -> Self {
        Self {
            layer: String::new(),
            tiling: Tiling::Grid,
            spacing: Point::default(),
            offset: Point::default(),
            scale: 1.,
        }
    }
}

impl Pattern {
    pub fn of(layer: impl Into<String>) -> Self {
        Self {
            layer: layer.into(),
            ..Self::default()
        }
    }

    pub(super) fn validate(&self) -> Result<(), String> {
        if self.layer.trim().is_empty() || self.layer.len() > 8192 {
            return Err("a pattern needs the ID of the layer it repeats".into());
        }
        let lengths = [self.spacing, self.offset];
        if !lengths.iter().all(|at| offset(at.x) && offset(at.y)) {
            return Err("the spacing or offset of a pattern is out of range".into());
        }
        if !PATTERN_SCALES.contains(&self.scale) {
            return Err(format!(
                "a pattern's scale is {} to {}",
                PATTERN_SCALES.start(),
                PATTERN_SCALES.end()
            ));
        }
        Ok(())
    }

    fn scale_lengths(&mut self, by: f32) {
        for length in [
            &mut self.spacing.x,
            &mut self.spacing.y,
            &mut self.offset.x,
            &mut self.offset.y,
        ] {
            *length *= by;
        }
    }

    /// How far apart the copies of a layer of this size are across and down, and how far every
    /// other row moves.
    pub fn steps(&self, width: f32, height: f32) -> ([f32; 2], f32) {
        let (width, height) = (width * self.scale, height * self.scale);
        // Copies that overlap more than this would only cost time.
        let step = |size: f32, gap: f32| (size + gap).max(size / 4.).max(1e-3);
        let across = step(width, self.spacing.x);
        match self.tiling {
            Tiling::Grid => ([across, step(height, self.spacing.y)], 0.),
            Tiling::Brick => ([across, step(height, self.spacing.y)], across / 2.),
            Tiling::Hexagon => {
                let row = (width * 3f32.sqrt() / 2.).max(height * 0.75);
                ([across, step(row, self.spacing.y)], across / 2.)
            }
        }
    }
}

impl Paint {
    pub fn with_pattern(mut self, pattern: Pattern) -> Self {
        self.pattern = Some(pattern);
        self
    }
}

impl Appearance {
    pub fn patterns(&self) -> impl Iterator<Item = &Pattern> {
        let paints = self.fills.iter().chain(&self.stroke.paints);
        paints.filter_map(|paint| paint.pattern.as_ref())
    }

    fn patterns_mut(&mut self) -> impl Iterator<Item = &mut Pattern> {
        let paints = self.fills.iter_mut().chain(&mut self.stroke.paints);
        paints.filter_map(|paint| paint.pattern.as_mut())
    }

    pub(super) fn scale_patterns(&mut self, by: f32) {
        self.patterns_mut()
            .for_each(|pattern| pattern.scale_lengths(by));
    }
}

/// The layers that patterns name in a patch, which can be of any age.
fn each_in(value: &mut Value, edit: &mut impl FnMut(&mut String)) {
    match value {
        Value::Object(fields) => {
            for (key, value) in fields {
                if key == "pattern"
                    && let Some(Value::String(layer)) = value.get_mut("layer")
                {
                    edit(layer);
                } else {
                    each_in(value, edit);
                }
            }
        }
        Value::Array(entries) => entries.iter_mut().for_each(|entry| each_in(entry, edit)),
        _ => {}
    }
}

fn read_in(value: &Value, found: &mut Vec<String>) {
    match value {
        Value::Object(fields) => {
            for (key, value) in fields {
                match value.get("layer").and_then(Value::as_str) {
                    Some(layer) if key == "pattern" => found.push(layer.to_owned()),
                    _ => read_in(value, found),
                }
            }
        }
        Value::Array(entries) => entries.iter().for_each(|entry| read_in(entry, found)),
        _ => {}
    }
}

fn look(patch: &Patch) -> Option<&Value> {
    patch.get("appearance")
}

impl Node {
    /// Every layer a pattern of this one repeats, including in its overrides, states and content.
    pub fn pattern_layers(&self) -> Vec<String> {
        let own = self.appearance.patterns();
        let mut found: Vec<_> = own.map(|pattern| pattern.layer.clone()).collect();
        for value in self.overrides.values().filter_map(look) {
            read_in(value, &mut found);
        }
        for value in self.design.prototype.values() {
            read_in(value, &mut found);
        }
        for content in self.design.replacements.values() {
            for node in content.nodes.values() {
                found.extend(node.pattern_layers());
            }
        }
        found
    }

    /// Points patterns at other layers. `find` returns the new one, or nothing to leave it.
    pub(crate) fn retarget_patterns(&mut self, find: &impl Fn(&str) -> Option<String>) {
        let mut edit = |layer: &mut String| {
            if let Some(new) = find(layer) {
                *layer = new;
            }
        };
        for pattern in self.appearance.patterns_mut() {
            edit(&mut pattern.layer);
        }
        let looks = self.overrides.values_mut();
        for value in looks.filter_map(|patch| patch.get_mut("appearance")) {
            each_in(value, &mut edit);
        }
        for value in self.design.prototype.values_mut() {
            each_in(value, &mut edit);
        }
        for content in self.design.replacements.values_mut() {
            for node in content.nodes.values_mut() {
                node.retarget_patterns(find);
            }
        }
    }
}

/// The stored layer at the end of an expanded path.
fn stored(path: &str) -> &str {
    path.rsplit('/').next().unwrap_or(path)
}

impl Document {
    /// Whether a pattern on `layer` that repeats `source` would have to draw itself. Both can be
    /// expanded paths. Hidden layers count, so showing one never breaks a pattern.
    pub fn pattern_loops(&self, layer: &str, source: &str) -> bool {
        let layer = stored(layer);
        let mut seen = HashSet::new();
        let mut left = vec![stored(source).to_owned()];
        while let Some(id) = left.pop() {
            if id == layer {
                return true;
            }
            let Some(node) = self.nodes.get(&id) else {
                continue;
            };
            if !seen.insert(id) {
                continue;
            }
            left.extend(node.children.iter().cloned());
            left.extend(node.master.clone());
            let patterns = node.pattern_layers().into_iter();
            left.extend(patterns.map(|path| stored(&path).to_owned()));
            for content in node.design.replacements.values() {
                for (id, inner) in &content.nodes {
                    if id == layer {
                        return true;
                    }
                    left.extend(inner.master.clone());
                }
            }
        }
        false
    }
}
