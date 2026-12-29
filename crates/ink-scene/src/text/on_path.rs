//! Sets text along a curve.
//!
//! Lines are shaped as usual but never wrapped. Each cluster then turns as one about the middle of
//! its baseline, which sits on the curve. A cluster whose middle is past the end of an open curve
//! is left out, as in SVG. Lines after a line break run beside the first at their usual distance.
//! Marks of list items are left out.

use super::{Arranged, Block, Cluster, Fonts, Shaper, advance, clusters, pens::Pens};
use ink_model::{Node, Rect, TextAlign, TextPath};
use ink_paths::{Spot, Track};
use parley::{FontData, PositionedLayoutItem};
use std::sync::Arc;
use tiny_skia::Transform;

/// A cluster on a curve, for a caller that sets the glyphs itself.
pub(crate) struct Turned {
    pub font: FontData,
    pub size: f32,
    /// Its `x` is where it was on the straight line.
    pub cluster: Cluster,
    /// From the start of the cluster's baseline to the layer's own space.
    pub place: Transform,
}

fn track(node: &Node, local: Rect) -> Option<(Track, TextPath)> {
    let style = node.text_path()?;
    let guide = ink_paths::guide(node, local.width, local.height)?;
    Some((Track::new(&guide, style.flip)?, style))
}

impl Fonts {
    /// The text of a layer at its size after layout.
    pub(crate) fn place(&self, node: &Node, local: Rect) -> Arc<Block> {
        match track(node, local) {
            Some((track, style)) => {
                let block = self.shaper().follow(node, &track, style, local, |_| {});
                Arc::new(block)
            }
            None => self.shape(node, crate::wrap(node, local), Some(local.height)),
        }
    }

    /// The clusters that [`Self::place`] draws along a path, or `None` for other text.
    pub(crate) fn turned(&self, node: &Node, local: Rect) -> Option<Vec<Turned>> {
        let (track, style) = track(node, local)?;
        let mut clusters = vec![];
        self.shaper()
            .follow(node, &track, style, local, |cluster| clusters.push(cluster));
        Some(clusters)
    }
}

/// What layout needs to know about text on a path. Its curve decides how large it is, so typing
/// never moves the layers around it.
pub(super) fn measure(node: &Node) -> Option<Block> {
    node.text_path()?;
    Track::new(&node.path, false)?;
    let [width, height] = match node.view_box {
        Some(_) => [node.width, node.height],
        None => {
            let bounds = ink_paths::bounds(&node.path)?;
            [bounds.x + bounds.width, bounds.y + bounds.height].map(|side| side.max(0.))
        }
    };
    Some(Block {
        width,
        height,
        ..Block::default()
    })
}

/// Moves a spot's surroundings from the origin, with the track along the x axis, to where it is.
fn turn(Spot { point, along }: Spot) -> Transform {
    Transform::from_row(along.x, along.y, -along.y, along.x, point.x, point.y)
}

/// Where a line lies on its track.
struct Course<'a> {
    track: &'a Track,
    start: f32,
    width: f32,
    rtl: bool,
}

impl<'a> Course<'a> {
    fn new(track: &'a Track, style: TextPath, align: TextAlign, width: f32, rtl: bool) -> Self {
        let length = track.length();
        let free = length - width;
        let share = match align {
            TextAlign::Left => 0.,
            TextAlign::Center => 0.5,
            TextAlign::Right => 1.,
            TextAlign::Start | TextAlign::Justify => f32::from(u8::from(rtl)),
        };
        // A line that is too long loses its end, whatever its alignment.
        let start = match (free < 0., rtl) {
            (false, _) => free * share,
            (true, false) => 0.,
            (true, true) => free,
        };
        Self {
            track,
            start: start + style.offset * length,
            width,
            rtl,
        }
    }

    /// The part of the line that has room on the track. A closed one holds a single lap.
    fn shown(&self) -> (f32, f32) {
        let length = self.track.length();
        if !self.track.is_closed() {
            let from = (-self.start).clamp(0., self.width);
            return (from, (length - self.start).clamp(from, self.width));
        }
        let shown = self.width.min(length);
        if self.rtl {
            (self.width - shown, self.width)
        } else {
            (0., shown)
        }
    }

    /// The place `x` along the line, or nothing where the track has no room for it.
    fn at(&self, x: f32) -> Option<Transform> {
        const SLACK: f32 = 0.01;
        let (from, to) = self.shown();
        // Spaces that hang past a line have no place, and need none.
        (from - SLACK..=to + SLACK)
            .contains(&x)
            .then(|| self.track.at(self.start + x.clamp(from, to)).map(turn))?
    }

    /// Corners of a bar along part of the line, `top` below the track.
    fn bar(&self, [from, to]: [f32; 2], top: f32, thickness: f32, detail: f32) -> Vec<(f32, f32)> {
        const MOST: f32 = 2048.;
        let shown = self.shown();
        let (from, to) = (from.max(shown.0), to.min(shown.1));
        if to <= from {
            return vec![];
        }
        let steps = ((to - from) / detail).ceil().clamp(1., MOST) as usize;
        let spots: Vec<_> = (0..=steps)
            .filter_map(|step| self.at(from + (to - from) * step as f32 / steps as f32))
            .collect();
        let edge = |turn: &Transform, y: f32| (turn.kx * y + turn.tx, turn.sy * y + turn.ty);
        let above = spots.iter().map(|turn| edge(turn, top));
        let below = spots.iter().rev().map(|turn| edge(turn, top + thickness));
        above.chain(below).collect()
    }
}

impl Shaper {
    /// `seen` gets every cluster that has room on the track.
    fn follow(
        &mut self,
        node: &Node,
        track: &Track,
        style: TextPath,
        local: Rect,
        mut seen: impl FnMut(Turned),
    ) -> Block {
        // Editors and exports that need lines get them as they were before they were bent.
        let lines = self.shape(node, None, None).lines.clone();
        let Arranged { styles, parts, .. } = self.arrange(node, None, None);
        let mut pens = Pens::new(styles.is_tinted(), styles.table.len() > 1);
        let apart = styles.is_decorated_apart();
        let mut first = None;
        let mut cut = 0_f32;
        for part in &parts {
            let rtl = part.layout.is_rtl();
            for (line, natural) in part.layout.lines().zip(&part.natural) {
                let metrics = *line.metrics();
                let baseline = part.at.1 + metrics.baseline;
                let down = baseline - *first.get_or_insert(baseline) - style.lift;
                let hanging = metrics.hanging_advance;
                let left = metrics.offset + if rtl { hanging } else { 0. };
                let width = (metrics.advance - hanging + advance(&line) - natural).max(0.);
                let course = Course::new(track, style, node.typography.align, width, rtl);
                let mut last = None;
                let mut waiting = vec![].into_iter().peekable();
                let mut bars = vec![];
                pens.begin_line();
                for item in line.items() {
                    let PositionedLayoutItem::GlyphRun(glyphs) = item else {
                        continue;
                    };
                    let run = glyphs.run();
                    let start = glyphs.offset() - left;
                    let own = &styles.table[usize::from(glyphs.style().brush)];
                    if apart || last.is_none() {
                        let span = if apart {
                            [start, start + glyphs.advance()]
                        } else {
                            [0., width]
                        };
                        let (font, size) = (*run.font_metrics(), run.font_size());
                        let mut bar = |offset: f32, thickness: f32| {
                            let thickness = if thickness > 0. {
                                thickness
                            } else {
                                size / 16.
                            };
                            let bar = course.bar(span, down - offset, thickness, size / 8.);
                            bars.push((bar, own.color));
                        };
                        if own.underline {
                            bar(font.underline_offset, font.underline_size);
                        }
                        if own.strikethrough {
                            bar(font.strikethrough_offset, font.strikethrough_size);
                        }
                    }
                    // Colors cut a run into several of these, which all lead back to it.
                    if last.replace(run.index()) != Some(run.index()) {
                        waiting = clusters(run, start).into_iter().peekable();
                    }
                    let end = start + glyphs.advance() + 0.01;
                    let mut placed = vec![];
                    while let Some(mut cluster) =
                        waiting.next_if(|next| next.x + next.width / 2. <= end)
                    {
                        let middle = cluster.x + cluster.width / 2.;
                        let Some(turn) = course.at(middle) else {
                            continue;
                        };
                        let mut x = cluster.x - middle;
                        for glyph in &cluster.glyphs {
                            let to = turn.pre_translate(x + glyph.x, down + glyph.y);
                            placed.push((glyph.id, to));
                            x += glyph.advance;
                        }
                        cluster.text.start += part.range.start;
                        cluster.text.end += part.range.start;
                        seen(Turned {
                            font: run.font().clone(),
                            size: run.font_size(),
                            place: turn.pre_translate(cluster.x - middle, down),
                            cluster,
                        });
                    }
                    pens.glyphs(run, &placed, own);
                }
                // They wind like the glyphs they cross, so those come first.
                for (corners, color) in bars {
                    pens.polygon(corners, color);
                }
                let (from, to) = course.shown();
                cut = cut.max(width - (to - from));
            }
        }
        let drawn = pens.finish();
        Block {
            // What has no room on the curve counts as overflow.
            width: local.width + cut,
            height: local.height,
            lines,
            outline: drawn.outline,
            plain: drawn.plain,
            tints: drawn.tints,
            contrast_runs: drawn.contrast_runs,
            unpainted: drawn.unpainted,
            missing: drawn.missing,
        }
    }
}
