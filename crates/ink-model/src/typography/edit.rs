//! Styles and lists for part of a text, for editors. Parts are byte ranges.

use super::{ListMarker, SpanStyle, TextList, TextSpan, rich::bytes};
use crate::Node;
use std::{
    collections::{BTreeMap, BTreeSet},
    ops::Range,
};

impl TextSpan {
    /// Adds what a later span says.
    fn cover(&mut self, other: &Self) {
        let or = |mine: &mut Option<bool>, other: Option<bool>| *mine = other.or(*mine);
        if other.color.is_some() {
            self.color.clone_from(&other.color);
        }
        if other.font_family.is_some() {
            self.font_family.clone_from(&other.font_family);
        }
        self.font_size = other.font_size.or(self.font_size);
        self.font_weight = other.font_weight.or(self.font_weight);
        self.letter_spacing = other.letter_spacing.or(self.letter_spacing);
        or(&mut self.italic, other.italic);
        or(&mut self.underline, other.underline);
        or(&mut self.strikethrough, other.strikethrough);
        or(&mut self.small_caps, other.small_caps);
        self.axes.extend(other.axes.clone());
        self.features.extend(other.features.clone());
    }

    /// Leaves out what the layer already looks like.
    fn prune(&mut self, own: &SpanStyle) {
        self.font_family.take_if(|family| *family == own.family);
        self.font_size.take_if(|size| *size == own.size);
        self.font_weight.take_if(|weight| *weight == own.weight);
        self.letter_spacing
            .take_if(|space| *space == own.letter_spacing);
        self.italic.take_if(|on| *on == own.italic);
        self.underline.take_if(|on| *on == own.underline);
        self.strikethrough.take_if(|on| *on == own.strikethrough);
        self.small_caps.take_if(|on| *on == own.small_caps);
        self.axes
            .retain(|tag, value| own.axes.get(tag.as_str()) != Some(value));
        self.features
            .retain(|tag, value| own.features.get(tag.as_str()) != Some(value));
    }

    fn at(self, start: u32, end: u32) -> Self {
        Self { start, end, ..self }
    }
}

impl Node {
    /// The styles in part of the text, in order. A part without characters has the style that
    /// typing there would take.
    pub fn styles_in(&self, part: &Range<usize>) -> Vec<SpanStyle<'_>> {
        let mut segments = self.segments();
        segments.retain(|(range, _)| {
            if part.is_empty() {
                range.start < part.start.max(1) && part.start <= range.end
            } else {
                range.start < part.end && range.end > part.start
            }
        });
        if segments.is_empty() {
            return vec![self.text_style()];
        }
        segments.into_iter().map(|(_, style)| style).collect()
    }

    /// The spans after a change to part of the text. They no longer overlap, and say only what
    /// differs from the layer.
    pub fn restyled(&self, part: &Range<usize>, change: impl Fn(&mut TextSpan)) -> Vec<TextSpan> {
        let (text, spans) = (&self.text, &self.typography.spans);
        let own = self.text_style();
        let at = bytes(text, spans.iter().flat_map(|span| [span.start, span.end]));
        let ends = [part.start.min(text.len()), part.end.min(text.len())];
        let cuts: BTreeSet<usize> = at.values().copied().chain(ends).collect();
        let units = units(text, &cuts);
        let cuts: Vec<usize> = cuts.into_iter().collect();
        let mut out: Vec<TextSpan> = vec![];
        for cut in cuts.windows(2) {
            let mut look = TextSpan::default();
            for span in spans {
                if at[&span.start] <= cut[0] && cut[1] <= at[&span.end] {
                    look.cover(span);
                }
            }
            if part.start <= cut[0] && cut[1] <= part.end {
                change(&mut look);
            }
            look.prune(&own);
            let look = look.at(0, 0);
            if look == TextSpan::default() {
                continue;
            }
            let (start, end) = (units[&cut[0]], units[&cut[1]]);
            match out.last_mut() {
                Some(last) if last.end == start && last.clone().at(0, 0) == look => last.end = end,
                _ => out.push(look.at(start, end)),
            }
        }
        out
    }

    /// The marker and level of the paragraphs that part of the text touches, or of all of them.
    /// `None` when they differ.
    pub fn list_in(&self, part: Option<&Range<usize>>) -> Option<Option<(ListMarker, u8)>> {
        let paragraphs = self.paragraphs();
        let touched = touched(&paragraphs, part);
        let mut lists = paragraphs[touched].iter().map(|paragraph| {
            let item = paragraph.item.as_ref()?;
            let list = &self.typography.lists[item.list];
            Some((list.marker, list.level))
        });
        let first = lists.next()?;
        lists.all(|list| list == first).then_some(first)
    }

    /// The lists after the paragraphs that part of the text touches, or all of them, became items
    /// or stopped being ones. Lists around them keep counting.
    pub fn relisted(
        &self,
        part: Option<&Range<usize>>,
        list: Option<(ListMarker, u8)>,
    ) -> Vec<TextList> {
        let old = &self.typography.lists;
        let made = |start: u32, end: Option<u32>| {
            list.map(|(marker, level)| TextList {
                start,
                end,
                marker,
                level,
                ..TextList::default()
            })
        };
        let paragraphs = self.paragraphs();
        let touched = touched(&paragraphs, part);
        if touched == (0..paragraphs.len()) {
            return made(0, None).into_iter().collect();
        }

        let (from, to) = (
            paragraphs[touched.start].range.start,
            paragraphs[touched.end - 1].next,
        );
        let open = touched.end == paragraphs.len();
        let units = units(&self.text, &BTreeSet::from([from, to]));
        let (start, end) = (units[&from], (!open).then_some(units[&to]));
        let last = |list: &TextList| list.end.unwrap_or(u32::MAX);
        let stop = end.unwrap_or(u32::MAX);
        let mut out: Vec<TextList> = vec![];
        for (index, own) in old.iter().enumerate() {
            if own.start >= start && last(own) <= stop {
                continue;
            }
            // Shallower lists go on around the new items.
            let around = list.is_some_and(|(_, level)| own.level < level);
            if around || own.start >= stop || last(own) <= start {
                out.push(own.clone());
                continue;
            }
            // Any other list is split here, and the rest counts on.
            if own.start < start {
                out.push(TextList {
                    end: Some(start),
                    ..own.clone()
                });
            }
            if last(own) > stop {
                let before = paragraphs[..touched.start].iter();
                let before = before
                    .filter(|paragraph| paragraph.item.as_ref().is_some_and(|i| i.list == index));
                out.push(TextList {
                    start: stop,
                    first: own.first + before.count() as u32,
                    ..own.clone()
                });
            }
        }
        let Some(mut new) = made(start, end) else {
            return out;
        };
        // Neighbors of the same kind become one list, so its count runs through.
        let mut leads = true;
        while let Some(at) = out.iter().position(|other| {
            let same = (other.marker, other.level) == (new.marker, new.level);
            same && (last(other) >= new.start && other.start <= last(&new))
        }) {
            let other = out.remove(at);
            if other.start < new.start || leads {
                new.first = other.first;
            }
            leads &= other.start >= new.start;
            new.start = new.start.min(other.start);
            new.end = new.end.zip(other.end).map(|(a, b)| a.max(b));
            new.indent = other.indent;
        }
        // Lists inside this one stay on top of it.
        let above = out
            .iter()
            .position(|other| other.start >= new.start && last(other) <= last(&new));
        out.insert(above.unwrap_or(out.len()), new);
        // Deeper lists go on top wherever they overlap.
        out.sort_by_key(|list| list.level);
        out
    }
}

fn touched(paragraphs: &[super::Paragraph], part: Option<&Range<usize>>) -> Range<usize> {
    let Some(part) = part else {
        return 0..paragraphs.len();
    };
    // The place after a break belongs to the next paragraph, unless a selection ends there.
    let at = |byte: usize| paragraphs.partition_point(|paragraph| paragraph.next <= byte);
    let most = paragraphs.len() - 1;
    let first = at(part.start).min(most);
    let last = if part.is_empty() {
        first
    } else {
        at(part.end - 1).clamp(first, most)
    };
    first..last + 1
}

/// Where bytes of a text are in UTF-16 units. They must be on character boundaries.
fn units(text: &str, bytes: &BTreeSet<usize>) -> BTreeMap<usize, u32> {
    let (mut from, mut units) = (0, 0);
    let count = |byte: &usize| {
        units += text[from..*byte].encode_utf16().count() as u32;
        from = *byte;
        (*byte, units)
    };
    bytes.iter().map(count).collect()
}
