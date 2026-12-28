use super::*;
use crate::{
    icons,
    icons::icon,
    theme::{ink, kit, space},
    widgets::{bar, dot, mini},
};
use rune::{El, SurfaceFit, col, el, row, text, text_input};
use rune_kit::{Button, ButtonVariant, Dialog as Modal, TextInput};

type Press = fn(&mut Ink, &mut Tx);

fn button(id: &str, title: &str, press: Press) -> El {
    Button::new(title.to_owned())
        .variant(ButtonVariant::Ghost)
        .on_press(press)
        .build(&kit())
        .key(format!("browser/{id}"))
}

fn action(id: &str, glyph: &'static rune::Icon, label: &str, press: Press) -> El {
    mini(format!("browser/{id}"), glyph, label, press)
        .size(28., 28.)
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
            let color = if frame.failure.is_some() {
                k.c.danger.fg
            } else if frame.ready() {
                ink().live
            } else {
                k.c.icon_muted
            };
            return el().size(12., 12.).center().child(dot(color, 7.));
        }
        Phase::Still => &STILL,
        Phase::Frozen => &icons::PAUSE,
        Phase::Unloaded if frame.failure.is_some() => {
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
        .on_window_focus(|s: &mut Ink, focused, tx| {
            if !focused {
                s.browser.leave();
                if tx.focused() == Some(input::INPUT) {
                    tx.blur();
                }
            }
        })
        .on_drag(move |s: &mut Ink, d: &mut rune::Drag, tx: &mut Tx| input::drag(s, index, d, tx))
        .on_pointer_move_local(move |s: &mut Ink, e, tx: &mut Tx| input::hover(s, index, e, tx))
        .on_wheel(move |s: &mut Ink, e, tx: &mut Tx| input::wheel(s, index, e, tx));
    if let Some(image) = &frame.pixels {
        surface = surface.pixels_fit(image, SurfaceFit::Stretch);
    }
    let unloaded = frame.life.phase == Phase::Unloaded;
    if let Some(error) = &frame.failure {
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
                                    start(s, index);
                                })
                                .build(k)
                                .key(format!("browser/retry/{}", frame.id)),
                        ),
                ),
        );
    } else if unloaded {
        // The picture is from the last visit, so it is dimmed until the page is back.
        let mut scrim = el().absolute(0., 0.).size(w, h).center();
        if frame.pixels.is_some() {
            scrim = scrim.fill(k.c.bg_base.alpha(0.62));
        }
        if w >= 150. && h >= 48. {
            scrim = scrim.child(
                row()
                    .h(28.)
                    .px(10.)
                    .gap(space::LABEL)
                    .items_center()
                    .radius(14.)
                    .fill(k.c.layer_01)
                    .border(1., k.c.border_base)
                    .child(icon(&UNLOADED, 12.).color(k.c.icon_muted))
                    .child(text("Click to load again").font(k.ty.small_medium)),
            );
        }
        surface = surface.child(scrim);
    } else if frame.pixels.is_none() {
        surface = surface.center().child(note("Loading page…"));
    }
    if focused && b.mode == Mode::Interact {
        let clear = ink().selection.alpha(0.);
        surface = surface.child(
            text_input(&b.input, k.ty.ui)
                .key(input::INPUT)
                .absolute(0., 0.)
                .size(1., 1.)
                .label("Type in page")
                .color(clear)
                .caret(clear, clear)
                .no_focus_ring()
                .on_edit(|s: &mut Ink| &mut s.browser.input)
                .on_input_change(|s: &mut Ink, _| {
                    let edit = std::mem::take(&mut s.browser.input);
                    if s.browser.mode == Mode::Interact && !edit.text.is_empty() {
                        input::typed(&mut s.browser);
                        s.browser.send(Action::Text(edit.text.clone()));
                    }
                }),
        );
    }
    if let Some(p) = b.pick.as_ref().filter(|_| focused) {
        let z = s.view.camera.zoom;
        surface = surface.child(
            el().absolute(p.x * z, p.y * z)
                .size(p.width * z, p.height * z)
                .fill(ink().selection.alpha(0.13))
                .border(2., ink().selection),
        );
    }
    let (outline, width) = match b.mode {
        _ if !focused => (k.c.border_base, 1.),
        Mode::Interact => (ink().live, 2.),
        _ => (ink().selection, 2.),
    };
    surface.child(el().absolute(0., 0.).size(w, h).border(width, outline))
}

/// The line of words above a page nobody is using: its phase, a warning when it holds something
/// typed, and its address. It shortens to the phase and then to the mark as the page gets small.
fn tag(s: &Ink, index: usize) -> El {
    let k = &*kit();
    let frame = &s.browser.frames[index];
    let [x, y, w, _] = s.view.rect(frame.area);
    let (name, meaning) = phase_words(frame.life.phase);
    let name = match (&frame.failure, frame.loading) {
        (Some(_), _) => "Couldn’t open",
        (None, true) if frame.life.phase == Phase::Live => "Loading",
        _ => name,
    };
    let url = frame.site.url();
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
        tag = tag.child(
            text(frame.label().to_owned())
                .font(k.ty.small)
                .color(ink().frame_label)
                .grow(1.)
                .min_w(0.)
                .truncate(),
        );
    }
    tag
}

fn menu(s: &mut Ink, tx: &mut Tx) {
    let b = &mut s.browser;
    if b.mode == Mode::Interact {
        b.settle();
    }
    let Some(width) = b.frame().map(|frame| frame.area.width) else {
        return;
    };
    b.width = TextEdit::new(width.to_string());
    b.dialog = Some(Dialog::Menu);
    tx.blur();
}

/// Keeps the page selected while something else is done with it.
fn settle(b: &mut State) {
    b.leave();
    b.mode = Mode::Selected;
    b.busy = false;
}

fn reload(s: &mut Ink, _: &mut Tx) {
    settle(&mut s.browser);
    let index = s.browser.at;
    let Some(frame) = s.browser.frame_mut() else {
        return;
    };
    frame.blocked.clear();
    if frame.failure.is_some() || frame.worker.is_none() {
        start(s, index)
    } else {
        frame.loading = true;
        frame.send(Action::Reload);
    }
}

/// Goes back in the page's own history, or to the address it had before it was unloaded.
fn back(s: &mut Ink, _: &mut Tx) {
    s.browser.dismiss();
    settle(&mut s.browser);
    let Some(frame) = s.browser.frame_mut() else {
        return;
    };
    if frame.can_back {
        frame.send(Action::Back);
    } else if let Some(site) = frame.back.last().and_then(|url| Site::parse(url).ok()) {
        go(s, site);
    }
}

fn capture(s: &mut Ink, _: &mut Tx) {
    import(s, false, false, None)
}
fn layers(s: &mut Ink, _: &mut Tx) {
    import(s, true, false, None)
}
fn ask(s: &mut Ink, _: &mut Tx) {
    import(s, false, true, None)
}

pub fn controls(s: &Ink) -> Vec<El> {
    let b = &s.browser;
    let mut out = vec![];
    for index in shown(s) {
        if b.is_focused(index) {
            out.extend(focused_controls(s, index));
        } else {
            out.push(tag(s, index));
        }
    }
    out.extend(landing_marks(s));
    out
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
                .border(2., color),
        );
    }
    if let Some(line) = landing.line {
        let [x, y, w, h] = s.view.rect(line);
        out.push(
            el().key("browser/drop-line")
                .absolute(x - 1., y - 1.)
                .size(w.max(0.) + 2., h.max(0.) + 2.)
                .radius(1.)
                .fill(color),
        );
    }
    let (size, name) = match &b.pick {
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
            .border(1.5, color),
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

fn focused_controls(s: &Ink, index: usize) -> Vec<El> {
    let b = &s.browser;
    let frame = &b.frames[index];
    let k = &*kit();
    let [l, t, r, bottom] = s.insets();
    let [x, y, w, h] = s.view.rect(frame.area);
    let space = (s.view.size[0] - l - r).max(0.);
    let width = w.clamp(368., 510.).min(space);
    let left = x.clamp(l, (s.view.size[0] - r - width).max(l));
    let height = 40.;
    let floor = (s.view.size[1] - bottom - height).max(t);
    let top = (y - height - 6.).clamp(t, floor);
    let narrow = width < 340.;
    let url = frame.site.url();
    let ready = frame.ready();
    let mut head = bar("browser/bar")
        .h(height)
        .w(width)
        .absolute(left, top)
        .child(
            row()
                .key("browser/move")
                .grow(1.)
                .min_w(0.)
                .h_full()
                .items_center()
                .gap(8.)
                .px(6.)
                .on_drag(move |s: &mut Ink, d: &mut rune::Drag, tx: &mut Tx| {
                    input::move_browser(s, index, d, tx)
                })
                .help(format!("{url}\nDrag to move"))
                .child(mark(frame))
                .child(
                    text(frame.label().to_owned())
                        .font(k.ty.ui_medium)
                        .truncate(),
                ),
        );
    if !narrow {
        head = head
            .child(action("reload", &icons::REFRESH_PAGE, "Reload", reload))
            .child(el().w(1.).h(16.).fill(k.c.border_base))
            .child(
                button("width", &format!("{} px", frame.area.width), menu)
                    .help("Change viewport width"),
            );
    }
    if ready && width > 160. {
        let mut pick = action("pick", &icons::PICK_ELEMENT, "Pick element", input::pick);
        if matches!(b.mode, Mode::Pick { .. }) {
            pick = pick.fill(ink().selection.alpha(0.18));
        }
        head = head.child(pick);
    }
    if !narrow && ready {
        head = head.child(action(
            "capture",
            &icons::CAPTURE_PAGE,
            "Capture viewport",
            capture,
        ));
    }
    if !frame.blocked.is_empty() && !narrow {
        head = head.child(action(
            "blocked",
            &icons::INFO,
            "Some requests were blocked",
            menu,
        ));
    }
    head = head.child(action("menu", &icons::MORE, "Browser menu", menu));
    let mut out = vec![head];
    if frame.failure.is_some() {
        return out;
    }
    let strip_y = (y + h + 6.).min(floor).max(top + height + 6.);
    let info = |message: String| text(message).font(k.ty.ui).truncate().grow(1.).min_w(0.);
    let mut strip = bar("browser/strip")
        .pl(12.)
        .h(height)
        .w(width)
        .absolute(left, strip_y);
    strip = if b.busy {
        strip.child(info("Preparing artwork…".into()))
    } else if let Some(words) = landing_words(b) {
        strip.child(info(words))
    } else {
        match b.mode {
            Mode::Interact => strip
                .child(dot(ink().live, 7.))
                .child(info("Interacting. Esc to exit".into()))
                .child(button("exit", "Done", |s, tx| {
                    settle(&mut s.browser);
                    tx.blur();
                })),
            Mode::Pick { .. } => {
                if let Some(p) = &b.pick {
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
                    if p.parent && width > 260. {
                        strip = strip.child(action(
                            "parent",
                            &icons::UP,
                            "Select parent",
                            input::parent,
                        ));
                    }
                    if width > 232. {
                        strip = strip.child(action("ask", &icons::MESSAGE, "Ask an agent", ask));
                    }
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
    if !(200..=4096).contains(&width) {
        b.error = "Enter a width from 200 to 4096 px.".into();
        return;
    }
    b.dismiss();
    settle(b);
    if let Some(frame) = b.frame_mut() {
        frame.area.width = width as f32;
        // The picture of another width would be stretched until the page has drawn again.
        if frame.life.phase == Phase::Live {
            frame.pixels = None;
        }
    }
    b.touch();
}

fn custom(s: &mut Ink, _: &mut Tx) {
    resize(s, s.browser.width.text.trim().parse().unwrap_or_default());
}

fn heading(label: &'static str) -> El {
    text(label).font(kit().ty.ui_medium)
}

fn divider() -> El {
    el().w_full().h(1.).fill(kit().c.border_base)
}

fn group(label: &'static str, content: El) -> El {
    col().w_full().gap(8.).child(heading(label)).child(content)
}

fn tool(id: &str, title: &'static str, glyph: &'static rune::Icon, press: Press) -> El {
    Button::new(title)
        .leading_with(move |color| icon(glyph, 16.).color(color))
        .variant(ButtonVariant::Ghost)
        .on_press(press)
        .build(&kit())
        .key(format!("browser/{id}"))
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

fn options(s: &Ink, frame: &Frame) -> El {
    let b = &s.browser;
    let k = &*kit();
    let url = frame.site.url();
    let can_back = frame.can_back || !frame.back.is_empty();
    let mut back_button = action("back", &icons::PAGE_BACK, "Back", back);
    let mut forward_button = action("forward", &icons::PAGE_FORWARD, "Forward", |s, _| {
        s.browser.dismiss();
        settle(&mut s.browser);
        s.browser.send(Action::Forward);
    });
    if !can_back {
        back_button = back_button.opacity(0.4).disabled(true);
    }
    if !frame.can_forward {
        forward_button = forward_button.opacity(0.4).disabled(true);
    }
    let navigation = row()
        .w_full()
        .items_center()
        .gap(2.)
        .child(back_button)
        .child(forward_button)
        .child(action(
            "refresh",
            &icons::REFRESH_PAGE,
            "Reload",
            |s, tx| {
                s.browser.dismiss();
                reload(s, tx);
            },
        ))
        .child(
            text(url.to_owned())
                .font(k.ty.ui)
                .grow(1.)
                .min_w(0.)
                .truncate()
                .help_when_truncated(url.to_owned()),
        )
        .child(action(
            "change",
            &icons::RENAME,
            "Change address",
            |s, tx| {
                s.browser.dismiss();
                ask_address(s, true, tx);
            },
        ));
    let mut presets = row()
        .items_center()
        .gap(2.)
        .padding(2.)
        .radius(k.radius.md)
        .fill(k.c.bg_deep);
    for (id, width) in [("phone", 390), ("tablet", 768), ("desktop", 1440)] {
        let active = frame.area.width == width as f32;
        presets = presets.child(
            Button::new(width.to_string())
                .variant(if active {
                    ButtonVariant::Neutral
                } else {
                    ButtonVariant::Ghost
                })
                .on_press(move |s: &mut Ink, _: &mut Tx| resize(s, width))
                .build(k)
                .key(format!("browser/{id}"))
                .label(format!("{width} pixels"))
                .a11y_selected(active)
                .w(52.)
                .h(26.),
        );
    }
    let custom_width = TextInput::new(&b.width)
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
        .child(presets)
        .child(col().grow(1.).min_w(0.).child(custom_width))
        .child(note("px"))
        .child(
            Button::new("Apply")
                .variant(ButtonVariant::Outline)
                .on_press(custom)
                .build(k)
                .key("browser/apply"),
        );
    let mut viewport = group("Viewport width", widths);
    if !b.error.is_empty() {
        viewport = viewport.child(error_message(&b.error));
    }
    let mut view = row().w_full().gap(4.).items_center().child(tool(
        "fit",
        if frame.source.is_some() {
            "Fit both"
        } else {
            "Fit browser"
        },
        &icons::FIT,
        |s, _| {
            s.browser.dismiss();
            fit(s);
        },
    ));
    if b.restore.is_some() {
        view = view.child(tool("restore", "Restore view", &icons::UNDO, |s, _| {
            s.browser.dismiss();
            if let Some(camera) = s.browser.restore.take() {
                s.set_camera(camera);
            }
        }));
    }
    if let Some(f) = super::frame(s) {
        view = view.child(
            Button::new("Match frame")
                .variant(ButtonVariant::Ghost)
                .leading_with(|color| icon(&icons::FRAME, 16.).color(color))
                .on_press(move |s: &mut Ink, _: &mut Tx| {
                    let source = s.single().map(str::to_owned);
                    if let Some(frame) = s.browser.frame_mut() {
                        frame.source = source;
                    }
                    resize(s, f.width.round().clamp(200., 4096.) as u32);
                })
                .build(k)
                .key("browser/match"),
        );
    }
    let mut body = col()
        .w_full()
        .gap(16.)
        .child(navigation)
        .child(divider())
        .child(viewport)
        .child(view);
    if frame.ready() {
        let mut actions = row().gap(4.).child(tool(
            "snapshot",
            "Capture viewport",
            &icons::CAPTURE_PAGE,
            |s, tx| {
                s.browser.dismiss();
                capture(s, tx);
            },
        ));
        if let Some(p) = &b.pick {
            if p.parent {
                actions = actions.child(tool("up", "Parent", &icons::UP, |s, tx| {
                    s.browser.dismiss();
                    input::parent(s, tx);
                }));
            }
            actions = actions.child(tool("request", "Ask an agent", &icons::MESSAGE, |s, tx| {
                s.browser.dismiss();
                ask(s, tx);
            }));
        }
        body = body.child(divider()).child(actions);
    }
    if frame.worker.is_some() {
        let words = match frame.unsaved() {
            true => {
                "Something was typed into this page, so Ink keeps it in memory until you unload it."
            }
            false => {
                "A page rests when you stop using it and is unloaded after five minutes, sooner when memory is short. Its picture, address and place are kept."
            }
        };
        let memory = row()
            .w_full()
            .items_center()
            .gap(8.)
            .child(col().grow(1.).min_w(0.).child(note(words)))
            .child(tool("unload", "Unload now", &UNLOADED, unload_now));
        body = body.child(divider()).child(group("Memory", memory));
    }
    if !frame.blocked.is_empty() {
        let mut blocked = col().w_full().gap(6.);
        for url in &frame.blocked {
            blocked = blocked.child(
                text(url.clone())
                    .font(k.ty.ui)
                    .color(k.c.text_muted)
                    .truncate()
                    .help_when_truncated(url.clone()),
            );
        }
        body = body
            .child(divider())
            .child(group("Blocked requests", blocked));
    }
    body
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
    if let Some(f) = super::frame(s).filter(|_| !b.editing) {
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
                    text(format!("{:.0} px wide", f.width.round().clamp(200., 4096.)))
                        .font(k.ty.ui)
                        .color(k.c.text_muted),
                ),
        );
    }
    let mut access = col().w_full().gap(6.);
    if let Ok(site) = Site::parse(&b.address.text) {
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
            "Enter a local development address or a public HTTPS URL.",
        ));
    }
    access = access.child(note(if b.editing {
        "The selected page goes to this address."
    } else if b.frames.is_empty() {
        "Its address, its place and a picture are kept on this computer for this design. They are not saved in the file."
    } else {
        "This adds another page. Pages you aren’t using rest, so many can stay open."
    }));
    body.child(divider()).child(access)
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
                match (pasted, b.editing) {
                    (true, _) => "Open as browser",
                    (false, true) => "Go",
                    (false, false) => "Open and fit",
                },
                b.address.text.trim().is_empty(),
                launch,
            ));
            ("Browser on Canvas", address(s, pasted))
        }
        Dialog::Menu => {
            let Some(frame) = b.frame() else { return };
            footer = footer
                .child(tool(
                    "external",
                    "Open externally",
                    &icons::EXTERNAL,
                    |s, tx| {
                        s.browser.dismiss();
                        let url = s.browser.frame().map(|frame| frame.site.url().to_owned());
                        if let Some(url) = url
                            && let Err(e) = tx.open_url(&url)
                        {
                            s.say("Couldn’t open browser", e.to_string());
                        }
                    },
                ))
                .child(button("close", "Close browser", |s, _| {
                    let index = s.browser.at;
                    close(s, index);
                }));
            ("Browser", options(s, frame))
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
    let content = body
        .px(16.)
        .pt(6.)
        .pb(16.)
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
