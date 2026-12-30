use super::{color, face};
use crate::{paint, report::Report};
use ink_model::{Node, TextSpan};
use open_pencil_fig::model::{
    BlendMode, FontName, NodeChange, Number, NumberUnits, Paint, PaintType, TextCase, TextData,
    TextDecoration,
};
use std::collections::HashMap;

/// A style covering every character belongs to the layer, including its paints and line height.
pub(super) fn uniform_style(fields: &NodeChange) -> Option<NodeChange> {
    let data = fields.text_data()?;
    let ids = data.character_style_ids.as_deref()?;
    let first = *ids.first()?;
    if first == 0
        || ids.iter().any(|&id| id != first)
        || ids.len() < data.characters.as_ref()?.encode_utf16().count()
    {
        return None;
    }
    let style = data
        .style_override_table
        .as_ref()?
        .iter()
        .find(|style| style.style_id() == Some(first))?;
    let mut merged = fields.clone();
    merged.overlay(style.clone());
    Some(merged)
}

pub(super) fn spacing(space: &Number, size: f32) -> f32 {
    let value = space.value as f32;
    let value = match space.units {
        NumberUnits::Pixels => value,
        _ => value / 100. * size,
    };
    if value.is_finite() {
        value.clamp(-4096., 4096.)
    } else {
        0.
    }
}

pub(super) fn font<'a>(
    style: &'a NodeChange,
    layer: &str,
    report: &mut Report,
) -> Option<&'a FontName> {
    if style.font_variations().is_some_and(|axes| !axes.is_empty()) {
        report.add("Variable font axis settings were left out", layer);
    }
    let font = style.font_name()?;
    if font.family.trim().is_empty() || font.family.len() > 4096 {
        report.add("Ink used a fallback for an invalid font name", layer);
        return None;
    }
    Some(font)
}

pub(super) fn font_size(style: &NodeChange, layer: &str, report: &mut Report) -> Option<f32> {
    let size = style.font_size()? as f32;
    if !(0.1..=4096.).contains(&size) {
        report.add(
            "Ink adjusted font sizes outside the range of 0.1 to 4,096",
            layer,
        );
    }
    size.is_finite().then(|| size.clamp(0.1, 4096.))
}

fn solid(paints: &[Paint]) -> Option<String> {
    let mut visible = paints.iter().filter(|paint| paint.visible != Some(false));
    let Some(paint) = visible.next() else {
        return Some("#00000000".into());
    };
    if visible.next().is_some()
        || paint.r#type != Some(PaintType::Solid)
        || !matches!(
            paint.blend_mode,
            None | Some(BlendMode::Normal | BlendMode::PassThrough | BlendMode::Unset)
        )
    {
        return None;
    }
    Some(paint::faded(
        &color(paint.color.as_ref()?),
        paint.opacity.unwrap_or(1.) as f32,
    ))
}

fn span(node: &Node, base: &NodeChange, style: &NodeChange, report: &mut Report) -> TextSpan {
    let mut span = TextSpan::default();
    if let Some(font) = font(style, &node.name, report) {
        if font.family != node.font_family {
            span.font_family = Some(font.family.clone());
        }
        let (weight, italic) = face(&font.style);
        span.font_weight = (weight != node.font_weight).then_some(weight);
        span.italic = (italic != node.typography.italic).then_some(italic);
    }
    if let Some(size) = font_size(style, &node.name, report) {
        span.font_size = (size != node.font_size).then_some(size);
    }
    if let Some(space) = style.letter_spacing().or_else(|| base.letter_spacing()) {
        let value = spacing(space, span.font_size.unwrap_or(node.font_size));
        span.letter_spacing = (value != node.typography.letter_spacing).then_some(value);
    }
    if let Some(decoration) = style.text_decoration() {
        let underline = *decoration == TextDecoration::Underline;
        let strike = *decoration == TextDecoration::Strikethrough;
        span.underline = (underline != node.typography.underline).then_some(underline);
        span.strikethrough = (strike != node.typography.strikethrough).then_some(strike);
    }
    if let Some(case) = style.text_case() {
        let small = *case == TextCase::SmallCaps;
        span.small_caps = (small != node.typography.small_caps).then_some(small);
    }
    if let Some(paints) = style.fill_paints() {
        span.color = solid(paints);
        if span.color.is_none() {
            report.add(
                "Words with multiple or non-solid fills use the layer's fill",
                &node.name,
            );
        }
    }
    if style.line_height().is_some()
        || style.hyperlink().is_some()
        || style.effects().is_some_and(|effects| !effects.is_empty())
    {
        report.add(
            "Words use the layer's links, line height and effects",
            &node.name,
        );
    }
    span
}

fn append(node: &mut Node, part: &str, case: Option<&TextCase>, report: &mut Report) {
    match case {
        Some(TextCase::Upper | TextCase::Lower) => {
            if case == Some(&TextCase::Upper) {
                node.text.push_str(&part.to_uppercase());
            } else {
                node.text.push_str(&part.to_lowercase());
            }
            report.add("Letter case settings changed the text itself", &node.name);
        }
        None | Some(TextCase::Original | TextCase::SmallCaps) => node.text.push_str(part),
        Some(_) => {
            node.text.push_str(part);
            report.add(
                "Title case and forced small capitals were left out",
                &node.name,
            );
        }
    }
}

pub(super) fn content(
    node: &mut Node,
    data: &TextData,
    base: &NodeChange,
    uniform: bool,
    report: &mut Report,
) {
    const MOST: usize = 1024;
    let mut text = data.characters.as_deref().unwrap_or_default();
    let ids = data
        .character_style_ids
        .as_deref()
        .filter(|_| !uniform)
        .unwrap_or_default();
    node.typography.small_caps = base.text_case() == Some(&TextCase::SmallCaps);
    if ids.iter().all(|&id| id == 0) {
        append(node, text, base.text_case(), report);
        return;
    }
    let table: HashMap<_, _> = data
        .style_override_table
        .iter()
        .flatten()
        .filter_map(|style| Some((style.style_id()?, style)))
        .collect();
    // Both formats count UTF-16 units. Case conversion can change that count, e.g. ß to SS.
    let (mut input, mut output) = (0usize, 0u32);
    while !text.is_empty() {
        let id = ids.get(input).copied().unwrap_or(0);
        if id != 0 && node.typography.spans.len() == MOST {
            report.add(
                "Ink kept the first 1,024 styled ranges in this text layer",
                &node.name,
            );
            append(node, text, base.text_case(), report);
            break;
        }
        let mut bytes = 0;
        for ch in text.chars() {
            if ids.get(input).copied().unwrap_or(0) != id {
                break;
            }
            bytes += ch.len_utf8();
            input += ch.len_utf16();
        }
        let (part, rest) = text.split_at(bytes);
        text = rest;
        let style = if id == 0 {
            None
        } else if let Some(&style) = table.get(&id) {
            Some(style)
        } else {
            report.add(
                "Text with missing styles uses the layer's style",
                &node.name,
            );
            None
        };
        let case = style
            .and_then(NodeChange::text_case)
            .or_else(|| base.text_case());
        let before = node.text.len();
        append(node, part, case, report);
        let start = output;
        output += node.text[before..].encode_utf16().count() as u32;
        let Some(style) = style else { continue };
        let value = span(node, base, style, report);
        if value != TextSpan::default() {
            node.typography.spans.push(TextSpan {
                start,
                end: output,
                ..value
            });
        }
    }
}
