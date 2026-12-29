use ink_model::{Point, Rect};

#[derive(Clone, Copy)]
pub enum Axis {
    Horizontal,
    Vertical,
}

struct Span<'a> {
    id: &'a str,
    start: f64,
    size: f64,
    cross: f32,
}

pub struct Run<'a> {
    axis: Axis,
    spans: Vec<Span<'a>>,
}

impl<'a> Run<'a> {
    pub fn new(axis: Axis, layers: impl Iterator<Item = (&'a str, Rect)>) -> Self {
        let mut spans: Vec<_> = layers
            .map(|(id, rect)| {
                let (start, size, cross) = match axis {
                    Axis::Horizontal => (rect.x, rect.width, rect.y),
                    Axis::Vertical => (rect.y, rect.height, rect.x),
                };
                Span {
                    id,
                    start: start.into(),
                    size: size.into(),
                    cross,
                }
            })
            .collect();
        spans.sort_by(|a, b| {
            a.start
                .total_cmp(&b.start)
                .then(a.cross.total_cmp(&b.cross))
                .then(a.id.cmp(b.id))
        });
        Self { axis, spans }
    }

    fn gaps(&self) -> impl Iterator<Item = f64> + '_ {
        self.spans
            .windows(2)
            .map(|p| p[1].start - p[0].start - p[0].size)
    }

    pub fn common_gap(&self) -> Option<f32> {
        let mut gaps = self.gaps();
        let first = gaps.next()?;
        gaps.all(|g| (g - first).abs() < 0.0001)
            .then_some(first as f32)
    }

    pub fn average_gap(&self) -> f64 {
        self.gaps().sum::<f64>() / (self.spans.len() - 1) as f64
    }

    pub fn offsets(&self, key: Option<&str>, exact: Option<f32>) -> Vec<(&'a str, Point)> {
        let gap = exact.map_or_else(|| self.average_gap(), f64::from);
        let anchor = key.unwrap_or(self.spans[0].id);
        // Accumulate the gap errors, then subtract the key's error to keep it stationary.
        let mut shifts = vec![0.];
        for actual in self.gaps() {
            shifts.push(shifts.last().unwrap() + gap - actual);
        }
        let fixed = self.spans.iter().position(|s| s.id == anchor).unwrap();
        let origin = shifts[fixed];
        self.spans
            .iter()
            .zip(shifts)
            .filter_map(|(span, shift)| {
                let delta = (shift - origin) as f32;
                if delta.abs() < 0.0001 {
                    return None;
                }
                let point = match self.axis {
                    Axis::Horizontal => Point { x: delta, y: 0. },
                    Axis::Vertical => Point { x: 0., y: delta },
                };
                Some((span.id, point))
            })
            .collect()
    }
}
