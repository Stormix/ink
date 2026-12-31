//! Keeps the transparent field over a text layer in step with the glyphs the scene draws.

use ink_model::{Kind, Node, TextAlign, VerticalAlign};
use ink_scene::Item;
use rune::{Align, Chord, ChordKey, ChordMod, El, Family, Key, KeyEvent, TextStyle, Tx};
use serde_json::json;

use super::{Toggle, change, kind, toggle};
use crate::state::Ink;

pub fn field_style(node: &Node, item: Option<&Item>, zoom: f32) -> TextStyle {
    let line = item
        .and_then(|item| item.text.as_ref()?.lines.first())
        .map_or(node.font_size * 1.2, |line| line.bottom - line.top);
    let style = TextStyle::new(node.font_size * zoom, f32::from(node.font_weight))
        .family(Family::intern(&node.font_family))
        .tracking(node.typography.letter_spacing * zoom)
        .lh(line * zoom);
    if node.typography.italic {
        style.italic()
    } else {
        style
    }
}

/// The field's left edge and width over a layer `width` wide on screen. A layer that fits its
/// text gets room to type in before the next layout, on the side its lines grow towards.
pub fn field_box(node: &Node, width: f32, zoom: f32) -> (f32, f32) {
    if !node.hugs_text() {
        return (0., width);
    }
    let room = width.max(8.) + node.font_size * zoom * 8.;
    let left = match node.typography.align {
        TextAlign::Center => (width - room) / 2.,
        TextAlign::Right => width - room,
        TextAlign::Start | TextAlign::Left | TextAlign::Justify => 0.,
    };
    (left, room)
}

pub fn field(el: El, node: &Node, height: Option<f32>, zoom: f32) -> El {
    let el = match node.typography.align {
        TextAlign::Start | TextAlign::Left => el,
        TextAlign::Center => el.align(Align::Center),
        TextAlign::Right => el.align(Align::End),
        TextAlign::Justify => el.justify(),
    };
    let across = match node.typography.vertical_align {
        VerticalAlign::Top => return el,
        VerticalAlign::Middle => Align::Center,
        VerticalAlign::Bottom => Align::End,
    };
    match height {
        Some(height) => el.h(height * zoom).align_y(across),
        None => el,
    }
}

/// Type shortcuts while a text layer is being typed in.
pub fn input_key(s: &mut Ink, e: &KeyEvent, tx: &mut Tx) -> bool {
    s.writing.is_some() && (super::caret::key(s, e) || press(s, e, tx))
}

/// The same shortcuts for selected text layers.
pub fn shortcut(s: &mut Ink, e: &KeyEvent, tx: &mut Tx) -> bool {
    let all_text = !s.selection.is_empty()
        && s.selection
            .iter()
            .all(|id| s.shown().node(id).is_some_and(|n| n.kind == Kind::Text));
    all_text && press(s, e, tx)
}

fn press(s: &mut Ink, e: &KeyEvent, tx: &Tx) -> bool {
    let key = if e.mods.alt {
        // On layouts with AltGr, Ctrl+Alt can insert a character.
        if !crate::settings::MAC && matches!(e.key, Key::Text(_)) {
            return false;
        }
        let Some(key) = ['l', 't', 'r', 'j'].into_iter().find(|&key| {
            Chord::new(ChordKey::Char(key))
                .with(ChordMod::Primary)
                .with(ChordMod::Alt)
                .matches_tx(e, tx)
        }) else {
            return false;
        };
        key
    } else if let Key::Command(key) = e.key {
        key
    } else {
        return false;
    };
    let align = match (key, e.mods.shift) {
        ('l', false) => TextAlign::Left,
        ('e', false) => TextAlign::Center,
        ('t', false) if e.mods.alt => TextAlign::Center,
        ('r', false) => TextAlign::Right,
        ('j', false) => TextAlign::Justify,
        (key, shift) => {
            toggle(
                s,
                match (key, shift) {
                    ('b', false) => Toggle::Bold,
                    ('i', false) => Toggle::Italic,
                    ('u', false) => Toggle::Underline,
                    ('x', true) => Toggle::Strikethrough,
                    _ => return false,
                },
            );
            return true;
        }
    };
    change(s, "Align text", |_| kind([("align", json!(align))]));
    true
}
