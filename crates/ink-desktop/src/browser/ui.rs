use super::*;
use crate::{
    icons,
    theme::{ink, kit},
    widgets::{bar, dot, mini},
};
use rune::{El, SurfaceFit, col, el, icon, row, text, text_input};
use rune_kit::{Button, ButtonVariant, Dialog as Modal, TextArea, TextInput};

type Press = fn(&mut Ink, &mut Tx);

fn button(id: &str, title: &str, press: Press) -> El {
    Button::new(title.to_owned())
        .variant(ButtonVariant::Ghost)
        .on_press(press)
        .build(&kit())
        .key(format!("browser/{id}"))
        .h(30.)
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

pub fn surface(s: &Ink) -> Option<El> {
    let b = &s.browser;
    if !b.onscreen(s) {
        return None;
    }
    let k = &*kit();
    let [x, y, w, h] = s.view.rect(b.area);
    let mut surface = el()
        .key("browser/page")
        .absolute(x, y)
        .size(w, h)
        .clip_soft(0.)
        .fill(k.c.layer_01)
        .label("Browser preview")
        .on_window_focus(|s: &mut Ink, focused, tx| {
            if !focused {
                s.browser.leave();
                if tx.focused() == Some(input::INPUT) {
                    tx.blur();
                }
            }
        })
        .on_drag(input::drag)
        .on_pointer_move_local(input::hover)
        .on_wheel(input::wheel);
    if let Some(error) = &b.failure {
        surface = surface.center().child(
            col()
                .items_center()
                .gap(10.)
                .w((w - 24.).clamp(60., 320.))
                .child(text("Couldn’t open page").font(k.ty.ui_medium))
                .child(note(error))
                .child(button("retry", "Retry", |s, _| start(s))),
        );
    } else if let Some(image) = &b.pixels {
        surface = surface.pixels_fit(image, SurfaceFit::Stretch);
    } else {
        surface = surface.center().child(note("Loading page…"));
    }
    if b.mode == Mode::Interact {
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
                        s.browser.send(Action::Text(edit.text.clone()));
                    }
                }),
        );
    }
    if let Some(p) = &b.pick {
        let z = s.view.camera.zoom;
        surface = surface.child(
            el().absolute(p.x * z, p.y * z)
                .size(p.width * z, p.height * z)
                .fill(ink().selection.alpha(0.13))
                .border(2., ink().selection),
        );
    }
    let outline = match b.mode {
        Mode::Interact => ink().live,
        Mode::Design => k.c.border_base,
        _ => ink().selection,
    };
    Some(
        surface.child(
            el().absolute(0., 0.)
                .size(w, h)
                .border(if b.mode == Mode::Design { 1. } else { 2. }, outline),
        ),
    )
}

fn menu(s: &mut Ink, tx: &mut Tx) {
    let b = &mut s.browser;
    if b.mode == Mode::Interact {
        b.leave();
    }
    b.width = TextEdit::new(b.area.width.to_string());
    b.dialog = Some(Dialog::Menu);
    tx.blur();
}

fn reload(s: &mut Ink, _: &mut Tx) {
    s.browser.leave();
    s.browser.busy = false;
    s.browser.blocked.clear();
    if s.browser.failure.is_some() {
        start(s)
    } else {
        s.browser.send(Action::Reload);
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
    if !b.onscreen(s) {
        return vec![];
    }
    let k = &*kit();
    let [l, t, r, bottom] = s.insets();
    let [x, y, w, h] = s.view.rect(b.area);
    let space = (s.view.size[0] - l - r).max(0.);
    let width = w.clamp(368., 510.).min(space);
    let left = x.clamp(l, (s.view.size[0] - r - width).max(l));
    let height = 40.;
    let floor = (s.view.size[1] - bottom - height).max(t);
    let top = (y - height - 6.).clamp(t, floor);
    let narrow = width < 340.;
    let url = b.site.as_ref().unwrap().url();
    let title = url
        .trim_start_matches("https://")
        .trim_start_matches("http://")
        .trim_end_matches('/');
    let status = if b.failure.is_some() {
        k.c.danger.fg
    } else if b.ready() {
        ink().live
    } else {
        k.c.icon_muted
    };
    let label = if b.still {
        format!("Still · {title}")
    } else {
        title.to_owned()
    };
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
                .gap(7.)
                .px(6.)
                .on_drag(input::move_browser)
                .help(format!("{url} · Drag to move"))
                .child(dot(status, 7.))
                .child(text(label).font(k.ty.ui_medium).truncate()),
        );
    if !narrow {
        head = head
            .child(action(
                "reload",
                &icons::REFRESH_PAGE,
                if b.still { "Refresh still" } else { "Reload" },
                reload,
            ))
            .child(el().w(1.).h(16.).fill(k.c.border_base))
            .child(
                button("width", &format!("{} px", b.area.width), menu)
                    .help("Change viewport width"),
            );
    }
    if b.ready() && width > 160. {
        let mut pick = action("pick", &icons::PICK_ELEMENT, "Pick element", input::pick);
        if matches!(b.mode, Mode::Pick { .. }) {
            pick = pick.fill(ink().selection.alpha(0.18));
        }
        head = head.child(pick);
    }
    if !narrow && b.pixels.is_some() {
        head = head.child(action(
            "capture",
            &icons::CAPTURE_PAGE,
            "Capture viewport",
            capture,
        ));
    }
    if !b.blocked.is_empty() && !narrow {
        head = head.child(action(
            "blocked",
            &icons::INFO,
            "Some requests were blocked",
            menu,
        ));
    }
    head = head.child(action("menu", &icons::MORE, "Browser menu", menu));
    let mut out = vec![head];
    if b.mode == Mode::Design && !b.busy || b.failure.is_some() {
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
    } else {
        match b.mode {
            Mode::Interact => strip
                .child(dot(ink().live, 7.))
                .child(info("Interacting · Esc to exit".into()))
                .child(button("exit", "Done", |s, tx| {
                    s.browser.leave();
                    tx.blur();
                })),
            Mode::Pick { .. } => {
                if let Some(p) = &b.pick {
                    let dimensions = format!("{:.0} × {:.0}", p.width, p.height);
                    let desc = format!("{} · {dimensions} px", p.name);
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
                    strip.child(info("Click an element or drag it onto the canvas".into()))
                }
            }
            _ if b.ready() => strip
                .child(info("Double-click the page to interact".into()))
                .child(primary("interact", "Interact", false, input::interact)),
            _ => return out,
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
    b.leave();
    b.busy = false;
    b.area.width = width as f32;
    b.pixels = None;
    b.send(Action::Resize(width, b.area.height as u32));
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
        .leading_with(move |color| icon(glyph, 15.).color(color))
        .variant(ButtonVariant::Ghost)
        .on_press(press)
        .build(&kit())
        .key(format!("browser/{id}"))
        .h(30.)
}

fn options(s: &Ink) -> El {
    let b = &s.browser;
    let k = &*kit();
    let url = b.site.as_ref().unwrap().url();
    let navigation = row()
        .w_full()
        .items_center()
        .gap(2.)
        .child(action("back", &icons::PAGE_BACK, "Back", |s, _| {
            s.browser.dismiss();
            s.browser.leave();
            s.browser.send(Action::Back);
        }))
        .child(action(
            "forward",
            &icons::PAGE_FORWARD,
            "Forward",
            |s, _| {
                s.browser.dismiss();
                s.browser.leave();
                s.browser.send(Action::Forward);
            },
        ))
        .child(action(
            "refresh",
            &icons::REFRESH_PAGE,
            if b.still { "Refresh still" } else { "Reload" },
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
                open(s, tx);
            },
        ));
    let mut presets = row()
        .items_center()
        .gap(2.)
        .padding(2.)
        .radius(k.radius.md)
        .fill(k.c.bg_deep);
    for (id, width) in [("phone", 390), ("tablet", 768), ("desktop", 1440)] {
        let active = b.area.width == width as f32;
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
                .key("browser/apply")
                .h(30.),
        );
    let mut viewport = group("Viewport width", widths);
    if !b.error.is_empty() {
        viewport = viewport.child(error_message(&b.error));
    }
    let mut view = row().w_full().gap(4.).items_center().child(tool(
        "fit",
        if b.source.is_some() {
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
    if let Some(f) = frame(s) {
        view = view.child(
            Button::new("Match frame")
                .variant(ButtonVariant::Ghost)
                .leading_with(|color| icon(&icons::FRAME, 15.).color(color))
                .on_press(move |s: &mut Ink, _: &mut Tx| {
                    s.browser.source = s.single().map(str::to_owned);
                    resize(s, f.width.round().clamp(200., 4096.) as u32);
                })
                .build(k)
                .key("browser/match")
                .h(30.),
        );
    }
    let mut body = col()
        .w_full()
        .gap(14.)
        .child(navigation)
        .child(divider())
        .child(viewport)
        .child(view);
    if b.pixels.is_some() {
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
    if !b.blocked.is_empty() {
        let mut blocked = col().w_full().gap(5.);
        for url in &b.blocked {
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
        .child(icon(&icons::IMAGE, 15.).color(k.c.icon_muted))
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

fn request(s: &Ink, edit: &Edit, image: &Pixels, width: f32) -> El {
    let k = &*kit();
    let field = TextArea::new(&s.browser.brief)
        .label("Request")
        .placeholder("What should the agent change?")
        .width(None)
        .auto_grow(3, 6)
        .return_inserts_newline(true)
        .on_edit(|s: &mut Ink| &mut s.browser.brief)
        .on_submit(share)
        .build(k)
        .key("browser/brief");
    col()
        .w_full()
        .gap(16.)
        .child(attachment(edit, image, width))
        .child(group("Request", field))
        .child(note(
            "The image and request will be saved in the design for all connected agents. Check the image for private details.",
        ))
}

fn share(s: &mut Ink, tx: &mut Tx) {
    let words = s.browser.brief.text.trim().to_owned();
    if words.is_empty() {
        return;
    }
    if let Some((edit, _)) = s.browser.review.take() {
        s.browser.dismiss();
        tx.blur();
        commit(s, edit, Some(words));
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
    let mut body = col().w_full().gap(14.).child(address);
    if let Some(f) = frame(s) {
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
                .gap(7.)
                .child(icon(&icons::FRAME, 15.).color(k.c.icon_muted))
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
    let mut access = col().w_full().gap(5.);
    if let Ok(site) = Site::parse(&b.address.text) {
        access = access.child(
            text(format!("Allow {}", site.origin()))
                .font(k.ty.ui_medium)
                .wrap_anywhere(),
        );
        access = access.child(note(
            "Only open sites you trust. WebSockets and workers can reach other ports on this host.",
        ));
    } else {
        access = access.child(note(
            "Enter a local development address or a public HTTPS URL.",
        ));
    }
    if b.site.is_some() {
        access = access.child(note("Opening this address replaces the current preview."));
    } else if b.address.text.trim().is_empty() {
        access = access.child(note("The temporary browser stays in this tab."));
    }
    body.child(divider()).child(access)
}

fn primary(id: &str, title: &str, disabled: bool, press: Press) -> El {
    Button::new(title.to_owned())
        .variant(ButtonVariant::Contrast)
        .disabled(disabled)
        .on_press(press)
        .build(&kit())
        .key(format!("browser/{id}"))
        .h(30.)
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
                if b.on_page(s) {
                    footer = footer.child(button("return", "Show current", |s, _| {
                        s.browser.dismiss();
                        fit(s);
                    }));
                }
            }
            footer = footer.child(primary(
                "launch",
                if pasted {
                    "Open as browser"
                } else {
                    "Open and fit"
                },
                b.address.text.trim().is_empty(),
                launch,
            ));
            ("Browser on Canvas", address(s, pasted))
        }
        Dialog::Menu => {
            footer = footer
                .child(tool(
                    "external",
                    "Open externally",
                    &icons::EXTERNAL,
                    |s, tx| {
                        s.browser.dismiss();
                        if let Some(site) = &s.browser.site
                            && let Err(e) = tx.open_url(site.url())
                        {
                            s.say("Couldn’t open browser", e.to_string());
                        }
                    },
                ))
                .child(button("close", "Close browser", |s, _| {
                    s.browser = State::default()
                }));
            ("Browser", options(s))
        }
        Dialog::Share => {
            let Some((edit, image)) = &b.review else {
                return;
            };
            footer = footer.child(cancel()).child(primary(
                "share",
                "Add image and request",
                b.brief.text.trim().is_empty(),
                share,
            ));
            ("Ask an agent", request(s, edit, image, width))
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
