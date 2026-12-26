//! Window-level tools. Document changes still go through the active tab's owner.

pub mod history;

use rune::{
    Cx, El, FileDialogOptions, Icon, Key, KeyEvent, ScrollSpec, Tx, col, el, icon, row, text,
};
use rune_kit::{Button, Menu, MenuItem};

use crate::{
    canvas_tools, exports, icons, scripts,
    settings::{self, t},
    shapes, slides,
    state::Ink,
    theme::{ink, kit},
    typography,
    widgets::{CONTROL, mini, panel_title, row_chevron, surface, tool_button},
};

#[derive(Default)]
pub struct Extensions {
    pub activity: crate::overlay::activity::Activity,
    history: history::State,
    previous_view: Option<history::PreviousView>,
    pub brand: crate::brand::State,
    pub settings: settings::State,
    pub slides: slides::State,
    pub canvas_tools: canvas_tools::State,
    pub compare: crate::compare::State,
    pub exports: exports::State,
    pub typography: typography::State,
    pub scripts: scripts::State,
    pub shapes: shapes::State,
    pub appearance: crate::appearance::State,
    pub design: crate::design::State,
    pub interchange: crate::interchange::State,
    pub onboarding: crate::onboarding::State,
    pub updates: crate::updates::State,
    pub requests: crate::requests::State,
    pub voice: crate::voice::State,
    pub prototype: crate::prototype::State,
    drawer: Option<Drawer>,
}

#[derive(Clone, Copy, PartialEq)]
enum Drawer {
    Tools,
    History(u64),
    Fonts,
    Scripts,
    Design,
    Import,
    Access,
}

const TOOLS: &[(Drawer, &str, &Icon)] = &[
    (Drawer::Design, "Design system", &icons::COMPONENT),
    (Drawer::Fonts, "Document fonts", &icons::TEXT),
    (Drawer::Scripts, "Scripts", &icons::AGENT),
    (Drawer::Import, "Import and interchange", &icons::IMPORT),
    (Drawer::Access, "Agent permissions", &icons::LOCK),
];

fn open(s: &mut Ink, drawer: Drawer) {
    s.open = None;
    s.ext.drawer = Some(drawer);
}

pub fn open_extensions(s: &mut Ink) {
    open(s, Drawer::Access);
}

pub fn open_history(s: &mut Ink, tx: &mut Tx) {
    if !s.finish_drafts() {
        return;
    }
    crate::chrome::show_design(s);
    s.ext.history = history::State::default();
    open(s, Drawer::History(s.tab_id));
    tx.blur();
    tx.scroll_to_instant("history-list", 0., 0.);
}

pub fn show_edit(s: &mut Ink, tx: &mut Tx, revision: u64) {
    open_history(s, tx);
    if history_open(s) {
        history::select_edit(s, tx, revision);
    }
}

const DRAWER_WIDTH: f32 = 354.;

/// How wide the panel on the right is.
pub fn right_width(s: &Ink) -> f32 {
    if drawer_open(s) && !history_open(s) {
        DRAWER_WIDTH
    } else if s.chat.is_open() {
        settings::inspector_width().max(304.)
    } else {
        settings::inspector_width()
    }
}

/// Whether History or a tool drawer covers the right panel.
pub fn drawer_open(s: &Ink) -> bool {
    s.ext.drawer.is_some()
}

pub fn history_open(s: &Ink) -> bool {
    s.ext.drawer == Some(Drawer::History(s.tab_id))
}

pub fn scripts_open(s: &Ink) -> bool {
    s.ext.drawer == Some(Drawer::Scripts)
}

pub fn history_button(s: &Ink) -> El {
    tool_button(
        "history-button",
        &icons::HISTORY,
        "History",
        &[],
        history_open(s),
        |s, tx| {
            if history_open(s) {
                close_drawer(s);
                tx.blur();
            } else {
                open_history(s, tx);
            }
        },
    )
}

pub fn open_fonts(s: &mut Ink) {
    open(s, Drawer::Fonts);
}
pub fn open_scripts(s: &mut Ink) {
    open(s, Drawer::Scripts);
}
pub fn close_drawer(s: &mut Ink) {
    s.ext.drawer = None;
}
pub fn open_design(s: &mut Ink) {
    open(s, Drawer::Design);
}
pub fn open_interchange(s: &mut Ink) {
    open(s, Drawer::Import);
}

pub fn menu(mut menu: Menu) -> Menu {
    for &(drawer, name, glyph) in TOOLS {
        menu = menu.item(
            MenuItem::new(t(name))
                .icon(glyph)
                .on_select_tx(move |s: &mut Ink, _| open(s, drawer)),
        );
    }
    menu.separator()
}

pub fn open_tools(s: &mut Ink) {
    open(s, Drawer::Tools);
}

pub fn screen(s: &Ink, cx: &mut Cx<Ink>) -> Option<El> {
    if s.at_home {
        return None;
    }
    slides::view(s, cx).or_else(|| crate::prototype::full(s))
}

pub fn frame(s: &Ink, cx: &mut Cx<Ink>) {
    settings::frame(s, cx);
}

pub fn switched(s: &mut Ink) {
    if s.ext
        .previous_view
        .as_ref()
        .is_some_and(|view| view.tab != s.tab_id)
    {
        s.ext.previous_view = None;
    }
    if !history_open(s) {
        s.ext.drawer = crate::interchange::waiting(s).then_some(Drawer::Import);
    }
    s.ext.shapes = shapes::State::default();
    canvas_tools::reset(s);
    crate::appearance::reset(s);
    crate::design::switched(s);
    crate::interchange::switched(s);
}

pub fn key(s: &mut Ink, e: &KeyEvent, tx: &mut Tx) -> bool {
    if !s.at_home && s.token_review.is_some() {
        return false;
    }
    if crate::requests::key(s, e, tx) {
        return true;
    }
    if shapes::icons_open(s) || settings::is_open(s) || s.confirm.is_some() || s.open.is_some() {
        return false;
    }
    if e.key == Key::Escape && (history_open(s) || s.ext.previous_view.is_some()) {
        if !matches!(s.gesture, crate::canvas::Gesture::Idle) {
            return false;
        }
        if tx.text_focused() {
            if tx.focused() != Some("history-search") {
                return false;
            }
            tx.blur();
            return true;
        }
        if history::return_to_view(s, tx) {
            return true;
        }
    }
    let Some(drawer) = s.ext.drawer else {
        return false;
    };
    match e.key {
        Key::Escape => {
            close_drawer(s);
            tx.blur();
        }
        Key::Tab if drawer == Drawer::Tools && !e.mods.cmd && !e.mods.alt && !tx.text_focused() => {
            if e.mods.shift {
                tx.focus_previous_in("tools-panel", true);
            } else {
                tx.focus_next_in("tools-panel", true);
            }
        }
        _ => return false,
    }
    true
}

pub fn capture(s: &mut Ink, e: &KeyEvent, tx: &mut Tx) -> bool {
    !s.at_home
        && !crate::onboarding::is_open(s)
        && s.confirm.is_none()
        && s.token_review.is_none()
        && !settings::is_open(s)
        && !shapes::icons_open(s)
        && (slides::key(s, e, tx)
            || crate::prototype::capture(s, e, tx)
            || crate::voice::key(s, e, tx)
            || crate::browser::key(s, e, tx))
}

pub fn poll(s: &mut Ink, now: f64, tx: &mut Tx) -> bool {
    let mut changed = settings::poll(s, now, tx);
    changed |= crate::brand::poll(s, now, tx);
    changed |= crate::onboarding::poll(s, tx);
    changed |= crate::updates::poll(s, now, tx);
    changed |= crate::voice::poll(s, now, tx);
    if crate::overlay::activity::poll(s, now) {
        changed |= !crate::chrome::refresh_canvas(s);
    }
    changed |= crate::browser::poll(s, tx);
    changed |= slides::poll(s, now, tx);
    changed |= crate::prototype::poll(s, now, tx);
    changed |= scripts::poll(s, tx);
    changed |= crate::appearance::poll(s, tx);
    changed |= crate::design::poll(s, tx);
    changed |= crate::compare::poll(s, tx);
    changed |= crate::requests::variations::poll(s);
    changed
}

pub fn overlay(s: &Ink, layer: &mut Vec<El>) {
    if let Some(back) = history::back_button(s) {
        layer.push(back);
    }
    if let Some(drawer) = s.ext.drawer {
        drawer_panel(s, layer, drawer);
    }
    if settings::is_open(s) {
        settings::overlays(s, layer);
    } else {
        shapes::dialogs(s, layer);
        crate::design::dialogs(s, layer);
        crate::browser::dialogs(s, layer);
    }
}

fn drawer_panel(s: &Ink, layer: &mut Vec<El>, drawer: Drawer) {
    let gutter = ink().gutter;
    let top = crate::chrome::panel_top();
    let mut popovers = vec![];
    let body = match drawer {
        Drawer::History(_) => {
            layer.push(history::panel(s).pin(None, Some(top), Some(gutter), None));
            return;
        }
        // The first section’s rule falls on the one under the panel’s title.
        Drawer::Fonts => typography::panel(s, &mut popovers).mt(-1.),
        Drawer::Scripts => scripts::panel(s),
        Drawer::Access => permissions(s),
        Drawer::Design => crate::design::panel(s, &mut popovers),
        Drawer::Import => crate::interchange::panel(s).mt(-1.),
        Drawer::Tools => chooser(s),
    };
    let title = TOOLS
        .iter()
        .find(|(kind, ..)| *kind == drawer)
        .map_or("Tools and agents", |(_, label, _)| *label);
    let mut controls = vec![];
    if drawer != Drawer::Tools {
        controls.push(mini(
            "tools-index".into(),
            &icons::LAYOUT_NONE,
            "Tools and agents",
            |s, _| open(s, Drawer::Tools),
        ));
    }
    controls.push(mini(
        "tools-close".into(),
        &icons::CLOSE,
        "Close",
        |s, tx| {
            s.ext.drawer = None;
            tx.blur();
        },
    ));
    let body = if matches!(drawer, Drawer::Scripts | Drawer::Design) {
        body
    } else {
        kit().scroll_bar(
            col()
                .key(format!("tools/{title}"))
                .w_full()
                .max_h(s.right_panel_height())
                .scroll(ScrollSpec::default())
                .child(body),
        )
    };
    layer.push(
        crate::widgets::fit_right_panel(
            s,
            surface(
                col()
                    .key("tools-panel")
                    .w(DRAWER_WIDTH)
                    .child(panel_title(title, controls))
                    .child(body),
            ),
        )
        .pin(None, Some(top), Some(gutter), None),
    );
    layer.extend(popovers);
}

fn chooser(s: &Ink) -> El {
    let k = &*kit();
    let mut body = col().w_full().px(8.).py(6.);
    for &(drawer, name, glyph) in TOOLS {
        if s.at_home && !matches!(drawer, Drawer::Import | Drawer::Access) {
            continue;
        }
        if drawer == Drawer::Access {
            body = body.child(el().h(1.).mx(9.).my(4.).fill(k.c.border_base));
        }
        let label = t(name);
        body = body.child(
            k.interactive(
                row()
                    .key(format!("tools-entry/{name}"))
                    .w_full()
                    .h(32.)
                    .px(9.)
                    .gap(10.)
                    .items_center()
                    .radius(k.radius.md)
                    .role("button")
                    .label(label)
                    .focusable(true)
                    .focus_ring(2., 1., k.c.border_focus),
            )
            .keyboard_focus_only()
            .press_on_return()
            .on_press(move |s: &mut Ink| open(s, drawer))
            .child(icon(glyph, 16.).color(k.c.icon_muted))
            .child(
                text(label)
                    .font(k.ty.ui)
                    .color(k.c.text_base)
                    .grow(1.)
                    .min_w(0.)
                    .truncate(),
            )
            .child(row_chevron()),
        );
    }
    body
}

fn permissions(s: &Ink) -> El {
    let k = &*kit();
    let body = col()
        .w_full()
        .px(17.)
        .py(12.)
        .gap(16.)
        .child(settings::connect_button("permissions/connect").h(CONTROL))
        .child(
            rune_kit::Checkbox::new(s.access.usual_level() == ink_agent::Level::Edit)
                .label(t("Allow editing by default"))
                .description(t(
                    "Applies to agents without their own setting in the Agents menu.",
                ))
                .line_height(16.)
                .on_toggle(|s: &mut Ink| {
                    let next = match s.access.usual_level() {
                        ink_agent::Level::Edit => ink_agent::Level::Review,
                        ink_agent::Level::Review => ink_agent::Level::Edit,
                    };
                    s.access.set_usual_level(next);
                })
                .build(k)
                .items_start(),
        );
    let mut copies = col().w_full().gap(8.)
        .child(text(t("Agents in this window can save new copies only in folders you allow. Closing the window clears access.")).font(k.ty.ui).wrap());
    let folders = s.access.copy_folders();
    if folders.is_empty() {
        copies = copies.child(
            text(t("No folders allowed"))
                .font(k.ty.ui)
                .color(k.c.text_muted),
        );
    }
    for (name, path) in folders {
        let display = crate::files::display(&path);
        copies = copies.child(
            row()
                .w_full()
                .items_center()
                .gap(6.)
                .child(
                    col()
                        .grow(1.)
                        .min_w(0.)
                        .child(text(name.clone()).font(k.ty.ui_medium).truncate())
                        .child(
                            text(display.clone())
                                .help(display)
                                .font(k.ty.ui)
                                .truncate()
                                .color(k.c.text_muted),
                        ),
                )
                .child(mini(
                    format!("revoke/{name}"),
                    &icons::MINUS,
                    "Revoke access",
                    move |s, _| s.access.revoke_copies(&path),
                )),
        );
    }
    copies = copies.child(
        Button::new(t("Allow folder…"))
            .on_press(|_: &mut Ink, tx: &mut Tx| {
                tx.open_folder(
                    FileDialogOptions {
                        title: t("Allow agents to save copies here").into(),
                        ..Default::default()
                    },
                    |s: &mut Ink, answer, _| match answer {
                        Ok(Some(path)) => {
                            if let Err(error) = s.access.allow_copies(&path) {
                                s.fail(t("Cannot allow folder"), error.to_string());
                            }
                        }
                        Ok(None) => {}
                        Err(error) => s.say(t("Cannot open folder"), error.to_string()),
                    },
                );
            })
            .build(k)
            .h(CONTROL),
    );
    body.child(copies)
        .child(col().w_full().gap(8.).children(library_files(s)))
}

/// The files agents can read as libraries, each with a way to take that back.
fn library_files(s: &Ink) -> Vec<El> {
    let k = &*kit();
    let mut out = vec![
        text(t("Agents can link and refresh only the library files you allow. They see the file’s name, not where it is, and can’t change it. Closing the window clears access."))
            .font(k.ty.ui)
            .wrap(),
    ];
    let files = s.access.library_files();
    if files.is_empty() {
        out.push(
            text(t("No library files allowed"))
                .font(k.ty.ui)
                .color(k.c.text_muted),
        );
    }
    for file in files {
        let display = crate::files::display(&file.path);
        let id = file.id;
        out.push(
            row()
                .w_full()
                .items_center()
                .gap(6.)
                .child(
                    col()
                        .grow(1.)
                        .min_w(0.)
                        .child(text(file.name).font(k.ty.ui_medium).truncate())
                        .child(
                            text(display.clone())
                                .help(display)
                                .font(k.ty.ui)
                                .truncate()
                                .color(k.c.text_muted),
                        ),
                )
                .child(mini(
                    format!("revoke-library/{id}"),
                    &icons::MINUS,
                    "Revoke access",
                    move |s, _| s.access.revoke_library(&id),
                )),
        );
    }
    out.push(
        Button::new(t("Allow library…"))
            .on_press(|_: &mut Ink, tx: &mut Tx| {
                let options = FileDialogOptions {
                    title: t("Allow agents to read this library").into(),
                    filters: vec![(t("Ink designs").into(), vec!["ink".into()])],
                    ..Default::default()
                };
                tx.open_file(options, |s: &mut Ink, answer, _| match answer {
                    Ok(Some(path)) => {
                        if let Err(error) = s.access.allow_library(&path) {
                            s.fail(t("Cannot allow library"), error.to_string());
                        }
                    }
                    Ok(None) => {}
                    Err(error) => s.fail(t("The file dialog couldn’t open"), error.to_string()),
                });
            })
            .build(k)
            .key("permissions/allow-library")
            .h(CONTROL),
    );
    out
}
