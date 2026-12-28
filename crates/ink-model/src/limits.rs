//! Size limits, wrapping lines and grid columns.

use super::*;

/// The most columns a grid can have, and the most columns or rows a layer can span.
pub const MAX_TRACKS: u16 = 100;

fn length(value: &f32) -> bool {
    (0.0..=10_000_000.0).contains(value)
}

impl Layout {
    /// Space between wrapped lines or grid rows.
    pub fn line_gap(&self) -> f32 {
        self.line_gap.unwrap_or(self.gap)
    }

    pub fn validate(&self) -> Result<(), String> {
        if self
            .line_gap
            .is_some_and(|gap| gap.abs() > 10_000_000. || gap.is_nan())
        {
            return Err("the space between lines is out of range".into());
        }
        if !self.min_column.iter().all(length) {
            return Err("the smallest column width must be zero or more".into());
        }
        if self
            .columns
            .is_some_and(|count| !(1..=MAX_TRACKS).contains(&count))
        {
            return Err(format!("a grid needs 1 to {MAX_TRACKS} columns"));
        }
        Ok(())
    }
}

impl Flow {
    /// The smallest and largest size along an axis, 0 for width and 1 for height.
    pub fn limits(&self, axis: usize) -> [Option<f32>; 2] {
        [
            [self.min_width, self.max_width],
            [self.min_height, self.max_height],
        ][axis]
    }

    /// A size within the limits. The smallest size wins when the two contradict each other.
    pub fn limit(&self, axis: usize, size: f32) -> f32 {
        let [min, max] = self.limits(axis);
        let size = max.map_or(size, |max| size.min(max));
        min.map_or(size, |min| size.max(min))
    }

    pub fn is_limited(&self, axis: usize) -> bool {
        self.limits(axis).iter().any(Option::is_some)
    }

    pub(crate) fn validate_limits(&self) -> Result<(), String> {
        if ![0, 1]
            .into_iter()
            .flat_map(|axis| self.limits(axis))
            .flatten()
            .all(|limit| length(&limit))
        {
            return Err("a smallest or largest size must be zero or more".into());
        }
        if ![self.column_span, self.row_span]
            .iter()
            .all(|span| (1..=MAX_TRACKS).contains(span))
        {
            return Err(format!("a layer spans 1 to {MAX_TRACKS} columns or rows"));
        }
        Ok(())
    }
}

impl Node {
    /// Whether the width of a text layer always follows its longest line. Limits can wrap it, or
    /// leave it room to align in.
    pub fn hugs_text(&self) -> bool {
        self.width_mode == Sizing::Fit && !self.flow.is_limited(0)
    }
}
