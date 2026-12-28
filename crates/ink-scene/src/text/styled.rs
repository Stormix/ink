//! Turns the styles of a text layer into what Parley shapes.

use ink_model::{Node, SpanStyle, families};
use parley::{
    FontContext, FontFamily, FontFamilyName, FontFeature, FontFeatures, FontStyle, FontVariation,
    FontVariations, FontWeight, FontWidth, GenericFamily, Layout, LayoutContext, LineHeight,
    OverflowWrap, TextStyle, fontique::Blob, setting::Tag,
};
use skrifa::{FontRef, raw::TableProvider};
use std::{
    borrow::Cow,
    collections::{BTreeMap, HashMap},
    ops::Range,
};

/// The size of drawn small capitals next to full ones, as in Chromium.
const SMALL_CAPS: f32 = 0.7;

/// Glyphs carry the place of their style in `Styles::table`.
pub(super) type Brush = u16;

pub(super) struct Styles<'a> {
    /// What to shape. Every byte stands for the same byte of the layer's text, also where capitals
    /// take the place of lowercase letters.
    text: Cow<'a, str>,
    /// The layer's own style comes first.
    pub table: Vec<SpanStyle<'a>>,
    /// Covers the text in order.
    runs: Vec<(Range<usize>, Brush)>,
    segments: Vec<(Range<usize>, SpanStyle<'a>)>,
    line_height: Option<f32>,
}

impl<'a> Styles<'a> {
    /// `has_small_caps` tells whether the font of a style has its own.
    pub fn of(node: &'a Node, mut has_small_caps: impl FnMut(&SpanStyle) -> bool) -> Self {
        let segments = node.segments();
        let mut styles = Self {
            text: Cow::Borrowed(&node.text),
            table: vec![node.text_style()],
            runs: vec![],
            line_height: node.typography.line_height,
            segments: vec![],
        };
        for (range, style) in &segments {
            if style.small_caps && !has_small_caps(style) {
                styles.draw_small_caps(range.clone(), style);
            } else {
                let brush = styles.add(style.clone());
                styles.runs.push((range.clone(), brush));
            }
        }
        styles.segments = segments;
        styles
    }

    fn add(&mut self, style: SpanStyle<'a>) -> Brush {
        if self.table[0] == style {
            return 0;
        }
        self.table.push(style);
        // Every span adds at most two segments of two styles, which stays far below the limit.
        (self.table.len() - 1) as Brush
    }

    fn draw_small_caps(&mut self, range: Range<usize>, style: &SpanStyle<'a>) {
        let full = SpanStyle {
            small_caps: false,
            ..style.clone()
        };
        let small = SpanStyle {
            size: style.size * SMALL_CAPS,
            ..full.clone()
        };
        let brushes = [self.add(full), self.add(small)];
        let mut capitals = String::with_capacity(range.len());
        let mut last = None;
        for (at, char) in self.text[range.clone()].char_indices() {
            let capital = capital(char);
            capitals.push(capital.unwrap_or(char));
            let brush = brushes[usize::from(capital.is_some())];
            let start = range.start + at;
            let end = start + char.len_utf8();
            match self.runs.last_mut() {
                Some((run, _)) if last == Some(brush) => run.end = end,
                _ => self.runs.push((start..end, brush)),
            }
            last = Some(brush);
        }
        self.text.to_mut().replace_range(range, &capitals);
    }

    /// The style the text has at a byte, or the layer's own at the end.
    pub fn at(&self, byte: usize) -> &SpanStyle<'a> {
        let after = self.segments.partition_point(|(run, _)| run.end <= byte);
        let segment = self.segments.get(after);
        segment.map_or(&self.table[0], |(_, style)| style)
    }

    /// Whether some characters have a color of their own.
    pub fn is_tinted(&self) -> bool {
        self.table.iter().any(|style| style.color.is_some())
    }

    /// Whether one line through the whole text would be wrong somewhere.
    pub fn is_decorated_apart(&self) -> bool {
        let decoration = |style: &SpanStyle<'a>| (style.underline, style.strikethrough);
        let own = decoration(&self.table[0]);
        self.table
            .iter()
            .any(|style| decoration(style) != own || style.color.is_some())
    }

    /// Shapes part of the text, without breaking it into lines.
    pub fn layout(
        &self,
        fonts: &mut FontContext,
        layouts: &mut LayoutContext<Brush>,
        range: Range<usize>,
    ) -> Layout<Brush> {
        let text = &self.text[range.clone()];
        let mut builder = layouts.style_run_builder(fonts, text, 1., false);
        // The layer's style sets the least height of every line, so it is always there.
        let own = builder.push_style(shaped(&self.table[0], self.line_height, 0));
        let mut known = HashMap::from([(0, own)]);
        let first = self.runs.partition_point(|(run, _)| run.end <= range.start);
        for (run, brush) in &self.runs[first..] {
            if run.start >= range.end {
                break;
            }
            let index = *known.entry(*brush).or_insert_with(|| {
                let style = &self.table[usize::from(*brush)];
                builder.push_style(shaped(style, self.line_height, *brush))
            });
            let start = run.start.max(range.start) - range.start;
            let end = run.end.min(range.end) - range.start;
            builder.push_style_run(index, start..end);
        }
        builder.build(text)
    }

    /// Shapes what stands in front of a list item, in the style of the item's first character.
    pub fn label(
        &self,
        fonts: &mut FontContext,
        layouts: &mut LayoutContext<Brush>,
        at: usize,
        label: &str,
    ) -> Layout<Brush> {
        let mut builder = layouts.style_run_builder(fonts, label, 1., false);
        let style = SpanStyle {
            small_caps: false,
            ..self.at(at).clone()
        };
        let index = builder.push_style(shaped(&style, self.line_height, 0));
        builder.push_style_run(index, 0..label.len());
        let mut layout = builder.build(label);
        layout.break_all_lines(None);
        layout
    }
}

/// The capital of a lowercase letter, if it takes as many bytes.
fn capital(char: char) -> Option<char> {
    let mut capitals = char.to_uppercase();
    let capital = capitals.next()?;
    let alone = capitals.next().is_none();
    (alone && capital != char && capital.len_utf8() == char.len_utf8()).then_some(capital)
}

fn shaped<'s>(
    style: &'s SpanStyle<'_>,
    line_height: Option<f32>,
    brush: Brush,
) -> TextStyle<'s, 'static, Brush> {
    let mut names: Vec<_> = families(style.family)
        .map(|name| match GenericFamily::parse(name) {
            Some(generic) => FontFamilyName::Generic(generic),
            None => FontFamilyName::Named(Cow::Borrowed(name)),
        })
        .collect();
    names.push(FontFamilyName::Generic(GenericFamily::SansSerif));

    let mut features = BTreeMap::new();
    if style.letter_spacing != 0. {
        // Joined letters cannot be spaced apart, so browsers turn them off here too.
        features.extend([(*b"liga", 0), (*b"clig", 0)]);
    }
    if style.small_caps {
        features.insert(*b"smcp", 1);
    }
    features.extend(tagged(&style.features));
    let features: Vec<_> = features
        .into_iter()
        .map(|(tag, value)| FontFeature::new(Tag::from_bytes(tag), value))
        .collect();
    let axes: Vec<_> = tagged(&style.axes)
        .map(|(tag, value)| FontVariation::new(Tag::from_bytes(tag), value))
        .collect();

    TextStyle {
        font_family: FontFamily::List(names.into()),
        font_size: style.size.max(0.01),
        font_weight: FontWeight::new(f32::from(style.weight)),
        font_style: slope(style),
        font_variations: FontVariations::List(axes.into()),
        font_features: FontFeatures::List(features.into()),
        letter_spacing: style.letter_spacing,
        line_height: line_height.map_or_else(LineHeight::default, LineHeight::FontSizeRelative),
        overflow_wrap: OverflowWrap::Anywhere,
        brush,
        ..TextStyle::default()
    }
}

fn slope(style: &SpanStyle) -> FontStyle {
    if style.italic {
        FontStyle::Italic
    } else {
        FontStyle::Normal
    }
}

fn tagged<T: Copy>(values: &BTreeMap<&str, T>) -> impl Iterator<Item = ([u8; 4], T)> {
    values
        .iter()
        .filter_map(|(tag, value)| Some((tag.as_bytes().try_into().ok()?, *value)))
}

/// The file of the font a style asks for first, and its place in it.
pub(super) fn face(fonts: &mut FontContext, style: &SpanStyle) -> Option<(Blob<u8>, u32)> {
    let FontContext {
        collection,
        source_cache,
        ..
    } = fonts;
    let mut names = families(style.family).chain(["sans-serif"]);
    let family = names.find_map(|name| match GenericFamily::parse(name) {
        Some(generic) => {
            let id = collection.generic_families(generic).next()?;
            collection.family(id)
        }
        None => collection.family_by_name(name),
    })?;
    let weight = FontWeight::new(f32::from(style.weight));
    let font = family.match_font(FontWidth::default(), slope(style), weight, true)?;
    Some((font.load(Some(source_cache))?, font.index()))
}

/// Whether that font has small capitals.
pub(super) fn has_small_caps(fonts: &mut FontContext, style: &SpanStyle) -> bool {
    let Some((data, index)) = face(fonts, style) else {
        return false;
    };
    let font = FontRef::from_index(data.as_ref(), index);
    let list = font.and_then(|font| font.gsub()?.feature_list());
    list.is_ok_and(|list| {
        let mut records = list.feature_records().iter();
        records.any(|record| record.feature_tag() == skrifa::Tag::new(b"smcp"))
    })
}
