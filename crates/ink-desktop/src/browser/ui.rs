use super::*;
use crate::wet::Pours;
use crate::widgets::Button;
use crate::{
    icons,
    icons::icon,
    state::Open,
    theme::{ink, kit, menu_kit, opposite, space},
    widgets::{bar, dot, mini},
};
use hand::Chrome;
use parts::{Nav, Press};
use rune::{El, SurfaceFit, col, el, row, text};
use rune_kit::{ButtonVariant, Dialog as Modal, MenuItem, TextInput};

fn button(id: &str, title: &str, press: Press) -> El {
    Button::new(title.to_owned())
        .variant(ButtonVariant::Ghost)
        .on_press(press)
        .build(&kit())
        .key(format!("browser/{id}"))
}

fn action(id: &str, glyph: &'static rune::Icon, label: &str, press: Press) -> El {
    mini(format!("browser/{id}"), glyph, label, press)
        .size(parts::TOOL, parts::TOOL)
        .focusable(true)
        .press_on_return()
        .focus_ring(2., 1., kit().c.border_focus)
}

fn note(message: impl Into<String>) -> El {
    text(message.into())
        .font(kit().ty.ui)
        .color(kit().c.text_muted)
        .wrap()
}

/// A picture frame: the page rests behind a picture of itself.
static STILL: rune::Icon = rune::Icon {
    name: "ink-page-still",
    view: 24.,
    body: r#"<rect x="3" y="5" width="18" height="14" rx="3" fill="none" stroke="currentColor" stroke-width="1.8"/>"#,
};
/// An empty ring: the page is not loaded.
static UNLOADED: rune::Icon = rune::Icon {
    name: "ink-page-unloaded",
    view: 24.,
    body: r#"<circle cx="12" cy="12" r="7" fill="none" stroke="currentColor" stroke-width="1.8"/>"#,
};
static UNSAVED: rune::Icon = rune::Icon {
    name: "ink-page-unsaved",
    view: 24.,
    body: r#"<path fill="currentColor" d="M12 3L22 21H2Z"/>"#,
};

/// The height of the line of words above a page, and how far it is from the page.
const TAG: f32 = 18.;
const TAG_GAP: f32 = 4.;

/// What a page's phase is called, and what that means for the person looking at it.
fn phase_words(phase: Phase) -> (&'static str, &'static str) {
    match phase {
        Phase::Live => ("Live", "The page runs and shows what changes."),
        Phase::Still => ("Still", "The page runs behind this picture of it."),
        Phase::Frozen => (
            "Frozen",
            "Its scripts are paused. Select the page to run it again.",
        ),
        Phase::Unloaded => (
            "Unloaded",
            "Select the page to load it again where you left it.",
        ),
    }
}

/// The mark for a page's phase. Each has its own shape, so it doesn't depend on colour.
fn mark(frame: &Frame) -> El {
    let k = &*kit();
    let glyph = match frame.life.phase {
        Phase::Live => {
            let color = if frame.facts.failure.is_some() {
                k.c.danger.fg
            } else if frame.ready() && !frame.facts.loading {
                ink().live
            } else {
                k.c.icon_muted
            };
            return el().size(12., 12.).center().child(dot(color, 7.));
        }
        Phase::Still => &STILL,
        Phase::Frozen => &icons::PAUSE,
        Phase::Unloaded if frame.facts.failure.is_some() => {
            return el().size(12., 12.).center().child(dot(k.c.danger.fg, 7.));
        }
        Phase::Unloaded => &UNLOADED,
    };
    icon(glyph, 12.).color(k.c.icon_muted)
}

/// The pages of the design page on screen, from the back. The one in use is in front.
fn shown(s: &Ink) -> Vec<usize> {
    let b = &s.browser;
    let mut order: Vec<usize> = (0..b.frames.len())
        .filter(|&index| b.frames[index].onscreen(s))
        .collect();
    order.sort_by_key(|&index| b.is_focused(index));
    order
}

pub fn surface(s: &Ink) -> Vec<El> {
    shown(s).into_iter().map(|index| page(s, index)).collect()
}

fn field(s: &mut Ink) -> &mut TextEdit {
    &mut s.browser.input
}

fn typed(s: &mut Ink, text: String) {
    if s.browser.mode == Mode::Interact {
        input::typed(&mut s.browser);
        s.browser.send(Action::Text(text));
    }
}

fn page(s: &Ink, index: usize) -> El {
    let b = &s.browser;
    let frame = &b.frames[index];
    let focused = b.is_focused(index);
    let k = &*kit();
    let [x, y, w, h] = s.view.rect(frame.area);
    let mut surface = el()
        .key(format!("browser/page/{}", frame.id))
        .absolute(x, y)
        .size(w, h)
        .clip_soft(0.)
        .fill(k.c.layer_01)
        .label(format!(
            "Browser preview, {}",
            phase_words(frame.life.phase).0
        ))
        .on_window_focus(|s: &mut Ink, focused, _| {
            if !focused {
                s.browser.release();
            }
        })
        .on_drag(move |s: &mut Ink, d: &mut rune::Drag, tx: &mut Tx| input::drag(s, index, d, tx))
        .on_pointer_move_local(move |s: &mut Ink, e, tx: &mut Tx| input::hover(s, index, e, tx))
        .on_hover_change(move |s: &mut Ink, inside, tx: &mut Tx| input::left(s, index, inside, tx))
        .on_wheel(move |s: &mut Ink, e, tx: &mut Tx| input::wheel(s, index, e, tx));
    surface = match b.mode {
        _ if !focused => surface,
        Mode::Pick { .. } => surface.cursor(rune::Cursor::Crosshair),
        Mode::Interact => surface.cursor(frame.facts.cursor),
        _ => surface,
    };
    if let Some(image) = &frame.facts.pixels {
        let drawn = frame.facts.drawn;
        surface = if drawn == [0, 0] || drawn == frame.size() {
            surface.pixels_fit(image, SurfaceFit::Stretch)
        } else {
            // Until the page has drawn at a new size, its last picture stays as large as it was.
            let [w, h] = drawn.map(|side| side as f32 * s.view.camera.zoom);
            surface.child(
                el().absolute(0., 0.)
                    .size(w, h)
                    .pixels_fit(image, SurfaceFit::Stretch),
            )
        };
    }
    let unloaded = frame.life.phase == Phase::Unloaded;
    if let Some(error) = &frame.facts.failure {
        surface = surface.child(
            el().absolute(0., 0.)
                .size(w, h)
                .center()
                .fill(k.c.layer_01.alpha(0.92))
                .child(
                    col()
                        .items_center()
                        .gap(8.)
                        .w((w - 24.).clamp(60., 320.))
                        .child(text("Couldn’t open page").font(k.ty.ui_medium))
                        .child(note(error))
                        .child(
                            Button::new("Retry")
                                .variant(ButtonVariant::Ghost)
                                .on_press(move |s: &mut Ink, tx: &mut Tx| {
                                    input::select(s, index, tx);
                                    reload(s, tx);
                                })
                                .build(k)
                                .key(format!("browser/retry/{}", frame.id)),
                        ),
                ),
        );
    } else if unloaded {
        // The picture is from the last visit, so it is dimmed until the page is back.
        let mut scrim = el().absolute(0., 0.).size(w, h).center();
        if frame.facts.pixels.is_some() {
            scrim = scrim.fill(k.c.bg_base.alpha(0.62));
        }
        if w >= 150. && h >= 48. {
            scrim = scrim.child(
                row()
                    .h(28.)
                    .px(10.)
                    .gap(space::LABEL)
                    .items_center()
                    .radius(k.radius.sm)
                    .fill(k.c.layer_01)
                    .border(1., k.c.border_base)
                    .child(icon(&UNLOADED, 12.).color(k.c.icon_muted))
                    .child(text("Click to load again").font(k.ty.small_medium)),
            );
        }
        surface = surface.child(scrim);
    } else if frame.facts.pixels.is_none() {
        surface = surface.center().child(note("Loading page…"));
    }
    if focused && b.mode == Mode::Interact {
        surface = surface.child(hand::field(&b.input, input::INPUT, field, typed));
    }
    if let Some(pick) = b.hand.pick.as_ref().filter(|_| focused) {
        surface = surface.child(hand::pick_box(pick, s.view.camera.zoom));
    }
    let (outline, width) = match b.mode {
        _ if !focused => (k.c.border_base, 1.),
        Mode::Interact => (ink().live, 2.),
        _ => (ink().selection, 2.),
    };
    if frame.facts.loading && frame.life.phase == Phase::Live {
        let key = format!("browser/line/{}", frame.id);
        surface = surface.child(parts::loading_line(key, width));
    }
    let frame = el().absolute(0., 0.).size(w, h).border(width, outline);
    surface.child(if focused {
        frame.outline(1., -width - 1., opposite(outline))
    } else {
        frame
    })
}

/// The line of words above a page nobody is using: its phase, a warning when it holds something
/// typed, and its address. It shortens to the phase and then to the mark as the page gets small.
fn tag(s: &Ink, index: usize) -> El {
    let k = &*kit();
    let frame = &s.browser.frames[index];
    let [x, y, w, _] = s.view.rect(frame.area);
    let (name, meaning) = phase_words(frame.life.phase);
    let name = match (&frame.facts.failure, frame.facts.loading) {
        (Some(_), _) => "Couldn’t open",
        (None, true) if frame.life.phase == Phase::Live => "Loading",
        _ => name,
    };
    let url = frame.facts.url.as_str();
    let unsaved = frame.unsaved() && frame.life.phase != Phase::Unloaded;
    let help = match unsaved {
        true => {
            format!("{url}\n{meaning}\nSomething was typed here, so Ink keeps this page in memory.")
        }
        false => format!("{url}\n{meaning}"),
    };
    let mut tag = row()
        .key(format!("browser/tag/{}", frame.id))
        .absolute(x, y - TAG - TAG_GAP)
        .w(w.max(12.))
        .h(TAG)
        .items_center()
        .gap(space::LABEL)
        .clip_soft(0.)
        .role("button")
        .label(format!("{name}, {}", frame.label()))
        .help(help)
        .on_press(move |s: &mut Ink, tx: &mut Tx| input::select(s, index, tx))
        .on_drag(move |s: &mut Ink, d: &mut rune::Drag, tx: &mut Tx| {
            input::move_browser(s, index, d, tx)
        })
        .child(mark(frame));
    if w < 64. {
        return tag;
    }
    tag = tag.child(text(name).font(k.ty.small_medium).color(k.c.text_base));
    // Roughly what the words before the address take, which decides whether it still fits.
    let mut taken = 18. + 7. * name.len() as f32 + space::LABEL;
    if unsaved && taken + 100. <= w {
        taken += 100.;
        tag = tag
            .child(icon(&UNSAVED, 12.).color(k.c.warning.icon))
            .child(text("Unsaved input").font(k.ty.small).color(k.c.warning.fg));
    } else if unsaved {
        tag = tag.child(icon(&UNSAVED, 12.).color(k.c.warning.icon));
    }
    if taken + 96. <= w {
        // A page is known by its title. Until it has one, by its address.
        let title = frame.facts.title.trim();
        if let Some(icon) = frame.facts.icon.as_ref().filter(|_| !title.is_empty()) {
            tag = tag.child(
                el().size(12., 12.)
                    .shrink_by(0.)
                    .radius(k.radius.xs)
                    .pixels_fit(icon, SurfaceFit::Fit),
            );
        }
        let name = match title {
            "" => frame.label(),
            title => title,
        };
        tag = tag.child(
            text(name.to_owned())
                .font(k.ty.small)
                .color(ink().frame_label)
                .grow(1.)
                .min_w(0.)
                .truncate(),
        );
    }
    tag
}

/// Gets the page ready to go somewhere else. Whoever was using it keeps using it.
fn depart(s: &mut Ink, tx: &mut Tx) {
    let b = &mut s.browser;
    b.release();
    b.busy = false;
    if b.mode == Mode::Interact {
        tx.focus_when_shown(input::INPUT, false);
    }
}

fn reload(s: &mut Ink, tx: &mut Tx) {
    depart(s, tx);
    let index = s.browser.at;
    let Some(frame) = s.browser.frame_mut() else {
        return;
    };
    // A page that didn't open still has to scroll back to where it was left.
    if frame.facts.failure.is_some() {
        frame.returning = !frame.place.is_empty();
    }
    if !frame.facts.reload() {
        start(s, index);
    }
}

fn back(s: &mut Ink, tx: &mut Tx) {
    s.browser.dismiss();
    depart(s, tx);
    super::back(s);
}

fn forward(s: &mut Ink, tx: &mut Tx) {
    s.browser.dismiss();
    depart(s, tx);
    s.browser.send(Action::Forward);
}

/// A shortcut for the browser around the page that has the keyboard.
pub(super) fn follow(s: &mut Ink, shortcut: Chrome, tx: &mut Tx) {
    match shortcut {
        Chrome::Address => tx.focus(input::ADDRESS, true),
        Chrome::New => open(s, tx),
        Chrome::Close => close_asking(s, tx),
        Chrome::Reload => reload(s, tx),
        Chrome::Back => back(s, tx),
        Chrome::Forward => forward(s, tx),
    }
}

fn stop(s: &mut Ink, tx: &mut Tx) {
    if let Some(frame) = s.browser.frame_mut() {
        frame.facts.stop();
    }
    s.browser.show_address();
    s.browser.touch();
    refocus(s, tx);
}

/// Gives the keyboard back to the page after one of the bar's controls took it.
fn refocus(s: &Ink, tx: &mut Tx) {
    if s.browser.mode == Mode::Interact && s.browser.dialog.is_none() {
        tx.focus_when_shown(input::INPUT, false);
    }
}
fn layers(s: &mut Ink, _: &mut Tx) {
    import(s, true, false, None)
}
fn ask(s: &mut Ink, _: &mut Tx) {
    import(s, false, true, None)
}

const WIDTH_MENU: &str = "browser-width";
const MORE_MENU: &str = "browser-more";
const CAPTURE_MENU: &str = "browser-capture";

/// Whether a menu of the bar is open. Choosing from it is still using the page.
pub(super) fn menu_open(s: &Ink) -> bool {
    let own = |menu: &&str| [WIDTH_MENU, MORE_MENU, CAPTURE_MENU].contains(menu);
    matches!(&s.open, Some(Open::Select(menu)) if own(menu))
}

/// The words above the pages nobody uses, and where a dragged element will land.
pub fn controls(s: &Ink) -> Vec<El> {
    let b = &s.browser;
    let mut out = vec![];
    for index in shown(s) {
        if !b.is_focused(index) {
            out.push(tag(s, index));
        }
    }
    out.extend(landing_marks(s));
    out
}

/// The bar and the strip around the page in use. Its menus open over the window.
pub fn bars(s: &Ink, layer: &mut Vec<El>) -> Vec<El> {
    let b = &s.browser;
    // The expanded panel covers the canvas and its pages.
    if panel::is_expanded(s) {
        return vec![];
    }
    match b.focused().filter(|frame| frame.onscreen(s)) {
        Some(_) => focused_controls(s, b.at, layer),
        None => vec![],
    }
}

/// Where a dragged element will go: the frame, the line among its layers, and the element's size.
fn landing_marks(s: &Ink) -> Vec<El> {
    let b = &s.browser;
    let Some(landing) = b.drag.as_ref().and_then(|drag| drag.landing.as_ref()) else {
        return vec![];
    };
    let k = &*kit();
    let zoom = s.view.camera.zoom;
    let color = ink().selection;
    let mut out = vec![];
    let shown = s.shown();
    if let Some((item, node)) = landing
        .parent
        .as_ref()
        .and_then(|id| Some((shown.item(id)?, shown.node(id)?)))
    {
        let [x, y, w, h] = s.view.rect(item.bounds);
        out.push(
            el().key("browser/drop-frame")
                .absolute(x, y)
                .size(w, h)
                .radius(node.radius * zoom)
                .border(2., color)
                .outline(1., 0., opposite(color)),
        );
    }
    if let Some(line) = landing.line {
        let [x, y, w, h] = s.view.rect(line);
        out.push(
            el().key("browser/drop-line")
                .absolute(x - 1., y - 1.)
                .size(w.max(0.) + 2., h.max(0.) + 2.)
                .outline(1., 0., opposite(color))
                .fill(color),
        );
    }
    let (size, name) = match &b.hand.pick {
        Some(pick) => ([pick.width, pick.height], pick.name.as_str()),
        None => ([24., 24.], ""),
    };
    let [x, y] = s.view.to_screen(landing.at);
    let [w, h] = size.map(|side| (side * zoom).max(4.));
    out.push(
        el().key("browser/drop-ghost")
            .absolute(x, y)
            .size(w, h)
            .fill(color.alpha(0.13))
            .border(1.5, color)
            .outline(1., 0., opposite(color)),
    );
    if !name.is_empty() {
        out.push(
            el().key("browser/drop-size").absolute(x, y + h + 6.).child(
                row()
                    .h(TAG)
                    .px(space::LABEL)
                    .items_center()
                    .radius(k.radius.xs)
                    .fill(ink().measure)
                    .outline(1., 0., opposite(ink().measure))
                    .child(
                        text(format!("{name} {:.0} × {:.0}", size[0], size[1]))
                            .font(k.ty.small_medium)
                            .color(ink().on_measure),
                    ),
            ),
        );
    }
    out
}

/// What the strip under the page says while an element is dragged.
fn landing_words(b: &State) -> Option<String> {
    let drag = b.drag.as_ref()?;
    Some(match &drag.landing {
        None => "Drop it on the canvas or in a frame. Back here to cancel".into(),
        Some(landing) => match (&landing.parent, landing.index, &landing.before) {
            (None, ..) => "Place on the canvas".into(),
            (Some(_), None, _) => format!("Place in {}", landing.name),
            (Some(_), Some(_), Some(before)) => {
                format!("Insert in {}, before {before}", landing.name)
            }
            (Some(_), Some(_), None) => format!("Insert in {}, at the end", landing.name),
        },
    })
}

fn bar_field(s: &mut Ink) -> &mut TextEdit {
    &mut s.browser.bar
}

/// Goes to what the bar's address field says.
fn go_typed(s: &mut Ink, tx: &mut Tx) {
    match destination(&s.browser.bar.text) {
        Ok(url) => {
            go(s, url);
            match s.browser.mode {
                Mode::Interact => tx.focus_when_shown(input::INPUT, false),
                _ => tx.blur(),
            }
        }
        Err(error) => s.fail("That address can’t be opened", error),
    }
}

fn width_menu(s: &Ink, frame: &Frame, layer: &mut Vec<El>) -> El {
    let trigger = button("width", &format!("{} px", frame.area.width), |_, _| {})
        .help("Change viewport width");
    let mut menu = parts::menu(s, WIDTH_MENU, "Page width", trigger).min_width(190.);
    for &(label, width) in parts::WIDTHS {
        menu = menu.item(
            MenuItem::new(label)
                .radio(frame.area.width == width as f32)
                .shortcut(width.to_string())
                .on_select_tx(move |s: &mut Ink, tx| {
                    s.open = None;
                    resize(s, width);
                    refocus(s, tx);
                }),
        );
    }
    menu = menu.separator();
    if let Some(f) = super::frame(s) {
        let width = rules::fit(f.width) as u32;
        menu = menu.item(
            MenuItem::new("Match frame")
                .shortcut(width.to_string())
                .on_select_tx(move |s: &mut Ink, tx| {
                    s.open = None;
                    let source = s.single().map(str::to_owned);
                    if let Some(frame) = s.browser.frame_mut() {
                        frame.source = source;
                    }
                    resize(s, width);
                    refocus(s, tx);
                }),
        );
    }
    menu.item(
        MenuItem::new("Custom width…").on_select_tx(|s: &mut Ink, tx| {
            s.open = None;
            let b = &mut s.browser;
            let Some(width) = b.frame().map(|frame| frame.area.width) else {
                return;
            };
            b.settle();
            b.width = TextEdit::new(width.to_string());
            b.dialog = Some(Dialog::Width);
            tx.focus_when_shown("browser/custom", true);
        }),
    )
    .pour(&menu_kit(), layer)
}

fn more_menu(s: &Ink, frame: &Frame, layer: &mut Vec<El>) -> El {
    let trigger =
        mini("browser/menu".into(), &icons::MORE, "More", |_, _| {}).size(parts::TOOL, parts::TOOL);
    let item = |label: &str, glyph: &'static rune::Icon, press: Press| {
        MenuItem::new(label)
            .icon(glyph)
            .key(format!("browser/{label}"))
            .on_select_tx(move |s: &mut Ink, tx| {
                s.open = None;
                press(s, tx);
                refocus(s, tx);
            })
    };
    let fits = match frame.source.is_some() {
        true => "Fit both",
        false => "Fit browser",
    };
    let mut menu = parts::menu(s, MORE_MENU, "More", trigger)
        .min_width(210.)
        .item(item(fits, &icons::FIT, |s, _| fit(s)));
    if s.browser.restore.is_some() {
        menu = menu.item(item("Restore view", &icons::UNDO, |s, _| {
            if let Some(camera) = s.browser.restore.take() {
                s.set_camera(camera);
            }
        }));
    }
    menu = menu
        .separator()
        .item(item("Open externally", &icons::EXTERNAL, |s, tx| {
            let url = s.browser.frame().map(|frame| frame.facts.url.clone());
            if let Some(url) = url
                && let Err(e) = tx.open_url(&url)
            {
                s.say("Couldn’t open browser", e.to_string());
            }
        }));
    if !frame.facts.blocked.is_empty() {
        menu = menu.item(item("Blocked requests", &icons::INFO, |s, _| {
            s.browser.settle();
            s.browser.dialog = Some(Dialog::Blocked);
        }));
    }
    if frame.facts.worker.is_some() {
        menu = menu.item(item("Unload now", &UNLOADED, unload_now));
    }
    menu.separator()
        .item(item("Close page", &icons::CLOSE, close_asking))
        .pour(&menu_kit(), layer)
}

fn capture_tool(s: &Ink, frame: &Frame, layer: &mut Vec<El>) -> El {
    let (key, label) = ("browser/capture", "Capture");
    if !frame.ready() || frame.capture.is_some() || frame.shot.is_some() {
        return parts::tool(key, &icons::CAPTURE_PAGE, label, false, |_, _| {});
    }
    let trigger =
        mini(key.into(), &icons::CAPTURE_PAGE, label, |_, _| {}).size(parts::TOOL, parts::TOOL);
    parts::capture_menu(s, CAPTURE_MENU, trigger, capture, layer)
}

fn focused_controls(s: &Ink, index: usize, layer: &mut Vec<El>) -> Vec<El> {
    let b = &s.browser;
    let frame = &b.frames[index];
    let k = &*kit();
    let [l, t, r, bottom] = s.insets();
    let [x, y, w, h] = s.view.rect(frame.area);
    let space = (s.view.size[0] - l - r).max(0.);
    let width = w.clamp(440., 560.).min(space);
    let left = x.clamp(l, (s.view.size[0] - r - width).max(l));
    let height = ((s.view.size[1] - bottom - t - 6.) / 2.).clamp(parts::TOOL, 40.);
    let floor = (s.view.size[1] - bottom - height).max(t);
    let last_top = if frame.facts.failure.is_some() {
        floor
    } else {
        (floor - height - 6.).max(t)
    };
    let top = (y - height - 6.).clamp(t, last_top);
    let narrow = width < 340.;
    let ready = frame.ready();
    let name = match frame.facts.title.trim() {
        "" => frame.facts.url.clone(),
        title => format!("{title}\n{}", frame.facts.url),
    };
    let handle = row()
        .key("browser/move")
        .w(26.)
        .h_full()
        .pl(6.)
        .items_center()
        .on_drag(move |s: &mut Ink, d: &mut rune::Drag, tx: &mut Tx| {
            input::move_browser(s, index, d, tx)
        })
        .help(format!("{name}\nDrag to move"))
        .child(mark(frame));
    let [back, forward, reload] = parts::nav(Nav {
        keys: [
            "browser/back",
            "browser/forward",
            "browser/reload",
            "browser/stop",
        ],
        can_back: frame.facts.can_back || frame.back.last().is_some(),
        can_forward: frame.facts.can_forward,
        loading: frame.facts.loading,
        blank: false,
        back,
        forward,
        reload,
        stop,
    });
    let address = parts::address(&b.bar, input::ADDRESS, bar_field, go_typed, |s| {
        s.browser.show_address()
    });
    let mut pick = parts::tool(
        "browser/pick",
        &icons::PICK_ELEMENT,
        "Pick element",
        ready && frame.capture.is_none(),
        input::pick,
    );
    if matches!(b.mode, Mode::Pick { .. }) {
        pick = pick.fill(ink().selection.alpha(0.18));
    }
    let controls = row()
        .items_center()
        .grow(1.)
        .min_w(0.)
        .child(back)
        .child(forward)
        .child(reload)
        .child(el().grow(1.).min_w(0.).mx(4.).child(address.w_full()))
        .child(width_menu(s, frame, layer))
        .child(pick)
        .child(capture_tool(s, frame, layer));
    let controls = if narrow {
        el().key("browser/controls")
            .scroll_x()
            .scroll_x_wheel(true)
            .scroll_edge_fade(12.)
            .grow(1.)
            .min_w(0.)
            .h_full()
            .child(controls.w(340.))
    } else {
        controls
    };
    let head = bar("browser/bar")
        .h(height)
        .w(width)
        .absolute(left, top)
        .px(6.)
        .gap(0.)
        .child(handle)
        .child(controls)
        .child(more_menu(s, frame, layer));
    let mut out = vec![head];
    if frame.facts.failure.is_some() {
        return out;
    }
    let strip_y = (y + h + 6.).max(top + height + 6.).min(floor);
    let info = |message: String| text(message).font(k.ty.ui).truncate().grow(1.).min_w(0.);
    let mut strip = bar("browser/strip")
        .pl(12.)
        .h(height)
        .w(width)
        .absolute(left, strip_y);
    strip = if let Some(capture) = &frame.capture {
        let (title, detail) = parts::capture_words(capture.full);
        strip
            .clip_rounded(k.radius.xl)
            .child(info(title.to_owned()).help(detail))
            .child(button("cancel-capture", "Cancel", cancel_capture))
            .child(parts::capture_line(capture.progress))
    } else if b.busy {
        strip.child(info("Preparing artwork…".into()))
    } else if let Some(words) = landing_words(b) {
        strip.child(info(words))
    } else {
        match b.mode {
            Mode::Interact => strip
                .child(dot(ink().live, 7.))
                .child(info("Interacting. Esc to exit".into()))
                .child(button("exit", "Done", |s, tx| {
                    let b = &mut s.browser;
                    b.leave();
                    b.mode = Mode::Selected;
                    b.busy = false;
                    tx.blur();
                })),
            Mode::Pick { .. } => {
                if let Some(p) = &b.hand.pick {
                    let dimensions = format!("{:.0} × {:.0}", p.width, p.height);
                    let desc = format!(
                        "{}, {dimensions} px\nArrow keys choose the element around, beside or inside it",
                        p.name
                    );
                    let mut target = row()
                        .grow(1.)
                        .min_w(0.)
                        .items_center()
                        .gap(8.)
                        .help(desc)
                        .child(
                            text(p.name.clone())
                                .font(k.ty.ui_medium)
                                .min_w(0.)
                                .truncate(),
                        );
                    if width > 310. {
                        target = target.child(text(dimensions).font(k.ty.ui).color(k.c.text_muted));
                    }
                    strip = strip.child(target);
                    if p.parent {
                        strip = strip.child(action(
                            "parent",
                            &icons::UP,
                            "Select parent",
                            input::parent,
                        ));
                    }
                    strip = strip.child(action("ask", &icons::MESSAGE, "Ask an agent", ask));
                    strip.child(primary(
                        "layers",
                        if narrow { "Import" } else { "Import as layers" },
                        false,
                        layers,
                    ))
                } else {
                    strip.child(info("Click an element, then drag it into a frame".into()))
                }
            }
            _ if ready => strip
                .child(info("Double-click the page to interact".into()))
                .child(primary("interact", "Interact", false, input::interact)),
            _ if frame.returning => strip.child(info("Loading the page where you left it…".into())),
            _ => strip.child(info("Loading page…".into())),
        }
    };
    out.push(strip);
    out
}

fn resize(s: &mut Ink, width: u32) {
    let b = &mut s.browser;
    b.dismiss();
    // The element is somewhere else in a page of another width.
    b.clear_pick();
    if let Some(frame) = b.frame_mut() {
        frame.area.width = width as f32;
    }
    b.touch();
}

fn custom(s: &mut Ink, _: &mut Tx) {
    match rules::width(&s.browser.width.text) {
        Some(width) => resize(s, width),
        None => {
            s.browser.error = format!(
                "Enter a width from {} to {} px.",
                rules::NARROWEST,
                rules::WIDEST
            )
        }
    }
}

fn heading(label: &'static str) -> El {
    text(label).font(kit().ty.ui_medium)
}

fn group(label: &'static str, content: El) -> El {
    col().w_full().gap(8.).child(heading(label)).child(content)
}

/// Closes the selected page, after asking when it holds something typed.
fn close_asking(s: &mut Ink, _: &mut Tx) {
    let b = &mut s.browser;
    if b.frame().is_some_and(Frame::unsaved) && b.dialog != Some(Dialog::Close) {
        b.dialog = Some(Dialog::Close);
        return;
    }
    let index = b.at;
    close(s, index);
}

/// Unloads the selected page, after asking when it holds something typed.
fn unload_now(s: &mut Ink, _: &mut Tx) {
    let b = &mut s.browser;
    if b.frame().is_some_and(Frame::unsaved) && b.dialog != Some(Dialog::Unload) {
        b.dialog = Some(Dialog::Unload);
        return;
    }
    b.dismiss();
    let index = b.at;
    unload(s, index);
}

fn custom_width(s: &Ink) -> El {
    let b = &s.browser;
    let k = &*kit();
    let field = TextInput::new(&b.width)
        .label("Custom width in pixels")
        .width(None)
        .on_edit(|s: &mut Ink| &mut s.browser.width)
        .on_submit(custom)
        .build(k)
        .key("browser/custom")
        .on_input_change(|s: &mut Ink, _| s.browser.error.clear());
    let widths = row()
        .w_full()
        .items_center()
        .gap(8.)
        .child(col().grow(1.).min_w(0.).child(field))
        .child(note("px"));
    let mut body = group("Viewport width", widths);
    if !b.error.is_empty() {
        body = body.child(error_message(&b.error));
    }
    body
}

fn blocked(frame: &Frame) -> El {
    let k = &*kit();
    let mut list = col().w_full().gap(6.);
    for url in &frame.facts.blocked {
        list = list.child(
            text(url.clone())
                .font(k.ty.ui)
                .color(k.c.text_muted)
                .truncate()
                .help_when_truncated(url.clone()),
        );
    }
    col()
        .w_full()
        .gap(16.)
        .child(note(
            "A public page can’t reach this computer or your local network, so these were not loaded.",
        ))
        .child(list)
}

fn error_message(message: &str) -> El {
    text(message.to_owned())
        .font(kit().ty.ui)
        .color(kit().c.danger.fg)
        .wrap_anywhere()
}

fn attachment(edit: &Edit, image: &Pixels, width: f32) -> El {
    let k = &*kit();
    let (w, h) = root_size(edit);
    let scale = ((width - 72.) / w).min(168. / h).clamp(0., 1.);
    let description = format!("{w:.0} × {h:.0} px");
    let caption = row()
        .items_center()
        .gap(6.)
        .w_full()
        .child(icon(&icons::IMAGE, 16.).color(k.c.icon_muted))
        .child(heading("Captured element").grow(1.))
        .child(text(description).font(k.ty.ui).color(k.c.text_muted));
    let preview = el()
        .w_full()
        .h((h * scale + 36.).max(80.))
        .center()
        .fill(k.c.bg_deep)
        .radius(k.radius.md)
        .border(1., k.c.border_base)
        .child(
            el().key("browser/attachment")
                .size((w * scale).max(1.), (h * scale).max(1.))
                .pixels_fit(image, SurfaceFit::Fit)
                .label("Image to share"),
        );
    col().gap(8.).w_full().child(caption).child(preview)
}

fn share(s: &mut Ink, tx: &mut Tx) {
    if let Some((edit, _)) = s.browser.review.take() {
        s.browser.dismiss();
        commit(s, edit, Some(tx));
    }
}

fn address(s: &Ink, pasted: bool) -> El {
    let b = &s.browser;
    let k = &*kit();
    let field = if pasted {
        text(b.address.text.trim().to_owned())
            .font(k.ty.ui)
            .wrap_anywhere()
    } else {
        TextInput::new(&b.address)
            .width(None)
            .label("Website address")
            .placeholder("localhost:3000 or https://example.com")
            .on_edit(|s: &mut Ink| &mut s.browser.address)
            .on_submit(launch)
            .build(k)
            .key("browser/address")
            .on_input_change(|s: &mut Ink, _| s.browser.error.clear())
    };
    let mut address = group("Website address", field);
    if !b.error.is_empty() {
        address = address.child(error_message(&b.error));
    }
    let mut body = col().w_full().gap(16.).child(address);
    if let Some(f) = super::frame(s) {
        let name = s
            .single()
            .and_then(|id| s.shown().node(id))
            .map(|node| node.name.clone())
            .unwrap_or_default();
        let title = if name.trim().is_empty() {
            "Selected frame".into()
        } else {
            name
        };
        body = body.child(
            row()
                .w_full()
                .items_center()
                .gap(8.)
                .child(icon(&icons::FRAME, 16.).color(k.c.icon_muted))
                .child(
                    text(format!("Beside {title}"))
                        .font(k.ty.ui)
                        .grow(1.)
                        .min_w(0.)
                        .truncate(),
                )
                .child(
                    text(format!("{:.0} px wide", rules::fit(f.width)))
                        .font(k.ty.ui)
                        .color(k.c.text_muted),
                ),
        );
    }
    let mut access = col().w_full().gap(6.);
    if let Some(site) = wanted(b).ok().and_then(|url| Site::parse(&url).ok()) {
        access = access.child(
            text(format!("Open {}", site.origin()))
                .font(k.ty.ui_medium)
                .wrap_anywhere(),
        );
        access = access.child(note(
            "Only open sites you trust. The page can load what it needs from other public sites.",
        ));
    } else {
        access = access.child(note(
            "Enter a local development address, a public HTTPS URL or words to search for.",
        ));
    }
    access = access.child(note(if b.frames.is_empty() {
        "Its address, its place and a picture are kept on this computer for this design. They are not saved in the file."
    } else {
        "This adds another page. Pages you aren’t using rest, so many can stay open."
    }));
    body.child(el().w_full().h(1.).fill(k.c.border_base))
        .child(access)
}

fn primary(id: &str, title: &str, disabled: bool, press: Press) -> El {
    Button::new(title.to_owned())
        .variant(ButtonVariant::Contrast)
        .disabled(disabled)
        .on_press(press)
        .build(&kit())
        .key(format!("browser/{id}"))
}

pub fn dialogs(s: &Ink, layer: &mut Vec<El>) {
    let b = &s.browser;
    let Some(dialog) = b.dialog else { return };
    if s.at_home || s.confirm.is_some() {
        return;
    }
    let k = &*kit();
    let width = (s.view.size[0] - 32.).min(456.);
    let cancel = || button("cancel", "Cancel", |s, _| s.browser.dismiss());
    let mut footer = row().items_center().gap(8.);
    let (title, body) = match dialog {
        Dialog::Open | Dialog::Paste => {
            let pasted = dialog == Dialog::Paste;
            if pasted {
                footer = footer.child(button("paste", "Paste as text", |s, _| {
                    let text = s.browser.address.text.clone();
                    s.browser.dismiss();
                    crate::edit::paste_text(s, &text);
                }));
            } else {
                footer = footer.child(cancel());
            }
            footer = footer.child(primary(
                "launch",
                match pasted {
                    true => "Open as browser",
                    false => "Open and fit",
                },
                b.address.text.trim().is_empty(),
                launch,
            ));
            ("Browser on Canvas", address(s, pasted))
        }
        Dialog::Width => {
            footer = footer
                .child(cancel())
                .child(primary("apply", "Apply", false, custom));
            ("Custom width", col().w_full().child(custom_width(s)))
        }
        Dialog::Blocked => {
            let Some(frame) = b.frame() else { return };
            footer = footer.child(button("close", "Done", |s, _| s.browser.dismiss()));
            ("Blocked requests", blocked(frame))
        }
        Dialog::Close => {
            footer = footer.child(cancel()).child(primary(
                "close-anyway",
                "Close and lose it",
                false,
                close_asking,
            ));
            let body = col().w_full().gap(16.).child(note(
                "Something was typed into this page and not sent. Closing the page loses it.",
            ));
            ("Close this page?", body)
        }
        Dialog::Unload => {
            footer = footer.child(cancel()).child(primary(
                "unload-anyway",
                "Unload and lose it",
                false,
                unload_now,
            ));
            let body = col().w_full().gap(16.).child(note(
                "Something was typed into this page and not sent. Unloading the page loses it. Its address and where it was scrolled to are kept.",
            ));
            ("Unload this page?", body)
        }
        Dialog::Variables => {
            let Some(review) = &b.variables else { return };
            let mut body = col().w_full().gap(space::ROW).child(note(
                "This design uses the same names for different values. Ink will keep the existing variables.",
            ));
            for (css, name) in review.edit.renamed() {
                body = body.child(
                    text(format!("Renamed {css} to {name}"))
                        .font(k.ty.ui_medium)
                        .wrap_anywhere(),
                );
            }
            let add = Button::new("Add layers")
                .control_size(rune_kit::ControlSize::Large)
                .variant(ButtonVariant::Contrast)
                .on_press(|s: &mut Ink, _: &mut Tx| {
                    if let Some(review) = s.browser.variables.take() {
                        s.browser.dismiss();
                        apply_import(s, review, None);
                    }
                })
                .build(k)
                .w(114.)
                .key("browser/confirm-variables");
            let cancel = Button::new("Cancel")
                .control_size(rune_kit::ControlSize::Large)
                .variant(ButtonVariant::Neutral)
                .on_press(|s: &mut Ink, _: &mut Tx| s.browser.dismiss())
                .build(k)
                .w(72.)
                .key("browser/cancel");
            footer = footer.child(cancel).child(add);
            ("Review imported variables", body)
        }
        Dialog::Share => {
            let Some((edit, image)) = &b.review else {
                return;
            };
            footer = footer.child(cancel()).child(primary(
                "share",
                "Add image and open chat",
                false,
                share,
            ));
            let body = col().w_full().gap(16.)
                .child(attachment(edit, image, width))
                .child(note("Check for private details. This image will be saved in the design and visible to connected agents. You can write your message in chat."));
            ("Review captured image", body)
        }
    };
    let (top, bottom) = if dialog == Dialog::Variables {
        (space::TIGHT, space::GROUP)
    } else {
        (space::LABEL, space::EDGE)
    };
    let content = body
        .px(16.)
        .pt(top)
        .pb(bottom)
        .max_h((s.view.size[1] - 160.).max(120.))
        .scroll(rune::ScrollSpec::default());
    Modal::new("browser/dialog", title)
        .open(true)
        .fit()
        .body_padded(false)
        .width(width)
        .child(k.scroll_bar(content))
        .footer(footer)
        .on_close(|s: &mut Ink| s.browser.dismiss())
        .build(k, layer);
}
