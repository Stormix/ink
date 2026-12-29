//! The caret and selection over styled text. Rune's own field sets everything in one style, so
//! over text with several it only takes the typing, and these follow the glyphs the scene draws.

use std::ops::Range;

use ink_model::{Node, Point, Rect};
use ink_scene::text::{Carets, Fonts};
use rune::{Cursor, Drag, El, Key, KeyEvent, Phase, Tx, el};

use super::parts;
use crate::{
    settings::MAC,
    state::Ink,
    theme::{ink, opposite},
};

/// How long the caret shows and hides, in seconds.
const BLINK: f64 = 0.5;
const WIDTH: f32 = 1.5;

#[derive(Default)]
pub struct State {
    /// Where Up and Down put the caret, and how far along the line it wants to be.
    column: Option<(usize, f32)>,
    /// The caret as last seen, and when it got there.
    since: Option<(usize, f64)>,
    hidden: bool,
}

/// Where the caret can go in a layer, if the field can't tell.
fn carets(s: &Ink, id: &str) -> Option<(Carets, f32)> {
    let shown = s.shown();
    let node: &Node = shown.node(id)?;
    if !node.typography.is_rich() {
        return None;
    }
    let carets = Fonts::of(&shown.document).carets(node, shown.local(id)?)?;
    Some((carets, node.font_size))
}

/// Whether the layer being typed in gets its caret from here.
pub fn draws(s: &Ink) -> bool {
    let id = s.writing.as_ref().map(|writing| writing.id.as_str());
    id.is_some_and(|id| carets(s, id).is_some())
}

fn covers(carets: &Carets, part: &Range<usize>, zoom: f32) -> impl Iterator<Item = El> {
    let color = ink().selection.alpha(0.25);
    let rects = carets.cover(part).into_iter().enumerate();
    rects.map(
        move |(
            index,
            Rect {
                x,
                y,
                width,
                height,
            },
        )| {
            el().key(format!("text-selection/{index}"))
                .absolute(x * zoom, y * zoom)
                .size(width * zoom, height * zoom)
                .fill(color)
                .outline(1., 0., opposite(color).alpha(0.65))
        },
    )
}

/// What goes over the layer while it is typed in, and what takes the pointer there.
pub fn over(s: &Ink, [width, height]: [f32; 2]) -> Vec<El> {
    let Some(writing) = &s.writing else {
        return vec![];
    };
    let Some((carets, size)) = carets(s, &writing.id) else {
        return vec![];
    };
    let zoom = s.view.camera.zoom;
    let (start, end) = writing.edit.range();
    let mut out: Vec<El> = covers(&carets, &(start..end), zoom).collect();
    if start == end && !s.ext.typography.caret.hidden {
        let at = carets.at(end, size);
        out.push(
            el().key("text-caret")
                .absolute(at.x * zoom - WIDTH / 2., at.y * zoom)
                .size(WIDTH, at.height * zoom)
                .fill(ink().selection)
                .outline(1., 0., opposite(ink().selection)),
        );
    }
    out.push(
        el().key("text-pointer")
            .absolute(0., 0.)
            .size(width, height)
            .cursor(Cursor::Text)
            .on_drag(drag),
    );
    out
}

/// The words that stay chosen after typing, to draw over their layer.
pub fn kept(s: &Ink) -> Option<(String, Vec<El>)> {
    if s.writing.is_some() {
        return None;
    }
    let part = parts::current(s)?;
    let shown = s.shown();
    let node = shown.node(&part.id)?;
    let carets = Fonts::of(&shown.document).carets(node, shown.local(&part.id)?)?;
    let covers = covers(&carets, &part.range, s.view.camera.zoom).collect();
    Some((part.id, covers))
}

fn drag(s: &mut Ink, d: &mut Drag, tx: &mut Tx) {
    if d.phase == Phase::Up {
        return;
    }
    let zoom = s.view.camera.zoom;
    let Some((carets, _)) = s
        .writing
        .as_ref()
        .and_then(|writing| carets(s, &writing.id))
    else {
        return;
    };
    let at = |x: f32, y: f32| {
        carets.nearest(Point {
            x: x / zoom,
            y: y / zoom,
        })
    };
    let (from, to) = (at(d.start_x, d.start_y), at(d.x, d.y));
    let extends = tx.mods().shift;
    let Some(writing) = &mut s.writing else {
        return;
    };
    let text = writing.edit.text.as_str();
    let around = |byte: usize| match d.clicks {
        0 | 1 => byte..byte,
        2 => word(text, byte),
        _ => carets.edges(byte),
    };
    let (first, last) = (around(from), around(to));
    let (anchor, focus) = if to < from {
        (first.end, last.start)
    } else {
        (first.start, last.end)
    };
    if d.phase == Phase::Down {
        d.data = if extends && d.clicks < 2 {
            writing.edit.anchor as f32
        } else {
            -1.
        };
    }
    let anchor = if d.data < 0. { anchor } else { d.data as usize };
    writing.edit.set_selection(anchor, focus);
    s.ext.typography.caret.column = None;
    if d.phase == Phase::Down {
        tx.focus("writing", false);
    }
}

/// The word around a byte, or the run of spaces or signs there.
fn word(text: &str, byte: usize) -> Range<usize> {
    let byte = text.floor_char_boundary(byte);
    let class = |char: char| match char {
        '\n' | '\r' => 0,
        char if char.is_whitespace() => 1,
        char if char.is_alphanumeric() || char == '_' || char == '\'' || char == '’' => 2,
        _ => 3,
    };
    let after = text[byte..].chars().next().map(class);
    let before = text[..byte].chars().next_back().map(class);
    // At the end of a word the pointer is still on it.
    let on = match (before, after) {
        (Some(2), Some(after)) if after != 2 => 2,
        (_, Some(after)) if after != 0 => after,
        (Some(before), _) if before != 0 => before,
        _ => return byte..byte,
    };
    let left = text[..byte]
        .chars()
        .rev()
        .take_while(|char| class(*char) == on);
    let right = text[byte..].chars().take_while(|char| class(*char) == on);
    let left: usize = left.map(char::len_utf8).sum();
    let right: usize = right.map(char::len_utf8).sum();
    byte - left..byte + right
}

/// Moves the caret between lines, which only the scene knows here.
pub fn key(s: &mut Ink, e: &KeyEvent) -> bool {
    let lines = matches!(e.key, Key::Up | Key::Down);
    let edges = matches!(e.key, Key::Home | Key::End) && !MAC;
    if !(lines || edges) || e.mods.cmd || e.mods.alt {
        return false;
    }
    let Some((focus, (carets, size))) = s
        .writing
        .as_ref()
        .and_then(|writing| Some((writing.edit.focus, carets(s, &writing.id)?)))
    else {
        return false;
    };
    let column = s.ext.typography.caret.column.filter(|(at, _)| *at == focus);
    let x = column.map_or_else(|| carets.at(focus, size).x, |(_, x)| x);
    let next = match e.key {
        Key::Up => carets.beside(focus, false, x),
        Key::Down => carets.beside(focus, true, x),
        Key::Home => carets.edges(focus).start,
        _ => carets.edges(focus).end,
    };
    s.ext.typography.caret.column = lines.then_some((next, x));
    if let Some(writing) = &mut s.writing {
        let anchor = if e.mods.shift {
            writing.edit.anchor
        } else {
            next
        };
        writing.edit.set_selection(anchor, next);
    }
    true
}

/// Blinks the caret. True when it has to be drawn again.
pub fn poll(s: &mut Ink, now: f64) -> bool {
    let focus = s.writing.as_ref().map(|writing| writing.edit.focus);
    let state = &mut s.ext.typography.caret;
    let Some(focus) = focus else {
        *state = State::default();
        return false;
    };
    let since = match state.since {
        Some((at, since)) if at == focus => since,
        _ => now,
    };
    state.since = Some((focus, since));
    let hidden = ((now - since) / BLINK) as u64 % 2 == 1;
    std::mem::replace(&mut state.hidden, hidden) != hidden && draws(s)
}
