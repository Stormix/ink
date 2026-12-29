//! Type settings, the font picker and the fonts attached to a document. See `docs/type.md`.

mod attach;
mod caret;
mod details;
mod download;
mod glyphs;
mod live;
mod panel;
mod parts;
mod picker;
mod section;

pub use attach::{choose_files, is_font, load, take_fonts};
pub use caret::{draws as draws_caret, kept, over};
pub use details::section as details;
pub use download::{fetch_missing, toggle_downloads};
pub use live::{field, field_box, field_style, input_key, shortcut};
pub use panel::panel;
pub use parts::{
    color as words_color, forget, read as read_words, remember, write as write_words,
    write_color as write_words_color,
};
pub use section::section;

use ink_model::{Node, Patch, SpanStyle, families};
use serde_json::{Value, json};

use crate::{overlay::number, settings, state::Ink};

#[derive(Default)]
pub struct State {
    picker: picker::State,
    parts: parts::State,
    caret: caret::State,
}

/// Follows the words and the caret in the text being typed. True when something changed.
pub fn poll(s: &mut Ink, now: f64) -> bool {
    let chosen = parts::poll(s);
    caret::poll(s, now) || chosen
}

/// Inspector fields that `read` and `write` handle.
pub const FIELDS: &[&str] = &["line_height", "letter_spacing", "paragraph_spacing", "link"];

const AUTO: &str = "Auto";

pub fn is_numeric(key: &str) -> bool {
    key != "link"
}

/// How far one step of a drag or an arrow key goes.
pub fn step(key: &str) -> f32 {
    match key {
        "line_height" => 0.05,
        "paragraph_spacing" => 1.,
        _ => 0.1,
    }
}

/// What a field shows for a layer.
pub fn read(node: &Node, key: &str) -> Option<String> {
    let kind = &node.typography;
    Some(match key {
        "line_height" => kind
            .line_height
            .map_or_else(|| settings::t(AUTO).to_owned(), number),
        "letter_spacing" => number(kind.letter_spacing),
        "paragraph_spacing" => number(kind.paragraph_spacing),
        "link" => kind.link.clone().unwrap_or_default(),
        _ => return None,
    })
}

/// Where a drag starts when the field shows a word instead of a number.
pub fn natural(node: &Node, key: &str) -> Option<f32> {
    match key {
        "line_height" => Some(node.typography.line_height.unwrap_or(1.2)),
        "letter_spacing" => Some(node.typography.letter_spacing),
        _ => None,
    }
}

/// The change that typing `text` makes, or `None` when it means nothing.
///
/// Line height takes a multiple, a percentage or a size in px. Letter spacing takes document
/// units or a percentage of the font size.
pub fn write(node: &Node, key: &str, text: &str) -> Option<Patch> {
    let text = text.trim();
    let value = match key {
        "line_height" => {
            let word = text.to_lowercase();
            if text.is_empty() || word == "auto" || word == settings::t(AUTO).to_lowercase() {
                Value::Null
            } else {
                let value = settings::number(text)?;
                let ratio = if text.ends_with('%') {
                    value / 100.
                } else if text.ends_with("px") {
                    value / node.font_size
                } else {
                    value
                };
                json!(round(ratio.clamp(0.1, 100.)))
            }
        }
        "letter_spacing" => {
            let value = settings::number(text)?;
            let size = if text.ends_with('%') {
                value / 100. * node.font_size
            } else {
                value
            };
            json!(round(size.clamp(-4096., 4096.)))
        }
        "paragraph_spacing" => json!(round(settings::number(text)?.clamp(0., 4096.))),
        "link" => {
            if text.is_empty() {
                Value::Null
            } else {
                json!(address(text)?)
            }
        }
        _ => return None,
    };
    Some(kind([(key, value)]))
}

fn round(value: f32) -> f32 {
    (value * 1000.).round() / 1000.
}

/// Completes an address typed without its scheme.
fn address(text: &str) -> Option<String> {
    let full = if ink_model::is_link(text) {
        text.to_owned()
    } else if text.contains('@') && !text.contains([':', '/']) {
        format!("mailto:{text}")
    } else if text.contains("://") {
        return None;
    } else {
        format!("https://{text}")
    };
    ink_model::is_link(&full).then_some(full)
}

/// A patch of type settings that leaves the others alone.
fn kind<const N: usize>(fields: [(&str, Value); N]) -> Patch {
    crate::state::patch([("typography", Value::Object(crate::state::patch(fields)))])
}

/// The layers a type command changes: the one being typed in, or the selection.
fn targets(s: &Ink) -> Vec<String> {
    match &s.writing {
        Some(writing) => vec![writing.id.clone()],
        None => s.selection.clone(),
    }
}

/// Restyles the target layers in one step. Typing goes on where it was.
fn change(s: &mut Ink, label: &str, fields: impl Fn(&Node) -> Patch) {
    if s.writing.is_none() {
        s.finish_drafts();
    }
    let commands = targets(s)
        .iter()
        .filter_map(|id| Some(s.set(id, fields(s.committed().node(id)?))))
        .flatten()
        .collect();
    s.apply(label, commands);
    let Some(id) = s.writing.as_ref().map(|writing| writing.id.clone()) else {
        return;
    };
    let now = s.committed().node(&id).cloned();
    if let (Some(writing), Some(now)) = (&mut s.writing, now) {
        // Typing compares the layer with how it was, and this change was not someone else's.
        writing.node.typography = now.typography;
        writing.node.font_weight = now.font_weight;
        writing.node.font_family = now.font_family;
        crate::canvas::preview_writing(s);
    }
}

fn first(s: &Ink) -> Option<&Node> {
    targets(s).first().and_then(|id| s.committed().node(id))
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Toggle {
    Bold,
    Italic,
    Underline,
    Strikethrough,
}

/// Turns a style on everywhere, or off when the first layer or all chosen words have it.
fn toggle(s: &mut Ink, toggle: Toggle) {
    let was = |style: &SpanStyle| match toggle {
        Toggle::Bold => style.weight >= 600,
        Toggle::Italic => style.italic,
        Toggle::Underline => style.underline,
        Toggle::Strikethrough => style.strikethrough,
    };
    let on = if parts::current(s).is_some() {
        // Words that differ all get it first.
        parts::shared(s, was) != Some(true)
    } else {
        let Some(node) = first(s) else { return };
        !was(&node.text_style())
    };
    let weight = if on { 700 } else { 400 };
    parts::restyle(
        s,
        "Change type",
        |span| match toggle {
            Toggle::Bold => span.font_weight = Some(weight),
            Toggle::Italic => span.italic = Some(on),
            Toggle::Underline => span.underline = Some(on),
            Toggle::Strikethrough => span.strikethrough = Some(on),
        },
        |_| match toggle {
            Toggle::Bold => crate::state::patch([("font_weight", json!(weight))]),
            Toggle::Italic => kind([("italic", json!(on))]),
            Toggle::Underline => kind([("underline", json!(on))]),
            Toggle::Strikethrough => kind([("strikethrough", json!(on))]),
        },
    );
}

/// `list` with its first family replaced.
fn with_family(list: &str, family: &str) -> String {
    let rest = families(list).skip(1).filter(|other| *other != family);
    std::iter::once(family)
        .chain(rest)
        .collect::<Vec<_>>()
        .join(", ")
}
