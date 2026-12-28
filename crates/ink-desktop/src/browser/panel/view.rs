use ink_agent::web::canvas::{Action, Shot};
use rune::{
    Align, Cursor, Cx, Drag, Easing, El, Icon, LoopSpec, Phase, SurfaceFit, TextEdit, Transition,
    Tx, col, el, row, text, text_input,
};
use rune_kit::{Button, ButtonVariant, ControlSize, Menu, MenuItem, Placement, TextInput};

use super::{
    ADDRESS, Capture, GAP, PAGE, Page, cancel_capture, capture, chromium, close, close_tab, go,
    height, import, input, limits, measured, new_tab, open_link, run, select, short, width,
};
use crate::{
    icons,
    icons::icon,
    settings::{self, change, prefs, t, tf},
    state::{Ink, Open},
    theme::{ink, kit, menu_kit},
    widgets::{mini, select_on_entry, surface},
};

const CAPTURE_MENU: &str = "web-capture";
const WIDTH_MENU: &str = "web-width";
const HEADER: f32 = 42.;
const BAR: f32 = 44.;
const SMALL: f32 = 26.;
const TOOL: f32 = 28.;

/// Page widths worth checking a design at.
const WIDTHS: &[(&str, Option<u32>)] = &[
    ("Fit panel", None),
    ("Phone", Some(390)),
    ("Tablet", Some(768)),
    ("Laptop", Some(1280)),
    ("Desktop", Some(1440)),
];

type Press = fn(&mut Ink, &mut Tx);

/// The button at the top of the window.
pub fn button(s: &Ink) -> El {
    let k = &*kit();
    let on = super::is_open(s);
    let label = t(if on { "Close browser" } else { "Open browser" });
    let shell = row()
        .key("web-button")
        .size(32., 32.)
        .center()
        .radius(k.radius.sm)
        .role("button")
        .label(label)
        .help(label);
    k.interactive(if on { shell.fill(k.c.layer_03) } else { shell })
        .keyboard_focus_only()
        .on_press(super::toggle)
        .child(icon(&icons::WEB, 16.).color(k.c.icon_base))
}

/// Draws the page again without the rest of the window. False when it isn't on screen.
pub fn refresh(s: &Ink) -> bool {
    s.ext.settings.regions.web.invalidate()
}

pub fn build(s: &Ink, layer: &mut Vec<El>) -> Option<El> {
    if !super::is_open(s) {
        return None;
    }
    let page = s.web.page()?;
    let k = &*kit();
    let (w, h) = (width(s), height(s));
    let missing = page.worker.is_none() && page.failure.is_none() && chromium::program().is_none();
    let body = if missing {
        download(s)
    } else if page.url.is_empty() {
        start(w)
    } else if let Some(failure) = &page.failure {
        message(
            None,
            t("This page didn’t open"),
            failure,
            primary("web/retry", t("Try again"), |s, _| run(s)),
        )
    } else {
        s.ext
            .settings
            .regions
            .web
            .view("web-region", |s: &Ink, _: &mut Cx<Ink>| content(s))
            .w_full()
            .grow(1.)
            .min_h(0.)
    };
    // The page fills its frame even while there is something else to say, so its size is known.
    let panel = surface(col().key("web").w(w).h(h))
        .preserve_focus_on_press(true)
        .clip_rounded(k.radius.xl)
        .child(tabs(s, w))
        .child(bar(s, page, layer))
        .child(
            col()
                .w_full()
                .grow(1.)
                .min_h(0.)
                .on_layout_tx(|s: &mut Ink, rect, tx| measured(s, rect, tx))
                .child(body)
                .children(progress(page))
                .children(picked(page)),
        );
    let mut bounds =
        el().key("web-bounds")
            .w(w + GAP)
            .h(h)
            .child(panel.pin(None, None, Some(0.), Some(0.)));
    if !s.web.expanded {
        bounds = bounds.child(resize(s, w));
    }
    Some(bounds.pin(
        None,
        Some(crate::chrome::panel_top()),
        Some(ink().gutter),
        None,
    ))
}

fn resize(s: &Ink, size: f32) -> El {
    let k = &*kit();
    let (min, max) = limits(s);
    row()
        .key("web/resize")
        .pin(Some(0.), Some(12.), None, Some(12.))
        .w(GAP)
        .center()
        .cursor(Cursor::ResizeEw)
        .hover(k.c.hover)
        .radius(k.radius.sm)
        .role("separator")
        .label(t("Resize browser"))
        .help(t("Drag to resize · Double-click to reset"))
        .preserve_focus_on_press(true)
        .child(el().w(3.).h(32.).radius(1.5).fill(k.c.border_strong))
        .on_drag(move |_: &mut Ink, d: &mut Drag, tx| {
            tx.instant();
            if d.phase == Phase::Down {
                d.data_xy = [size, prefs().browser_width];
                return;
            }
            let [start, saved] = d.data_xy;
            let next = if d.cancelled() {
                saved
            } else if d.clicks == 2 {
                settings::Prefs::default().browser_width
            } else if d.dx == 0. || min == max {
                saved
            } else {
                (start - d.dx).clamp(min, max)
            };
            if d.phase == Phase::Up && !d.cancelled() {
                change(|p| p.browser_width = next);
            } else {
                settings::preview(|p| p.browser_width = next);
            }
        })
}

fn tool(key: &str, glyph: &'static Icon, label: &str, on: bool, press: Press) -> El {
    let k = &*kit();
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
        .child(icon(glyph, 16.).color(k.c.icon_faint))
}

fn small(key: &str, glyph: &'static Icon, label: &str, press: Press) -> El {
    mini(key.into(), glyph, label, press)
        .size(SMALL, SMALL)
        .press_on_return()
}

/// The page's own icon, or a globe.
fn mark(page: &Page) -> El {
    match &page.icon {
        Some(pixels) => el()
            .size(16., 16.)
            .shrink_by(0.)
            .radius(3.)
            .pixels_fit(pixels, SurfaceFit::Fit),
        None => icon(&icons::WEB, 16.).color(kit().c.icon_muted),
    }
}

fn tabs(s: &Ink, width: f32) -> El {
    const INSET: f32 = 8.;
    const SPACE: f32 = 2.;
    let k = &*kit();
    let pages = &s.web.pages;
    let count = pages.len() as f32;
    let room = width - 2. * INSET - 3. * SMALL - 3. * SPACE - 8.;
    // With many tabs only the one on screen keeps its title.
    let each = ((room - (count - 1.) * SPACE) / count).min(150.);
    let titled = each >= 92.;
    let mut strip = row()
        .key("web/tabs")
        .gap(SPACE)
        .items_center()
        .min_w(0.)
        .shrink()
        .clip_x()
        .role("tablist");
    for (index, page) in pages.iter().enumerate() {
        let on = index == s.web.at;
        let named = titled || on;
        let id = page.id;
        let title = page.name();
        let mut tab = row()
            .key(format!("web/tab/{id}"))
            .h(30.)
            .w(match (titled, on) {
                (true, _) => each,
                (_, true) => 150.,
                _ => 34.,
            })
            .shrink_by(if on { 0. } else { 1. })
            .items_center()
            .gap(8.)
            .px(8.)
            .radius(k.radius.sm)
            .clip_x()
            .role("tab")
            .label(title)
            .help(title);
        if on {
            tab = tab.fill(k.c.layer_03);
        }
        let mut tab = k
            .interactive(tab)
            .keyboard_focus_only()
            .on_press(move |s: &mut Ink| {
                if let Some(at) = s.web.pages.iter().position(|page| page.id == id) {
                    select(s, at);
                }
            })
            .on_middle_press(move |s: &mut Ink, tx: &mut Tx| close_tab(s, id, tx))
            .child(mark(page));
        if named {
            let (font, color) = match on {
                true => (k.ty.ui_medium, k.c.text_base),
                false => (k.ty.ui, k.c.text_muted),
            };
            tab = tab.child(
                text(title.to_owned())
                    .font(font)
                    .color(color)
                    .grow(1.)
                    .min_w(0.)
                    .truncate(),
            );
        }
        if on {
            tab = tab.child(
                mini(
                    format!("web/close/{id}"),
                    &icons::CLOSE,
                    "Close tab",
                    move |s, tx| close_tab(s, id, tx),
                )
                .size(18., 18.)
                .shrink_by(0.),
            );
        }
        strip = strip.child(tab);
    }
    let expand = match s.web.expanded {
        true => "Show beside canvas",
        false => "Expand browser",
    };
    row()
        .h(HEADER)
        .w_full()
        .px(INSET)
        .gap(SPACE)
        .items_center()
        .shrink_by(0.)
        .border_sides([0., 0., 1., 0.], k.c.border_base)
        .child(strip)
        .child(small("web/new", &icons::PLUS, "New tab", new_tab))
        .child(el().grow(1.))
        .child(small("web/expand", &icons::EXPAND, expand, |s, _| {
            s.web.expanded = !s.web.expanded;
        }))
        .child(small("web/close", &icons::CLOSE, "Close browser", close))
}

pub(super) fn reload(s: &mut Ink, _: &mut Tx) {
    let Some(page) = s.web.page_mut() else { return };
    if page.worker.is_none() || page.failure.is_some() {
        run(s);
    } else {
        page.stop_picking();
        page.loading = true;
        page.send(Action::Reload);
    }
}

fn stop(s: &mut Ink, _: &mut Tx) {
    if let Some(page) = s.web.page_mut() {
        page.loading = false;
        page.waiting = None;
        page.send(Action::Stop);
    }
}

fn bar(s: &Ink, page: &Page, layer: &mut Vec<El>) -> El {
    let k = &*kit();
    let blank = page.url.is_empty();
    let reload = match page.loading {
        true => tool("web/stop", &icons::CLOSE, "Stop loading", true, stop),
        false => tool("web/reload", &icons::REFRESH_PAGE, "Reload", !blank, reload),
    };
    let address = TextInput::new(&s.web.address)
        .width(None)
        .label(t("Address"))
        .placeholder(t("Search or enter address"))
        .on_edit(|s: &mut Ink| &mut s.web.address)
        .on_submit(go)
        .on_focus_change(|s: &mut Ink, focused, tx| {
            if focused {
                select_on_entry(s, tx, |s| Some(&mut s.web.address));
            } else if let Some(page) = s.web.page().filter(|page| !page.url.is_empty()) {
                s.web.address = TextEdit::new(short(&page.url));
            }
        })
        .build(k)
        .key(ADDRESS);
    let ready = page.ready();
    let mut pick = tool(
        "web/pick",
        &icons::PICK_ELEMENT,
        "Pick element",
        ready,
        input::pick,
    );
    if page.picking {
        let fill = k.c.bg_accent;
        let fg = rune_kit::legible_on_all(k.c.submit_fg, &[fill], 3.);
        pick = k
            .interactive(
                row()
                    .key("web/pick")
                    .size(TOOL, TOOL)
                    .center()
                    .radius(k.radius.sm)
                    .fill(fill)
                    .role("button")
                    .label(t("Stop picking"))
                    .help(t("Stop picking")),
            )
            .keyboard_focus_only()
            .on_press(input::pick)
            .child(icon(&icons::PICK_ELEMENT, 16.).color(fg));
    }
    row()
        .h(BAR)
        .w_full()
        .px(6.)
        .items_center()
        .shrink_by(0.)
        .border_sides([0., 0., 1., 0.], k.c.border_base)
        .child(tool(
            "web/back",
            &icons::PAGE_BACK,
            "Back",
            page.back,
            |s, _| step(s, Action::Back),
        ))
        .child(tool(
            "web/forward",
            &icons::PAGE_FORWARD,
            "Forward",
            page.forward,
            |s, _| step(s, Action::Forward),
        ))
        .child(reload)
        .child(el().grow(1.).min_w(0.).mx(4.).child(address.w_full()))
        .child(width_menu(s, layer))
        .child(pick)
        .child(el().w(6.))
        .child(capture_menu(s, page, layer))
}

pub(super) fn step(s: &mut Ink, action: Action) {
    if let Some(page) = s.web.page_mut() {
        page.failure = None;
        page.stop_picking();
        page.send(action);
    }
}

fn menu(s: &Ink, key: &'static str, label: &str, trigger: El) -> Menu {
    let open = s.open == Some(Open::Select(key));
    Menu::new(key)
        .label(t(label))
        .trigger(trigger)
        .placement(Placement::BottomEnd)
        .open(open)
        .on_toggle(move |s: &mut Ink| s.open = (!open).then_some(Open::Select(key)))
        .on_close(|s: &mut Ink| s.open = None)
}

fn width_menu(s: &Ink, layer: &mut Vec<El>) -> El {
    let trigger =
        mini("web/width".into(), &icons::DESKTOP, "Page width", |_, _| {}).size(TOOL, TOOL);
    let mut menu = menu(s, WIDTH_MENU, "Page width", trigger).min_width(190.);
    for &(label, width) in WIDTHS {
        let mut item = MenuItem::new(t(label))
            .radio(s.web.width == width)
            .on_select_tx(move |s: &mut Ink, _| {
                s.open = None;
                s.web.width = width;
                super::resize(s);
            });
        if let Some(width) = width {
            item = item.shortcut(width.to_string());
        }
        menu = menu.item(item);
    }
    menu.build(&menu_kit(), layer)
}

fn capture_menu(s: &Ink, page: &Page, layer: &mut Vec<El>) -> El {
    let k = &*kit();
    let ready = page.ready() && page.capture.is_none();
    let trigger = Button::new(t("Capture"))
        .variant(ButtonVariant::Contrast)
        .disabled(!ready)
        .trailing_with(|c| icon(&icons::CHEVRON_DOWN, 12.).color(c))
        .build(k)
        .key("web/capture");
    if !ready {
        return trigger;
    }
    let item = |label: &str, glyph, shot: Shot, canvas: bool| {
        MenuItem::new(t(label))
            .icon(glyph)
            .key(format!("{label}/{canvas}"))
            .on_select_tx(move |s: &mut Ink, tx| {
                s.open = None;
                capture(s, shot.clone(), canvas, tx);
            })
    };
    menu(s, CAPTURE_MENU, "Capture", trigger)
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
        .build(&menu_kit(), layer)
}

/// The page itself.
fn content(s: &Ink) -> El {
    let k = &*kit();
    let Some(page) = s.web.page() else {
        return el();
    };
    let mut view = el()
        .key("web/page")
        .w_full()
        .h_full()
        .clip_soft(0.)
        .label(t("Website"))
        .on_drag(input::drag)
        .on_pointer_move_local(input::hover)
        .on_hover_change(input::leave)
        .cursor(if page.picking {
            Cursor::Crosshair
        } else {
            page.cursor
        })
        .on_wheel(input::wheel);
    view = match &page.pixels {
        Some(pixels) => {
            // Until the page fits a new size, its last picture stays as large as it was.
            let zoom = s.web.zoom();
            let [w, h] = match page.drawn == s.web.fit().0 {
                true => s.web.size,
                false => page.drawn.map(|side| side as f32 * zoom),
            };
            if let Some(edge) = page.edge {
                view = view.fill(edge);
            }
            view.child(
                el().absolute(0., 0.)
                    .size(w, h)
                    .pixels_fit(pixels, SurfaceFit::Stretch),
            )
        }
        None => view.center().child(
            text(tf("Opening {0}…", &[short(&page.url)]))
                .font(k.ty.ui)
                .color(k.c.text_muted)
                .truncate(),
        ),
    };
    // Takes what is typed into the page, also with an input method.
    let clear = ink().selection.alpha(0.);
    view = view.child(
        text_input(&s.web.input, k.ty.ui)
            .key(PAGE)
            .absolute(0., 0.)
            .size(1., 1.)
            .label(t("Type in page"))
            .color(clear)
            .caret(clear, clear)
            .no_focus_ring()
            .on_edit(|s: &mut Ink| &mut s.web.input)
            .on_input_change(|s: &mut Ink, _| {
                if s.web.input.is_composing() {
                    return;
                }
                let text = s.web.input.text.clone();
                // It keeps the keyboard. Otherwise the next letter would be a shortcut of Ink.
                let focused = s.web.input.focused;
                s.web.input = TextEdit::default();
                s.web.input.focused = focused;
                if let Some(page) = s.web.page().filter(|_| !text.is_empty()) {
                    page.send(Action::Text(text));
                }
            }),
    );
    if let Some(pick) = &page.pick {
        let zoom = s.web.zoom();
        view = view.child(
            el().absolute(pick.x * zoom, pick.y * zoom)
                .size(pick.width * zoom, pick.height * zoom)
                .fill(ink().selection.alpha(0.13))
                .border(2., ink().selection),
        );
    }
    if page.loading {
        // How far a page is can't be known, so the line slows down before the end. A page that
        // is there at once doesn't show it.
        let along = LoopSpec::slide(12., [-0.9, 0.], [-0.1, 0.]).easing(Easing::ENTER);
        view = view.child(
            el().key(format!("web/line/{}", page.id))
                .absolute(0., 0.)
                .w_full()
                .h(2.)
                .fill(k.c.bg_accent)
                .looping(along)
                .loop_times(1)
                .transition(Transition::opacity())
                .enter_delay(0.15),
        );
    }
    view
}

/// A card over the bottom of the page.
fn card(key: &str) -> El {
    let k = &*kit();
    k.elevate(
        row()
            .key(key.to_owned())
            .h(52.)
            .pl(16.)
            .pr(8.)
            .gap(8.)
            .items_center()
            .fill(k.c.layer_02)
            .radius(12.)
            .border(1., k.c.border_strong),
        &k.elevation.floating,
    )
    .hit()
    .pin(Some(12.), None, Some(12.), Some(12.))
}

fn lines(title: &str, detail: &str) -> El {
    let k = &*kit();
    col()
        .grow(1.)
        .min_w(0.)
        .gap(2.)
        .child(text(title.to_owned()).font(k.ty.ui_medium).truncate())
        .child(
            text(detail.to_owned())
                .font(k.ty.small)
                .color(k.c.text_muted)
                .truncate(),
        )
}

fn progress(page: &Page) -> Option<El> {
    let Capture { full, progress, .. } = page.capture.as_ref()?;
    let k = &*kit();
    let (title, detail) = match full {
        true => (
            t("Capturing the full page"),
            t("Scrolling through so every section appears"),
        ),
        false => (
            t("Capturing the page"),
            t("Waiting for its animations to settle"),
        ),
    };
    let progress = progress.clamp(0., 1.);
    let done = el().h(3.).grow(progress).fill(k.c.bg_accent);
    let left = el().h(3.).grow(1. - progress);
    Some(
        card("web/capturing")
            .clip_rounded(12.)
            .child(lines(title, detail))
            .child(ghost("web/cancel", t("Cancel"), |s, _| cancel_capture(s)))
            .child(
                row()
                    .pin(Some(0.), None, Some(0.), Some(0.))
                    .child(done)
                    .child(left),
            ),
    )
}

fn picked(page: &Page) -> Option<El> {
    if !page.picking {
        return None;
    }
    let Some(pick) = page.pick.as_ref().filter(|_| page.frozen) else {
        return Some(
            card("web/picking")
                .child(lines(
                    t("Pick an element"),
                    t("Click a part of the page to capture or import it"),
                ))
                .child(ghost("web/stop-picking", t("Cancel"), input::pick)),
        );
    };
    let size = format!("{:.0} × {:.0}", pick.width, pick.height);
    Some(
        card("web/picked")
            .child(lines(&pick.name, &size))
            .children(
                pick.parent
                    .then(|| small("web/parent", &icons::UP, "Select parent", input::parent)),
            )
            .child(ghost(
                "web/layers",
                t(match page.import {
                    Some(_) => "Adding…",
                    None => "Add layers",
                }),
                |s, _| import(s),
            ))
            .child(primary("web/send", t("Send to chat"), |s, tx| {
                let pick = s.web.page().and_then(|page| page.pick.as_ref());
                if let Some(shot) = pick.map(|pick| Shot::Element(pick.id.clone())) {
                    capture(s, shot, false, tx);
                }
            })),
    )
}

fn primary(key: &str, label: &str, press: Press) -> El {
    Button::new(label.to_owned())
        .variant(ButtonVariant::Contrast)
        .control_size(ControlSize::Large)
        .on_press(press)
        .build(&kit())
        .key(key.to_owned())
}

fn ghost(key: &str, label: &str, press: Press) -> El {
    Button::new(label.to_owned())
        .variant(ButtonVariant::Neutral)
        .control_size(ControlSize::Large)
        .on_press(press)
        .build(&kit())
        .key(key.to_owned())
}

fn message(glyph: Option<&'static Icon>, title: &str, detail: &str, button: El) -> El {
    let k = &*kit();
    col()
        .w_full()
        .grow(1.)
        .center()
        .px(24.)
        .children(glyph.map(|glyph| icon(glyph, 20.).color(k.c.icon_muted).mb(16.)))
        .child(text(title.to_owned()).font(k.ty.ui_medium))
        .child(
            text(detail.to_owned())
                .font(k.ty.ui)
                .color(k.c.text_muted)
                .max_w(340.)
                .mt(6.)
                .align(Align::Center)
                .wrap(),
        )
        .child(button.mt(16.))
}

fn download(s: &Ink) -> El {
    let k = &*kit();
    let state = &s.ext.chromium;
    let size = chromium::megabytes(chromium::size()).to_string();
    if let Some(transfer) = &state.transfer {
        let done = transfer.done.load(std::sync::atomic::Ordering::Relaxed);
        let part = done as f32 / chromium::size() as f32;
        let title = match done >= chromium::size() {
            true => t("Unpacking the browser").to_owned(),
            false => t("Getting the browser").to_owned(),
        };
        let detail = tf(
            "{0} of {1} MB",
            &[&chromium::megabytes(done).to_string(), &size],
        );
        let line = row()
            .w(240.)
            .h(4.)
            .radius(2.)
            .clip_rounded(2.)
            .fill(k.c.layer_03)
            .child(el().h(4.).w(240. * part).fill(k.c.bg_accent));
        let cancel = ghost("web/cancel-download", t("Cancel"), |s, _| {
            chromium::cancel(s);
        });
        let below = col().items_center().gap(16.).child(line).child(cancel);
        return message(Some(&icons::WEB), &title, &detail, below);
    }
    let detail = match &state.error {
        Some(error) => error.clone(),
        None => t("Ink uses a small copy of Chromium to show websites. It downloads once and stays inside Ink.").to_owned(),
    };
    message(
        Some(&icons::WEB),
        t("Get the browser"),
        &detail,
        primary(
            "web/download",
            &tf("Download · {0} MB", &[&size]),
            |s, _| chromium::install(s),
        ),
    )
}

/// What a new tab shows.
fn start(width: f32) -> El {
    let k = &*kit();
    let prefs = prefs();
    let offers: [(&'static Icon, &str, &str); 3] = [
        (
            &icons::CAPTURE_PAGE,
            "Capture a page",
            "Send the visible part or the whole page to chat",
        ),
        (
            &icons::PICK_ELEMENT,
            "Pick an element",
            "Take one part as an image",
        ),
        (
            &icons::LAYERS,
            "Import as layers",
            "Edit a copy of an element on the canvas",
        ),
    ];
    let offer = |(glyph, title, detail): (&'static Icon, &str, &str)| {
        row()
            .h(44.)
            .gap(16.)
            .items_center()
            .child(
                el().size(36., 36.)
                    .shrink_by(0.)
                    .center()
                    .radius(9.)
                    .fill(k.c.layer_02)
                    .child(icon(glyph, 16.).color(k.c.icon_base)),
            )
            .child(
                col()
                    .min_w(0.)
                    .shrink()
                    .gap(2.)
                    .child(text(t(title)).font(k.ty.ui_medium))
                    .child(
                        text(t(detail))
                            .font(k.ty.ui)
                            .color(k.c.text_muted)
                            .truncate(),
                    ),
            )
    };
    let mut body = col()
        .key("web/start")
        .w_full()
        .grow(1.)
        .min_h(0.)
        .px(24.)
        .pt(36.)
        .pb(16.)
        .child(text(t("Bring the web into your design")).font(k.ty.ui_medium))
        .child(
            text(t("Open a site or your own localhost, then capture it for chat or add it to the canvas."))
                .font(k.ty.ui)
                .color(k.c.text_muted)
                .mt(4.)
                .max_w(410.)
                .wrap(),
        )
        .child(col().mt(24.).gap(8.).children(offers.map(offer)));
    if !prefs.recent_sites.is_empty() {
        let clear = k
            .interactive(
                row()
                    .key("web/clear-recent")
                    .h(24.)
                    .px(6.)
                    .items_center()
                    .radius(k.radius.sm)
                    .role("button")
                    .label(t("Clear recent sites")),
            )
            .keyboard_focus_only()
            .on_press(|_: &mut Ink| change(|p| p.recent_sites.clear()))
            .child(text(t("Clear all")).font(k.ty.ui).color(k.c.text_muted));
        let sites = prefs.recent_sites.iter().enumerate().map(|(index, url)| {
            let target = url.clone();
            k.interactive(
                row()
                    .key(format!("web/recent/{index}"))
                    .w(width - 32.)
                    .h(34.)
                    .px(8.)
                    .gap(8.)
                    .items_center()
                    .radius(k.radius.sm)
                    .role("button")
                    .label(short(url)),
            )
            .keyboard_focus_only()
            .on_press(move |s: &mut Ink| open_link(s, target.clone()))
            .child(icon(&icons::WEB, 16.).color(k.c.icon_muted))
            .child(
                text(short(url).to_owned())
                    .font(k.ty.ui)
                    .min_w(0.)
                    .shrink()
                    .truncate(),
            )
        });
        body = body
            .child(
                row()
                    .mt(24.)
                    .mb(6.)
                    .items_center()
                    .child(text(t("Recent")).font(k.ty.ui_medium).grow(1.))
                    .child(clear),
            )
            .child(col().ml(-8.).children(sites));
    }
    body.child(el().grow(1.)).child(
        text(t(
            "Runs on this computer with an empty profile. You start signed out of every site.",
        ))
        .font(k.ty.small)
        .color(k.c.text_muted)
        .wrap(),
    )
}
