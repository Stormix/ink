//! Shapes text and finds fonts, for the editor, captures and exports alike.

mod caret;
mod fonts;
mod on_path;
mod opentype;
mod outline;
mod pens;
mod styled;

pub use caret::Carets;
pub(crate) use fonts::name;
pub use fonts::{Face, Family, FontSource, Fonts, MAX_FONT_BYTES, Sample, decode_font, inspect};
pub(crate) use on_path::Turned;
pub use opentype::{Axis, FaceMetrics};

use ink_model::{Node, Paragraph, SpanStyle, TextAlign, Typography, VerticalAlign};
use parley::{
    Alignment, AlignmentOptions, FontContext, FontData, Glyph, Layout, LayoutContext,
    PositionedLayoutItem,
};
use pens::Pens;
use std::{
    collections::{HashMap, VecDeque},
    hash::{DefaultHasher, Hash, Hasher},
    ops::Range,
    sync::{Arc, Weak},
};
use styled::{Brush, Styles, has_small_caps};
use tiny_skia::Path;

#[derive(Clone, Debug)]
pub struct Line {
    /// Bytes of the layer's text, including the line break or space it ends at.
    pub range: Range<usize>,
    pub text: String,
    pub x: f32,
    pub baseline: f32,
    pub width: f32,
    pub top: f32,
    pub bottom: f32,
    /// Extra width of each space on a justified line.
    pub word_spacing: f32,
}

/// Shaped, wrapped and aligned text. Coordinates are relative to the text box origin.
#[derive(Clone, Debug, Default)]
pub struct Block {
    pub width: f32,
    /// Height of the lines, which can differ from the box they are aligned in.
    pub height: f32,
    pub lines: Vec<Line>,
    /// Glyphs, underlines and strikethroughs, to be filled by the nonzero rule. `None` when
    /// nothing in the text leaves a mark.
    pub outline: Option<Path>,
    /// The part of `outline` that takes the layer's fills when `tints` has the rest.
    plain: Option<Path>,
    /// The parts of `outline` with a color of their own.
    pub tints: Vec<Tint>,
    /// Marks from the actual shaped runs, before decorations. Plain text needs only the full path.
    pub(crate) contrast_runs: Vec<ContrastRun>,
    /// Glyphs that exist only as color or bitmap images, which `outline` leaves out.
    pub unpainted: usize,
    /// Missing after shaping, including fallback to other families.
    pub missing: usize,
}

/// Bound the number of separate renders per text and moment.
pub(crate) const MAX_CONTRAST_RUNS: usize = 64;

#[derive(Clone, Debug)]
pub(crate) struct ContrastRun {
    pub size: f32,
    pub weight: u16,
    pub outline: Path,
}

/// Text that a span gives its own color, with the lines through it.
#[derive(Clone, Debug)]
pub struct Tint {
    pub color: String,
    pub outline: Path,
}

impl Block {
    /// SVG path data for the shaped glyphs and decorations in text-box coordinates.
    pub fn outline_svg(&self) -> Option<String> {
        self.outline.as_ref().map(crate::svg::path_data)
    }

    /// What the layer's fills paint.
    pub fn filled(&self) -> Option<&Path> {
        if self.tints.is_empty() {
            self.outline.as_ref()
        } else {
            self.plain.as_ref()
        }
    }
}

/// Glyphs in one font on one line, relative to the text box origin.
pub(crate) struct Run {
    pub font: FontData,
    pub size: f32,
    pub baseline: f32,
    /// Its line's place in `Block::lines`.
    pub line: usize,
    pub rtl: bool,
    /// Edges of the line.
    pub top: f32,
    pub bottom: f32,
    /// From left to right.
    pub clusters: Vec<Cluster>,
}

/// Glyphs that stand for a piece of text together, such as a letter with its accents.
pub(crate) struct Cluster {
    /// Bytes of the layer's text.
    pub text: Range<usize>,
    pub x: f32,
    pub width: f32,
    /// Letters drawn as one shape.
    pub ligature: bool,
    /// Each is placed relative to where the one before it ends.
    pub glyphs: Vec<Glyph>,
}

const RECENT_BLOCKS: usize = 4096;
const RECENT_BYTES: usize = 24 * 1024 * 1024;
const LIVE_KEYS: usize = 131_072;

/// How far each level of a list is indented, and the space after its marks, in font sizes.
const LIST_INDENT: f32 = 1.5;
const LABEL_GAP: f32 = 0.5;

/// Text laid out at once: all of it, or one paragraph where lists or spacing set them apart.
struct Part {
    layout: Layout<Brush>,
    /// The width of each line before it was justified.
    natural: Vec<f32>,
    /// Bytes of the layer's text.
    range: Range<usize>,
    /// Where the next part starts, after a line break.
    next: usize,
    /// Added to every position in `layout`.
    at: (f32, f32),
    /// What marks a list item, and where it goes.
    label: Option<(Layout<Brush>, (f32, f32))>,
}

struct Arranged<'a> {
    styles: Styles<'a>,
    parts: Vec<Part>,
    width: f32,
    height: f32,
}

struct Shaper {
    fonts: FontContext,
    layouts: LayoutContext<Brush>,
    /// Whether the font of a family, weight and slope has small capitals.
    small_caps: HashMap<(String, u16, bool), bool>,
    // A scene already owns the text it draws. Reuse those blocks across revisions
    // even if a large page has cycled through the cache of recently measured text.
    blocks: HashMap<u64, Weak<Block>>,
    recent: VecDeque<(u64, Arc<Block>, usize)>,
    bytes: usize,
}

impl Shaper {
    fn new(fonts: FontContext) -> Self {
        Self {
            fonts,
            layouts: LayoutContext::new(),
            small_caps: HashMap::new(),
            blocks: HashMap::new(),
            recent: VecDeque::new(),
            bytes: 0,
        }
    }

    fn shape(&mut self, node: &Node, width: Option<f32>, height: Option<f32>) -> Arc<Block> {
        let (width, height) = limits(node, width, height);
        let key = key(node, width, height);
        if let Some(block) = self.blocks.get(&key).and_then(Weak::upgrade) {
            return block;
        }
        let block = Arc::new(self.build(node, width, height));
        if self.blocks.len() >= LIVE_KEYS {
            self.blocks.retain(|_, block| block.strong_count() > 0);
            if self.blocks.len() > LIVE_KEYS * 3 / 4 {
                self.blocks.clear();
            }
        }
        self.blocks.insert(key, Arc::downgrade(&block));
        let bytes = size_of::<Block>()
            + block.lines.capacity() * size_of::<Line>()
            + block.contrast_runs.capacity() * size_of::<ContrastRun>()
            + block
                .lines
                .iter()
                .map(|line| line.text.capacity())
                .sum::<usize>()
            + block
                .outline
                .iter()
                .chain(&block.plain)
                .chain(block.tints.iter().map(|tint| &tint.outline))
                .chain(block.contrast_runs.iter().map(|run| &run.outline))
                .map(|path| size_of_val(path.points()) + size_of_val(path.verbs()))
                .sum::<usize>();
        if bytes <= RECENT_BYTES {
            self.recent.push_back((key, block.clone(), bytes));
            self.bytes += bytes;
            while self.recent.len() > RECENT_BLOCKS || self.bytes > RECENT_BYTES {
                let (old_key, old, removed) = self.recent.pop_front().unwrap();
                if Arc::strong_count(&old) == 1
                    && self
                        .blocks
                        .get(&old_key)
                        .is_some_and(|entry| entry.as_ptr() == Arc::as_ptr(&old))
                {
                    self.blocks.remove(&old_key);
                }
                self.bytes -= removed;
            }
        }
        block
    }

    /// Wraps, aligns and stacks the text.
    fn arrange<'a>(
        &mut self,
        node: &'a Node,
        width: Option<f32>,
        height: Option<f32>,
    ) -> Arranged<'a> {
        let kind = &node.typography;
        let styles = Styles::of(node, |style| self.has_small_caps(style));
        let apart = kind.paragraph_spacing > 0. && node.text.contains('\n');
        let paragraphs = if apart || !kind.lists.is_empty() {
            node.paragraphs()
        } else {
            vec![Paragraph {
                range: 0..node.text.len(),
                next: node.text.len(),
                item: None,
            }]
        };
        let (labels, indents) = self.labels(node, &styles, &paragraphs);
        let mut parts = vec![];
        let mut full = 0_f32;
        for ((paragraph, label), indent) in paragraphs.into_iter().zip(labels).zip(&indents) {
            let (fonts, layouts) = (&mut self.fonts, &mut self.layouts);
            let mut layout = styles.layout(fonts, layouts, paragraph.range.clone());
            layout.break_all_lines(width.map(|width| (width - indent).max(0.)));
            full = full.max(indent + layout.width());
            parts.push(Part {
                layout,
                natural: vec![],
                range: paragraph.range,
                next: paragraph.next,
                at: (0., 0.),
                label: label.map(|label| (label, (0., 0.))),
            });
        }

        let several = parts.len() > 1 || !kind.lists.is_empty();
        let mut bottom = 0.;
        for (index, (part, indent)) in parts.iter_mut().zip(indents).enumerate() {
            let layout = &mut part.layout;
            if several && width.is_none() {
                // Paragraphs line up with the longest one. The slack keeps rounding from wrapping
                // that one.
                layout.break_all_lines(Some(full - indent + 0.01));
            }
            part.natural = layout.lines().map(|line| advance(&line)).collect();
            layout.align(
                match kind.align {
                    TextAlign::Start => Alignment::Start,
                    TextAlign::Left => Alignment::Left,
                    TextAlign::Center => Alignment::Center,
                    TextAlign::Right => Alignment::Right,
                    TextAlign::Justify => Alignment::Justify,
                },
                AlignmentOptions::default(),
            );
            if index > 0 {
                bottom += kind.paragraph_spacing;
            }
            let is_rtl = layout.is_rtl();
            part.at = (if is_rtl { 0. } else { indent }, bottom);
            if let Some((label, at)) = &mut part.label
                && let (Some(line), Some(own)) = (layout.lines().next(), label.lines().next())
            {
                let (line, own) = (*line.metrics(), *own.metrics());
                let gap = node.font_size * LABEL_GAP;
                let x = if is_rtl {
                    line.offset + line.advance + gap
                } else {
                    line.offset - gap - own.advance
                };
                *at = (part.at.0 + x, bottom + line.baseline - own.baseline);
            }
            bottom += layout.height();
        }

        let free = height.map_or(0., |height| (height - bottom).max(0.));
        let shift = match kind.vertical_align {
            VerticalAlign::Top => 0.,
            VerticalAlign::Middle => free / 2.,
            VerticalAlign::Bottom => free,
        };
        for part in &mut parts {
            part.at.1 += shift;
            if let Some((_, at)) = &mut part.label {
                at.1 += shift;
            }
        }
        Arranged {
            styles,
            parts,
            width: full,
            height: bottom,
        }
    }

    /// What marks each paragraph, and how far its text is indented. The items of a list share an
    /// indent that has room for the widest mark.
    fn labels(
        &mut self,
        node: &Node,
        styles: &Styles,
        paragraphs: &[Paragraph],
    ) -> (Vec<Option<Layout<Brush>>>, Vec<f32>) {
        let lists = &node.typography.lists;
        let mut widest = vec![0_f32; lists.len()];
        let labels: Vec<_> = paragraphs
            .iter()
            .map(|paragraph| {
                let item = paragraph.item.as_ref()?;
                let (fonts, layouts) = (&mut self.fonts, &mut self.layouts);
                let label = styles.label(fonts, layouts, paragraph.range.start, &item.label);
                widest[item.list] = widest[item.list].max(label.full_width());
                Some(label)
            })
            .collect();
        let step = node.font_size * LIST_INDENT;
        let indent = |paragraph: &Paragraph| {
            let Some(item) = &paragraph.item else {
                return 0.;
            };
            let list = &lists[item.list];
            list.indent.unwrap_or_else(|| {
                let room = widest[item.list] + node.font_size * LABEL_GAP;
                f32::from(list.level) * step + room.max(step)
            })
        };
        let indents = paragraphs.iter().map(indent).collect();
        (labels, indents)
    }

    fn has_small_caps(&mut self, style: &SpanStyle) -> bool {
        let key = (style.family.to_owned(), style.weight, style.italic);
        if let Some(known) = self.small_caps.get(&key) {
            return *known;
        }
        let has = has_small_caps(&mut self.fonts, style);
        self.small_caps.insert(key, has);
        has
    }

    fn build(&mut self, node: &Node, width: Option<f32>, height: Option<f32>) -> Block {
        let Arranged {
            styles,
            parts,
            width,
            height,
        } = self.arrange(node, width, height);
        let mut pens = Pens::new(styles.is_tinted(), styles.table.len() > 1);
        let mut lines = Vec::new();
        for part in &parts {
            for (index, (line, natural)) in part.layout.lines().zip(&part.natural).enumerate() {
                pens.begin_line();
                if index == 0
                    && let Some((label, at)) = &part.label
                {
                    let style = styles.at(part.range.start);
                    for item in label.lines().flat_map(|line| line.items()) {
                        if let PositionedLayoutItem::GlyphRun(run) = item {
                            pens.run(&run, *at, style);
                        }
                    }
                }
                let last = index + 1 == part.layout.len();
                lines.push(draw(node, &styles, part, &line, *natural, last, &mut pens));
            }
        }
        let drawn = pens.finish();
        Block {
            width,
            height,
            lines,
            outline: drawn.outline,
            plain: drawn.plain,
            tints: drawn.tints,
            contrast_runs: drawn.contrast_runs,
            unpainted: drawn.unpainted,
            missing: drawn.missing,
        }
    }

    /// Marks of list items are not part of the layer's text, so they are left out.
    fn runs(&mut self, node: &Node, width: Option<f32>, height: Option<f32>) -> Vec<Run> {
        let (width, height) = limits(node, width, height);
        let arranged = self.arrange(node, width, height);
        let mut runs = vec![];
        let mut above = 0;
        for part in &arranged.parts {
            let first = above;
            above += part.layout.len();
            // The caret's synthetic space stands for no text.
            if part.range.is_empty() {
                continue;
            }
            let (x, y) = part.at;
            for (index, line) in part.layout.lines().enumerate() {
                let metrics = *line.metrics();
                let mut last = None;
                for item in line.items() {
                    let PositionedLayoutItem::GlyphRun(glyphs) = item else {
                        continue;
                    };
                    let run = glyphs.run();
                    // Colors cut a run into several of these, which all lead back to it.
                    if last.replace(run.index()) == Some(run.index()) {
                        continue;
                    }
                    let mut clusters = clusters(run, glyphs.offset() + x);
                    for cluster in &mut clusters {
                        cluster.text.start += part.range.start;
                        cluster.text.end += part.range.start;
                    }
                    runs.push(Run {
                        font: run.font().clone(),
                        size: run.font_size(),
                        baseline: glyphs.baseline() + y,
                        line: first + index,
                        rtl: run.is_rtl(),
                        top: metrics.block_min_coord + y,
                        bottom: metrics.block_max_coord + y,
                        clusters,
                    });
                }
            }
        }
        runs
    }
}

/// Draws one line of a part.
fn draw<'a>(
    node: &Node,
    styles: &Styles<'a>,
    part: &Part,
    line: &parley::Line<'_, Brush>,
    natural: f32,
    last: bool,
    pens: &mut Pens<'a>,
) -> Line {
    let (x, y) = part.at;
    let metrics = *line.metrics();
    let stretch = advance(line) - natural;
    let width = metrics.advance - metrics.hanging_advance + stretch;
    // Trailing spaces hang past the line and carry no decoration.
    let left = metrics.offset
        + if part.layout.is_rtl() {
            metrics.hanging_advance
        } else {
            0.
        };
    let apart = styles.is_decorated_apart();
    let mut start = f32::INFINITY;
    let mut rules = vec![];
    for item in line.items() {
        let PositionedLayoutItem::GlyphRun(run) = item else {
            continue;
        };
        let style = &styles.table[usize::from(run.style().brush)];
        pens.run(&run, part.at, style);
        let first = start.is_infinite();
        start = start.min(run.offset());
        let (from, to) = if apart {
            let end = run.offset() + run.advance();
            (run.offset().max(left), end.min(left + width))
        } else if first {
            (left, left + width)
        } else {
            continue;
        };
        let (font, size) = (*run.run().font_metrics(), run.run().font_size());
        let mut rule = |offset: f32, thickness: f32| {
            let thickness = if thickness > 0. {
                thickness
            } else {
                size / 16.
            };
            let at = (from + x, metrics.baseline - offset + y);
            rules.push((at, to - from, thickness, style.color));
        };
        if style.underline {
            rule(font.underline_offset, font.underline_size);
        }
        if style.strikethrough {
            rule(font.strikethrough_offset, font.strikethrough_size);
        }
    }
    // They wind like the glyphs they cross, so those come first.
    for (at, width, thickness, color) in rules {
        pens.rule(at, width, thickness, color);
    }

    // Parley shapes a synthetic space for empty text to give the caret a height.
    let mut range = if part.range.is_empty() {
        0..0
    } else {
        line.text_range()
    };
    range.start += part.range.start;
    range.end = if last {
        part.next
    } else {
        range.end + part.range.start
    };
    let content = node.text[range.clone()].trim_end_matches(['\r', '\n']);
    let gaps = content
        .trim_end()
        .chars()
        .filter(|c| matches!(c, ' ' | '\u{a0}'))
        .count();
    Line {
        text: content.to_owned(),
        range,
        x: x + if start.is_finite() {
            start
        } else {
            metrics.offset
        },
        baseline: metrics.baseline + y,
        width,
        top: metrics.block_min_coord + y,
        bottom: metrics.block_max_coord + y,
        word_spacing: if gaps > 0 { stretch / gaps as f32 } else { 0. },
    }
}

fn limits(node: &Node, width: Option<f32>, height: Option<f32>) -> (Option<f32>, Option<f32>) {
    let width = width
        .filter(|width| width.is_finite())
        .map(|width| width.max(0.));
    let height = height.filter(|_| node.typography.vertical_align != VerticalAlign::Top);
    (width, height)
}

/// The clusters of a run that starts at `x`, with each ligature as one.
fn clusters(run: &parley::Run<'_, Brush>, mut x: f32) -> Vec<Cluster> {
    let mut clusters: Vec<Cluster> = vec![];
    for cluster in run.clusters() {
        let text = cluster.text_range();
        match clusters.last_mut() {
            Some(ligature) if cluster.is_ligature_continuation() => {
                ligature.text.end = text.end;
                ligature.ligature = true;
            }
            _ if cluster.is_hard_line_break() => {}
            _ => clusters.push(Cluster {
                text,
                x: 0.,
                width: 0.,
                ligature: false,
                glyphs: cluster.glyphs().collect(),
            }),
        }
    }
    if run.is_rtl() {
        clusters.reverse();
    }
    for cluster in &mut clusters {
        cluster.x = x;
        cluster.width = cluster.glyphs.iter().map(|glyph| glyph.advance).sum();
        x += cluster.width;
    }
    clusters.retain(|cluster| !cluster.glyphs.is_empty());
    clusters
}

fn advance(line: &parley::Line<'_, Brush>) -> f32 {
    line.runs().map(|run| run.advance()).sum()
}

/// Covers everything `Shaper::build` reads.
fn key(node: &Node, width: Option<f32>, height: Option<f32>) -> u64 {
    let Typography {
        line_height,
        letter_spacing,
        align,
        vertical_align,
        italic,
        underline,
        strikethrough,
        link: _,
        small_caps,
        paragraph_spacing,
        axes,
        features,
        spans,
        lists,
    } = &node.typography;
    let mut hash = DefaultHasher::new();
    node.text.hash(&mut hash);
    node.font_family.hash(&mut hash);
    node.font_weight.hash(&mut hash);
    node.font_size.to_bits().hash(&mut hash);
    line_height.map(f32::to_bits).hash(&mut hash);
    letter_spacing.to_bits().hash(&mut hash);
    (align, vertical_align, italic, underline, strikethrough).hash(&mut hash);
    if node.typography.is_rich() {
        // Floats and maps of them have no hash of their own.
        let details = (small_caps, paragraph_spacing, axes, features, spans, lists);
        format!("{details:?}").hash(&mut hash);
    }
    width.map(f32::to_bits).hash(&mut hash);
    height.map(f32::to_bits).hash(&mut hash);
    hash.finish()
}
