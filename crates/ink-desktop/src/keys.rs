//! Keys that depend on what the canvas is doing. `settings` lists and runs the other shortcuts.

use ink_model::{Kind, Node, Point};
use rune::{ClipboardContent, Key, KeyEvent, Tx};

use crate::{
    appearance,
    canvas::{self, Gesture, set_tool},
    canvas_tools,
    edit::{self, Order},
    path, settings,
    state::{Ink, Tool},
    typography,
};

pub fn paste(tx: &mut Tx) {
    tx.read_clipboard(|s: &mut Ink, content: &ClipboardContent, tx: &mut Tx| {
        edit::paste(s, content, tx)
    });
}

pub fn select_all(s: &mut Ink) {
    let ids = match s.selection.first() {
        Some(id) => s.shown().siblings(id).to_vec(),
        None => s.shown().document.roots.clone(),
    };
    let ids = ids
        .into_iter()
        .filter(|id| !s.shown().is_locked(id))
        .collect();
    s.select(ids);
}

pub fn down(s: &mut Ink, e: &KeyEvent, tx: &mut Tx) -> bool {
    if s.confirm.is_some()
        || s.chat.is_viewing()
        || s.token_review.is_some()
        || crate::shapes::icons_open(s)
    {
        return false;
    }
    if settings::is_open(s) {
        return settings::press(s, e, tx);
    }
    let typing = tx.text_focused();
    if e.key == Key::Escape && s.grab.as_ref().is_some_and(|g| g.spacing) {
        s.cancel_preview();
        return true;
    }
    if tx.focused() == Some("toggle-layers") && matches!(e.key, Key::Backspace | Key::Delete) {
        return true;
    }
    if !typing && e.key == Key::Escape && (s.open.take().is_some() || appearance::escape(s)) {
        return true;
    }
    if !typing && path::key(s, e, tx) {
        return true;
    }
    if !typing && typography::shortcut(s, e, tx) {
        return true;
    }
    if settings::press(s, e, tx) {
        return true;
    }
    if typing {
        return false;
    }
    if !matches!(e.key, Key::Left | Key::Right | Key::Up | Key::Down) {
        s.settle_nudge();
    }
    let plain = !e.mods.cmd && !e.mods.alt;
    match &e.key {
        Key::Text(text) if text == " " => {
            s.panning = true;
            true
        }
        Key::Text(text) if plain && text.eq_ignore_ascii_case("z") => {
            if matches!(s.gesture, Gesture::Idle) {
                canvas_tools::hold(s, e.mods.shift);
            }
            true
        }
        Key::Escape => escape(s),
        Key::Enter if e.mods.shift => {
            canvas_tools::select_parents(s);
            true
        }
        Key::Enter => enter(s, tx),
        Key::Tab if plain && s.editing.is_none() => {
            if e.mods.shift {
                canvas_tools::previous_sibling(s);
            } else {
                canvas_tools::next_sibling(s);
            }
            true
        }
        Key::Delete | Key::Backspace => {
            edit::delete(s);
            true
        }
        Key::Left | Key::Right | Key::Up | Key::Down if !s.selection.is_empty() => {
            let step = settings::nudge_step(e.mods.shift);
            let by = match e.key {
                Key::Left => Point { x: -step, y: 0. },
                Key::Right => Point { x: step, y: 0. },
                Key::Up => Point { x: 0., y: -step },
                _ => Point { x: 0., y: step },
            };
            nudge(s, by, tx);
            true
        }
        _ => false,
    }
}

pub fn up(s: &mut Ink, e: &KeyEvent, tx: &mut Tx) -> bool {
    if crate::voice::key_up(s, e, tx) {
        return true;
    }
    let Key::Text(text) = &e.key else {
        return false;
    };
    if text == " " && s.panning {
        s.panning = false;
        return true;
    }
    text.eq_ignore_ascii_case("z") && canvas_tools::release(s)
}

fn nudge(s: &mut Ink, by: Point, tx: &Tx) {
    // Arrows step through a row or column instead of moving off its layout.
    if let Some(id) = s.single().filter(|id| edit::is_flowed(s.shown(), id)) {
        let column = s
            .shown()
            .parent(id)
            .and_then(|parent| s.shown().node(parent))
            .is_some_and(|n| n.layout.direction == ink_model::Direction::Column);
        let along = if column { by.y } else { by.x };
        if along != 0. {
            edit::reorder(
                s,
                if along > 0. {
                    Order::Forward
                } else {
                    Order::Backward
                },
            );
        }
        return;
    }
    s.nudge(by, tx.clock());
}

fn escape(s: &mut Ink) -> bool {
    if !matches!(s.gesture, Gesture::Idle) {
        canvas::cancel(s);
    } else if s.tool != Tool::Select {
        set_tool(s, Tool::Select);
    } else if s.ext.canvas_tools.scaling {
        s.ext.canvas_tools.scaling = false;
    } else if crate::prototype::posing::escape(s) {
    } else if !settings::MAC
        && let Some(parent) = s.single().and_then(|id| s.shown().parent(id))
    {
        s.select(vec![parent.to_owned()]);
    } else {
        s.select(vec![]);
    }
    true
}

/// Whether a layer has text or anchors to edit on the canvas.
pub fn has_content(node: &Node) -> bool {
    matches!(node.kind, Kind::Text | Kind::Path) || crate::shapes::is_note(node)
}

fn enter(s: &mut Ink, tx: &mut Tx) -> bool {
    let node = s.single().and_then(|id| s.shown().node(id));
    if let Some(id) = node
        .filter(|node| has_content(node))
        .map(|node| node.id.clone())
    {
        canvas::edit_content(s, &id, tx);
        return true;
    }
    canvas_tools::enter_children(s)
}
