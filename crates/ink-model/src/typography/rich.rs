//! Styles for part of a text, paragraphs and lists.
//!
//! Positions count UTF-16 units, as strings do in JavaScript, because scripts write them. They may
//! lie past the end of the text or inside a surrogate pair, and are moved to the nearest character
//! at or before them when read.

use super::Typography;
use crate::{Node, appearance::parse_color};
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, BTreeSet},
    ops::Range,
};

/// Values by four-letter OpenType tag.
pub type Axes = BTreeMap<String, f32>;
pub type Features = BTreeMap<String, u16>;

const MOST_ENTRIES: usize = 1024;
const MOST_TAGS: usize = 64;
const DEEPEST_LEVEL: u8 = 8;

/// What part of a text sets differently from the layer. Where spans overlap, later ones win.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct TextSpan {
    pub start: u32,
    /// The position after the last character.
    pub end: u32,
    /// Takes the place of every fill of the layer.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub color: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub font_family: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub font_size: Option<f32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub font_weight: Option<u16>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub letter_spacing: Option<f32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub italic: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub underline: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub strikethrough: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub small_caps: Option<bool>,
    /// Added to the layer's axes, tag by tag.
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub axes: Axes,
    /// Added to the layer's features, tag by tag.
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub features: Features,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ListMarker {
    #[default]
    Bullet,
    Number,
    Letter,
}

/// Makes list items of the paragraphs it touches. A later list inside another one interrupts it
/// without restarting its count, which is how lists nest.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct TextList {
    pub start: u32,
    /// `None` reaches the end of the text.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub end: Option<u32>,
    pub marker: ListMarker,
    /// How deep the list is nested, from 0.
    pub level: u8,
    /// What the first item counts from.
    pub first: u32,
    /// From the edge of the box to the text, in document units. `None` follows the font size.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub indent: Option<f32>,
}

impl Default for TextList {
    fn default() -> Self {
        Self {
            start: 0,
            end: None,
            marker: ListMarker::Bullet,
            level: 0,
            first: 1,
            indent: None,
        }
    }
}

/// Everything that decides how some characters look.
#[derive(Clone, Debug, PartialEq)]
pub struct SpanStyle<'a> {
    /// `None` takes the layer's fills.
    pub color: Option<&'a str>,
    pub family: &'a str,
    pub size: f32,
    pub weight: u16,
    pub letter_spacing: f32,
    pub italic: bool,
    pub underline: bool,
    pub strikethrough: bool,
    pub small_caps: bool,
    pub axes: BTreeMap<&'a str, f32>,
    pub features: BTreeMap<&'a str, u16>,
}

/// Text up to a line break. Ranges are in bytes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Paragraph {
    pub range: Range<usize>,
    /// Where the next paragraph starts, after the line break.
    pub next: usize,
    pub item: Option<ListItem>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ListItem {
    /// Its place in `Typography::lists`.
    pub list: usize,
    /// What stands in front of it, such as `•` or `3.`.
    pub label: String,
}

impl TextSpan {
    fn apply<'a>(&'a self, style: &mut SpanStyle<'a>) {
        if let Some(color) = &self.color {
            style.color = Some(color);
        }
        if let Some(family) = &self.font_family {
            style.family = family;
        }
        style.size = self.font_size.unwrap_or(style.size);
        style.weight = self.font_weight.unwrap_or(style.weight);
        style.letter_spacing = self.letter_spacing.unwrap_or(style.letter_spacing);
        style.italic = self.italic.unwrap_or(style.italic);
        style.underline = self.underline.unwrap_or(style.underline);
        style.strikethrough = self.strikethrough.unwrap_or(style.strikethrough);
        style.small_caps = self.small_caps.unwrap_or(style.small_caps);
        style.axes.extend(borrowed(&self.axes));
        style.features.extend(borrowed(&self.features));
    }

    fn validate(&self) -> Result<(), String> {
        if self.start >= self.end {
            return Err("a text span must end after it starts".into());
        }
        if self.color.as_deref().is_some_and(|color| {
            !color.starts_with('#')
                || !matches!(color.len(), 7 | 9)
                || !color[1..].bytes().all(|byte| byte.is_ascii_hexdigit())
        }) {
            return Err("a text span has an invalid color".into());
        }
        if self
            .font_family
            .as_ref()
            .is_some_and(|family| family.trim().is_empty() || family.len() > 4096)
        {
            return Err("a text span needs a font family name".into());
        }
        if self
            .font_size
            .is_some_and(|size| !(0.1..=4096.).contains(&size))
            || self
                .font_weight
                .is_some_and(|weight| !(1..=1000).contains(&weight))
            || self
                .letter_spacing
                .is_some_and(|space| !(-4096. ..=4096.).contains(&space))
        {
            return Err("a text span has an invalid size, weight or letter spacing".into());
        }
        validate_tags(&self.axes, &self.features)
    }
}

impl TextList {
    fn validate(&self) -> Result<(), String> {
        if self.end.is_some_and(|end| self.start >= end) {
            return Err("a list must end after it starts".into());
        }
        if self.level > DEEPEST_LEVEL {
            return Err(format!("lists nest at most {DEEPEST_LEVEL} levels deep"));
        }
        if self.first > 1_000_000 {
            return Err("a list must count from 1000000 or less".into());
        }
        if self
            .indent
            .is_some_and(|indent| !(0. ..=4096.).contains(&indent))
        {
            return Err("a list indent must be between 0 and 4096".into());
        }
        Ok(())
    }

    fn label(&self, position: usize) -> String {
        let number = u64::from(self.first) + position as u64;
        match self.marker {
            ListMarker::Bullet => ["•", "◦", "▪"][usize::from(self.level) % 3].into(),
            ListMarker::Letter if number > 0 => format!("{}.", letters(number)),
            ListMarker::Number | ListMarker::Letter => format!("{number}."),
        }
    }
}

/// 1 is `a`, 26 is `z` and 27 is `aa`.
fn letters(mut number: u64) -> String {
    let mut out = vec![];
    while number > 0 {
        number -= 1;
        out.push(char::from(b'a' + (number % 26) as u8));
        number /= 26;
    }
    out.iter().rev().collect()
}

fn borrowed<T: Copy>(tags: &BTreeMap<String, T>) -> impl Iterator<Item = (&str, T)> {
    tags.iter().map(|(tag, value)| (tag.as_str(), *value))
}

fn validate_tags(axes: &Axes, features: &Features) -> Result<(), String> {
    if axes.len() > MOST_TAGS || features.len() > MOST_TAGS {
        return Err(format!(
            "text can set at most {MOST_TAGS} axes and {MOST_TAGS} features"
        ));
    }
    for tag in axes.keys().chain(features.keys()) {
        if tag.len() != 4 || !tag.bytes().all(|byte| (b' '..=b'~').contains(&byte)) {
            return Err(format!(
                "{tag:?} is not a four-character OpenType tag such as wdth or tnum"
            ));
        }
    }
    if !axes.values().all(|value| value.abs() <= 32_768.) {
        return Err("a font axis must be between -32768 and 32768".into());
    }
    Ok(())
}

impl Typography {
    pub(super) fn validate_rich(&self) -> Result<(), String> {
        if !(0. ..=4096.).contains(&self.paragraph_spacing) {
            return Err("paragraph spacing must be between 0 and 4096".into());
        }
        if self.spans.len() > MOST_ENTRIES || self.lists.len() > MOST_ENTRIES {
            return Err(format!(
                "a text can have at most {MOST_ENTRIES} spans and {MOST_ENTRIES} lists"
            ));
        }
        validate_tags(&self.axes, &self.features)?;
        self.spans.iter().try_for_each(TextSpan::validate)?;
        self.lists.iter().try_for_each(TextList::validate)
    }

    pub(super) fn scale_rich(&mut self, by: f32) {
        self.paragraph_spacing *= by;
        let spans = self.spans.iter_mut();
        let lengths = spans.flat_map(|span| [&mut span.font_size, &mut span.letter_spacing]);
        let indents = self.lists.iter_mut().map(|list| &mut list.indent);
        for length in lengths.chain(indents).flatten() {
            *length *= by;
        }
    }

    pub(crate) fn normalize_colors(&mut self) {
        for color in self.spans.iter_mut().filter_map(|span| span.color.as_mut()) {
            if let Some(parsed) = parse_color(color) {
                *color = parsed;
            }
        }
    }

    /// Whether anything here goes beyond one plain style for the whole layer.
    pub fn is_rich(&self) -> bool {
        !self.same_details(&Self::default())
    }

    /// Whether two texts agree on spans, lists, paragraphs and OpenType settings.
    pub fn same_details(&self, other: &Self) -> bool {
        self.small_caps == other.small_caps
            && self.paragraph_spacing == other.paragraph_spacing
            && self.axes == other.axes
            && self.features == other.features
            && self.spans == other.spans
            && self.lists == other.lists
    }

    /// Keeps spans and lists on the words they were on after the text changed. What is typed takes
    /// the style of the character before it, and what replaces a selection takes the style of the
    /// selection's first character.
    pub fn follow(&mut self, old: &str, new: &str) {
        if old == new || self.spans.is_empty() && self.lists.is_empty() {
            return;
        }
        let change = Change::between(old, new);
        self.spans.retain_mut(|span| {
            span.start = change.start(span.start);
            span.end = change.end(span.end);
            span.start < span.end
        });
        self.lists.retain_mut(|list| {
            list.start = change.start(list.start);
            list.end = list.end.map(|end| change.end(end));
            list.end.is_none_or(|end| list.start < end)
        });
    }
}

/// The one stretch of a text that was replaced.
struct Change {
    at: u32,
    removed: u32,
    added: u32,
}

impl Change {
    fn between(old: &str, new: &str) -> Self {
        let units = |text: &str| text.encode_utf16().count() as u32;
        let same = |(a, b): &(char, char)| a == b;
        let start: usize = old
            .chars()
            .zip(new.chars())
            .take_while(same)
            .map(|(char, _)| char.len_utf8())
            .sum();
        let (old, at) = (&old[start..], units(&old[..start]));
        let new = &new[start..];
        let end: usize = old
            .chars()
            .rev()
            .zip(new.chars().rev())
            .take_while(same)
            .map(|(char, _)| char.len_utf8())
            .sum();
        Self {
            at,
            removed: units(&old[..old.len() - end]),
            added: units(&new[..new.len() - end]),
        }
    }

    fn start(&self, position: u32) -> u32 {
        // Typing in front of the first character continues its style.
        let stays = position == self.at && (self.removed > 0 || position == 0);
        if position < self.at || stays {
            position
        } else {
            self.after(position)
        }
    }

    fn end(&self, position: u32) -> u32 {
        let typed = position == self.at && self.removed == 0;
        if position <= self.at && !typed {
            position
        } else {
            self.after(position)
        }
    }

    fn after(&self, position: u32) -> u32 {
        let past = position.saturating_sub(self.at + self.removed);
        self.at.saturating_add(self.added).saturating_add(past)
    }
}

/// Finds the bytes that positions in a text stand for, in one pass.
pub(super) fn bytes(text: &str, positions: impl Iterator<Item = u32>) -> BTreeMap<u32, usize> {
    let wanted: BTreeSet<u32> = positions.collect();
    let mut wanted = wanted.into_iter().peekable();
    let mut found = BTreeMap::new();
    let mut units = 0;
    for (byte, char) in text.char_indices() {
        units += char.len_utf16() as u32;
        while let Some(position) = wanted.next_if(|position| *position < units) {
            found.insert(position, byte);
        }
        if wanted.peek().is_none() {
            return found;
        }
    }
    found.extend(wanted.map(|position| (position, text.len())));
    found
}

impl Node {
    /// Replaces the text and keeps styled parts on their words.
    pub fn set_text(&mut self, text: String) {
        self.typography.follow(&self.text, &text);
        self.text = text;
    }

    /// The style of the layer itself, which every span starts from.
    pub fn text_style(&self) -> SpanStyle<'_> {
        let kind = &self.typography;
        SpanStyle {
            color: None,
            family: &self.font_family,
            size: self.font_size,
            weight: self.font_weight,
            letter_spacing: kind.letter_spacing,
            italic: kind.italic,
            underline: kind.underline,
            strikethrough: kind.strikethrough,
            small_caps: kind.small_caps,
            axes: borrowed(&kind.axes).collect(),
            features: borrowed(&kind.features).collect(),
        }
    }

    /// The whole text, in order, cut in bytes where its style changes. Empty for no text.
    pub fn segments(&self) -> Vec<(Range<usize>, SpanStyle<'_>)> {
        let (text, spans) = (&self.text, &self.typography.spans);
        let base = self.text_style();
        if text.is_empty() {
            return vec![];
        }
        let at = bytes(text, spans.iter().flat_map(|span| [span.start, span.end]));
        let ranges: Vec<_> = spans
            .iter()
            .map(|span| at[&span.start]..at[&span.end])
            .collect();
        let cuts: BTreeSet<usize> = at.into_values().chain([0, text.len()]).collect();
        let cuts: Vec<usize> = cuts.into_iter().collect();
        let mut segments: Vec<(Range<usize>, SpanStyle<'_>)> = vec![];
        for cut in cuts.windows(2) {
            let mut style = base.clone();
            for (span, range) in spans.iter().zip(&ranges) {
                if range.start <= cut[0] && cut[1] <= range.end {
                    span.apply(&mut style);
                }
            }
            match segments.last_mut() {
                Some((range, last)) if *last == style => range.end = cut[1],
                _ => segments.push((cut[0]..cut[1], style)),
            }
        }
        segments
    }

    /// The paragraphs of the text with what numbers or marks them. There is always at least one,
    /// and a text that ends in a line break has an empty one after it.
    pub fn paragraphs(&self) -> Vec<Paragraph> {
        let (text, lists) = (self.text.as_str(), &self.typography.lists);
        let ends = lists.iter().filter_map(|list| list.end);
        let at = bytes(text, lists.iter().map(|list| list.start).chain(ends));
        let mut counts = vec![0; lists.len()];
        let mut paragraph = |range: Range<usize>, next: usize| {
            let covers = |list: &TextList| {
                let start = at[&list.start];
                let end = list.end.map_or(usize::MAX, |end| at[&end]);
                let trails = range.start == text.len() && start <= next && end >= next;
                trails || start < next && end > range.start
            };
            let list = lists.iter().rposition(covers);
            let item = list.map(|list| {
                let label = lists[list].label(counts[list]);
                counts[list] += 1;
                ListItem { list, label }
            });
            Paragraph { range, next, item }
        };
        let mut out = vec![];
        let mut start = 0;
        for line in text.split_inclusive('\n') {
            let next = start + line.len();
            let content = line.strip_suffix('\n').unwrap_or(line);
            let content = content.strip_suffix('\r').unwrap_or(content);
            out.push(paragraph(start..start + content.len(), next));
            start = next;
        }
        if text.is_empty() || text.ends_with('\n') {
            out.push(paragraph(start..start, start));
        }
        out
    }
}
