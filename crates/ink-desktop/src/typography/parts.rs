//! The words that type settings apply to instead of the whole layer: the ones selected while
//! typing. They stay chosen when typing ends because an inspector field was pressed.

use std::ops::Range;

use ink_model::{Command, Fill, Node, Patch, SpanStyle, TextSpan};
use rune::{El, row, text};
use serde_json::json;

use super::{change, kind};
use crate::{
    canvas,
    overlay::number,
    settings::{self, t},
    state::{Ink, Shown, Writing},
    theme::{ink, kit},
    widgets::{self, mini},
};

#[derive(Default)]
pub struct State {
    kept: Option<Part>,
    /// What the inspector's fields were last filled in for.
    seen: Option<Part>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Part {
    pub id: String,
    /// Bytes of `text`.
    pub range: Range<usize>,
    /// The layer's whole text. The part is gone once it changes.
    pub(super) text: String,
}

fn typed(writing: &Writing) -> Part {
    let (start, end) = writing.edit.range();
    Part {
        id: writing.id.clone(),
        range: start..end,
        text: writing.edit.text.clone(),
    }
}

/// The words chosen now.
pub fn current(s: &Ink) -> Option<Part> {
    place(s).filter(|part| !part.range.is_empty())
}

/// The words chosen now, or the caret while typing.
pub fn place(s: &Ink) -> Option<Part> {
    if let Some(writing) = &s.writing {
        return Some(typed(writing));
    }
    let part = s.ext.typography.parts.kept.as_ref()?;
    let node = s.committed().node(&part.id)?;
    (s.single() == Some(&part.id) && node.text == part.text).then(|| part.clone())
}

/// Keeps the selected words chosen after typing.
pub fn remember(s: &mut Ink) {
    let part = s.writing.as_ref().map(typed);
    s.ext.typography.parts.kept = part.filter(|part| !part.range.is_empty());
}

/// Goes back to the whole layer.
pub fn forget(s: &mut Ink) {
    s.ext.typography.parts.kept = None;
}

/// Fills in the inspector again when other words are chosen. True when they are.
pub fn poll(s: &mut Ink) -> bool {
    let now = current(s);
    if s.ext.typography.parts.seen == now {
        return false;
    }
    s.ext.typography.parts.seen = now;
    crate::inspector::refresh(s);
    true
}

/// The layer around a part, with the text as typed so far.
pub fn layer(shown: &Shown, part: &Part) -> Option<Node> {
    let mut node = shown.node(&part.id)?.clone();
    if node.text != part.text {
        node.set_text(part.text.clone());
    }
    Some(node)
}

/// A value that the chosen words share, or every selected layer without any.
pub fn shared<T: PartialEq>(s: &Ink, read: impl Fn(&SpanStyle) -> T) -> Option<T> {
    match current(s) {
        Some(part) => within(s.shown(), &part, read),
        None => super::section::every(s, |node| read(&node.text_style())),
    }
}

fn within<T: PartialEq>(shown: &Shown, part: &Part, read: impl Fn(&SpanStyle) -> T) -> Option<T> {
    let node = layer(shown, part)?;
    let styles = node.styles_in(&part.range);
    let mut values = styles.iter().map(read);
    let first = values.next()?;
    values.all(|value| value == first).then_some(first)
}

/// Runs an edit that needs the typed text in the document, and goes on typing after it.
pub fn while_typing(s: &mut Ink, edit: impl FnOnce(&mut Ink)) {
    let typing = s.writing.as_ref();
    let typing = typing.map(|writing| (writing.id.clone(), writing.edit.clone()));
    if !s.finish_drafts() {
        return;
    }
    edit(s);
    let Some((id, edit)) = typing else { return };
    let node = s.committed().node(&id).cloned();
    if let Some(node) = node.filter(|node| node.text == edit.text) {
        let base = s.revision();
        s.writing = Some(Writing {
            id,
            edit,
            base,
            node,
        });
    }
}

/// Changes the chosen words, or every target layer without any.
pub fn restyle(
    s: &mut Ink,
    label: &str,
    words: impl Fn(&mut TextSpan),
    layers: impl Fn(&Node) -> Patch,
) {
    if current(s).is_none() {
        return change(s, label, layers);
    }
    while_typing(s, |s| {
        let commands = current(s).map(|part| spans(s, &part, words));
        s.apply(label, commands.unwrap_or_default());
    });
}

/// The edit that changes the look of a part.
pub fn spans(s: &Ink, part: &Part, words: impl Fn(&mut TextSpan)) -> Vec<Command> {
    let Some(node) = layer(s.committed(), part) else {
        return vec![];
    };
    let spans = node.restyled(&part.range, words);
    s.set(&part.id, kind([("spans", json!(spans))]))
}

// Inspector fields

fn chosen(s: &Ink, id: &str, key: &str) -> Option<Part> {
    let applies = matches!(key, "font_size" | "letter_spacing");
    current(s).filter(|part| applies && part.id == id)
}

/// What a field shows for the chosen words. `None` when it is about the whole layer.
pub fn read(s: &Ink, shown: &Shown, id: &str, key: &str) -> Option<Option<String>> {
    let part = chosen(s, id, key)?;
    let value = within(shown, &part, |style| match key {
        "font_size" => style.size,
        _ => style.letter_spacing,
    });
    Some(value.map(number))
}

/// What typing in a field does to the chosen words. `None` when it is about the whole layer.
pub fn write(s: &Ink, id: &str, key: &str, text: &str) -> Option<Option<Vec<Command>>> {
    let part = chosen(s, id, key)?;
    let Some(value) = settings::number(text) else {
        return Some(None);
    };
    if key == "font_size" {
        let size = value.clamp(1., 4096.);
        return Some(Some(spans(s, &part, |span| span.font_size = Some(size))));
    }
    let size = within(s.committed(), &part, |style| style.size);
    let value = match size {
        _ if !text.trim().ends_with('%') => value,
        Some(size) => value / 100. * size,
        None => return Some(None),
    };
    let space = super::round(value.clamp(-4096., 4096.));
    Some(Some(spans(s, &part, |span| {
        span.letter_spacing = Some(space)
    })))
}

/// The color of the chosen words, which is the layer's until they have their own.
pub fn color(s: &Ink) -> Option<String> {
    let part = current(s)?;
    let own = within(s.shown(), &part, |style| style.color.map(str::to_owned))?;
    own.or_else(|| match &s.shown().node(&part.id)?.fill {
        Some(Fill::Solid { color }) => Some(color.clone()),
        _ => None,
    })
}

pub fn write_color(s: &Ink, color: &str) -> Vec<Command> {
    let part = current(s);
    part.map(|part| spans(s, &part, |span| span.color = Some(color.into())))
        .unwrap_or_default()
}

/// Says which words are chosen, with a way back to the whole layer.
pub fn scope(part: &Part) -> El {
    let k = &*kit();
    let words = part.text[part.range.clone()].split_whitespace();
    let words = words.take(12).collect::<Vec<_>>().join(" ");
    row()
        .key("text-scope")
        .h(widgets::CONTROL)
        .pl(widgets::control_inset())
        .pr(6.)
        .gap(6.)
        .items_center()
        .radius(k.radius.sm)
        .fill(ink().row)
        .child(
            text(format!("“{words}”"))
                .font(k.ty.ui)
                .color(ink().on_row)
                .truncate()
                .grow(1.)
                .min_w(0.),
        )
        .child(mini(
            "text-scope/layer".into(),
            &crate::icons::CLOSE,
            t("Style the whole layer"),
            |s, _| {
                if let Some(writing) = &mut s.writing {
                    let end = writing.edit.range().1;
                    writing.edit.set_selection(end, end);
                }
                forget(s);
                canvas::preview_writing(s);
            },
        ))
}
