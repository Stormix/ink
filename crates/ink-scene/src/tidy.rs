//! Spatial order and spacing of loose siblings, measured in their parent's axes.

use crate::{Item, Scene, geometry, masks, polygon};
use ink_model::{Direction, Point, Rect};

#[derive(Debug, PartialEq, Eq)]
pub enum Unavailable {
    Missing,
    Locked,
    Virtual,
    Parents,
    Flow,
    Hidden,
}

#[derive(Debug, PartialEq)]
struct Cell {
    id: String,
    bounds: Rect,
}

#[derive(Debug, PartialEq)]
pub struct Arrangement {
    cells: Vec<Cell>,
    columns: Vec<Rect>,
    rows: Vec<Rect>,
    gaps: [f32; 2],
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Handle {
    pub axis: usize,
    pub divider: usize,
    pub at: Point,
}

impl Scene {
    /// The caller removes descendants of other selected layers before measuring.
    pub fn tidy(&self, ids: &[String]) -> Result<Arrangement, Unavailable> {
        use Unavailable::*;
        if ids.len() < 2 {
            return Err(Missing);
        }
        if ids.iter().any(|id| id.contains('/')) {
            return Err(Virtual);
        }
        let parent = self.get(&ids[0]).ok_or(Missing)?.parent.as_deref();
        let container = parent.and_then(|id| self.get(id));
        let flowed = container.is_some_and(|p| p.node.layout.direction != Direction::Free);
        let mut clips = Vec::new();
        let mut masked = false;
        if let Some(container) = container {
            let mut ancestor = Some(container);
            while let Some(item) = ancestor {
                masked |= masks::any(&self.items, &item.children);
                if item.node.clip {
                    let window = if item.node.id == container.node.id {
                        geometry::corners(Default::default(), item.frame())
                    } else {
                        item.corners().map(|p| container.to_local(p))
                    };
                    clips.push(window);
                }
                ancestor = item.parent.as_deref().and_then(|id| self.get(id));
            }
        }
        let windows = masked.then(|| self.mask_windows());
        let mut cells = Vec::with_capacity(ids.len());
        for id in ids {
            let item = self.get(id).ok_or(Missing)?;
            if item.parent.as_deref() != parent {
                return Err(Parents);
            }
            if item.locked {
                return Err(Locked);
            }
            if flowed && !item.node.flow.absolute {
                return Err(Flow);
            }
            if !item.visible {
                return Err(Hidden);
            }
            let mask = windows
                .as_ref()
                .and_then(|windows| windows.get(id.as_str()));
            if let Some(window) = mask {
                let area = window.ok_or(Hidden)?;
                let parent = container.ok_or(Missing)?;
                clips.push(geometry::corners(Default::default(), area).map(|p| parent.to_local(p)));
            }
            let bounds = visible(item, &clips).ok_or(Hidden)?;
            if mask.is_some() {
                clips.pop();
            }
            cells.push(Cell {
                id: id.clone(),
                bounds,
            });
        }
        Ok(Arrangement::infer(cells))
    }
}

fn visible(item: &Item, clips: &[[Point; 4]]) -> Option<Rect> {
    // Undoing a parent's rotation on a world bounding box would inflate it twice.
    let corners = geometry::corners(item.placement(), item.frame());
    if clips.is_empty() {
        return polygon::cover(&corners);
    }
    let mut outline = corners.to_vec();
    for window in clips {
        outline = polygon::intersect(&outline, window);
    }
    polygon::cover(&outline)
}

impl Arrangement {
    fn infer(mut cells: Vec<Cell>) -> Self {
        cells.sort_by(|a, b| {
            a.bounds
                .y
                .total_cmp(&b.bounds.y)
                .then(a.bounds.x.total_cmp(&b.bounds.x))
                .then(a.id.cmp(&b.id))
        });
        let mut rows = Vec::new();
        let mut first = 0;
        let mut columns: Vec<Rect> = Vec::new();
        while first < cells.len() {
            let top = cells[first].bounds;
            // Compare against a fixed row anchor so staggered cards cannot bridge two rows.
            let count = 1 + cells[first + 1..]
                .iter()
                .take_while(|cell| {
                    let b = cell.bounds;
                    b.y <= top.y + top.height - 0.5 * top.height.min(b.height)
                })
                .count();
            let row = &mut cells[first..first + count];
            row.sort_by(|a, b| {
                a.bounds
                    .x
                    .total_cmp(&b.bounds.x)
                    .then(a.bounds.y.total_cmp(&b.bounds.y))
                    .then(a.id.cmp(&b.id))
            });
            rows.push(
                row.iter()
                    .map(|c| c.bounds)
                    .reduce(geometry::union)
                    .unwrap(),
            );
            for (col, cell) in row.iter().enumerate() {
                if col == columns.len() {
                    columns.push(cell.bounds);
                } else {
                    columns[col] = geometry::union(columns[col], cell.bounds);
                }
            }
            first += count;
        }
        let gaps = [
            median_gap(&columns, |a, b| b.x - a.x - a.width),
            median_gap(&rows, |a, b| b.y - a.y - a.height),
        ];
        Self {
            cells,
            columns,
            rows,
            gaps,
        }
    }

    pub fn columns(&self) -> usize {
        self.columns.len()
    }

    pub fn count(&self) -> usize {
        self.cells.len()
    }

    pub fn first(&self) -> &str {
        &self.cells[0].id
    }

    pub fn gaps(&self) -> [f32; 2] {
        self.gaps
    }

    pub fn handles(&self) -> impl Iterator<Item = Handle> + '_ {
        let across = self.columns.windows(2).enumerate().map(|(i, pair)| Handle {
            axis: 0,
            divider: i + 1,
            at: Point {
                x: (pair[0].x + pair[0].width + pair[1].x) / 2.,
                y: self.rows[0].y + self.rows[0].height / 2.,
            },
        });
        let down = self.rows.windows(2).enumerate().map(|(i, pair)| Handle {
            axis: 1,
            divider: i + 1,
            at: Point {
                x: self.columns[0].x + self.columns[0].width / 2.,
                y: (pair[0].y + pair[0].height + pair[1].y) / 2.,
            },
        });
        across.chain(down)
    }

    /// Translate in reading order. A short last row shares the tracks of the complete rows.
    pub fn offsets(&self, columns: usize, gaps: [f32; 2]) -> Vec<(&str, Point)> {
        let columns = columns.clamp(1, self.count());
        let mut widths = vec![0_f32; columns];
        let mut heights = vec![0_f32; self.count().div_ceil(columns)];
        let mut origin = self.cells[0].bounds;
        for (i, cell) in self.cells.iter().enumerate() {
            origin = geometry::union(origin, cell.bounds);
            widths[i % columns] = widths[i % columns].max(cell.bounds.width);
            heights[i / columns] = heights[i / columns].max(cell.bounds.height);
        }
        let positions = |sizes: &mut [f32], mut start: f32, gap: f32| {
            for size in sizes {
                start += std::mem::replace(size, start) + gap;
            }
        };
        positions(&mut widths, origin.x, gaps[0]);
        positions(&mut heights, origin.y, gaps[1]);
        self.cells
            .iter()
            .enumerate()
            .map(|(i, cell)| {
                (
                    cell.id.as_str(),
                    Point {
                        x: widths[i % columns] - cell.bounds.x,
                        y: heights[i / columns] - cell.bounds.y,
                    },
                )
            })
            .collect()
    }
}

fn median_gap(tracks: &[Rect], gap: fn(Rect, Rect) -> f32) -> f32 {
    let mut values: Vec<_> = tracks
        .windows(2)
        .map(|pair| gap(pair[0], pair[1]).max(0.))
        .collect();
    if values.is_empty() {
        return 0.;
    }
    values.sort_by(f32::total_cmp);
    let n = values.len();
    (values[(n - 1) / 2] + values[n / 2]) * 0.5
}
