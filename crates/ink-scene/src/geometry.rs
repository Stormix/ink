use ink_model::{Node, Point, Rect};
use tiny_skia::{Path, PathBuilder, Transform};

pub fn union(a: Rect, b: Rect) -> Rect {
    let (x, y) = (a.x.min(b.x), a.y.min(b.y));
    Rect {
        x,
        y,
        width: (a.x + a.width).max(b.x + b.width) - x,
        height: (a.y + a.height).max(b.y + b.height) - y,
    }
}

pub fn intersect(a: Rect, b: Rect) -> Option<Rect> {
    let (x, y) = (a.x.max(b.x), a.y.max(b.y));
    let width = (a.x + a.width).min(b.x + b.width) - x;
    let height = (a.y + a.height).min(b.y + b.height) - y;
    (width >= 0. && height >= 0.).then_some(Rect {
        x,
        y,
        width,
        height,
    })
}

pub fn covers(outer: Rect, inner: Rect) -> bool {
    const SLACK: f32 = 0.01;
    inner.x >= outer.x - SLACK
        && inner.y >= outer.y - SLACK
        && inner.x + inner.width <= outer.x + outer.width + SLACK
        && inner.y + inner.height <= outer.y + outer.height + SLACK
}

/// Grows every side by `amount`, or shrinks it when negative.
pub fn grow(rect: Rect, amount: f32) -> Rect {
    Rect {
        x: rect.x - amount,
        y: rect.y - amount,
        width: (rect.width + amount * 2.).max(0.),
        height: (rect.height + amount * 2.).max(0.),
    }
}

pub fn from_path(path: &Path) -> Rect {
    let b = path.bounds();
    Rect {
        x: b.x(),
        y: b.y(),
        width: b.width(),
        height: b.height(),
    }
}

pub fn map(transform: Transform, point: Point) -> Point {
    let t = transform;
    Point {
        x: t.sx * point.x + t.kx * point.y + t.tx,
        y: t.ky * point.x + t.sy * point.y + t.ty,
    }
}

pub fn corners(transform: Transform, rect: Rect) -> [Point; 4] {
    let (right, bottom) = (rect.x + rect.width, rect.y + rect.height);
    [
        (rect.x, rect.y),
        (right, rect.y),
        (right, bottom),
        (rect.x, bottom),
    ]
    .map(|(x, y)| map(transform, Point { x, y }))
}

/// Smallest upright rectangle around `rect` after `transform`.
pub fn cover(transform: Transform, rect: Rect) -> Rect {
    let points = corners(transform, rect);
    let low = points
        .iter()
        .fold((f32::MAX, f32::MAX), |a, p| (a.0.min(p.x), a.1.min(p.y)));
    let high = points
        .iter()
        .fold((f32::MIN, f32::MIN), |a, p| (a.0.max(p.x), a.1.max(p.y)));
    Rect {
        x: low.0,
        y: low.1,
        width: high.0 - low.0,
        height: high.1 - low.1,
    }
}

/// Whether boxes stay boxes, including when flipped or turned upside down.
pub fn upright(transform: Transform) -> bool {
    transform.kx.abs() < 1e-5 && transform.ky.abs() < 1e-5
}

/// Maps a layer's own space into its parent's. A flip mirrors the box about its centre before the
/// layer turns, so rotation stays clockwise on screen.
pub fn placement(local: Rect, node: &Node) -> Transform {
    let (x, y) = (local.width / 2., local.height / 2.);
    let side = |flipped: bool| if flipped { -1. } else { 1. };
    Transform::from_translate(local.x, local.y)
        .pre_rotate_at(node.rotation, x, y)
        .pre_translate(x, y)
        .pre_scale(side(node.flip_x), side(node.flip_y))
        .pre_translate(-x, -y)
}

pub fn is_mirrored(transform: Transform) -> bool {
    let t = transform;
    t.sx * t.sy - t.kx * t.ky < 0.
}

/// Clockwise degrees of a transform. A mirrored one counts as flipped left to right.
pub fn turn(transform: Transform) -> f32 {
    let t = transform;
    if is_mirrored(t) {
        (-t.kx).atan2(t.sy).to_degrees()
    } else {
        t.ky.atan2(t.sx).to_degrees()
    }
}

/// Radii that fit the box, clockwise from the top left. Those sharing a side shrink together.
pub fn corner(rect: Rect, radii: impl Into<Radii>) -> Radii {
    Radii(ink_paths::fit_radii(radii.into().0, rect.width, rect.height))
}

/// Corner radii, clockwise from the top left.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Radii(pub [f32; 4]);

impl From<f32> for Radii {
    fn from(radius: f32) -> Self {
        Self([radius; 4])
    }
}

impl From<[f32; 4]> for Radii {
    fn from(radii: [f32; 4]) -> Self {
        Self(radii)
    }
}

impl Radii {
    /// The radius when all four corners share it.
    pub fn uniform(self) -> Option<f32> {
        let [first, rest @ ..] = self.0;
        rest.iter()
            .all(|radius| (radius - first).abs() < 1e-4)
            .then_some(first)
    }

    pub fn max(self) -> f32 {
        self.0.into_iter().fold(0., f32::max)
    }

    /// Follows an edge moved outwards by `amount`. Square corners stay square.
    pub fn grow(self, amount: f32) -> Self {
        let grow = |radius: f32| if radius > 0. { (radius + amount).max(0.) } else { 0. };
        Self(self.0.map(grow))
    }
}

pub fn rounded(rect: Rect, radii: impl Into<Radii>) -> Option<Path> {
    // Control distance that makes a cubic follow a quarter circle.
    const ARC: f32 = 0.552_284_8;
    let radii = corner(rect, radii);
    let bounds = tiny_skia::Rect::from_xywh(rect.x, rect.y, rect.width, rect.height)?;
    if radii.max() <= 0. {
        return Some(PathBuilder::from_rect(bounds));
    }
    let (left, top, right, bottom) = (rect.x, rect.y, bounds.right(), bounds.bottom());
    let [a, b, c, d] = radii.0;
    let k = |radius: f32| radius * (1. - ARC);
    let mut path = PathBuilder::new();
    path.move_to(left + a, top);
    path.line_to(right - b, top);
    if b > 0. {
        path.cubic_to(right - k(b), top, right, top + k(b), right, top + b);
    }
    path.line_to(right, bottom - c);
    if c > 0. {
        path.cubic_to(right, bottom - k(c), right - k(c), bottom, right - c, bottom);
    }
    path.line_to(left + d, bottom);
    if d > 0. {
        path.cubic_to(left + k(d), bottom, left, bottom - k(d), left, bottom - d);
    }
    path.line_to(left, top + a);
    if a > 0. {
        path.cubic_to(left, top + k(a), left + k(a), top, left + a, top);
    }
    path.close();
    path.finish()
}

pub fn ellipse(rect: Rect) -> Option<Path> {
    PathBuilder::from_oval(tiny_skia::Rect::from_xywh(
        rect.x,
        rect.y,
        rect.width,
        rect.height,
    )?)
}

/// Curves of a path, polygon or partial ellipse at its laid-out size, in the layer's own space.
pub fn curves(node: &Node, local: Rect) -> Option<Path> {
    let data = ink_paths::curves(node, local.width, local.height)?;
    let mut path = PathBuilder::new();
    for contour in &data.contours {
        let Some(first) = contour.anchors.first() else {
            continue;
        };
        path.move_to(first.position.x, first.position.y);
        let next = contour
            .anchors
            .iter()
            .skip(1)
            .chain(contour.closed.then_some(first));
        for (from, to) in contour.anchors.iter().zip(next) {
            let end = to.position;
            if from.outgoing.is_none() && to.incoming.is_none() {
                path.line_to(end.x, end.y);
            } else {
                let a = from.outgoing.unwrap_or(from.position);
                let b = to.incoming.unwrap_or(end);
                path.cubic_to(a.x, a.y, b.x, b.y, end.x, end.y);
            }
        }
        if contour.closed {
            path.close();
        }
    }
    path.finish()
}
