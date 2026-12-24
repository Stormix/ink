use std::fmt::Write;

use ink_model::{PathData, Point};
use kurbo::{BezPath, ParamCurve, PathSeg};
use svgtypes::{SimplePathSegment, SimplifyingPathParser};

use crate::convert::{from_bez, p, segment, segment_count};

/// Parses SVG path data. Arcs and quadratics become cubics.
pub fn parse(data: &str) -> Result<PathData, String> {
    let mut bez = BezPath::new();
    // SVG allows `none` as well as an empty string for a path that draws nothing.
    if data.trim() == "none" {
        return Ok(PathData::default());
    }
    for segment in SimplifyingPathParser::from(data) {
        match segment.map_err(|error| format!("Invalid SVG path: {error}"))? {
            SimplePathSegment::MoveTo { x, y } => bez.move_to((x, y)),
            SimplePathSegment::LineTo { x, y } => bez.line_to((x, y)),
            SimplePathSegment::Quadratic { x1, y1, x, y } => bez.quad_to((x1, y1), (x, y)),
            SimplePathSegment::CurveTo {
                x1,
                y1,
                x2,
                y2,
                x,
                y,
            } => bez.curve_to((x1, y1), (x2, y2), (x, y)),
            SimplePathSegment::ClosePath => bez.close_path(),
        }
    }
    let path = from_bez(&bez);
    let finite = |point: Point| point.x.is_finite() && point.y.is_finite();
    let valid = path
        .contours
        .iter()
        .flat_map(|contour| &contour.anchors)
        .all(|anchor| {
            finite(anchor.position)
                && anchor.incoming.is_none_or(finite)
                && anchor.outgoing.is_none_or(finite)
        });
    if valid {
        Ok(path)
    } else {
        Err("Invalid SVG path: a coordinate is out of range".into())
    }
}

/// Writes absolute SVG path data that parses back to the same coordinates.
pub fn to_svg(path: &PathData) -> String {
    let mut out = String::new();
    for contour in &path.contours {
        let Some(first) = contour.anchors.first() else {
            continue;
        };
        command(&mut out, 'M', &[first.position]);
        let count = segment_count(contour);
        for index in 0..count {
            match segment(contour, index) {
                PathSeg::Cubic(c) => command(&mut out, 'C', &[p(c.p1), p(c.p2), p(c.p3)]),
                PathSeg::Line(_) if contour.closed && index + 1 == count => {}
                other => command(&mut out, 'L', &[p(other.end())]),
            }
        }
        if contour.closed {
            command(&mut out, 'Z', &[]);
        }
    }
    out
}

fn command(out: &mut String, letter: char, points: &[Point]) {
    if !out.is_empty() {
        out.push(' ');
    }
    out.push(letter);
    for (index, point) in points.iter().enumerate() {
        let gap = if index == 0 { "" } else { " " };
        // Adding zero turns -0 into 0.
        let _ = write!(out, "{gap}{} {}", point.x + 0., point.y + 0.);
    }
}
