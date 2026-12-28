//! Styled parts of live text.

use super::{color, drop_shadow, escape, n};
use crate::Item;
use ink_model::{EffectKind, SpanStyle};
use std::{fmt::Write, ops::Range};

/// Whether a browser can set the styles of a text the way they are drawn.
pub fn is_live(item: &Item, effects: &[EffectKind]) -> bool {
    let kind = &item.node.typography;
    let Some(block) = &item.text else {
        return false;
    };
    if !kind.is_rich() {
        return true;
    }
    let own = item.node.text_style();
    let is_lined = own.underline || own.strikethrough;
    // A line through the whole text keeps one color, and what is in it can't turn it off.
    let fits = |style: &SpanStyle| {
        !is_lined
            || style.color.is_none()
                && (style.underline || !own.underline)
                && (style.strikethrough || !own.strikethrough)
    };
    let is_tinted = !block.tints.is_empty();
    // Every line gets the same height.
    let (Some(first), Some(last)) = (block.lines.first(), block.lines.last()) else {
        return true;
    };
    let height = (last.bottom - first.top) / block.lines.len() as f32;
    let is_even = block.lines.iter().enumerate().all(|(index, line)| {
        let top = first.top + height * index as f32;
        (line.top - top).abs() < 0.1 && (line.bottom - top - height).abs() < 0.1
    });
    kind.lists.is_empty()
        && is_even
        && !(is_tinted && effects.iter().any(|effect| drop_shadow(effect).is_some()))
        && item.node.segments().iter().all(|(_, style)| fits(style))
}

pub fn families(list: &str) -> String {
    let names: Vec<_> = ink_model::families(list)
        .map(|name| format!("'{}'", name.replace(['\\', '\''], "")))
        .chain(["sans-serif".into()])
        .collect();
    names.join(",")
}

pub fn decoration(style: &SpanStyle) -> &'static str {
    match (style.underline, style.strikethrough) {
        (true, true) => "underline line-through",
        (true, false) => "underline",
        (false, true) => "line-through",
        (false, false) => "none",
    }
}

/// Small capitals, axes and features, for a style that sets any.
pub fn opentype(style: &SpanStyle) -> String {
    let mut css = String::new();
    if style.small_caps {
        css.push_str("font-variant-caps:small-caps;");
    }
    let quoted = |tag: &str| tag.replace('\\', "\\\\").replace('\'', "\\'");
    if !style.axes.is_empty() {
        let axes = style.axes.iter();
        let axes: Vec<_> = axes
            .map(|(tag, value)| format!("'{}' {}", quoted(tag), n(*value)))
            .collect();
        let _ = write!(css, "font-variation-settings:{};", axes.join(","));
    }
    if !style.features.is_empty() {
        let features = style.features.iter();
        let features: Vec<_> = features
            .map(|(tag, value)| format!("'{}' {value}", quoted(tag)))
            .collect();
        let _ = write!(css, "font-feature-settings:{};", features.join(","));
    }
    css
}

/// A line with an element around each part whose style is not `own`. `start` is where the line
/// starts in the layer's text.
pub fn line(
    segments: &[(Range<usize>, SpanStyle)],
    own: &SpanStyle,
    start: usize,
    text: &str,
) -> String {
    let mut out = String::new();
    for (range, style) in segments {
        let from = range.start.max(start) - start;
        let to = range.end.min(start + text.len()).saturating_sub(start);
        if from >= to {
            continue;
        }
        let part = escape(&text[from..to]);
        let css = changes(style, own);
        if css.is_empty() {
            out.push_str(&part);
        } else {
            let _ = write!(out, "<span style=\"{}\">{part}</span>", escape(&css));
        }
    }
    out
}

fn changes(style: &SpanStyle, own: &SpanStyle) -> String {
    let mut css = String::new();
    if let Some(value) = style.color {
        let _ = write!(css, "color:{};", color(value, 1.));
    }
    if style.family != own.family {
        let _ = write!(css, "font-family:{};", families(style.family));
    }
    if style.size != own.size {
        let _ = write!(css, "font-size:{}px;", n(style.size));
    }
    if style.weight != own.weight {
        let _ = write!(css, "font-weight:{};", style.weight);
    }
    if style.letter_spacing != own.letter_spacing {
        let _ = write!(css, "letter-spacing:{}px;", n(style.letter_spacing));
    }
    if style.italic != own.italic {
        let slope = if style.italic { "italic" } else { "normal" };
        let _ = write!(css, "font-style:{slope};");
    }
    if decoration(style) != decoration(own) {
        let _ = write!(css, "text-decoration:{};", decoration(style));
    }
    if own.small_caps && !style.small_caps {
        css.push_str("font-variant-caps:normal;");
    }
    if (style.small_caps, &style.axes, &style.features)
        != (own.small_caps, &own.axes, &own.features)
    {
        css.push_str(&opentype(style));
    }
    css
}
