use ink_agent::web::canvas::Action;
use rune::{Drag, Key, KeyEvent, Phase, PointerEvent, Tx, WheelEvent};

use super::{ADDRESS, PAGE, close_tab, is_open, new_tab, view};
use crate::{
    browser::hand::{self, Chrome, Keyed},
    state::Ink,
};

fn local(s: &Ink, x: f32, y: f32) -> [f32; 2] {
    [x, y].map(|v| v / s.web.zoom())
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
    if let Some(page) = s.web.page_mut() {
        page.hand.parent(&page.facts);
    }
}

/// Moving over the page and scrolling it changes nothing in Ink until the page answers, so none
/// of these draw the window again.
pub(super) fn hover(s: &mut Ink, e: PointerEvent, tx: &mut Tx) {
    tx.live_only();
    let at = local(s, e.x, e.y);
    let page = s.web.page_mut().filter(|page| page.capture.is_none());
    if let Some(page) = page {
        page.hand.hover(&page.facts, at, page.picking, tx.mods());
    }
}

pub(super) fn leave(s: &mut Ink, inside: bool, tx: &mut Tx) {
    tx.live_only();
    let page = s.web.page().filter(|page| !page.picking);
    if let Some(page) = page.filter(|page| !inside && page.capture.is_none()) {
        page.hand.left(&page.facts);
    }
}

pub(super) fn drag(s: &mut Ink, d: &mut Drag, tx: &mut Tx) {
    let at = local(s, d.x, d.y);
    let Some(page) = s.web.page_mut() else { return };
    if !d.cancelled() {
        if page.capture.is_some() {
            return;
        }
        if page.picking {
            if d.phase == Phase::Down {
                page.hand.choose(&page.facts, at);
            }
            return;
        }
        if d.phase != Phase::Down {
            tx.live_only();
        }
    }
    if page.hand.press(&page.facts, at, d, tx.mods()) {
        tx.focus_when_shown(PAGE, false);
    }
}

pub(super) fn wheel(s: &mut Ink, e: WheelEvent, tx: &mut Tx) -> bool {
    tx.live_only();
    let (at, delta) = (local(s, e.x, e.y), local(s, -e.dx, -e.dy));
    if let Some(page) = s.web.page().filter(|page| page.capture.is_none()) {
        hand::wheel(&page.facts, at, delta, e.mods);
    }
    true
}

fn follow(s: &mut Ink, shortcut: Chrome, tx: &mut Tx) {
    match shortcut {
        Chrome::Address => tx.focus(ADDRESS, true),
        Chrome::New => new_tab(s, tx),
        Chrome::Close => {
            if let Some(id) = s.web.page().map(|page| page.id) {
                close_tab(s, id, tx);
            }
        }
        Chrome::Reload => view::reload(s, tx),
        Chrome::Back => view::step(s, Action::Back),
        Chrome::Forward => view::step(s, Action::Forward),
    }
}

pub fn key(s: &mut Ink, e: &KeyEvent, tx: &mut Tx) -> bool {
    if !is_open(s) || s.open.is_some() {
        return false;
    }
    let focused = tx.focused().filter(|id| id.starts_with("web/"));
    if let Some(page) = s.web.page_mut().filter(|page| page.picking) {
        if e.key == Key::Escape {
            page.stop_picking();
            return true;
        }
        // Only for an element that was clicked, and never while a text field has the keys.
        let elsewhere = tx.text_focused() && focused != Some(PAGE);
        if !elsewhere && page.hand.held && page.hand.walk(&page.facts, &e.key) {
            return true;
        }
    }
    let Some(focused) = focused else {
        return false;
    };
    let in_page = focused == PAGE;
    // Back and forward are for the page. In the address they move through what is typed.
    let around = |shortcut: &Chrome| in_page || !matches!(shortcut, Chrome::Back | Chrome::Forward);
    if let Some(shortcut) = hand::chrome(&e.key).filter(around) {
        follow(s, shortcut, tx);
        return true;
    }
    let page = s.web.page().filter(|page| page.ready());
    if focused == ADDRESS && e.key == Key::Escape {
        // Leaving the field also takes back what was typed.
        match page {
            Some(_) => tx.focus_when_shown(PAGE, false),
            None => tx.blur(),
        }
        return true;
    }
    if !in_page {
        return false;
    }
    if page.is_none() {
        if e.key == Key::Escape {
            tx.blur();
        }
        // The page takes the keys as soon as it is there, and Ink never does meanwhile.
        return !matches!(e.key, Key::Text(_));
    }
    let Some(page) = s.web.page_mut() else {
        return false;
    };
    match hand::key(&page.facts, e, true) {
        Keyed::Ignored => false,
        Keyed::Escape => {
            tx.blur();
            true
        }
        Keyed::Typed => {
            page.typed = true;
            true
        }
        Keyed::Sent | Keyed::Chrome(_) => true,
    }
}
