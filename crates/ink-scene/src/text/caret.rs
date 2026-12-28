//! Where the caret and a selection go in text as it is drawn. Positions are bytes of the layer's
//! text, and places are relative to its box.

use super::Fonts;
use ink_model::{Node, Point, Rect};
use std::ops::Range;

/// How far a caret reaches from the baseline, in font sizes.
const ASCENT: f32 = 0.95;
const DESCENT: f32 = 0.25;

/// The places in one text layer.
#[derive(Clone, Debug, Default)]
pub struct Carets {
    lines: Vec<Line>,
}

#[derive(Clone, Debug)]
struct Line {
    /// Up to the line break, or the space the line wraps at.
    text: Range<usize>,
    /// Whether a line break ends it.
    breaks: bool,
    /// Where an empty line starts.
    x: f32,
    baseline: f32,
    top: f32,
    bottom: f32,
    /// From left to right.
    cells: Vec<Cell>,
}

/// Characters drawn together.
#[derive(Clone, Debug)]
struct Cell {
    text: Range<usize>,
    /// The bytes between its characters, with both ends.
    cuts: Vec<usize>,
    x: f32,
    width: f32,
    rtl: bool,
    size: f32,
    baseline: f32,
}

impl Cell {
    fn at(&self, byte: usize) -> Option<f32> {
        let cut = self.cuts.iter().position(|cut| *cut == byte)?;
        let share = cut as f32 / (self.cuts.len() - 1).max(1) as f32;
        let share = if self.rtl { 1. - share } else { share };
        Some(self.x + self.width * share)
    }

    fn caret(&self, x: f32) -> Rect {
        Rect {
            x,
            y: self.baseline - self.size * ASCENT,
            width: 0.,
            height: self.size * (ASCENT + DESCENT),
        }
    }
}

impl Fonts {
    /// `None` for text on a path, whose lines are bent.
    pub fn carets(&self, node: &Node, local: Rect) -> Option<Carets> {
        if node.text_path().is_some() {
            return None;
        }
        let (width, height) = (crate::wrap(node, local), Some(local.height));
        let block = self.shape(node, width, height);
        let mut lines: Vec<Line> = block
            .lines
            .iter()
            .map(|line| Line {
                text: line.range.start..line.range.start + line.text.len(),
                breaks: line.text.len() < line.range.len(),
                x: line.x,
                baseline: line.baseline,
                top: line.top,
                bottom: line.bottom,
                cells: vec![],
            })
            .collect();
        for run in self.runs(node, width, height) {
            let Some(line) = lines.get_mut(run.line) else {
                continue;
            };
            for cluster in run.clusters {
                let text = cluster.text;
                // Only letters drawn as one shape have places inside it. Accents move with theirs.
                let inside = node.text[text.clone()].char_indices().skip(1);
                let inside = inside.map(|(at, _)| text.start + at);
                let inside: Vec<_> = inside.filter(|_| cluster.ligature).collect();
                line.cells.push(Cell {
                    cuts: [vec![text.start], inside, vec![text.end]].concat(),
                    text,
                    x: cluster.x,
                    width: cluster.width,
                    rtl: run.rtl,
                    size: run.size,
                    baseline: run.baseline,
                });
            }
        }
        Some(Carets { lines })
    }
}

impl Carets {
    fn line(&self, byte: usize) -> usize {
        let after = self.lines.partition_point(|line| line.text.start <= byte);
        after.saturating_sub(1)
    }

    /// The caret in front of a byte. It has no width, and is as tall as the text before it.
    pub fn at(&self, byte: usize, size: f32) -> Rect {
        let Some(line) = self.lines.get(self.line(byte)) else {
            return Rect {
                height: size * (ASCENT + DESCENT),
                ..Rect::default()
            };
        };
        let ends = |cell: &&Cell| cell.text.start < byte && byte <= cell.text.end;
        let before = line.cells.iter().find(ends);
        let after = || line.cells.iter().find(|cell| cell.text.start == byte);
        if let Some((cell, x)) = before
            .or_else(after)
            .and_then(|cell| Some((cell, cell.at(byte)?)))
        {
            return cell.caret(x);
        }
        // Past the last character that shows.
        let last = line.cells.iter().max_by_key(|cell| cell.text.end);
        match last.filter(|cell| cell.text.end <= byte) {
            Some(cell) => cell.caret(cell.at(cell.text.end).unwrap_or(cell.x)),
            None => Rect {
                x: line.x,
                y: line.baseline - size * ASCENT,
                width: 0.,
                height: size * (ASCENT + DESCENT),
            },
        }
    }

    /// The byte closest to a point.
    pub fn nearest(&self, point: Point) -> usize {
        let below = self.lines.partition_point(|line| line.bottom <= point.y);
        let index = below.min(self.lines.len().saturating_sub(1));
        self.nearest_in(index, point.x)
    }

    fn nearest_in(&self, index: usize, x: f32) -> usize {
        let Some(line) = self.lines.get(index) else {
            return 0;
        };
        // The end of a wrapped line is also the start of the next, where the caret would show.
        let wraps = !line.breaks && index + 1 < self.lines.len();
        let places = line.cells.iter().flat_map(|cell| {
            let places = cell.cuts.iter();
            places.filter_map(move |cut| Some((*cut, cell.at(*cut)?)))
        });
        places
            .filter(|(byte, _)| !wraps || *byte < line.text.end)
            .min_by(|(_, a), (_, b)| (a - x).abs().total_cmp(&(b - x).abs()))
            .map_or(line.text.start, |(byte, _)| byte)
    }

    /// The byte a line above or below, closest to `x`. Past the first and last lines it is the
    /// start or end of the text.
    pub fn beside(&self, byte: usize, down: bool, x: f32) -> usize {
        let index = self.line(byte);
        match (index.checked_sub(1), down) {
            (_, true) if index + 1 < self.lines.len() => self.nearest_in(index + 1, x),
            (_, true) => self.lines.last().map_or(0, |line| line.text.end),
            (Some(above), false) => self.nearest_in(above, x),
            (None, false) => 0,
        }
    }

    /// Where the line around a byte starts and ends.
    pub fn edges(&self, byte: usize) -> Range<usize> {
        let line = self.lines.get(self.line(byte));
        line.map_or(0..0, |line| line.text.clone())
    }

    /// What a selection covers, line by line.
    pub fn cover(&self, part: &Range<usize>) -> Vec<Rect> {
        let mut out: Vec<Rect> = vec![];
        for line in &self.lines {
            let height = line.bottom - line.top;
            let mut add = |x: f32, width: f32| match out.last_mut() {
                Some(last) if last.y == line.top && (last.x + last.width - x).abs() < 0.5 => {
                    last.width = x + width - last.x;
                }
                _ => out.push(Rect {
                    x,
                    y: line.top,
                    width,
                    height,
                }),
            };
            for cell in &line.cells {
                let inside = |cut: &&usize| part.start <= **cut && **cut <= part.end;
                let mut cuts = cell.cuts.iter().filter(inside);
                let (Some(first), Some(last)) = (cuts.next(), cuts.next_back()) else {
                    continue;
                };
                if let (Some(a), Some(b)) = (cell.at(*first), cell.at(*last)) {
                    add(a.min(b), (a - b).abs());
                }
            }
            // A selected line break shows, also on a line with nothing else.
            if line.breaks && part.start <= line.text.end && line.text.end < part.end {
                let end = self.at(line.text.end, height);
                add(end.x, height * 0.2);
            }
        }
        out
    }
}
