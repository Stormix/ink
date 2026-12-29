//! Geometry for one rendered view, at one moment.
use std::collections::{HashMap, HashSet};

use ink_model::{Kind, Point, Rect};
use ink_scene::{Item, Scene};
use serde::Serialize;

use crate::clip::Clips;

pub const MAX_CAPTURES: usize = 16;
pub const MAX_PIXELS: u64 = 32_000_000;
pub const MAX_SIDE: u32 = 8192;

const MAX_DEPTH: usize = 12;
const MAX_LABELS: usize = 99;
const MIN_SIDE: f32 = 4.;
pub const BADGE_WIDTH: u32 = 20;
pub const BADGE_HEIGHT: u32 = 14;

#[derive(Debug, Serialize)]
pub struct Mark {
    pub number: usize,
    pub id: String,
    pub kind: Kind,
    pub name: String,
    pub locked: bool,
    /// Image pixels relative to the common crop.
    pub bounds: Rect,
    pub label: Point,
}

#[derive(Default, Debug, Serialize)]
pub struct Legend {
    pub marks: Vec<Mark>,
    pub omitted: Omitted,
}

#[derive(Default, Debug, Serialize)]
pub struct Omitted {
    pub too_deep: usize,
    pub too_small: usize,
    pub no_room: usize,
    pub limit: usize,
}

/// Visible items in paint order. The root of a subtree is rendered in isolation.
pub(crate) fn visible<'a>(
    scene: &'a Scene,
    id: Option<&str>,
    crop: Rect,
) -> impl Iterator<Item = (&'a Item, usize, Rect)> {
    let mut depth: HashMap<&str, usize> = HashMap::new();
    let mut items = Vec::new();
    for item in &scene.items {
        let key = item.node.id.as_str();
        let level = if id.map_or_else(|| item.parent.is_none(), |root| key == root) {
            0
        } else if let Some(parent) = item.parent.as_deref().and_then(|p| depth.get(p)) {
            parent + 1
        } else {
            continue;
        };
        if item.visible && item.node.opacity > 0. {
            depth.insert(key, level);
            items.push(item);
        }
    }
    let clips = Clips::in_crop(scene, &items, crop);
    items.into_iter().filter_map(move |item| {
        let id = item.node.id.as_str();
        let rect = clips.visible_box(id)?;
        Some((item, depth[id], rect))
    })
}

pub fn marks(scene: &Scene, id: Option<&str>, crop: Rect, scale: f32) -> Legend {
    let mut legend = Legend::default();
    let Ok((width, height)) = ink_scene::png_size(crop, scale) else {
        return legend;
    };
    let mut labels = Labels::new(width, height);
    // Reserve room for sibling controls before one detailed illustration uses every label.
    let mut candidates: Vec<_> = visible(scene, id, crop).collect();
    candidates.sort_by_key(|(_, depth, _)| *depth);
    for (item, depth, rect) in candidates {
        let bounds = Rect {
            x: (rect.x - crop.x) * scale,
            y: (rect.y - crop.y) * scale,
            width: rect.width * scale,
            height: rect.height * scale,
        };
        if depth > MAX_DEPTH {
            legend.omitted.too_deep += 1;
        } else if bounds.width.min(bounds.height) < MIN_SIDE {
            legend.omitted.too_small += 1;
        } else if legend.marks.len() >= MAX_LABELS {
            legend.omitted.limit += 1;
        } else if let Some(label) = labels.reserve(bounds) {
            legend.marks.push(Mark {
                number: legend.marks.len() + 1,
                id: item.node.id.clone(),
                kind: item.node.kind,
                name: item.node.name.clone(),
                locked: item.locked,
                bounds,
                label,
            });
        } else {
            legend.omitted.no_room += 1;
        }
    }
    legend
}

struct Labels {
    columns: i32,
    rows: i32,
    taken: HashSet<(i32, i32)>,
}

impl Labels {
    fn new(width: u32, height: u32) -> Self {
        Self {
            columns: (width / BADGE_WIDTH) as i32,
            rows: (height / BADGE_HEIGHT) as i32,
            taken: HashSet::new(),
        }
    }

    fn reserve(&mut self, bounds: Rect) -> Option<Point> {
        if self.columns == 0 || self.rows == 0 {
            return None;
        }
        let x = (bounds.x as i32 / BADGE_WIDTH as i32).clamp(0, self.columns - 1);
        let y = (bounds.y as i32 / BADGE_HEIGHT as i32).clamp(0, self.rows - 1);
        // Keep leaders local, even on a large page with many stacked layers.
        for radius in 0i32..=6 {
            for dy in -radius..=radius {
                let dx = radius - dy.abs();
                for col in [x - dx, x + dx] {
                    let row = y + dy;
                    if (0..self.columns).contains(&col)
                        && (0..self.rows).contains(&row)
                        && self.taken.insert((col, row))
                    {
                        return Some(Point {
                            x: (col as u32 * BADGE_WIDTH) as f32,
                            y: (row as u32 * BADGE_HEIGHT) as f32,
                        });
                    }
                }
            }
        }
        None
    }
}

pub fn pick<'a>(
    scene: &'a Scene,
    root: Option<&str>,
    crop: Rect,
    scale: f32,
    pixel: Point,
) -> Option<impl Iterator<Item = &'a Item>> {
    let (width, height) = ink_scene::png_size(crop, scale).ok()?;
    if !(0. ..width as f32).contains(&pixel.x) || !(0. ..height as f32).contains(&pixel.y) {
        return None;
    }
    let point = Point {
        x: crop.x + pixel.x / scale,
        y: crop.y + pixel.y / scale,
    };
    if point.x >= crop.x + crop.width || point.y >= crop.y + crop.height {
        return None;
    }
    let eligible: HashSet<_> = visible(scene, root, crop)
        .map(|(item, _, _)| item.node.id.as_str())
        .collect();
    Some(
        scene
            .hit_stack(point)
            .filter(move |item| eligible.contains(item.node.id.as_str())),
    )
}

#[derive(Debug, Serialize)]
pub struct Measurement {
    pub gap_x: f32,
    pub gap_y: f32,
    pub first_contains_second: bool,
    pub second_contains_first: bool,
    pub overlap: Option<Rect>,
}

pub fn measure(
    scene: &Scene,
    root: Option<&str>,
    crop: Rect,
    first: &str,
    second: &str,
) -> Option<Measurement> {
    let (mut a, mut b) = (None, None);
    for (item, _, rect) in visible(scene, root, crop) {
        if item.node.id == first {
            a = Some(rect);
        }
        if item.node.id == second {
            b = Some(rect);
        }
    }
    let (a, b) = (a?, b?);
    let x = a.x.max(b.x);
    let y = a.y.max(b.y);
    let gap_x = x - (a.x + a.width).min(b.x + b.width);
    let gap_y = y - (a.y + a.height).min(b.y + b.height);
    let contains = |a: Rect, b: Rect| {
        a.x <= b.x
            && a.y <= b.y
            && a.x + a.width >= b.x + b.width
            && a.y + a.height >= b.y + b.height
    };
    Some(Measurement {
        gap_x,
        gap_y,
        first_contains_second: contains(a, b),
        second_contains_first: contains(b, a),
        overlap: (gap_x < 0. && gap_y < 0.).then_some(Rect {
            x,
            y,
            width: -gap_x,
            height: -gap_y,
        }),
    })
}
