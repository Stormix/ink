use ink_agent::web::canvas::{Action, Shot};
use rune::{
    Align, Cursor, Cx, Drag, El, Icon, Phase, SurfaceFit, TextEdit, Tx, col, el, row, text,
};
use rune_kit::{Button, ButtonVariant, ControlSize, MenuItem};

use super::{
    ADDRESS, Capture, GAP, PAGE, Page, cancel_capture, capture, close, close_tab, go, height,
    import, input, limits, measured, new_tab, open_link, run, select, short, width,
};
use crate::{
    browser::{
        chromium, hand,
        parts::{self, Nav, Press, TOOL, tool},
    },
    icons,
    icons::icon,
    settings::{self, change, prefs, t, tf},
    state::Ink,
    theme::{ink, kit, menu_kit},
    widgets::{mini, surface},
};

const CAPTURE_MENU: &str = "web-capture";
const WIDTH_MENU: &str = "web-width";
const HEADER: f32 = 42.;
const BAR: f32 = 44.;
const SMALL: f32 = 26.;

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
    let missing = page.facts.worker.is_none()
        && page.facts.failure.is_none()
        && chromium::program().is_none();
    let body = if missing {
        download(s)
    } else if page.facts.url.is_empty() {
        start(w)
    } else if let Some(failure) = &page.facts.failure {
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

fn small(key: &str, glyph: &'static Icon, label: &str, press: Press) -> El {
    mini(key.into(), glyph, label, press)
        .size(SMALL, SMALL)
        .press_on_return()
}

/// The page's own icon, or a globe.
fn mark(page: &Page) -> El {
    match &page.facts.icon {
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
    page.stop_picking();
    if !page.facts.reload() {
        run(s);
    }
}

fn stop(s: &mut Ink, _: &mut Tx) {
    if let Some(page) = s.web.page_mut() {
        page.waiting = None;
        page.facts.stop();
    }
}

fn bar(s: &Ink, page: &Page, layer: &mut Vec<El>) -> El {
    let k = &*kit();
    let blank = page.facts.url.is_empty();
    let nav = parts::nav(Nav {
        keys: ["web/back", "web/forward", "web/reload", "web/stop"],
        can_back: page.facts.can_back,
        can_forward: page.facts.can_forward,
        loading: page.facts.loading,
        blank,
        back: |s, _| step(s, Action::Back),
        forward: |s, _| step(s, Action::Forward),
        reload,
        stop,
    });
    let address = parts::address(&s.web.address, ADDRESS, address_field, go, |s| {
        if let Some(page) = s.web.page().filter(|page| !page.facts.url.is_empty()) {
            s.web.address = TextEdit::new(short(&page.facts.url));
        }
    });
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
        .children(nav)
        .child(el().grow(1.).min_w(0.).mx(4.).child(address.w_full()))
        .child(width_menu(s, layer))
        .child(pick)
        .child(el().w(6.))
        .child(capture_menu(s, page, layer))
}

pub(super) fn step(s: &mut Ink, action: Action) {
    if let Some(page) = s.web.page_mut() {
        page.facts.failure = None;
        page.stop_picking();
        page.facts.send(action);
    }
}

fn width_menu(s: &Ink, layer: &mut Vec<El>) -> El {
    let trigger =
        mini("web/width".into(), &icons::DESKTOP, "Page width", |_, _| {}).size(TOOL, TOOL);
    let mut menu = parts::menu(s, WIDTH_MENU, "Page width", trigger).min_width(190.);
    let fit = [("Fit panel", None)];
    let sizes = parts::WIDTHS
        .iter()
        .map(|&(label, width)| (label, Some(width)));
    for (label, width) in fit.into_iter().chain(sizes) {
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
    let ready = page.ready() && page.capture.is_none();
    let trigger = Button::new(t("Capture"))
        .variant(ButtonVariant::Contrast)
        .disabled(!ready)
        .trailing_with(|c| icon(&icons::CHEVRON_DOWN, 12.).color(c))
        .build(&kit())
        .key("web/capture");
    match ready {
        true => parts::capture_menu(s, CAPTURE_MENU, trigger, capture, layer),
        false => trigger,
    }
}

fn address_field(s: &mut Ink) -> &mut TextEdit {
    &mut s.web.address
}

fn field(s: &mut Ink) -> &mut TextEdit {
    &mut s.web.input
}

fn typed(s: &mut Ink, text: String) {
    if let Some(page) = s.web.page_mut() {
        page.typed = true;
        page.facts.send(Action::Text(text));
    }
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
            page.facts.cursor
        })
        .on_wheel(input::wheel);
    view = match &page.facts.pixels {
        Some(pixels) => {
            // Until the page fits a new size, its last picture stays as large as it was.
            let zoom = s.web.zoom();
            let [w, h] = match page.facts.drawn == s.web.fit().0 {
                true => s.web.size,
                false => page.facts.drawn.map(|side| side as f32 * zoom),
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
            text(tf("Opening {0}…", &[short(&page.facts.url)]))
                .font(k.ty.ui)
                .color(k.c.text_muted)
                .truncate(),
        ),
    };
    view = view.child(hand::field(&s.web.input, PAGE, field, typed));
    if let Some(pick) = &page.hand.pick {
        view = view.child(hand::pick_box(pick, s.web.zoom()));
    }
    if page.facts.loading {
        view = view.child(parts::loading_line(format!("web/line/{}", page.id), 0.));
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
    let (title, detail) = parts::capture_words(*full);
    Some(
        card("web/capturing")
            .clip_rounded(12.)
            .child(lines(title, detail))
            .child(ghost("web/cancel", t("Cancel"), |s, _| cancel_capture(s)))
            .child(parts::capture_line(*progress)),
    )
}

fn picked(page: &Page) -> Option<El> {
    if !page.picking {
        return None;
    }
    let Some(pick) = page.hand.pick.as_ref().filter(|_| page.hand.held) else {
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
                let pick = s.web.page().and_then(|page| page.hand.pick.as_ref());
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

pub(crate) fn download(s: &Ink) -> El {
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
