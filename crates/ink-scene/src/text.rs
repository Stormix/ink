//! Shapes text and finds fonts, for the editor, captures and exports alike.

mod fonts;
mod outline;

pub(crate) use fonts::name;
pub use fonts::{Face, Family, Fonts, Sample, inspect};

use ink_model::{Node, TextAlign, Typography, VerticalAlign, families};
use outline::Outline;
use parley::{
    Alignment, AlignmentOptions, FontContext, FontData, FontFamily, FontFamilyName, FontFeatures,
    FontStyle, FontWeight, GenericFamily, Glyph, Layout, LayoutContext, LineHeight, OverflowWrap,
    PositionedLayoutItem, StyleProperty,
};
use std::{
    borrow::Cow,
    collections::{HashMap, VecDeque},
    hash::{DefaultHasher, Hash, Hasher},
    ops::Range,
    sync::{Arc, Weak},
};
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
#[derive(Clone, Debug)]
pub struct Block {
    pub width: f32,
    /// Height of the lines, which can differ from the box they are aligned in.
    pub height: f32,
    pub lines: Vec<Line>,
    /// Glyphs, underlines and strikethroughs, to be filled by the nonzero rule. `None` when
    /// nothing in the text leaves a mark.
    pub outline: Option<Path>,
    /// Glyphs that exist only as color or bitmap images, which `outline` leaves out.
    pub unpainted: usize,
}

/// Glyphs in one font on one line, relative to the text box origin.
pub(crate) struct Run {
    pub font: FontData,
    pub size: f32,
    pub baseline: f32,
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
    /// Each is placed relative to where the one before it ends.
    pub glyphs: Vec<Glyph>,
}

const RECENT_BLOCKS: usize = 4096;
const RECENT_BYTES: usize = 24 * 1024 * 1024;
const LIVE_KEYS: usize = 131_072;

struct Shaper {
    fonts: FontContext,
    layouts: LayoutContext<()>,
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
            + block
                .lines
                .iter()
                .map(|line| line.text.capacity())
                .sum::<usize>()
            + block.outline.as_ref().map_or(0, |path| {
                size_of_val(path.points()) + size_of_val(path.verbs())
            });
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

    /// Wraps and aligns the text. Also returns the width of each line before it was justified, and
    /// how far down the lines start.
    fn arrange(
        &mut self,
        node: &Node,
        width: Option<f32>,
        height: Option<f32>,
    ) -> (Layout<()>, Vec<f32>, f32) {
        let kind = &node.typography;
        let mut layout = self.layout(node);
        layout.break_all_lines(width);
        let natural: Vec<f32> = layout.lines().map(|line| advance(&line)).collect();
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

        let free = height.map_or(0., |height| (height - layout.height()).max(0.));
        let shift = match kind.vertical_align {
            VerticalAlign::Top => 0.,
            VerticalAlign::Middle => free / 2.,
            VerticalAlign::Bottom => free,
        };
        (layout, natural, shift)
    }

    fn build(&mut self, node: &Node, width: Option<f32>, height: Option<f32>) -> Block {
        let text = node.text.as_str();
        let kind = &node.typography;
        let (layout, natural, shift) = self.arrange(node, width, height);
        let mut pen = Outline::new(shift);
        let mut lines = Vec::new();
        for (line, natural) in layout.lines().zip(natural) {
            let metrics = *line.metrics();
            let stretch = advance(&line) - natural;
            let mut start = f32::INFINITY;
            let mut font = None;
            pen.begin_line();
            for item in line.items() {
                let PositionedLayoutItem::GlyphRun(run) = item else {
                    continue;
                };
                start = start.min(run.offset());
                font.get_or_insert((*run.run().font_metrics(), run.run().font_size()));
                pen.run(&run);
            }
            // Parley shapes a synthetic space for empty text to give the caret a height.
            let range = if text.is_empty() {
                0..0
            } else {
                line.text_range()
            };
            let content = text[range.clone()].trim_end_matches(['\r', '\n']);
            let width = metrics.advance - metrics.hanging_advance + stretch;
            if let Some((font, size)) = font {
                // Trailing spaces hang past the line and carry no decoration.
                let left = metrics.offset
                    + if layout.is_rtl() {
                        metrics.hanging_advance
                    } else {
                        0.
                    };
                let mut rule = |offset: f32, thickness: f32| {
                    let thickness = if thickness > 0. {
                        thickness
                    } else {
                        size / 16.
                    };
                    pen.rule(left, metrics.baseline - offset, width, thickness);
                };
                if kind.underline {
                    rule(font.underline_offset, font.underline_size);
                }
                if kind.strikethrough {
                    rule(font.strikethrough_offset, font.strikethrough_size);
                }
            }
            let gaps = content
                .trim_end()
                .chars()
                .filter(|c| matches!(c, ' ' | '\u{a0}'))
                .count();
            lines.push(Line {
                range,
                text: content.to_owned(),
                x: if start.is_finite() {
                    start
                } else {
                    metrics.offset
                },
                baseline: metrics.baseline + shift,
                width,
                top: metrics.block_min_coord + shift,
                bottom: metrics.block_max_coord + shift,
                word_spacing: if gaps > 0 { stretch / gaps as f32 } else { 0. },
            });
        }
        let (outline, unpainted) = pen.finish();
        Block {
            width: layout.width(),
            height: layout.height(),
            lines,
            outline,
            unpainted,
        }
    }

    fn runs(&mut self, node: &Node, width: Option<f32>, height: Option<f32>) -> Vec<Run> {
        // The caret's synthetic space stands for no text.
        if node.text.is_empty() {
            return vec![];
        }
        let (width, height) = limits(node, width, height);
        let (layout, _, shift) = self.arrange(node, width, height);
        let mut runs = vec![];
        for line in layout.lines() {
            let metrics = *line.metrics();
            for item in line.items() {
                let PositionedLayoutItem::GlyphRun(glyphs) = item else {
                    continue;
                };
                let run = glyphs.run();
                runs.push(Run {
                    font: run.font().clone(),
                    size: run.font_size(),
                    baseline: glyphs.baseline() + shift,
                    top: metrics.block_min_coord + shift,
                    bottom: metrics.block_max_coord + shift,
                    clusters: clusters(run, glyphs.offset()),
                });
            }
        }
        runs
    }

    fn layout(&mut self, node: &Node) -> Layout<()> {
        let Typography {
            line_height,
            letter_spacing,
            italic,
            ..
        } = node.typography;
        let mut list: Vec<_> = families(&node.font_family)
            .map(|name| match GenericFamily::parse(name) {
                Some(generic) => FontFamilyName::Generic(generic),
                None => FontFamilyName::Named(Cow::Borrowed(name)),
            })
            .collect();
        list.push(FontFamilyName::Generic(GenericFamily::SansSerif));

        let mut builder =
            self.layouts
                .ranged_builder(&mut self.fonts, node.text.as_str(), 1., false);
        builder.push_default(StyleProperty::FontFamily(FontFamily::List(list.into())));
        builder.push_default(StyleProperty::FontSize(node.font_size.max(0.01)));
        builder.push_default(StyleProperty::FontWeight(FontWeight::new(f32::from(
            node.font_weight,
        ))));
        builder.push_default(StyleProperty::OverflowWrap(OverflowWrap::Anywhere));
        if italic {
            builder.push_default(StyleProperty::FontStyle(FontStyle::Italic));
        }
        if let Some(ratio) = line_height {
            builder.push_default(StyleProperty::LineHeight(LineHeight::FontSizeRelative(
                ratio,
            )));
        }
        if letter_spacing != 0. {
            builder.push_default(StyleProperty::LetterSpacing(letter_spacing));
            // Joined letters cannot be spaced apart, so browsers turn them off here too.
            builder.push_default(StyleProperty::FontFeatures(FontFeatures::from(
                "\"liga\" 0, \"clig\" 0",
            )));
        }
        builder.build(node.text.as_str())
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
fn clusters(run: &parley::Run<'_, ()>, mut x: f32) -> Vec<Cluster> {
    let mut clusters: Vec<Cluster> = vec![];
    for cluster in run.clusters() {
        let text = cluster.text_range();
        match clusters.last_mut() {
            Some(ligature) if cluster.is_ligature_continuation() => ligature.text.end = text.end,
            _ if cluster.is_hard_line_break() => {}
            _ => clusters.push(Cluster {
                text,
                x: 0.,
                width: 0.,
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

fn advance(line: &parley::Line<'_, ()>) -> f32 {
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
    } = &node.typography;
    let mut hash = DefaultHasher::new();
    node.text.hash(&mut hash);
    node.font_family.hash(&mut hash);
    node.font_weight.hash(&mut hash);
    node.font_size.to_bits().hash(&mut hash);
    line_height.map(f32::to_bits).hash(&mut hash);
    letter_spacing.to_bits().hash(&mut hash);
    (align, vertical_align, italic, underline, strikethrough).hash(&mut hash);
    width.map(f32::to_bits).hash(&mut hash);
    height.map(f32::to_bits).hash(&mut hash);
    hash.finish()
}
