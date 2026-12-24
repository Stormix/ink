use ink_model::{Anchor, Contour, PathData, Point};
use kurbo::{BezPath, CubicBez, Line, ParamCurve, PathEl, PathSeg};

/// Largest sine of the angle between two handles that still counts as a straight tangent.
const SMOOTH_SINE: f64 = 0.01;

pub(crate) fn k(point: Point) -> kurbo::Point {
    kurbo::Point::new(point.x as f64, point.y as f64)
}

pub(crate) fn p(point: kurbo::Point) -> Point {
    // Adding zero turns -0 into 0, which keeps serialized paths tidy.
    Point {
        x: point.x as f32 + 0.,
        y: point.y as f32 + 0.,
    }
}

pub(crate) fn corner(position: Point) -> Anchor {
    Anchor {
        position,
        incoming: None,
        outgoing: None,
        smooth: false,
    }
}

/// Number of drawn segments, including the closing one.
pub(crate) fn segment_count(contour: &Contour) -> usize {
    match (contour.closed, contour.anchors.len()) {
        (_, 0) => 0,
        (true, 1) => usize::from(is_curve(&contour.anchors[0], &contour.anchors[0])),
        (true, count) => count,
        (false, count) => count - 1,
    }
}

fn is_curve(from: &Anchor, to: &Anchor) -> bool {
    from.outgoing.is_some() || to.incoming.is_some()
}

/// The segment that leaves anchor `index`. The caller keeps `index` below `segment_count`.
pub(crate) fn segment(contour: &Contour, index: usize) -> PathSeg {
    let from = &contour.anchors[index];
    let to = &contour.anchors[(index + 1) % contour.anchors.len()];
    if is_curve(from, to) {
        PathSeg::Cubic(CubicBez::new(
            k(from.position),
            k(from.outgoing.unwrap_or(from.position)),
            k(to.incoming.unwrap_or(to.position)),
            k(to.position),
        ))
    } else {
        PathSeg::Line(Line::new(k(from.position), k(to.position)))
    }
}

pub fn to_bez(path: &PathData) -> BezPath {
    let mut out = BezPath::new();
    for contour in &path.contours {
        let Some(first) = contour.anchors.first() else {
            continue;
        };
        out.move_to(k(first.position));
        let count = segment_count(contour);
        for index in 0..count {
            match segment(contour, index) {
                PathSeg::Cubic(c) => out.curve_to(c.p1, c.p2, c.p3),
                // ClosePath draws a straight closing segment by itself.
                PathSeg::Line(_) if contour.closed && index + 1 == count => {}
                other => out.line_to(other.end()),
            }
        }
        if contour.closed {
            out.close_path();
        }
    }
    out
}

pub fn from_bez(bez: &BezPath) -> PathData {
    let mut contours: Vec<Contour> = Vec::new();
    let mut open = false;
    for element in bez.elements() {
        if let PathEl::MoveTo(start) = *element {
            finish(&mut contours, open);
            contours.push(Contour {
                anchors: vec![corner(p(start))],
                closed: false,
            });
            open = true;
            continue;
        }
        let Some(last) = contours.last_mut() else {
            continue;
        };
        if !open {
            if matches!(element, PathEl::ClosePath) {
                continue;
            }
            // Drawing after a close starts a new contour at the closed one's first anchor.
            let start = last.anchors[0].position;
            contours.push(Contour {
                anchors: vec![corner(start)],
                closed: false,
            });
            open = true;
        }
        let contour = contours
            .last_mut()
            .expect("a contour was just found or pushed");
        let from = contour
            .anchors
            .last()
            .expect("contours start with an anchor")
            .position;
        match *element {
            PathEl::MoveTo(_) => unreachable!("handled above"),
            PathEl::LineTo(end) => contour.anchors.push(corner(p(end))),
            PathEl::QuadTo(control, end) => {
                let (a, b) = (k(from).lerp(control, 2. / 3.), end.lerp(control, 2. / 3.));
                curve(contour, from, a, b, end);
            }
            PathEl::CurveTo(a, b, end) => curve(contour, from, a, b, end),
            PathEl::ClosePath => {
                contour.closed = true;
                weld_ends(contour);
                finish(&mut contours, open);
                open = false;
            }
        }
    }
    finish(&mut contours, open);
    PathData { contours }
}

fn curve(contour: &mut Contour, from: Point, a: kurbo::Point, b: kurbo::Point, end: kurbo::Point) {
    let end = p(end);
    let (a, b) = (p(a), p(b));
    if let Some(last) = contour.anchors.last_mut() {
        last.outgoing = (a != from).then_some(a);
    }
    contour.anchors.push(Anchor {
        incoming: (b != end).then_some(b),
        ..corner(end)
    });
}

/// Drops a bare move, which draws nothing, and marks tangent-continuous anchors.
fn finish(contours: &mut Vec<Contour>, open: bool) {
    let Some(contour) = contours.last_mut() else {
        return;
    };
    if open && !contour.closed && contour.anchors.len() == 1 {
        contours.pop();
        return;
    }
    for anchor in &mut contour.anchors {
        anchor.smooth = is_smooth(anchor);
    }
}

fn is_smooth(anchor: &Anchor) -> bool {
    let (Some(incoming), Some(outgoing)) = (anchor.incoming, anchor.outgoing) else {
        return false;
    };
    let a = k(anchor.position) - k(incoming);
    let b = k(outgoing) - k(anchor.position);
    a.dot(b) > 0. && a.cross(b).abs() <= SMOOTH_SINE * a.hypot() * b.hypot()
}

/// Merges a final anchor that repeats the first one, as SVG writes closed curves.
pub(crate) fn weld_ends(contour: &mut Contour) {
    if contour.anchors.len() < 2 {
        return;
    }
    let first = contour.anchors[0].position;
    let last = contour.anchors[contour.anchors.len() - 1];
    let reach = first.x.abs().max(first.y.abs()).max(1.);
    let gap = (first.x - last.position.x)
        .abs()
        .max((first.y - last.position.y).abs());
    if gap <= reach * 1e-5 {
        contour.anchors.pop();
        contour.anchors[0].incoming = last.incoming;
    }
}
