//! The controls around a page that the panel and the canvas both show. Each surface passes what
//! its own page can do, so neither can leave one out without saying so.

use crate::wet::Pours;
use ink_agent::web::canvas::Shot;
use rune::{Easing, El, Icon, LoopSpec, TextEdit, Transition, Tx, el, row};
use rune_kit::{Menu, MenuItem, Placement, TextInput};

use crate::{
    icons::{self, icon},
    settings::t,
    state::{Ink, Open},
    theme::{kit, menu_kit},
    widgets::{mini, select_on_entry},
};

pub(super) const TOOL: f32 = 28.;

pub(super) type Press = fn(&mut Ink, &mut Tx);

/// Page widths worth checking a design at.
pub(super) const WIDTHS: &[(&str, u32)] = &[
    ("Phone", 390),
    ("Tablet", 768),
    ("Laptop", 1280),
    ("Desktop", 1440),
];

/// A button with one icon. One that can't be used keeps its place and fades.
pub(super) fn tool(key: &str, glyph: &'static Icon, label: &str, on: bool, press: Press) -> El {
    let button = mini(key.into(), glyph, label, press)
        .size(TOOL, TOOL)
        .press_on_return();
    if on {
        return button;
    }
    row()
        .key(key.to_owned())
        .size(TOOL, TOOL)
        .center()
        .role("button")
        .label(t(label))
        .child(icon(glyph, 16.).color(kit().c.icon_faint))
}

/// Where a page can go from where it is.
pub(super) struct Nav {
    /// The keys of Back, Forward, Reload and Stop.
    pub keys: [&'static str; 4],
    pub can_back: bool,
    pub can_forward: bool,
    pub loading: bool,
    /// It has no address yet.
    pub blank: bool,
    pub back: Press,
    pub forward: Press,
    pub reload: Press,
    pub stop: Press,
}

/// Back, Forward, and Reload, which stops a page that is loading.
pub(super) fn nav(nav: Nav) -> [El; 3] {
    let [back, forward, reload, stop] = nav.keys;
    [
        tool(back, &icons::PAGE_BACK, "Back", nav.can_back, nav.back),
        tool(
            forward,
            &icons::PAGE_FORWARD,
            "Forward",
            nav.can_forward,
            nav.forward,
        ),
        match nav.loading {
            true => tool(stop, &icons::CLOSE, "Stop loading", true, nav.stop),
            false => tool(
                reload,
                &icons::REFRESH_PAGE,
                "Reload",
                !nav.blank,
                nav.reload,
            ),
        },
    ]
}

/// The field for a page's address. It takes what was typed back when it loses the keyboard.
pub(super) fn address(
    edit: &TextEdit,
    key: &'static str,
    state: fn(&mut Ink) -> &mut TextEdit,
    go: Press,
    restore: fn(&mut Ink),
) -> El {
    TextInput::new(edit)
        .width(None)
        .label(t("Address"))
        .placeholder(t("Search or enter address"))
        .on_edit(state)
        .on_submit(go)
        .on_focus_change(move |s: &mut Ink, focused, tx| match focused {
            true => select_on_entry(s, tx, move |s| Some(state(s))),
            false => restore(s),
        })
        .build(&kit())
        .key(key)
}

/// The line over a page that is loading. How far a page is can't be known, so it slows down
/// before the end. A page that is there at once doesn't show it.
pub(super) fn loading_line(key: String, inset: f32) -> El {
    let along = LoopSpec::slide(12., [-0.9, 0.], [-0.1, 0.]).easing(Easing::ENTER);
    el().key(key)
        .pin(Some(inset), Some(inset), Some(inset), None)
        .h(2.)
        .fill(kit().c.bg_accent)
        .looping(along)
        .loop_times(1)
        .transition(Transition::opacity())
        .enter_delay(0.15)
}

/// A menu that opens under its trigger. Only one is open at a time.
pub(super) fn menu(s: &Ink, key: &'static str, label: &str, trigger: El) -> Menu {
    let open = s.open == Some(Open::Select(key));
    Menu::new(key)
        .label(t(label))
        .trigger(trigger)
        .placement(Placement::BottomEnd)
        .open(open)
        .on_toggle(move |s: &mut Ink| s.open = (!open).then_some(Open::Select(key)))
        .on_close(|s: &mut Ink| s.open = None)
}

/// What to capture and where it goes: the visible part or the full page, to chat or to the canvas.
pub(super) fn capture_menu(
    s: &Ink,
    key: &'static str,
    trigger: El,
    capture: fn(&mut Ink, Shot, bool, &mut Tx),
    layer: &mut Vec<El>,
) -> El {
    let item = |label: &str, glyph, shot: Shot, canvas: bool| {
        MenuItem::new(t(label))
            .icon(glyph)
            .key(format!("{label}/{canvas}"))
            .on_select_tx(move |s: &mut Ink, tx| {
                s.open = None;
                capture(s, shot.clone(), canvas, tx);
            })
    };
    menu(s, key, "Capture", trigger)
        .min_width(210.)
        .group_label(t("Send to chat"))
        .item(item(
            "Visible part",
            &icons::CAPTURE_PAGE,
            Shot::Visible,
            false,
        ))
        .item(item("Full page", &icons::LAYOUT_COLUMN, Shot::Full, false))
        .separator()
        .group_label(t("Add to canvas"))
        .item(item("Visible part", &icons::IMAGE, Shot::Visible, true))
        .item(item("Full page", &icons::LAYOUT_COLUMN, Shot::Full, true))
        .pour(&menu_kit(), layer)
}

/// How far a capture is, along the bottom of the card or the strip that shows it.
pub(super) fn capture_line(progress: f32) -> El {
    let progress = progress.clamp(0., 1.);
    row()
        .pin(Some(0.), None, Some(0.), Some(0.))
        .child(el().h(3.).grow(progress).fill(kit().c.bg_accent))
        .child(el().h(3.).grow(1. - progress))
}

/// What a capture is doing, for the card or the strip that shows it.
pub(super) fn capture_words(full: bool) -> (&'static str, &'static str) {
    match full {
        true => (
            t("Capturing the full page"),
            t("Scrolling through so every section appears"),
        ),
        false => (
            t("Capturing the page"),
            t("Waiting for its animations to settle"),
        ),
    }
}
