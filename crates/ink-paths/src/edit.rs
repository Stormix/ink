use ink_model::{Anchor, Contour, PathData, PathEdit, Point};
use kurbo::{ParamCurve, PathSeg, Vec2};

use crate::convert::{corner, k, p, segment, segment_count, weld_ends};

/// Applies one edit. A failed edit leaves the path unchanged.
///
/// Moving an anchor carries its handles. Moving a handle on a smooth anchor turns the opposite
/// handle to match and keeps its length; removing a handle makes the anchor a corner. Turning
/// `smooth` on aligns the handles and derives missing ones from the neighbours. Turning it off
/// keeps both handles and lets them move independently.
pub fn edit(path: &mut PathData, edit: &PathEdit) -> Result<(), String> {
    match edit {
        PathEdit::AddContour { contour } => {
            contour.anchors.iter().try_for_each(check_anchor)?;
            if contour.anchors.is_empty() {
                return Err("A contour needs at least one anchor".into());
            }
            path.contours.push(contour.clone());
        }
        PathEdit::DeleteContour { contour } => {
            contour_mut(path, *contour)?;
            path.contours.remove(*contour);
        }
        PathEdit::Insert {
            contour,
            index,
            anchor,
        } => {
            check_anchor(anchor)?;
            let target = contour_mut(path, *contour)?;
            let count = target.anchors.len();
            if *index > count {
                return Err(format!(
                    "Cannot insert at {index}; the contour has {count} anchors"
                ));
            }
            target.anchors.insert(*index, *anchor);
        }
        PathEdit::Delete { contour, index } => {
            anchor_mut(path, *contour, *index)?;
            path.contours[*contour].anchors.remove(*index);
            if path.contours[*contour].anchors.is_empty() {
                path.contours.remove(*contour);
            }
        }
        PathEdit::Move {
            contour,
            index,
            position,
        } => {
            check_point(*position)?;
            let anchor = anchor_mut(path, *contour, *index)?;
            let delta = k(*position) - k(anchor.position);
            anchor.position = *position;
            for handle in [&mut anchor.incoming, &mut anchor.outgoing]
                .into_iter()
                .flatten()
            {
                *handle = p(k(*handle) + delta);
            }
        }
        PathEdit::Handle {
            contour,
            index,
            incoming,
            position,
        } => {
            position.map_or(Ok(()), check_point)?;
            let anchor = anchor_mut(path, *contour, *index)?;
            set_handle(anchor, *incoming, *position);
        }
        PathEdit::Smooth {
            contour,
            index,
            smooth,
        } => {
            anchor_mut(path, *contour, *index)?;
            let target = &mut path.contours[*contour];
            if *smooth {
                make_smooth(target, *index);
            }
            target.anchors[*index].smooth = *smooth;
        }
        PathEdit::Close { contour, closed } => {
            let target = contour_mut(path, *contour)?;
            if *closed && !target.closed {
                weld_ends(target);
            }
            target.closed = *closed;
        }
    }
    Ok(())
}

/// Edits that add an anchor at `t` on a segment without changing the drawn shape.
///
/// `segment` is the index of the anchor the segment leaves, as reported by `nearest`.
pub fn insert_edits(
    path: &PathData,
    contour: usize,
    segment: usize,
    t: f32,
) -> Result<Vec<PathEdit>, String> {
    let target = path
        .contours
        .get(contour)
        .ok_or_else(|| no_contour(contour))?;
    if segment >= segment_count(target) {
        return Err(format!("Contour {contour} has no segment {segment}"));
    }
    if !(t > 0. && t < 1.) {
        return Err("The insert position must be between 0 and 1".into());
    }
    let index = segment + 1;
    let t = t as f64;
    let PathSeg::Cubic(curve) = self::segment(target, segment) else {
        let position = p(self::segment(target, segment).eval(t));
        return Ok(vec![PathEdit::Insert {
            contour,
            index,
            anchor: corner(position),
        }]);
    };
    let (left, right) = (curve.subsegment(0. ..t), curve.subsegment(t..1.));
    let handle = |index, incoming, position| PathEdit::Handle {
        contour,
        index,
        incoming,
        position: Some(p(position)),
    };
    let mut edits = Vec::new();
    // A segment with one handle keeps the other end straight.
    if target.anchors[segment].outgoing.is_some() {
        edits.push(handle(segment, false, left.p1));
    }
    let next = index % target.anchors.len();
    if target.anchors[next].incoming.is_some() {
        edits.push(handle(next, true, right.p2));
    }
    let anchor = Anchor {
        position: p(left.p3),
        incoming: Some(p(left.p2)),
        outgoing: Some(p(right.p1)),
        smooth: true,
    };
    edits.push(PathEdit::Insert {
        contour,
        index,
        anchor,
    });
    Ok(edits)
}

pub(crate) fn set_handle(anchor: &mut Anchor, incoming: bool, position: Option<Point>) {
    let position = position.filter(|position| *position != anchor.position);
    let center = k(anchor.position);
    let (moved, opposite) = if incoming {
        (&mut anchor.incoming, &mut anchor.outgoing)
    } else {
        (&mut anchor.outgoing, &mut anchor.incoming)
    };
    *moved = position;
    let Some(position) = position else {
        anchor.smooth = false;
        return;
    };
    if let (true, Some(opposite)) = (anchor.smooth, opposite) {
        let direction = (center - k(position)).normalize();
        *opposite = p(center + direction * (k(*opposite) - center).hypot());
    }
}

pub(crate) fn make_smooth(contour: &mut Contour, index: usize) {
    let count = contour.anchors.len();
    let neighbour = |step: usize, exists: bool| {
        (count > 1 && (contour.closed || exists))
            .then(|| k(contour.anchors[(index + step) % count].position))
    };
    let previous = neighbour(count - 1, index > 0);
    let next = neighbour(1, index + 1 < count);
    let anchor = &mut contour.anchors[index];
    let center = k(anchor.position);
    let unit = |vector: Vec2| (vector.hypot() > 1e-6).then(|| vector.normalize());

    let incoming = anchor.incoming.and_then(|handle| unit(center - k(handle)));
    let outgoing = anchor.outgoing.and_then(|handle| unit(k(handle) - center));
    let chord = match (previous, next) {
        // Both sides meet the same point, so curve across the chord instead of along it.
        (Some(a), Some(b)) => unit(b - a).or_else(|| unit(center - a).map(Vec2::turn_90)),
        (Some(a), None) => unit(center - a),
        (None, Some(b)) => unit(b - center),
        (None, None) => None,
    };
    let tangent = match (incoming, outgoing) {
        (Some(a), Some(b)) => unit(a + b).or(Some(b.turn_90())),
        (one, other) => one.or(other).or(chord),
    };
    let Some(tangent) = tangent else { return };

    let length = |handle: Option<Point>, neighbour: Option<kurbo::Point>| {
        handle
            .map(|handle| (k(handle) - center).hypot())
            .or_else(|| neighbour.map(|point| (point - center).hypot() / 3.))
            .filter(|length| *length > 0.)
    };
    anchor.incoming = length(anchor.incoming, previous).map(|length| p(center - tangent * length));
    anchor.outgoing = length(anchor.outgoing, next).map(|length| p(center + tangent * length));
}

fn no_contour(index: usize) -> String {
    format!("The path has no contour {index}")
}

fn contour_mut(path: &mut PathData, index: usize) -> Result<&mut Contour, String> {
    path.contours
        .get_mut(index)
        .ok_or_else(|| no_contour(index))
}

fn anchor_mut(path: &mut PathData, contour: usize, index: usize) -> Result<&mut Anchor, String> {
    contour_mut(path, contour)?
        .anchors
        .get_mut(index)
        .ok_or_else(|| format!("Contour {contour} has no anchor {index}"))
}

fn check_point(point: Point) -> Result<(), String> {
    if point.x.is_finite() && point.y.is_finite() {
        Ok(())
    } else {
        Err("Path coordinates must be finite numbers".into())
    }
}

fn check_anchor(anchor: &Anchor) -> Result<(), String> {
    [Some(anchor.position), anchor.incoming, anchor.outgoing]
        .into_iter()
        .flatten()
        .try_for_each(check_point)
}
