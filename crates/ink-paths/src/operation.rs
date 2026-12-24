//! Edits that change several anchors or whole segments at once.

use ink_model::{Contour, PathData, Point};
use kurbo::{CubicBez, Line, ParamCurve, PathSeg};
use serde::{Deserialize, Serialize};

use crate::convert::{corner, k, p, segment, segment_count};
use crate::edit::{edit, insert_edits, make_smooth, set_handle};
use crate::geometry::reverse;

/// Curve positions this close to an anchor mean the anchor itself.
const AT_ANCHOR: f32 = 1e-3;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PointRef {
    pub contour: usize,
    pub index: usize,
}

/// Points and distances are in the path's own coordinates. A segment is named by the anchor it
/// leaves, and `t` runs from 0 to 1 along it, as `nearest` reports them.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "action", rename_all = "snake_case", deny_unknown_fields)]
pub enum Operation {
    /// Moves anchors with their handles.
    Move { points: Vec<PointRef>, by: Point },
    /// Copies connected anchors into a new contour. A lone anchor is copied next to itself, joined
    /// by a straight segment.
    Duplicate { points: Vec<PointRef>, by: Point },
    Delete { points: Vec<PointRef> },
    Smooth { points: Vec<PointRef>, smooth: bool },
    /// Opens the path at one place. An open contour falls into two.
    Cut {
        contour: usize,
        segment: usize,
        t: f32,
    },
    /// Cuts every segment that a straight line crosses.
    Slice { from: Point, to: Point },
    /// Connects endpoints of open contours, nearest pairs first. Two ends of one contour close it.
    Join { points: Vec<PointRef> },
    /// Drags the place at `t` on a segment. Smooth anchors at its ends stay smooth, which turns
    /// the neighbouring curves, unless `keep_neighbors` makes them corners.
    Bend {
        contour: usize,
        segment: usize,
        t: f32,
        by: Point,
        #[serde(default)]
        keep_neighbors: bool,
    },
    Straighten { contour: usize, segment: usize },
    /// Gives an anchor two mirrored handles, with the outgoing one at `to`.
    Pull {
        contour: usize,
        index: usize,
        to: Point,
    },
    /// Removes one handle and keeps the other.
    DeleteHandle {
        contour: usize,
        index: usize,
        incoming: bool,
    },
    /// Removes a segment and keeps the anchors that still draw something.
    DeleteSegment { contour: usize, segment: usize },
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Outcome {
    /// Empty when nothing drawable is left.
    pub path: PathData,
    /// The anchors the operation leaves selected.
    pub points: Vec<PointRef>,
}

pub fn operate(path: &PathData, operation: &Operation) -> Result<Outcome, String> {
    let mut work = Work::new(path);
    match operation {
        Operation::Move { points, by } => {
            finite(*by)?;
            work.select(points)?;
            work.move_selected(*by);
        }
        Operation::Duplicate { points, by } => {
            finite(*by)?;
            work.select(points)?;
            work.duplicate(*by);
        }
        Operation::Delete { points } => {
            work.select(points)?;
            work.delete();
        }
        Operation::Smooth { points, smooth } => {
            work.select(points)?;
            work.smooth(*smooth);
        }
        Operation::Cut {
            contour,
            segment,
            t,
        } => {
            work.segment(*contour, *segment)?;
            if !(0.0..=1.0).contains(t) {
                return Err("The cut position must be between 0 and 1".into());
            }
            if !work.cut(*contour, &[(*segment, *t)])? {
                return Err("The path already ends there".into());
            }
        }
        Operation::Slice { from, to } => {
            finite(*from)?;
            finite(*to)?;
            work.slice(Line::new(k(*from), k(*to)))?;
        }
        Operation::Join { points } => {
            work.select(points)?;
            work.join()?;
        }
        Operation::Bend {
            contour,
            segment,
            t,
            by,
            keep_neighbors,
        } => {
            finite(*by)?;
            let curve = work.segment(*contour, *segment)?;
            if !(0.0..=1.0).contains(t) {
                return Err("The bend position must be between 0 and 1".into());
            }
            work.bend(*contour, *segment, curve, *t, *by, *keep_neighbors);
        }
        Operation::Straighten { contour, segment } => {
            work.segment(*contour, *segment)?;
            let next = work.after(*contour, *segment);
            let anchors = &mut work.strands[*contour].contour.anchors;
            set_handle(&mut anchors[*segment], false, None);
            set_handle(&mut anchors[next], true, None);
            work.mark_segment(*contour, *segment);
        }
        Operation::Pull { contour, index, to } => {
            finite(*to)?;
            let point = PointRef {
                contour: *contour,
                index: *index,
            };
            work.select(&[point])?;
            let anchor = &mut work.strands[*contour].contour.anchors[*index];
            if *to == anchor.position {
                (anchor.incoming, anchor.outgoing) = (None, None);
                anchor.smooth = false;
            } else {
                let center = k(anchor.position);
                anchor.outgoing = Some(*to);
                anchor.incoming = Some(p(center + (center - k(*to))));
                anchor.smooth = true;
            }
        }
        Operation::DeleteHandle {
            contour,
            index,
            incoming,
        } => {
            let point = PointRef {
                contour: *contour,
                index: *index,
            };
            work.select(&[point])?;
            let anchor = &mut work.strands[*contour].contour.anchors[*index];
            let handle = if *incoming {
                anchor.incoming
            } else {
                anchor.outgoing
            };
            if handle.is_none() {
                return Err("The anchor has no such handle".into());
            }
            set_handle(anchor, *incoming, None);
        }
        Operation::DeleteSegment { contour, segment } => {
            work.segment(*contour, *segment)?;
            work.delete_segment(*contour, *segment);
        }
    }
    Ok(work.finish())
}

fn finite(point: Point) -> Result<(), String> {
    if point.x.is_finite() && point.y.is_finite() {
        Ok(())
    } else {
        Err("Path coordinates must be finite numbers".into())
    }
}

/// A contour whose anchors remember whether they are selected.
struct Strand {
    contour: Contour,
    marks: Vec<bool>,
}

impl Strand {
    fn piece(&self, range: std::ops::RangeInclusive<usize>) -> Self {
        // Indexes past the end wrap, which only closed contours ask for.
        let count = self.contour.anchors.len();
        let indexes = || range.clone().map(|index| index % count);
        let mut piece = Self {
            contour: Contour {
                anchors: indexes().map(|i| self.contour.anchors[i]).collect(),
                closed: false,
            },
            marks: indexes().map(|i| self.marks[i]).collect(),
        };
        piece.trim();
        piece
    }

    /// Drops the handles that point out of an open contour.
    fn trim(&mut self) {
        if let Some(first) = self.contour.anchors.first_mut()
            && first.incoming.take().is_some()
        {
            first.smooth = false;
        }
        if let Some(last) = self.contour.anchors.last_mut()
            && last.outgoing.take().is_some()
        {
            last.smooth = false;
        }
    }

    fn reverse(&mut self) {
        let mut path = PathData {
            contours: vec![std::mem::take(&mut self.contour)],
        };
        // The only contour always exists.
        let _ = reverse(&mut path, 0);
        self.contour = path.contours.remove(0);
        self.marks.reverse();
    }

    /// Adds an anchor on a segment without changing the drawing.
    fn insert(&mut self, segment: usize, t: f32) -> Result<(), String> {
        let mut path = PathData {
            contours: vec![self.contour.clone()],
        };
        for change in insert_edits(&path, 0, segment, t)? {
            edit(&mut path, &change)?;
        }
        self.contour = path.contours.remove(0);
        self.marks.insert(segment + 1, false);
        Ok(())
    }
}

struct Work {
    strands: Vec<Strand>,
}

impl Work {
    fn new(path: &PathData) -> Self {
        Self {
            strands: path
                .contours
                .iter()
                .map(|contour| Strand {
                    contour: contour.clone(),
                    marks: vec![false; contour.anchors.len()],
                })
                .collect(),
        }
    }

    fn finish(self) -> Outcome {
        let mut outcome = Outcome::default();
        for strand in self.strands {
            let Strand { contour, marks } = strand;
            // One anchor only draws when a closed contour loops back to it.
            if contour.anchors.len() < 2 && segment_count(&contour) == 0 {
                continue;
            }
            let at = outcome.path.contours.len();
            let selected = marks.iter().enumerate().filter(|(_, marked)| **marked);
            outcome.points.extend(selected.map(|(index, _)| PointRef {
                contour: at,
                index,
            }));
            outcome.path.contours.push(contour);
        }
        outcome
    }

    fn select(&mut self, points: &[PointRef]) -> Result<(), String> {
        if points.is_empty() {
            return Err("Name at least one anchor".into());
        }
        for point in points {
            let mark = self
                .strands
                .get_mut(point.contour)
                .ok_or_else(|| format!("The path has no contour {}", point.contour))?
                .marks
                .get_mut(point.index)
                .ok_or_else(|| {
                    format!("Contour {} has no anchor {}", point.contour, point.index)
                })?;
            *mark = true;
        }
        Ok(())
    }

    fn segment(&self, contour: usize, index: usize) -> Result<PathSeg, String> {
        let strand = self
            .strands
            .get(contour)
            .ok_or_else(|| format!("The path has no contour {contour}"))?;
        if index >= segment_count(&strand.contour) {
            return Err(format!("Contour {contour} has no segment {index}"));
        }
        Ok(segment(&strand.contour, index))
    }

    fn after(&self, contour: usize, index: usize) -> usize {
        (index + 1) % self.strands[contour].contour.anchors.len()
    }

    fn mark_segment(&mut self, contour: usize, index: usize) {
        let next = self.after(contour, index);
        let marks = &mut self.strands[contour].marks;
        marks[index] = true;
        marks[next] = true;
    }

    fn move_selected(&mut self, by: Point) {
        for strand in &mut self.strands {
            for (anchor, marked) in strand.contour.anchors.iter_mut().zip(&strand.marks) {
                if *marked {
                    *anchor = moved(*anchor, by);
                }
            }
        }
    }

    fn duplicate(&mut self, by: Point) {
        let mut copies = Vec::new();
        for strand in &mut self.strands {
            let count = strand.marks.len();
            let copy = |mut piece: Strand| {
                for anchor in &mut piece.contour.anchors {
                    *anchor = moved(*anchor, by);
                }
                piece.marks.fill(true);
                piece
            };
            if count > 1 && strand.marks.iter().all(|marked| *marked) {
                copies.push(copy(Strand {
                    contour: strand.contour.clone(),
                    marks: strand.marks.clone(),
                }));
                strand.marks.fill(false);
                continue;
            }
            let mut lone = Vec::new();
            for (start, length) in runs(&strand.marks, strand.contour.closed) {
                if length > 1 {
                    copies.push(copy(strand.piece(start..=start + length - 1)));
                } else {
                    lone.push(start);
                }
            }
            strand.marks.fill(false);
            lone.sort_unstable();
            for index in lone.into_iter().rev() {
                let anchor = &mut strand.contour.anchors[index];
                let mut twin = corner(moved(*anchor, by).position);
                let at = if index == 0 && !strand.contour.closed {
                    0
                } else {
                    // The copy takes over the curve that leaves the anchor.
                    twin.outgoing = moved(*anchor, by).outgoing;
                    set_handle(anchor, false, None);
                    index + 1
                };
                strand.contour.anchors.insert(at, twin);
                strand.marks.insert(at, true);
            }
        }
        self.strands.extend(copies);
    }

    fn delete(&mut self) {
        for Strand { contour, marks } in &mut self.strands {
            let mut kept = marks.iter().map(|marked| !marked);
            contour.anchors.retain(|_| kept.next().unwrap_or(true));
            *marks = vec![false; contour.anchors.len()];
        }
        self.strands
            .retain(|strand| strand.contour.anchors.len() > 1);
    }

    fn smooth(&mut self, smooth: bool) {
        for strand in &mut self.strands {
            for index in 0..strand.marks.len() {
                if !strand.marks[index] {
                    continue;
                }
                if smooth {
                    make_smooth(&mut strand.contour, index);
                } else {
                    let anchor = &mut strand.contour.anchors[index];
                    (anchor.incoming, anchor.outgoing) = (None, None);
                }
                strand.contour.anchors[index].smooth = smooth;
            }
        }
    }

    /// Cuts one contour at places given as segment and `t`. False when nothing came apart.
    fn cut(&mut self, contour: usize, places: &[(usize, f32)]) -> Result<bool, String> {
        let strand = &mut self.strands[contour];
        let count = strand.contour.anchors.len();
        let mut anchors = Vec::new();
        let mut inside: Vec<(usize, f32)> = Vec::new();
        for &(segment, t) in places {
            if t <= AT_ANCHOR {
                anchors.push(segment);
            } else if t >= 1. - AT_ANCHOR {
                anchors.push((segment + 1) % count);
            } else {
                inside.push((segment, t));
            }
        }
        inside.sort_by(|a, b| a.0.cmp(&b.0).then(a.1.total_cmp(&b.1)));
        inside.dedup_by(|a, b| a.0 == b.0 && a.1 - b.1 < AT_ANCHOR);
        let mut cuts: Vec<usize> = anchors
            .iter()
            .map(|index| index + inside.iter().filter(|(segment, _)| segment < index).count())
            .collect();
        cuts.extend(
            inside
                .iter()
                .enumerate()
                .map(|(before, (segment, _))| segment + before + 1),
        );
        // From the far end, so earlier places keep their segment. What is left of a segment that
        // was already split is shorter, so its places move along it.
        let mut split: Option<(usize, f32)> = None;
        for &(segment, t) in inside.iter().rev() {
            let whole = split.filter(|(last, _)| *last == segment).map_or(1., |s| s.1);
            strand.insert(segment, t / whole)?;
            split = Some((segment, t));
        }
        cuts.sort_unstable();
        cuts.dedup();
        for index in &cuts {
            strand.marks[*index] = true;
        }
        let last = strand.contour.anchors.len() - 1;
        let pieces: Vec<Strand> = if strand.contour.closed {
            let Some(&first) = cuts.first() else {
                return Ok(false);
            };
            let ends = cuts[1..].iter().copied().chain([first + last + 1]);
            cuts.iter()
                .zip(ends)
                .map(|(start, end)| strand.piece(*start..=end))
                .collect()
        } else {
            cuts.retain(|index| *index > 0 && *index < last);
            if cuts.is_empty() {
                return Ok(false);
            }
            let starts = [0].into_iter().chain(cuts.iter().copied());
            let ends = cuts.iter().copied().chain([last]);
            starts
                .zip(ends)
                .map(|(start, end)| strand.piece(start..=end))
                .collect()
        };
        self.strands.splice(contour..=contour, pieces);
        Ok(true)
    }

    fn slice(&mut self, line: Line) -> Result<(), String> {
        let mut any = false;
        // Pieces take the place of their contour, so go backwards to keep the indexes ahead.
        for contour in (0..self.strands.len()).rev() {
            let data = &self.strands[contour].contour;
            let places: Vec<(usize, f32)> = (0..segment_count(data))
                .flat_map(|index| {
                    segment(data, index)
                        .intersect_line(line)
                        .into_iter()
                        .map(move |hit| (index, hit.segment_t as f32))
                })
                .collect();
            if !places.is_empty() {
                any |= self.cut(contour, &places)?;
            }
        }
        if any {
            Ok(())
        } else {
            Err("The line does not cross the path".into())
        }
    }

    fn join(&mut self) -> Result<(), String> {
        let size = self
            .strands
            .iter()
            .flat_map(|strand| &strand.contour.anchors)
            .fold(0_f32, |size, anchor| {
                size.max(anchor.position.x.abs()).max(anchor.position.y.abs())
            });
        let touching = f64::from(size.max(1.)) * 1e-4;
        let mut joined = false;
        // A joined anchor stays selected but is no longer an end, so every round has fewer.
        while let Some((a, b)) = self.nearest_ends() {
            self.connect(a, b, touching);
            joined = true;
        }
        if joined {
            Ok(())
        } else {
            Err("Select two endpoints of open paths to join them".into())
        }
    }

    /// Selected ends as strand and whether it is the last anchor.
    fn nearest_ends(&self) -> Option<((usize, bool), (usize, bool))> {
        let ends: Vec<_> = self
            .strands
            .iter()
            .enumerate()
            .filter(|(_, strand)| !strand.contour.closed && strand.marks.len() > 1)
            .flat_map(|(at, strand)| {
                let last = strand.marks.len() - 1;
                [(0, false), (last, true)]
                    .into_iter()
                    .filter(|(index, _)| strand.marks[*index])
                    .map(move |(_, end)| (at, end))
            })
            .collect();
        let place = |(at, end): (usize, bool)| {
            let anchors = &self.strands[at].contour.anchors;
            let anchor = if end { anchors.last() } else { anchors.first() };
            k(anchor.map_or(Point::default(), |anchor| anchor.position))
        };
        let mut best: Option<(f64, (usize, bool), (usize, bool))> = None;
        for (at, a) in ends.iter().enumerate() {
            for b in &ends[at + 1..] {
                let distance = place(*a).distance(place(*b));
                if best.is_none_or(|(least, ..)| distance < least) {
                    best = Some((distance, *a, *b));
                }
            }
        }
        best.map(|(_, a, b)| (a, b))
    }

    fn connect(&mut self, a: (usize, bool), b: (usize, bool), touching: f64) {
        if a.0 == b.0 {
            let Strand { contour, marks } = &mut self.strands[a.0];
            let (first, last) = (contour.anchors[0], contour.anchors[marks.len() - 1]);
            if marks.len() > 2 && k(first.position).distance(k(last.position)) <= touching {
                contour.anchors.pop();
                marks.pop();
                contour.anchors[0].incoming = last.incoming.map(|handle| {
                    p(k(handle) + (k(first.position) - k(last.position)))
                });
            }
            contour.closed = true;
            return;
        }
        // `b` always comes later, so removing it leaves `a` where it is.
        let mut tail = self.strands.remove(b.0);
        let head = &mut self.strands[a.0];
        if !a.1 {
            head.reverse();
        }
        if b.1 {
            tail.reverse();
        }
        let last = head.contour.anchors.len() - 1;
        let (end, start) = (head.contour.anchors[last], tail.contour.anchors[0]);
        let shift = k(end.position) - k(start.position);
        if shift.hypot() <= touching {
            head.contour.anchors[last].outgoing =
                start.outgoing.map(|handle| p(k(handle) + shift));
            tail.contour.anchors.remove(0);
            tail.marks.remove(0);
        }
        head.contour.anchors.append(&mut tail.contour.anchors);
        head.marks.append(&mut tail.marks);
    }

    fn bend(
        &mut self,
        contour: usize,
        index: usize,
        curve: PathSeg,
        t: f32,
        by: Point,
        keep_neighbors: bool,
    ) {
        let curve = match curve {
            PathSeg::Cubic(curve) => curve,
            PathSeg::Quad(curve) => curve.raise(),
            PathSeg::Line(line) => {
                CubicBez::new(line.p0, line.eval(1. / 3.), line.eval(2. / 3.), line.p1)
            }
        };
        // Near an end, the far handle would have to move without limit.
        let t = f64::from(t).clamp(0.05, 0.95);
        let u = 1. - t;
        // The nearer handle takes most of the move, and near an end all of it.
        let far = match t {
            t if t <= 1. / 6. => 0.,
            t if t <= 0.5 => ((6. * t - 1.) / 2.).powi(3) / 2.,
            t if t <= 5. / 6. => (1. - ((6. * u - 1.) / 2.).powi(3)) / 2. + 0.5,
            _ => 1.,
        };
        let by = k(by).to_vec2();
        let first = p(curve.p1 + by * ((1. - far) / (3. * t * u * u)));
        let second = p(curve.p2 + by * (far / (3. * t * t * u)));
        let next = self.after(contour, index);
        let anchors = &mut self.strands[contour].contour.anchors;
        for (at, incoming, handle) in [(index, false, first), (next, true, second)] {
            let anchor = &mut anchors[at];
            let opposite = if incoming {
                anchor.outgoing
            } else {
                anchor.incoming
            };
            if keep_neighbors && opposite.is_some() {
                anchor.smooth = false;
            }
            set_handle(anchor, incoming, Some(handle));
        }
        self.mark_segment(contour, index);
    }

    fn delete_segment(&mut self, contour: usize, index: usize) {
        let strand = &self.strands[contour];
        let last = strand.contour.anchors.len() - 1;
        let pieces: Vec<Strand> = if strand.contour.closed {
            vec![strand.piece(index + 1..=index + last + 1)]
        } else {
            vec![strand.piece(0..=index), strand.piece(index + 1..=last)]
        };
        let pieces = pieces
            .into_iter()
            .filter(|piece| piece.contour.anchors.len() > 1);
        self.strands.splice(contour..=contour, pieces);
    }
}

/// Stretches of selected anchors as start and length. One can wrap around a closed contour.
fn runs(marks: &[bool], closed: bool) -> Vec<(usize, usize)> {
    let count = marks.len();
    (0..count)
        .filter(|&index| {
            let before = if index > 0 {
                marks[index - 1]
            } else {
                closed && marks[count - 1]
            };
            marks[index] && !before
        })
        .map(|start| {
            let limit = if closed { count } else { count - start };
            let length = (0..limit)
                .take_while(|step| marks[(start + step) % count])
                .count();
            (start, length)
        })
        .collect()
}

fn moved(mut anchor: ink_model::Anchor, by: Point) -> ink_model::Anchor {
    let shift = |point: Point| Point {
        x: point.x + by.x,
        y: point.y + by.y,
    };
    anchor.position = shift(anchor.position);
    anchor.incoming = anchor.incoming.map(shift);
    anchor.outgoing = anchor.outgoing.map(shift);
    anchor
}
