//! Layout bands in the frame's own axes, independent of canvas zoom and the inspector.

use ink_model::{Align, Direction, Layout, Point, Rect};
use ink_scene::{Item, Scene};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Target {
    Gap,
    Lines,
    Padding(usize),
}

impl Target {
    pub fn value(self, layout: &Layout) -> f32 {
        match self {
            Self::Gap => layout.gap,
            Self::Lines => layout.line_gap(),
            Self::Padding(side) => layout.padding[side],
        }
    }

    pub fn offset(self, layout: &Layout, delta: f32) -> Option<Layout> {
        self.set(layout, (self.value(layout) + delta).max(0.))
    }

    pub fn set(self, layout: &Layout, value: f32) -> Option<Layout> {
        if value == self.value(layout) || !value.is_finite() {
            return None;
        }
        let mut next = layout.clone();
        match self {
            Self::Gap => next.gap = value,
            Self::Lines => next.line_gap = Some(value),
            Self::Padding(side) => next.padding[side] = value,
        }
        Some(next)
    }

    pub fn delta(self, axis: usize, by: Point) -> f32 {
        let d = [by.x, by.y][axis];
        if matches!(self, Self::Padding(1 | 2)) {
            -d
        } else {
            d
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Band {
    pub target: Target,
    pub axis: usize,
    pub area: Rect,
    pub distributed: bool,
}

impl Band {
    pub fn hit(&self, at: Point) -> bool {
        !self.distributed
            && at.x >= self.area.x
            && at.x < self.area.x + self.area.width
            && at.y >= self.area.y
            && at.y < self.area.y + self.area.height
    }
}

fn rect(x: f32, y: f32, width: f32, height: f32) -> Rect {
    Rect {
        x,
        y,
        width: width.max(0.),
        height: height.max(0.),
    }
}

fn spread(align: Align) -> bool {
    matches!(align, Align::SpaceAround | Align::SpaceBetween)
}

fn margin(parent: &Item, child: &Item) -> Rect {
    let area = child.local;
    if !parent.node.flow.include_stroke {
        return area;
    }
    let [t, r, b, l] = child.node.stroke_extents()[1];
    rect(
        area.x - l,
        area.y - t,
        area.width + l + r,
        area.height + t + b,
    )
}

fn orient(area: Rect, axis: usize) -> Rect {
    if axis == 0 {
        area
    } else {
        rect(area.y, area.x, area.height, area.width)
    }
}

pub fn measure(scene: &Scene, frame: &Item) -> Vec<Band> {
    let layout = &frame.node.layout;
    if layout.direction == Direction::Free {
        return Vec::new();
    }
    let [top, right, bottom, left] = frame.layout_padding();
    let (w, h) = (frame.local.width, frame.local.height);
    let inner = rect(left, top, w - left - right, h - top - bottom);
    let mut bands = vec![];
    for (side, area) in [
        rect(0., 0., w, top),
        rect(w - right, top, right, inner.height),
        rect(0., h - bottom, w, bottom),
        rect(0., top, left, inner.height),
    ]
    .into_iter()
    .enumerate()
    {
        bands.push(Band {
            target: Target::Padding(side),
            axis: 1 - side % 2,
            area,
            distributed: false,
        });
    }
    let children = frame
        .node
        .children
        .iter()
        .filter_map(|id| scene.get(id))
        .filter(|child| child.visible && !child.node.flow.absolute);
    if layout.direction == Direction::Grid {
        for cell in children.filter_map(Item::grid_cell) {
            if cell.x > left {
                bands.push(Band {
                    target: Target::Gap,
                    axis: 0,
                    area: rect(cell.x - layout.gap, cell.y, layout.gap, cell.height),
                    distributed: false,
                });
            }
            if cell.y > top {
                let gap = layout.line_gap();
                bands.push(Band {
                    target: Target::Lines,
                    axis: 1,
                    area: rect(cell.x, cell.y - gap, cell.width, gap),
                    distributed: false,
                });
            }
        }
        return bands;
    }
    let main = usize::from(layout.direction == Direction::Column);
    let inner = orient(inner, main);
    let boxes: Vec<_> = children
        .map(|child| orient(margin(frame, child), main))
        .collect();
    let mut rest = &boxes[..];
    let mut previous_end = None;
    while let Some(first) = rest.first() {
        // Flex lines keep document order. A new line restarts the main coordinate.
        let count = rest
            .windows(2)
            .position(|pair| {
                layout.wrap && pair[1].x < pair[0].x + pair[0].width + layout.gap - 0.001
            })
            .map_or(rest.len(), |i| i + 1);
        let line = &rest[..count];
        rest = &rest[count..];
        let (start, end) = line
            .iter()
            .fold((first.y, first.y + first.height), |(lo, hi), area| {
                (lo.min(area.y), hi.max(area.y + area.height))
            });
        if let Some(y) = previous_end {
            bands.push(Band {
                target: Target::Lines,
                axis: 1 - main,
                area: orient(rect(inner.x, y, inner.width, start - y), main),
                distributed: spread(layout.align),
            });
        }
        previous_end = Some(end);
        for pair in line.windows(2) {
            let x = pair[0].x + pair[0].width;
            bands.push(Band {
                target: Target::Gap,
                axis: main,
                area: orient(rect(x, start, pair[1].x - x, end - start), main),
                distributed: spread(layout.justify),
            });
        }
    }
    bands
}
