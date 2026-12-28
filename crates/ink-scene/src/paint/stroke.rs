//! Where strokes go: inside, centred or outside, with one width or one per edge, and dashed.

mod art;
mod drawn;
mod ribbon;
mod spine;

use super::{Canvas, Painter, clipped, fill::Target};
use crate::{Item, geometry, geometry::Radii, style, style::Shape};
use ink_model::{Cap, Join, Rect, StrokeAlign, Strokes};
use std::borrow::Cow;
use tiny_skia::{FillRule, LineCap, LineJoin, Path, PathBuilder, Stroke, StrokeDash};

/// The area a stroke covers, in the layer's own space.
pub(crate) struct Outline {
    pub path: Path,
    pub rule: FillRule,
    pub clip: Option<Clip>,
}

/// Limits a stroke to one side of a path.
pub(crate) struct Clip {
    pub path: Path,
    pub rule: FillRule,
    /// Keep what is inside the path, or else what is outside it.
    pub inside: bool,
}

enum Line<'a> {
    Area(Path, FillRule),
    Stroke(Cow<'a, Path>, Stroke),
}

struct Trace<'a> {
    line: Line<'a>,
    clip: Option<Clip>,
}

/// Dashes only repeat evenly in pairs, so an odd pattern runs twice, as in SVG.
fn dash(strokes: &Strokes) -> Option<StrokeDash> {
    let mut pattern = strokes.dashes.clone();
    if pattern.len() % 2 == 1 {
        pattern.extend_from_within(..);
    }
    StrokeDash::new(pattern, strokes.dash_offset)
}

fn pen(strokes: &Strokes, width: f32) -> Stroke {
    Stroke {
        width,
        miter_limit: strokes.miter,
        line_cap: match strokes.cap {
            Cap::Butt => LineCap::Butt,
            Cap::Round => LineCap::Round,
            Cap::Square => LineCap::Square,
        },
        line_join: match strokes.join {
            Join::Miter => LineJoin::Miter,
            Join::Round => LineJoin::Round,
            Join::Bevel => LineJoin::Bevel,
        },
        dash: dash(strokes),
    }
}

/// The stroke, or the part of it that a moment draws.
fn trace<'a>(item: &'a Item, strokes: &Strokes) -> Option<Trace<'a>> {
    let mut trace = whole_trace(item, strokes)?;
    if let Some(range) = item.part_drawn()
        && let Line::Stroke(path, pen) = &mut trace.line
    {
        *path = Cow::Owned(drawn::part(path, pen, strokes, range)?);
    }
    Some(trace)
}

fn whole_trace<'a>(item: &'a Item, strokes: &Strokes) -> Option<Trace<'a>> {
    let shape = Shape::of(item)?;
    let art = &strokes.art;
    // Keep the normal stroker for profiles that only differ by float rounding.
    if art.brush.is_some()
        || art.has_arrows()
        || art.wiggle.is_some()
        || art
            .width_profile
            .iter()
            .flatten()
            .any(|point| (point.width - 1.).abs() > 8. * f32::EPSILON)
    {
        return art::trace(item, shape, strokes);
    }
    let whole = || style::outline(item, shape);
    let plain = |line| Some(Trace { line, clip: None });
    // Only a line can be drawn in part, and not the area it covers.
    let partial = item.part_drawn().is_some();
    let dashed = !strokes.dashes.is_empty() || partial;
    // Draws both sides of an edge that has no simple outline beside it, and cuts one off.
    let along = |shape: Shape| -> Option<Trace<'a>> {
        let width = strokes.widest();
        let (path, rule) = style::outline(item, shape)?;
        let inside = match strokes.align {
            StrokeAlign::Center => {
                return plain(Line::Stroke(path, pen(strokes, width)));
            }
            StrokeAlign::Inside => true,
            StrokeAlign::Outside => false,
        };
        let clip = Clip {
            path: path.clone().into_owned(),
            rule,
            inside,
        };
        Some(Trace {
            line: Line::Stroke(path, pen(strokes, width * 2.)),
            clip: Some(clip),
        })
    };
    match shape {
        Shape::Box(rect, radii) if strokes.uniform().is_none() => {
            let ring = ring(rect, radii, strokes)?;
            if !dashed {
                return plain(Line::Area(ring, FillRule::EvenOdd));
            }
            // Dashes run along the middle of all four edges and are cut to each one's width.
            let shift: [f32; 4] = {
                let (outset, inset) = (strokes.outset(), strokes.inset());
                std::array::from_fn(|i| (outset[i] - inset[i]) / 2.)
            };
            let line = edges(rect, geometry::corner(rect, radii), shift)?;
            let pen = Stroke {
                line_cap: LineCap::Butt,
                ..pen(strokes, strokes.widest() * 2.)
            };
            Some(Trace {
                line: Line::Stroke(Cow::Owned(line), pen),
                clip: Some(Clip {
                    path: ring,
                    rule: FillRule::EvenOdd,
                    inside: true,
                }),
            })
        }
        Shape::Box(_, radii) if radii.is_smooth() => along(shape),
        Shape::Box(..) | Shape::Ellipse(_) => {
            let width = strokes.widest();
            let inside = strokes.align == StrokeAlign::Inside;
            if inside && shape.is_swallowed(width) {
                if partial {
                    // There is no inner border left. Sweeping the contour to the centre avoids
                    // self-intersections when a very wide pen doubles back across the shape.
                    let (path, _) = whole()?;
                    let mut pen = pen(strokes, width);
                    let part = drawn::part(&path, &mut pen, strokes, item.part_drawn()?)?;
                    return plain(Line::Area(
                        drawn::sectors(&part, item.frame())?,
                        FillRule::Winding,
                    ));
                }
                let (path, rule) = whole()?;
                return plain(Line::Area(path.into_owned(), rule));
            }
            // An inner line loses corners tighter than half its width, so those are cut out.
            let tight = match shape {
                Shape::Box(rect, radii) if inside => {
                    let radii = geometry::corner(rect, radii);
                    let small = |radius: &f32| *radius > 0. && *radius < width / 2.;
                    radii.0.iter().any(small).then_some((rect, radii))
                }
                _ => None,
            };
            if let (Some((rect, radii)), false) = (tight, dashed) {
                return plain(Line::Area(ring(rect, radii, strokes)?, FillRule::EvenOdd));
            }
            let by = match strokes.align {
                StrokeAlign::Inside => -width / 2.,
                StrokeAlign::Center => 0.,
                StrokeAlign::Outside => width / 2.,
            };
            let (line, _) = style::outline(item, shape.grow(by))?;
            let clip = match tight {
                Some(_) => whole().map(|(path, rule)| Clip {
                    path: path.into_owned(),
                    rule,
                    inside: true,
                }),
                None => None,
            };
            Some(Trace {
                line: Line::Stroke(line, pen(strokes, width)),
                clip,
            })
        }
        Shape::Curves | Shape::Glyphs => along(shape),
    }
}

/// The band between the outer and inner side of a box's stroke.
fn ring(rect: Rect, radii: Radii, strokes: &Strokes) -> Option<Path> {
    let radii = geometry::corner(rect, radii);
    let outer = edges(rect, radii, strokes.outset())?;
    let Some(inner) = edges(rect, radii, strokes.inset().map(|side| -side)) else {
        return Some(outer);
    };
    let mut both = PathBuilder::new();
    both.push_path(&outer);
    both.push_path(&inner);
    both.finish()
}

/// A rounded box with each edge moved outwards by its own amount: top, right, bottom, left.
fn edges(rect: Rect, radii: Radii, by: [f32; 4]) -> Option<Path> {
    const ARC: f32 = 0.552_284_8;
    let [top, right, bottom, left] = by;
    let (x0, y0) = (rect.x - left, rect.y - top);
    let (x1, y1) = (rect.x + rect.width + right, rect.y + rect.height + bottom);
    if x1 <= x0 || y1 <= y0 {
        return None;
    }
    let corner = |index: usize, x: f32, y: f32| {
        let radius = radii.0[index];
        if radius > 0. && radius + x > 0. && radius + y > 0. {
            (radius + x, radius + y)
        } else {
            (0., 0.)
        }
    };
    let (ax, ay) = corner(0, left, top);
    let (bx, by) = corner(1, right, top);
    let (cx, cy) = corner(2, right, bottom);
    let (dx, dy) = corner(3, left, bottom);
    let area = Rect {
        x: x0,
        y: y0,
        width: x1 - x0,
        height: y1 - y0,
    };
    let sizes = [[ax, ay], [bx, by], [cx, cy], [dx, dy]];
    if let Some(smooth) = ink_paths::smooth_box(area, sizes, radii.1) {
        return geometry::path(&smooth);
    }
    let k = |radius: f32| radius * (1. - ARC);
    let mut path = PathBuilder::new();
    path.move_to(x0 + ax, y0);
    path.line_to(x1 - bx, y0);
    if bx > 0. {
        path.cubic_to(x1 - k(bx), y0, x1, y0 + k(by), x1, y0 + by);
    }
    path.line_to(x1, y1 - cy);
    if cx > 0. {
        path.cubic_to(x1, y1 - k(cy), x1 - k(cx), y1, x1 - cx, y1);
    }
    path.line_to(x0 + dx, y1);
    if dx > 0. {
        path.cubic_to(x0 + k(dx), y1, x0, y1 - k(dy), x0, y1 - dy);
    }
    path.line_to(x0, y0 + ay);
    if ax > 0. {
        path.cubic_to(x0, y0 + k(ay), x0 + k(ax), y0, x0 + ax, y0);
    }
    path.close();
    path.finish()
}

/// A stroke as an area to fill, for formats without aligned or per-edge strokes.
pub(crate) fn stroke_outline(item: &Item, strokes: &Strokes) -> Option<Outline> {
    let Trace { line, clip } = trace(item, strokes)?;
    let (path, rule) = match line {
        Line::Area(path, rule) => (path, rule),
        Line::Stroke(path, mut pen) => {
            // Curves are flattened for this many pixels per unit.
            const DETAIL: f32 = 8.;
            let dashed = match pen.dash.take() {
                Some(dash) => Cow::Owned(path.dash(&dash, DETAIL)?),
                None => path,
            };
            (dashed.stroke(&pen, DETAIL)?, FillRule::Winding)
        }
    };
    Some(Outline { path, rule, clip })
}

/// The box around a stroke with a width profile, brush, arrowheads or wiggle.
pub(super) fn art_reach(item: &Item, strokes: &Strokes) -> Option<Rect> {
    let Outline { path, clip, .. } = stroke_outline(item, strokes)?;
    let reach = geometry::from_path(&path);
    match clip.filter(|clip| clip.inside) {
        Some(clip) => geometry::intersect(reach, geometry::from_path(&clip.path)),
        None => Some(reach),
    }
}

impl Painter<'_> {
    pub(super) fn stroke(&self, canvas: &mut Canvas, item: &Item, opacity: f32) {
        let Some(strokes) = item.node.stroke_style() else {
            return;
        };
        let Some(Trace { line, clip }) = trace(item, &strokes) else {
            return;
        };
        let target = match &line {
            Line::Area(path, rule) => Target::Fill(path, *rule),
            Line::Stroke(path, pen) => Target::Stroke(path, pen),
        };
        let draw = |canvas: &mut Canvas| {
            for paint in &strokes.paints {
                self.paint(canvas, item, paint, target, opacity);
            }
        };
        match (clip, canvas.region(item.reach)) {
            (None, _) => draw(canvas),
            (Some(clip), Some(region)) => {
                clipped(
                    canvas,
                    item,
                    region,
                    (&clip.path, clip.rule, clip.inside),
                    draw,
                );
            }
            (Some(_), None) => {}
        }
    }
}
