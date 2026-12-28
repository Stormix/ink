use ink_agent::web::canvas::{Action, Pointer};
use rune::{Cursor, Drag, Key, KeyEvent, Mods, Phase, PointerEvent, Tx, WheelEvent};

use super::{ADDRESS, PAGE, close_tab, is_open, new_tab};
use crate::{browser::input::named, state::Ink};

fn modifiers(m: Mods) -> u8 {
    crate::browser::input::modifiers(m)
}

fn local(s: &Ink, x: f32, y: f32) -> [f32; 2] {
    [x, y].map(|v| v / s.web.zoom())
}

fn probe(s: &mut Ink, at: [f32; 2], parent: Option<String>) {
    let Some(page) = s.web.page_mut() else { return };
    page.ticket += 1;
    page.send(Action::Pick {
        at,
        parent,
        ticket: page.ticket,
    });
}

pub(super) fn pick(s: &mut Ink, tx: &mut Tx) {
    let Some(page) = s.web.page_mut().filter(|page| page.ready()) else {
        return;
    };
    let on = !page.picking;
    page.stop_picking();
    page.picking = on;
    tx.blur();
}

pub(super) fn parent(s: &mut Ink, _: &mut Tx) {
    let pick = s.web.page_mut().and_then(|page| page.pick.take());
    if let Some(pick) = pick {
        probe(s, [0., 0.], Some(pick.id));
    }
}

pub(super) fn cursor(name: &str) -> Cursor {
    match name {
        "pointer" => Cursor::Pointer,
        "text" | "vertical-text" => Cursor::Text,
        "grab" | "-webkit-grab" => Cursor::Grab,
        "grabbing" | "-webkit-grabbing" => Cursor::Grabbing,
        "not-allowed" | "no-drop" => Cursor::NotAllowed,
        "move" => Cursor::Move,
        "all-scroll" => Cursor::AllScroll,
        "crosshair" => Cursor::Crosshair,
        "cell" => Cursor::Cell,
        "alias" => Cursor::Alias,
        "copy" => Cursor::Copy,
        "help" => Cursor::Help,
        "wait" => Cursor::Wait,
        "progress" => Cursor::Progress,
        "zoom-in" | "-webkit-zoom-in" => Cursor::ZoomIn,
        "zoom-out" | "-webkit-zoom-out" => Cursor::ZoomOut,
        "none" => Cursor::Hidden,
        "col-resize" => Cursor::ResizeColumn,
        "row-resize" => Cursor::ResizeRow,
        "ew-resize" | "e-resize" | "w-resize" => Cursor::ResizeEw,
        "ns-resize" | "n-resize" | "s-resize" => Cursor::ResizeNs,
        "nesw-resize" | "ne-resize" | "sw-resize" => Cursor::ResizeNesw,
        "nwse-resize" | "nw-resize" | "se-resize" => Cursor::ResizeNwse,
        _ => Cursor::Default,
    }
}

/// Moving over the page and scrolling it changes nothing in Ink until the page answers, so none
/// of these draw the window again.
pub(super) fn hover(s: &mut Ink, e: PointerEvent, tx: &mut Tx) {
    tx.live_only();
    let at = local(s, e.x, e.y);
    let Some(page) = s.web.page() else { return };
    if page.capture.is_some() {
        return;
    }
    if page.picking {
        if !page.frozen {
            probe(s, at, None);
        }
    } else if !page.pressed {
        page.send(Action::Pointer {
            at,
            phase: Pointer::Move,
            modifiers: modifiers(tx.mods()),
            count: 0,
        });
    }
}

/// Tells the page that the pointer left, so nothing on it stays highlighted.
pub(super) fn leave(s: &mut Ink, inside: bool, tx: &mut Tx) {
    tx.live_only();
    let page = s.web.page().filter(|page| !page.pressed && !page.picking);
    if let Some(page) = page.filter(|page| !inside && page.capture.is_none()) {
        page.send(Action::Pointer {
            at: [-1., -1.],
            phase: Pointer::Move,
            modifiers: 0,
            count: 0,
        });
    }
}

pub(super) fn drag(s: &mut Ink, d: &mut Drag, tx: &mut Tx) {
    let at = local(s, d.x, d.y);
    let Some(page) = s.web.page_mut() else { return };
    if d.cancelled() {
        page.pressed = false;
        page.send(Action::Release);
        return;
    }
    if page.capture.is_some() {
        return;
    }
    if page.picking {
        if d.phase == Phase::Down {
            page.pick = None;
            page.frozen = true;
            probe(s, at, None);
        }
        return;
    }
    if d.phase != Phase::Down {
        tx.live_only();
    }
    let phase = match d.phase {
        Phase::Down => {
            page.pressed = true;
            tx.focus_when_shown(PAGE, false);
            Pointer::Down
        }
        Phase::Move => Pointer::Move,
        Phase::Up => Pointer::Up,
    };
    if !page.pressed {
        return;
    }
    if phase == Pointer::Up {
        page.pressed = false;
    }
    page.send(Action::Pointer {
        at,
        phase,
        modifiers: modifiers(tx.mods()),
        count: if phase == Pointer::Move {
            0
        } else {
            d.clicks.clamp(1, 3) as u8
        },
    });
}

pub(super) fn wheel(s: &mut Ink, e: WheelEvent, tx: &mut Tx) -> bool {
    tx.live_only();
    let (at, delta) = (local(s, e.x, e.y), local(s, -e.dx, -e.dy));
    if let Some(page) = s.web.page().filter(|page| page.capture.is_none()) {
        page.send(Action::Wheel {
            at,
            delta,
            modifiers: modifiers(e.mods),
        });
    }
    true
}

pub fn key(s: &mut Ink, e: &KeyEvent, tx: &mut Tx) -> bool {
    if !is_open(s) || s.open.is_some() {
        return false;
    }
    if e.key == Key::Escape && s.web.page().is_some_and(|page| page.picking) {
        if let Some(page) = s.web.page_mut() {
            page.stop_picking();
        }
        return true;
    }
    let Some(focused) = tx.focused().filter(|id| id.starts_with("web/")) else {
        return false;
    };
    let in_page = focused == PAGE;
    if let Key::Command(c) = &e.key {
        match c.to_ascii_lowercase() {
            'l' => tx.focus(ADDRESS, true),
            't' => new_tab(s, tx),
            'w' => {
                if let Some(id) = s.web.page().map(|page| page.id) {
                    close_tab(s, id, tx);
                }
            }
            'r' => super::view::reload(s, tx),
            '[' if in_page => super::view::step(s, Action::Back),
            ']' if in_page => super::view::step(s, Action::Forward),
            // The text field takes the paste and passes it on.
            'v' => return false,
            _ if !in_page => return false,
            c => {
                if let Some(page) = s.web.page() {
                    page.send(Action::Key {
                        key: c.to_string(),
                        code: c.to_ascii_uppercase() as u32,
                        modifiers: modifiers(e.mods),
                    });
                }
            }
        }
        return true;
    }
    if focused == ADDRESS && e.key == Key::Escape {
        // Leaving the field also takes back what was typed.
        if s.web.page().is_some_and(super::Page::ready) {
            tx.focus_when_shown(PAGE, false);
        } else {
            tx.blur();
        }
        return true;
    }
    if !in_page {
        return false;
    }
    if e.key == Key::Escape && s.web.page().is_none_or(|page| !page.ready()) {
        tx.blur();
        return true;
    }
    if matches!(e.key, Key::Text(_)) {
        return false;
    }
    let Some((key, code)) = named(&e.key) else {
        return e.key != Key::Escape || {
            if let Some(page) = s.web.page() {
                page.send(Action::Key {
                    key: "Escape".into(),
                    code: 27,
                    modifiers: 0,
                });
            }
            tx.blur();
            true
        };
    };
    if let Some(page) = s.web.page() {
        page.send(Action::Key {
            key: key.into(),
            code,
            modifiers: modifiers(e.mods),
        });
    }
    true
}
