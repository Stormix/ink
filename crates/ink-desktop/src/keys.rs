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

fn window_focus(s: &Ink, e: &KeyEvent, tx: &mut Tx) -> bool {
    let cycle = e.key == Key::Function(6);
    if s.open.is_some() || e.mods.alt || e.mods.cmd && (!cycle || settings::MAC) {
        return false;
    }
    if !cycle && (tx.focused().is_none() || !matches!(e.key, Key::Escape | Key::Tab)) {
        return false;
    }
    let at = s.place();
    let scopes = [
        Some("window-corner"),
        Some("titlebar"),
        Some("window-actions-bar"),
        (at.left_width > 0.).then_some("layers"),
        at.foot.map(|_| "tools"),
        at.right_panel.map(|_| {
            if crate::browser::panel::is_open(s) {
                "web"
            } else if crate::extensions::history_open(s) {
                "history-panel"
            } else if crate::extensions::drawer_open(s) {
                "tools-panel"
            } else if crate::requests::review_open(s) {
                "requests"
            } else {
                "inspector"
            }
        }),
        at.timeline.map(|_| "timeline"),
        at.foot.map(|_| "page-bar"),
        at.foot
            .filter(|foot| crate::extensions::history::strip::fits(s, *foot))
            .map(|_| "history-strip"),
        (at.left_width == 0. && at.ask.is_some()).then_some(
            if crate::chat::conversation_shown(s) {
                "chat-card"
            } else {
                "chat/composer"
            },
        ),
        at.foot.map(|_| "zoom-bar"),
    ];
    let current = scopes
        .iter()
        .position(|scope| scope.is_some_and(|key| tx.focus_within(key)));
    if cycle {
        let next = if e.mods.shift {
            scopes[..current.unwrap_or(scopes.len())]
                .iter()
                .rev()
                .flatten()
                .next()
        } else {
            scopes[current.map_or(0, |i| i + 1)..]
                .iter()
                .flatten()
                .next()
        };
        if let Some(&key) = next {
            tx.focus_next_in(key, true);
        } else {
            tx.blur();
        }
        return true;
    }
    if current.is_some() && e.key == Key::Escape && !tx.text_focused() {
        tx.blur();
        return true;
    }
    false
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
    if window_focus(s, e, tx) {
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
        Key::Tab if plain && s.editing.is_none() && tx.focused().is_none() => {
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
    if crate::prototype::cancel_drag(s) {
        return true;
    }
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
    matches!(node.kind, Kind::Text | Kind::Path)
        || crate::shapes::is_note(node)
        || crate::path::can_preview(node)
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
    // A frame opens on Enter even when a model is its background.
    canvas_tools::enter_children(s) || crate::appearance::turn_selected_model(s)
}
