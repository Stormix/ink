use super::*;
use ink_agent::web::canvas::{Pointer, css_point};
use rune::{Drag, Key, KeyEvent, Mods, Phase, PointerEvent, WheelEvent};

pub(super) const INPUT: &str = "browser/input";

pub(super) fn modifiers(m: Mods) -> u8 {
    let command = m.logo || (cfg!(target_os = "macos") && m.cmd);
    m.alt as u8 | (m.ctrl as u8) << 1 | (command as u8) << 2 | (m.shift as u8) << 3
}

/// Makes a page the one that the bar, the keys and the menu are about. A page that rests wakes
/// up, because selecting it is using it.
pub(super) fn select(s: &mut Ink, index: usize, tx: &mut Tx) {
    let b = &mut s.browser;
    if b.at != index || b.mode == Mode::Design {
        b.leave();
        b.at = index;
        b.mode = Mode::Selected;
        tx.blur();
    }
}

pub(super) fn interact(s: &mut Ink, tx: &mut Tx) {
    if s.browser.frame().is_some_and(Frame::ready) && s.finish_drafts() {
        s.browser.clear_pick();
        s.browser.mode = Mode::Interact;
        tx.focus_when_shown(INPUT, false);
    }
}

pub(super) fn pick(s: &mut Ink, tx: &mut Tx) {
    if !s.browser.frame().is_some_and(Frame::ready) {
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
        b.held = true;
        probe(b, [0., 0.], Some(pick.id));
    }
}

/// Picks the element before, after or inside the picked one.
fn step(b: &mut State, to: Walk) {
    if let Some(pick) = &b.pick {
        b.held = true;
        b.ticket += 1;
        b.send(Action::Step {
            from: pick.id.clone(),
            to,
            ticket: b.ticket,
        });
    }
}

pub(super) fn move_browser(s: &mut Ink, index: usize, d: &mut Drag, tx: &mut Tx) {
    if d.phase == Phase::Down {
        select(s, index, tx);
        let b = &mut s.browser;
        b.settle();
        if let Some(frame) = b.frame() {
            d.data_xy = [frame.area.x, frame.area.y];
        }
    }
    let zoom = s.view.camera.zoom;
    let moved = !d.cancelled() && (d.dx != 0. || d.dy != 0.);
    let b = &mut s.browser;
    if let Some(frame) = b.frames.get_mut(index) {
        frame.area.x = d.data_xy[0] + if d.cancelled() { 0. } else { d.dx / zoom };
        frame.area.y = d.data_xy[1] + if d.cancelled() { 0. } else { d.dy / zoom };
    }
    if moved {
        b.touch();
    }
}

pub(super) fn hover(s: &mut Ink, index: usize, e: PointerEvent, tx: &mut Tx) {
    let at = css_point([e.x, e.y], s.view.camera.zoom);
    let b = &mut s.browser;
    if !b.is_focused(index) {
        return;
    }
    match b.mode {
        Mode::Pick { .. } if !b.held => probe(b, at, None),
        Mode::Interact if !b.pressed => b.send(Action::Pointer {
            at,
            phase: Pointer::Move,
            modifiers: modifiers(tx.mods()),
            count: 0,
        }),
        _ => {}
    }
}

/// The press that picks an element, and the drag that takes it out of the page.
fn pick_drag(s: &mut Ink, d: &mut Drag) {
    let zoom = s.view.camera.zoom;
    let at = css_point([d.x, d.y], zoom);
    let b = &mut s.browser;
    if d.phase == Phase::Down {
        let inside = b.pick.as_ref().is_some_and(|p| {
            at[0] >= p.x && at[0] < p.x + p.width && at[1] >= p.y && at[1] < p.y + p.height
        });
        if !b.held || !inside {
            b.pick = None;
            probe(b, at, None);
        }
        b.held = true;
        b.drag = None;
    }
    if b.drag.is_none() && d.phase != Phase::Down && d.dx.hypot(d.dy) >= drop::START {
        b.drag = Some(drop::Drag {
            from: css_point([d.start_x, d.start_y], zoom),
            landing: None,
            released: false,
        });
    }
    let Some(from) = b.drag.as_ref().map(|drag| drag.from) else {
        return;
    };
    // Back over its own page there is nowhere to land, which is how to change one's mind.
    let outside = d.x < 0. || d.y < 0. || d.x >= d.w || d.y >= d.h;
    let [x, y] = d.window;
    let [l, t, r, bottom] = s.insets();
    let canvas = x >= l && y >= t && x <= s.view.size[0] - r && y <= s.view.size[1] - bottom;
    let landing = (outside && canvas).then(|| {
        let (grip, size) = match &s.browser.pick {
            Some(p) => (
                [
                    (from[0] - p.x).clamp(0., p.width),
                    (from[1] - p.y).clamp(0., p.height),
                ],
                [p.width, p.height],
            ),
            None => ([0., 0.], [0., 0.]),
        };
        drop::landing(s, s.view.to_world([x, y]), grip, size)
    });
    let b = &mut s.browser;
    if let Some(drag) = &mut b.drag {
        drag.landing = landing;
    }
    if d.phase != Phase::Up {
        return;
    }
    match b.drag.as_mut().and_then(|drag| drag.landing.take()) {
        Some(landing) if b.pick.is_some() => {
            b.drag = None;
            import(s, true, false, Some(landing));
        }
        Some(landing) => {
            if let Some(drag) = &mut b.drag {
                drag.landing = Some(landing);
                drag.released = true;
            }
        }
        None => b.drag = None,
    }
}

pub(super) fn drag(s: &mut Ink, index: usize, d: &mut Drag, tx: &mut Tx) {
    let at = css_point([d.x, d.y], s.view.camera.zoom);
    if d.cancelled() {
        s.browser.leave();
        return;
    }
    if !s.browser.is_focused(index) {
        if d.phase == Phase::Down {
            select(s, index, tx);
            if d.clicks == 2 {
                interact(s, tx);
            }
        }
        return;
    }
    let b = &mut s.browser;
    match b.mode {
        Mode::Pick { .. } => pick_drag(s, d),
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
            if d.clicks == 2 {
                interact(s, tx);
            }
        }
        _ => {}
    }
}

pub(super) fn wheel(s: &mut Ink, index: usize, e: WheelEvent, _: &mut Tx) -> bool {
    let b = &s.browser;
    if !b.is_focused(index) || b.mode != Mode::Interact || e.mods.cmd || e.mods.ctrl {
        return false;
    }
    let scale = s.view.camera.zoom;
    b.send(Action::Wheel {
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

/// Marks the page as holding something typed, which keeps it from being unloaded by itself.
pub(super) fn typed(b: &mut State) {
    if let Some(frame) = b.frame_mut() {
        frame.typed = true;
    }
}

pub fn key(s: &mut Ink, e: &KeyEvent, tx: &mut Tx) -> bool {
    let b = &s.browser;
    if b.dialog.is_some() || !b.focused().is_some_and(|frame| frame.on_page(s)) || s.open.is_some()
    {
        return false;
    }
    if tx.focused().is_some_and(|id| id != INPUT) && tx.text_focused() {
        return false;
    }
    if e.key == Key::Escape {
        match s.browser.mode {
            Mode::Design => return false,
            Mode::Pick { .. } if s.browser.drag.is_some() => s.browser.drag = None,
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
    if matches!(s.browser.mode, Mode::Pick { .. }) && s.browser.pick.is_some() {
        match e.key {
            Key::Up => parent(s, tx),
            Key::Down => step(&mut s.browser, Walk::Child),
            Key::Left => step(&mut s.browser, Walk::Before),
            Key::Right => step(&mut s.browser, Walk::After),
            _ => return false,
        }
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
            typed(&mut s.browser);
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
    if matches!(e.key, Key::Backspace | Key::Delete) {
        typed(&mut s.browser);
    }
    s.browser.send(Action::Key {
        key: key.into(),
        code,
        modifiers: modifiers(e.mods),
    });
    true
}
