use super::*;
use ink_agent::web::canvas::{Pointer, css_point};
use rune::{Drag, Key, KeyEvent, Mods, Phase, PointerEvent, WheelEvent};

pub(super) const INPUT: &str = "browser/input";

pub(super) fn modifiers(m: Mods) -> u8 {
    let command = m.logo || (cfg!(target_os = "macos") && m.cmd);
    m.alt as u8 | (m.ctrl as u8) << 1 | (command as u8) << 2 | (m.shift as u8) << 3
}

pub(super) fn interact(s: &mut Ink, tx: &mut Tx) {
    if s.browser.ready() && s.finish_drafts() {
        s.browser.clear_pick();
        s.browser.mode = Mode::Interact;
        tx.focus_when_shown(INPUT, false);
    }
}

pub(super) fn pick(s: &mut Ink, tx: &mut Tx) {
    if !s.browser.ready() {
        return;
    }
    let b = &mut s.browser;
    if let Mode::Pick { resume } = b.mode {
        b.clear_pick();
        b.mode = Mode::Selected;
        if resume {
            interact(s, tx);
        }
    } else {
        let resume = b.mode == Mode::Interact;
        b.leave();
        b.mode = Mode::Pick { resume };
        tx.blur();
    }
}

fn probe(b: &mut State, at: [f32; 2], parent: Option<String>) {
    b.ticket += 1;
    b.send(Action::Pick {
        at,
        parent,
        ticket: b.ticket,
    });
}

pub(super) fn parent(s: &mut Ink, _: &mut Tx) {
    let b = &mut s.browser;
    if let Some(pick) = b.pick.take() {
        b.frozen = true;
        probe(b, [0., 0.], Some(pick.id));
    }
}

pub(super) fn move_browser(s: &mut Ink, d: &mut Drag, tx: &mut Tx) {
    let b = &mut s.browser;
    if d.phase == Phase::Down {
        b.leave();
        b.mode = Mode::Selected;
        tx.blur();
        d.data_xy = [b.area.x, b.area.y];
    }
    let zoom = s.view.camera.zoom;
    b.area.x = d.data_xy[0] + if d.cancelled() { 0. } else { d.dx / zoom };
    b.area.y = d.data_xy[1] + if d.cancelled() { 0. } else { d.dy / zoom };
}

pub(super) fn hover(s: &mut Ink, e: PointerEvent, tx: &mut Tx) {
    let at = css_point([e.x, e.y], s.view.camera.zoom);
    let b = &mut s.browser;
    match b.mode {
        Mode::Pick { .. } if !b.frozen => probe(b, at, None),
        Mode::Interact if !b.pressed => b.send(Action::Pointer {
            at,
            phase: Pointer::Move,
            modifiers: modifiers(tx.mods()),
            count: 0,
        }),
        _ => {}
    }
}

pub(super) fn drag(s: &mut Ink, d: &mut Drag, tx: &mut Tx) {
    let at = css_point([d.x, d.y], s.view.camera.zoom);
    if d.cancelled() {
        s.browser.leave();
        return;
    }
    let b = &mut s.browser;
    match b.mode {
        Mode::Pick { .. } => {
            if d.phase == Phase::Down {
                let inside = b.pick.as_ref().is_some_and(|p| {
                    at[0] >= p.x && at[0] < p.x + p.width && at[1] >= p.y && at[1] < p.y + p.height
                });
                if !b.frozen || !inside {
                    b.pick = None;
                    probe(b, at, None);
                }
                b.frozen = true;
            }
            if d.phase == Phase::Up && (d.x < 0. || d.y < 0. || d.x >= d.w || d.y >= d.h) {
                let [x, y] = d.window;
                let [l, t, r, bottom] = s.insets();
                if x < l || y < t || x > s.view.size[0] - r || y > s.view.size[1] - bottom {
                    return;
                }
                let p = s.view.to_world([x, y]);
                if s.browser.pick.is_some() {
                    import(s, true, false, Some([p.x, p.y]));
                } else {
                    s.browser.drop_at = Some([p.x, p.y]);
                }
            }
        }
        Mode::Interact => {
            if d.phase == Phase::Down {
                b.pressed = true;
                tx.focus_when_shown(INPUT, false);
            }
            if !b.pressed {
                return;
            }
            let phase = match d.phase {
                Phase::Down => Pointer::Down,
                Phase::Move => Pointer::Move,
                Phase::Up => {
                    b.pressed = false;
                    Pointer::Up
                }
            };
            b.send(Action::Pointer {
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
        _ if d.phase == Phase::Down => {
            tx.blur();
            b.mode = Mode::Selected;
            if d.clicks == 2 {
                interact(s, tx);
            }
        }
        _ => {}
    }
}

pub(super) fn wheel(s: &mut Ink, e: WheelEvent, _: &mut Tx) -> bool {
    if s.browser.mode != Mode::Interact || e.mods.cmd || e.mods.ctrl {
        return false;
    }
    let scale = s.view.camera.zoom;
    s.browser.send(Action::Wheel {
        at: css_point([e.x, e.y], scale),
        delta: css_point([-e.dx, -e.dy], scale),
        modifiers: modifiers(e.mods),
    });
    true
}

/// What the web calls a key, and its code.
pub(super) fn named(key: &Key) -> Option<(&'static str, u32)> {
    Some(match key {
        Key::Enter => ("Enter", 13),
        Key::Backspace => ("Backspace", 8),
        Key::Delete => ("Delete", 46),
        Key::Left => ("ArrowLeft", 37),
        Key::Right => ("ArrowRight", 39),
        Key::Up => ("ArrowUp", 38),
        Key::Down => ("ArrowDown", 40),
        Key::Home => ("Home", 36),
        Key::End => ("End", 35),
        Key::Tab => ("Tab", 9),
        Key::PageUp => ("PageUp", 33),
        Key::PageDown => ("PageDown", 34),
        _ => return None,
    })
}

pub fn key(s: &mut Ink, e: &KeyEvent, tx: &mut Tx) -> bool {
    if s.browser.dialog.is_some() || !s.browser.on_page(s) || s.open.is_some() {
        return false;
    }
    if tx.focused().is_some_and(|id| id != INPUT) && tx.text_focused() {
        return false;
    }
    if e.key == Key::Escape {
        match s.browser.mode {
            Mode::Design => return false,
            Mode::Pick { .. } => pick(s, tx),
            _ => {
                s.browser.leave();
                tx.blur();
            }
        }
        return true;
    }
    if s.browser.mode == Mode::Selected && e.key == Key::Enter && tx.focused().is_none() {
        interact(s, tx);
        return true;
    }
    if s.browser.mode != Mode::Interact {
        return false;
    }
    let (key, code) = match &e.key {
        Key::Text(t) => {
            if tx.focused() == Some(INPUT) {
                return false;
            }
            s.browser.send(Action::Text(t.clone()));
            return true;
        }
        Key::Command(c) if c.eq_ignore_ascii_case(&'v') => return false,
        Key::Command(c) => {
            s.browser.send(Action::Key {
                key: c.to_string(),
                code: c.to_ascii_uppercase() as u32,
                modifiers: modifiers(e.mods),
            });
            return true;
        }
        other => match named(other) {
            Some(named) => named,
            None => return true,
        },
    };
    s.browser.send(Action::Key {
        key: key.into(),
        code,
        modifiers: modifiers(e.mods),
    });
    true
}
