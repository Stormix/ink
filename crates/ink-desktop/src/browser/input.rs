use super::*;
use hand::Keyed;
use ink_agent::web::canvas::css_point;
use rune::{Drag, Key, KeyEvent, Phase, PointerEvent, WheelEvent};

pub(super) const INPUT: &str = "browser/input";
/// The address field of the bar.
pub(super) const ADDRESS: &str = "browser/url";

/// Makes a page the one that the bar, the keys and the menu are about. A page that rests wakes
/// up, because selecting it is using it.
pub(super) fn select(s: &mut Ink, index: usize, tx: &mut Tx) {
    let b = &mut s.browser;
    if b.at != index || b.mode == Mode::Design {
        b.leave();
        b.at = index;
        b.mode = Mode::Selected;
        b.show_address();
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
    let b = &mut s.browser;
    if let Mode::Pick { resume } = b.mode {
        b.clear_pick();
        b.mode = Mode::Selected;
        if resume {
            interact(s, tx);
        }
    } else if b.frame().is_some_and(Frame::ready) {
        let resume = b.mode == Mode::Interact;
        b.leave();
        b.mode = Mode::Pick { resume };
        tx.blur();
    }
}

pub(super) fn parent(s: &mut Ink, _: &mut Tx) {
    let b = &mut s.browser;
    if let Some(frame) = b.frames.get(b.at) {
        b.hand.parent(&frame.facts);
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

/// Moving over a page and scrolling it changes nothing in Ink until the page answers, so none of
/// these draw the window again.
pub(super) fn hover(s: &mut Ink, index: usize, e: PointerEvent, tx: &mut Tx) {
    tx.live_only();
    let at = css_point([e.x, e.y], s.view.camera.zoom);
    let b = &mut s.browser;
    let picking = match b.mode {
        Mode::Pick { .. } => true,
        Mode::Interact => false,
        _ => return,
    };
    let frame = b.frames.get(index).filter(|_| index == b.at);
    if let Some(frame) = frame.filter(|frame| frame.capture.is_none()) {
        b.hand.hover(&frame.facts, at, picking, tx.mods());
    }
}

pub(super) fn left(s: &mut Ink, index: usize, inside: bool, tx: &mut Tx) {
    tx.live_only();
    let b = &s.browser;
    if !inside
        && b.mode == Mode::Interact
        && let Some(frame) = b.frames.get(index).filter(|_| index == b.at)
    {
        b.hand.left(&frame.facts);
    }
}

/// The press that picks an element, and the drag that takes it out of the page.
fn pick_drag(s: &mut Ink, d: &mut Drag) {
    let zoom = s.view.camera.zoom;
    let at = css_point([d.x, d.y], zoom);
    let b = &mut s.browser;
    if d.phase == Phase::Down {
        let inside = b.hand.pick.as_ref().is_some_and(|p| {
            at[0] >= p.x && at[0] < p.x + p.width && at[1] >= p.y && at[1] < p.y + p.height
        });
        if (!b.hand.held || !inside)
            && let Some(frame) = b.frames.get(b.at)
        {
            b.hand.choose(&frame.facts, at);
        }
        b.hand.held = true;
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
        let (grip, size) = match &s.browser.hand.pick {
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
        Some(landing) if b.hand.pick.is_some() => {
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
    let pressed = d.phase == Phase::Down && !d.cancelled();
    if !s.browser.is_focused(index) {
        if pressed {
            select(s, index, tx);
            if d.clicks == 2 {
                interact(s, tx);
            }
        }
        return;
    }
    let b = &mut s.browser;
    match b.mode {
        // The element stays picked.
        Mode::Pick { .. } if d.cancelled() => b.drag = None,
        Mode::Pick { .. } => pick_drag(s, d),
        Mode::Interact => {
            if d.phase == Phase::Move {
                tx.live_only();
            }
            if let Some(frame) = b.frames.get(index).filter(|frame| frame.capture.is_none())
                && b.hand.press(&frame.facts, at, d, tx.mods())
            {
                tx.focus_when_shown(INPUT, false);
            }
        }
        _ if pressed => {
            tx.blur();
            if d.clicks == 2 {
                interact(s, tx);
            }
        }
        _ => {}
    }
}

/// The wheel scrolls a page that is used or picked from. With Ctrl or Cmd it zooms the canvas.
pub(super) fn wheel(s: &mut Ink, index: usize, e: WheelEvent, tx: &mut Tx) -> bool {
    let b = &s.browser;
    let scrolls = matches!(b.mode, Mode::Interact | Mode::Pick { .. });
    if !b.is_focused(index) || !scrolls || e.mods.cmd || e.mods.ctrl {
        return false;
    }
    // The outline of a held element would stay where the element was.
    match b.hand.pick.is_some() {
        true => s.browser.clear_pick(),
        false => tx.live_only(),
    }
    let b = &s.browser;
    let zoom = s.view.camera.zoom;
    if let Some(frame) = b.frames.get(index).filter(|frame| frame.capture.is_none()) {
        let (at, delta) = (css_point([e.x, e.y], zoom), css_point([-e.dx, -e.dy], zoom));
        hand::wheel(&frame.facts, at, delta, e.mods);
    }
    true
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
    if tx.focused() == Some(ADDRESS) {
        if e.key != Key::Escape {
            return false;
        }
        // Leaving the field also takes back what was typed.
        s.browser.show_address();
        match s.browser.mode {
            Mode::Interact => tx.focus_when_shown(INPUT, false),
            _ => tx.blur(),
        }
        return true;
    }
    let field = tx.focused() == Some(INPUT);
    if !field && tx.focused().is_some() && tx.text_focused() {
        return false;
    }
    match s.browser.mode {
        Mode::Design => false,
        Mode::Selected => match e.key {
            Key::Escape => {
                s.browser.leave();
                tx.blur();
                true
            }
            Key::Enter if tx.focused().is_none() => {
                interact(s, tx);
                true
            }
            _ => false,
        },
        Mode::Pick { .. } if e.key == Key::Escape => {
            match s.browser.drag.is_some() {
                true => s.browser.drag = None,
                false => pick(s, tx),
            }
            true
        }
        Mode::Pick { .. } => {
            let b = &mut s.browser;
            let frame = b.frames.get(b.at);
            frame.is_some_and(|frame| b.hand.walk(&frame.facts, &e.key))
        }
        Mode::Interact => {
            let Some(frame) = s.browser.frame() else {
                return false;
            };
            match hand::key(&frame.facts, e, field) {
                Keyed::Ignored => false,
                Keyed::Sent => true,
                Keyed::Typed => {
                    typed(&mut s.browser);
                    true
                }
                // The page heard it first, to close what it has open.
                Keyed::Escape => {
                    s.browser.settle();
                    tx.blur();
                    true
                }
                Keyed::Chrome(shortcut) => {
                    ui::follow(s, shortcut, tx);
                    true
                }
            }
        }
    }
}
