use crate::{Item, Scene, geometry, geometry::Radii, masks, style, style::Shape};
use ink_model::{Kind, Point, Rect};
use std::collections::HashMap;
use tiny_skia::{FillRule, Path, PathSegment};

impl Scene {
    /// The topmost layer at a world point. Hidden and locked layers are skipped, as are parts
    /// cut off by a clipping ancestor or a mask, or missing from the outline of a boolean group.
    /// Masks are skipped too. Other groups are only reached through their children.
    pub fn hit(&self, point: Point) -> Option<&Item> {
        self.hit_within(point, 0.)
    }

    /// Like `hit`, but forgives a miss of up to `slop` world units around outlines.
    pub fn hit_within(&self, point: Point, slop: f32) -> Option<&Item> {
        self.hit_open(point, slop, &[])
    }

    /// Like `hit_within`, but also finds what the boolean groups in `open` leave out of their
    /// outline, and the masks in the layers in `open` with everything they hide.
    pub fn hit_open(&self, point: Point, slop: f32, open: &[&str]) -> Option<&Item> {
        self.hits_open(point, slop, open).next()
    }

    /// Every eligible canvas hit, starting with the one that a click would select.
    pub fn hit_stack(&self, point: Point) -> impl Iterator<Item = &Item> {
        self.hits_open(point, 0., &[])
    }

    fn hits_open<'a>(
        &'a self,
        point: Point,
        slop: f32,
        open: &[&str],
    ) -> impl Iterator<Item = &'a Item> {
        self.items.iter().rev().filter(move |item| {
            item.visible
                && !item.locked
                && contains(item, point, slop)
                && self.reaches_open(item, point, open)
        })
    }

    /// Bounds allowed by sibling masks, inherited by their descendants. A mask itself
    /// paints nothing. Unlisted layers have no masking ancestor.
    pub fn mask_windows(&self) -> HashMap<&str, Option<Rect>> {
        let mut windows: HashMap<&str, Option<Rect>> = HashMap::new();
        for parent in &self.items {
            let outer = windows.get(parent.node.id.as_str()).copied();
            for run in masks::runs(&self.items, &parent.children) {
                let window = match run.mask {
                    Some(mask) => {
                        windows.insert(self.items[mask.0].node.id.as_str(), None);
                        let area = masks::extent(&self.items, mask);
                        match outer {
                            None => area,
                            Some(limit) => limit.and_then(|rect| geometry::intersect(rect, area?)),
                        }
                    }
                    None => match outer {
                        Some(limit) => limit,
                        None => continue,
                    },
                };
                for &index in run.layers {
                    windows.insert(self.items[index].node.id.as_str(), window);
                }
            }
        }
        windows
    }

    /// Unlocked, visible layers whose box touches a world rectangle, in paint order.
    pub fn touching(&self, area: Rect) -> impl Iterator<Item = &Item> {
        self.items.iter().filter(move |item| {
            item.visible && !item.locked && geometry::intersect(item.bounds, area).is_some()
        })
    }

    pub(crate) fn reaches(&self, item: &Item, point: Point) -> bool {
        self.reaches_open(item, point, &[])
    }

    fn reaches_open(&self, item: &Item, point: Point, open: &[&str]) -> bool {
        let mut next = item.parent_index;
        let mut child = self.index.get(&item.node.id).copied();
        while let Some(index) = next {
            let parent = &self.items[index];
            let within = child.replace(index);
            if parent.node.is_boolean()
                && !open.contains(&parent.node.id.as_str())
                && !encloses(parent, point)
            {
                return false;
            }
            if parent.node.clip && !inside(Shape::frame(parent), parent.to_local(point)) {
                return false;
            }
            if !open.contains(&parent.node.id.as_str())
                && within.is_some_and(|child| !masks::lets_through(self, parent, child, point))
            {
                return false;
            }
            next = parent.parent_index;
        }
        true
    }
}

pub(crate) fn contains(item: &Item, world: Point, slop: f32) -> bool {
    hits(item, world, slop, true)
}

/// Whether what the layer itself paints is over a point. The open middle of a frame is not.
pub(crate) fn covers(item: &Item, world: Point) -> bool {
    !item.absorbed && hits(item, world, 0., false)
}

/// Whether a point is inside a layer's outline, whatever the layer paints.
pub(crate) fn fills(item: &Item, world: Point) -> bool {
    let outline = Shape::of(item).and_then(|shape| style::outline(item, shape));
    outline.is_some_and(|(path, rule)| {
        let (winding, _) = trace(&path, item.to_local(world));
        match rule {
            FillRule::Winding => winding != 0,
            FillRule::EvenOdd => winding % 2 != 0,
        }
    })
}

fn encloses(item: &Item, world: Point) -> bool {
    let outline = item.outline.as_deref();
    outline.is_some_and(|path| trace(path, item.to_local(world)).0 != 0)
}

/// `grab` lets a frame be picked up by its open middle.
fn hits(item: &Item, world: Point, slop: f32, grab: bool) -> bool {
    if geometry::intersect(
        // A tilted layer is picked up where it lies flat, like its outline and handles.
        geometry::grow(item.flat_reach(), slop),
        Rect {
            x: world.x,
            y: world.y,
            width: 0.,
            height: 0.,
        },
    )
    .is_none()
    {
        return false;
    }
    let point = item.to_local(world);
    let node = &item.node;
    let [within, beyond] = node.stroke_extents();
    let widest = |sides: [f32; 4]| sides.into_iter().fold(0., f32::max);
    let filled = node.has_fill();
    // An unfilled outline lets clicks through its middle, unless there is nothing else to grab.
    let hollow = !filled && widest(within) + widest(beyond) > 0.;
    let Some(shape) = Shape::of(item) else {
        return false;
    };
    match shape {
        // The box of text on a path only covers its curve.
        Shape::Glyphs if node.text_path().is_some() => {
            let outline = item.text.as_ref().and_then(|text| text.outline.as_ref());
            outline.is_some_and(|path| {
                let (winding, distance) = trace(path, point);
                winding != 0 || distance <= node.font_size / 3. + slop
            })
        }
        Shape::Glyphs => inside(Shape::frame(item).grow(slop), point),
        Shape::Curves => item.outline.as_deref().is_some_and(|path| {
            let (winding, distance) = trace(path, point);
            let inside = match style::rule(item) {
                FillRule::Winding => winding != 0,
                FillRule::EvenOdd => winding % 2 != 0,
            };
            // A bare polygon can still be picked up by its middle. A bare path cannot.
            let solid = filled || (node.kind != Kind::Path && !hollow);
            let reach = widest(if inside { within } else { beyond });
            distance <= reach + slop || (solid && inside)
        }),
        // A mitred stroke reaches further out at square corners, which the boxes below cover.
        Shape::Box(_, radii)
            if radii.is_smooth()
                && radii.0.iter().all(|radius| *radius > 0.)
                && [within, beyond]
                    .iter()
                    .all(|sides| sides.iter().all(|side| *side == sides[0])) =>
        {
            let outline = style::outline(item, shape);
            outline.is_some_and(|(path, _)| {
                let (winding, distance) = trace(&path, point);
                let inside = winding != 0;
                let solid = !hollow || (grab && node.kind == Kind::Frame);
                let reach = if inside { within[0] } else { beyond[0] };
                distance <= reach + slop || (solid && inside)
            })
        }
        Shape::Box(..) | Shape::Ellipse(_) => {
            let hole = hollow && !(grab && node.kind == Kind::Frame);
            inside(outset(shape, beyond, slop), point)
                && !(hole && inside(outset(shape, within.map(|side| -side), -slop), point))
        }
    }
}

/// Moves each side of a box or ellipse outwards by its own amount and `slop`.
fn outset(shape: Shape, sides: [f32; 4], slop: f32) -> Shape {
    let [top, right, bottom, left] = sides.map(|side| side + slop);
    let stretch = |rect: Rect| Rect {
        x: rect.x - left,
        y: rect.y - top,
        width: (rect.width + left + right).max(0.),
        height: (rect.height + top + bottom).max(0.),
    };
    match shape {
        Shape::Box(rect, radii) => {
            let least = [top, right, bottom, left]
                .into_iter()
                .fold(f32::MAX, f32::min);
            Shape::Box(stretch(rect), geometry::corner(rect, radii).grow(least))
        }
        Shape::Ellipse(rect) => Shape::Ellipse(stretch(rect)),
        other => other,
    }
}

fn inside(shape: Shape, point: Point) -> bool {
    match shape {
        Shape::Box(rect, radii) => in_box(point, rect, radii),
        Shape::Ellipse(rect) => in_ellipse(point, rect),
        Shape::Curves | Shape::Glyphs => false,
    }
}

fn in_box(point: Point, rect: Rect, radii: Radii) -> bool {
    let (x, y) = (point.x - rect.x, point.y - rect.y);
    if x < 0. || y < 0. || x > rect.width || y > rect.height {
        return false;
    }
    if radii.is_smooth() {
        let outline = geometry::rounded(rect, radii);
        return outline.is_some_and(|path| trace(&path, point).0 != 0);
    }
    let [a, b, c, d] = geometry::corner(rect, radii).0;
    let (right, bottom) = (rect.width - x, rect.height - y);
    // Distance from each side that meets at a corner. Only one corner can be close enough.
    [(a, x, y), (b, right, y), (c, right, bottom), (d, x, bottom)]
        .into_iter()
        .all(|(r, x, y)| x >= r || y >= r || (r - x).powi(2) + (r - y).powi(2) <= r * r + 1e-3)
}

fn in_ellipse(point: Point, rect: Rect) -> bool {
    let (rx, ry) = (rect.width / 2., rect.height / 2.);
    if rx <= 0. || ry <= 0. {
        return false;
    }
    let x = (point.x - rect.x - rx) / rx;
    let y = (point.y - rect.y - ry) / ry;
    x * x + y * y <= 1.
}

/// Winding number of a point and its distance to the drawn curve.
fn trace(path: &Path, point: Point) -> (i32, f32) {
    const STEPS: u8 = 24;
    let mut winding = 0;
    let mut nearest = f32::INFINITY;
    let mut edge = |a: (f32, f32), b: (f32, f32), drawn: bool| {
        let side = (b.0 - a.0) * (point.y - a.1) - (point.x - a.0) * (b.1 - a.1);
        if a.1 <= point.y && b.1 > point.y && side > 0. {
            winding += 1;
        } else if a.1 > point.y && b.1 <= point.y && side < 0. {
            winding -= 1;
        }
        if drawn {
            let (dx, dy) = (b.0 - a.0, b.1 - a.1);
            let length = dx * dx + dy * dy;
            let along = (point.x - a.0) * dx + (point.y - a.1) * dy;
            let t = if length > 0. {
                (along / length).clamp(0., 1.)
            } else {
                0.
            };
            nearest = nearest.min((a.0 + dx * t - point.x).hypot(a.1 + dy * t - point.y));
        }
    };
    let (mut start, mut last) = ((0., 0.), (0., 0.));
    for segment in path.segments() {
        match segment {
            PathSegment::MoveTo(p) => {
                // Filling closes an open contour without drawing the closing edge.
                edge(last, start, false);
                start = (p.x, p.y);
                last = start;
            }
            PathSegment::LineTo(p) => {
                edge(last, (p.x, p.y), true);
                last = (p.x, p.y);
            }
            PathSegment::QuadTo(..) | PathSegment::CubicTo(..) => {
                let from = last;
                let (a, b, end) = match segment {
                    PathSegment::CubicTo(a, b, end) => (a, b, end),
                    PathSegment::QuadTo(control, end) => {
                        // The cubic that draws the same curve.
                        let near = |x: f32, y: f32| {
                            let mix = |to: f32, by: f32| to + (by - to) * 2. / 3.;
                            tiny_skia::Point::from_xy(mix(x, control.x), mix(y, control.y))
                        };
                        (near(from.0, from.1), near(end.x, end.y), end)
                    }
                    _ => unreachable!("only curves get here"),
                };
                for step in 1..=STEPS {
                    let t = f32::from(step) / f32::from(STEPS);
                    let u = 1. - t;
                    let weights = [u * u * u, 3. * u * u * t, 3. * u * t * t, t * t * t];
                    let mix = |p: [f32; 4]| p.iter().zip(weights).map(|(p, w)| p * w).sum::<f32>();
                    let next = (
                        mix([from.0, a.x, b.x, end.x]),
                        mix([from.1, a.y, b.y, end.y]),
                    );
                    edge(last, next, true);
                    last = next;
                }
            }
            PathSegment::Close => {
                edge(last, start, true);
                last = start;
            }
        }
    }
    edge(last, start, false);
    (winding, nearest)
}
