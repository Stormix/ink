//! Window-level tools. Document changes still go through the active tab's owner.

pub mod history;

use crate::widgets::Button;
use rune::{Cx, El, FileDialogOptions, Icon, Key, KeyEvent, ScrollSpec, Tx, col, el, row, text};
use rune_kit::{ButtonVariant, Dialog, Menu, MenuItem, glyphs};

use crate::{
    canvas_tools,
    chat::place::{self, Right},
    exports, icons,
    icons::icon,
    scripts,
    settings::{self, t, tf},
    shapes, slides,
    state::{Ink, Open},
    theme::{ink, kit},
    typography,
    widgets::{mini, panel_title, row_chevron, surface, tool_button},
};

#[derive(Default)]
pub struct Extensions {
    pub activity: crate::overlay::activity::Activity,
    history: history::State,
    strip: history::strip::State,
    ruler: Option<Box<history::strip::ruler::Ruler>>,
    preview: Option<Box<history::preview::Preview>>,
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
    pub blender: crate::blender::State,
    pub design: crate::design::State,
    pub interchange: crate::interchange::State,
    pub onboarding: crate::onboarding::State,
    pub updates: crate::updates::State,
    pub requests: crate::requests::State,
    pub voice: crate::voice::State,
    pub chromium: crate::browser::chromium::State,
    pub paste_html: crate::paste_html::State,
    pub prototype: crate::prototype::State,
    pub motion: crate::motion::State,
    permissions: bool,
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
}

const TOOLS: &[(Drawer, &str, &Icon)] = &[
    (Drawer::Design, "Design system", &icons::COMPONENT),
    (Drawer::Fonts, "Document fonts", &icons::FONTS),
    (Drawer::Scripts, "Scripts", &icons::AGENT),
    (Drawer::Import, "Import and interchange", &icons::IMPORT),
];

fn open(s: &mut Ink, drawer: Drawer) {
    crate::browser::panel::put_away(s);
    s.open = None;
    s.ext.drawer = Some(drawer);
}

pub fn open_extensions(s: &mut Ink) {
    s.ext.settings.access_menu = None;
    s.ext.permissions = true;
}

pub fn permissions_open(s: &Ink) -> bool {
    s.ext.permissions
}

fn close_permissions(s: &mut Ink) {
    s.ext.permissions = false;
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

/// How wide the right panel is, which can be less than the user left it at in a small window.
pub fn right_width(s: &Ink) -> f32 {
    let right_most = s.place().right_most;
    let room = right_room(s);
    room.saved.min(right_most).max(room.least)
}

/// How narrow the inspector or a drawer gets, and how wide the user left it.
pub fn right_room(s: &Ink) -> Right {
    if drawer_open(s) && !history_open(s) {
        return Right {
            least: DRAWER_WIDTH,
            saved: DRAWER_WIDTH,
        };
    }
    let saved = settings::saved_inspector_width();
    Right {
        least: place::INSPECTOR.min(saved),
        saved,
    }
}

/// Whether History or a tool drawer covers the right panel.
pub fn drawer_open(s: &Ink) -> bool {
    s.ext.drawer.is_some()
}

pub fn history_open(s: &Ink) -> bool {
    s.ext.drawer == Some(Drawer::History(s.tab_id))
}

pub fn history_canvas(s: &Ink) -> Option<El> {
    history::strip::canvas(s)
}

pub fn history_strip(s: &Ink, foot: place::Foot, layer: &mut Vec<El>) -> Option<El> {
    history::strip::view(s, foot, layer)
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
pub fn fonts_open(s: &Ink) -> bool {
    s.ext.drawer == Some(Drawer::Fonts)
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
    if let Some(action) = settings::Action::find("timeline") {
        menu = menu.item(action.menu_item("Motion timeline"));
    }
    menu.separator()
}

pub fn screen(s: &Ink, cx: &mut Cx<Ink>) -> Option<El> {
    if s.at_home {
        return None;
    }
    history::preview::screen(s, cx)
        .or_else(|| slides::view(s, cx))
        .or_else(|| crate::prototype::full(s))
}

pub fn frame(s: &Ink, cx: &mut Cx<Ink>) {
    settings::frame(s, cx);
}

pub fn switched(s: &mut Ink) {
    s.ext.preview = None;
    s.ext.ruler = None;
    settings::design_switched(s);
    crate::paste_html::close(s);
    crate::requests::dismiss_pin(s);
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
    if history::preview::active(s) {
        return true;
    }
    if s.confirm.is_none() && (permissions_open(s) || s.open == Some(Open::Activity)) {
        if e.key == Key::Escape {
            if permissions_open(s) {
                close_permissions(s);
            } else if s.ext.settings.access_menu.take().is_none() {
                if s.ext.settings.renaming_agent.take().is_none() {
                    s.open = None;
                }
                tx.blur();
            }
        }
        return true;
    }
    if !s.at_home && s.token_review.is_some() {
        return false;
    }
    if s.chat.is_viewing() && s.confirm.is_none() {
        return crate::chat::viewer::key(s, e);
    }
    if crate::requests::key(s, e, tx) {
        return true;
    }
    if shapes::icons_open(s) || settings::is_open(s) || s.confirm.is_some() || s.open.is_some() {
        return false;
    }
    if !s.at_home && (history::strip::key(s, e, tx) || (history_open(s) && history::key(s, e, tx)))
    {
        return true;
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
    crate::wet::keyed();
    if settings::capture(s, e, tx) {
        return true;
    }
    if history::preview::active(s) {
        return history::preview::capture(s, e, tx);
    }
    if history::strip::ruler::capture(s, e, tx) {
        return true;
    }
    !s.at_home
        && !permissions_open(s)
        && s.open != Some(Open::Activity)
        && !crate::onboarding::is_open(s)
        && s.confirm.is_none()
        && !s.chat.is_viewing()
        && s.token_review.is_none()
        && !settings::is_open(s)
        && !shapes::icons_open(s)
        && (slides::key(s, e, tx)
            || crate::prototype::capture(s, e, tx)
            || crate::voice::key(s, e, tx)
            || crate::browser::panel::key(s, e, tx)
            || crate::browser::key(s, e, tx))
}

pub fn poll(s: &mut Ink, now: f64, tx: &mut Tx) -> bool {
    let mut changed = settings::poll(s, now, tx);
    changed |= history::strip::ruler::poll(s, now, tx);
    if s.at_home {
        changed |= crate::tabs_home::poll_activity(s, now);
    } else {
        changed |= history::strip::poll(s, now);
        changed |= history::preview::poll(s, now, tx);
    }
    changed |= crate::brand::poll(s, now, tx);
    changed |= crate::onboarding::poll(s, tx);
    changed |= crate::updates::poll(s, now, tx);
    changed |= crate::blender::poll(s);
    changed |= crate::voice::poll(s, now, tx);
    if crate::overlay::activity::poll(s, now) {
        changed |= !crate::chrome::refresh_canvas(s);
    }
    changed |= crate::browser::poll(s, now, tx);
    changed |= crate::browser::panel::poll(s, tx);
    changed |= crate::paste_html::poll(s);
    changed |= exports::poll(s, now, tx);
    changed |= slides::poll(s, now, tx);
    changed |= crate::prototype::poll(s, now, tx);
    changed |= crate::motion::poll(s, now);
    changed |= crate::motion::autokey::follow(s);
    crate::motion::timeline::paint(s, now, tx);
    changed |= scripts::poll(s, tx);
    changed |= crate::appearance::poll(s, tx);
    changed |= typography::poll(s, now);
    changed |= crate::design::poll(s, tx);
    changed |= crate::compare::poll(s, tx);
    changed |= crate::requests::variations::poll(s);
    changed
}

pub fn overlay(s: &Ink, layer: &mut Vec<El>) {
    if let Some(cards) = crate::requests::card_layer(s) {
        layer.insert(0, cards);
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
        crate::paste_html::dialog(s, layer);
    }
    if permissions_open(s) {
        permissions(s, layer);
    }
}

pub fn back_button(s: &Ink) -> Option<El> {
    history::back_button(s)
}

fn drawer_panel(s: &Ink, layer: &mut Vec<El>, drawer: Drawer) {
    let mut popovers = vec![];
    let body = match drawer {
        Drawer::History(_) => {
            layer.push(history::panel(s).pin(None, Some(0.), Some(0.), None));
            return;
        }
        // The first section’s rule falls on the one under the panel’s title.
        Drawer::Fonts => typography::panel(s, &mut popovers).mt(-1.),
        Drawer::Scripts => scripts::panel(s),
        Drawer::Design => crate::design::panel(s, &mut popovers),
        Drawer::Import => crate::interchange::panel(s).mt(-1.),
        Drawer::Tools => chooser(s),
    };
    let title = TOOLS
        .iter()
        .find(|(kind, ..)| *kind == drawer)
        .map_or("More panels", |(_, label, _)| *label);
    let mut controls = vec![];
    if drawer != Drawer::Tools {
        controls.push(mini(
            "tools-index".into(),
            &icons::PANELS,
            "More panels",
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
                    .h(s.view.size[1])
                    .pt(crate::chrome::right_header_space(s))
                    .child(panel_title(title, controls))
                    .child(body),
            ),
        )
        .pin(None, Some(0.), Some(0.), None),
    );
    layer.extend(popovers);
}

fn chooser(s: &Ink) -> El {
    let k = &*kit();
    let mut body = col().w_full().px(8.).py(6.);
    for &(drawer, name, glyph) in TOOLS {
        if s.at_home && drawer != Drawer::Import {
            continue;
        }
        let label = t(name);
        body = body.child(
            k.interactive(
                row()
                    .key(format!("tools-entry/{name}"))
                    .w_full()
                    .h(32.)
                    .px(8.)
                    .gap(8.)
                    .items_center()
                    .radius(k.radius.sm)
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

fn permissions(s: &Ink, layer: &mut Vec<El>) {
    let k = &*kit();
    let title = t("Defaults and files");
    let header = row()
        .w_full()
        .pl(24.)
        .pr(14.)
        .pt(14.)
        .shrink_by(0.)
        .child(text(title).font(ink().title).mt(6.).grow(1.).wrap())
        .child(
            mini(
                "permissions/close".into(),
                &icons::CLOSE,
                "Close",
                |s, _| close_permissions(s),
            )
            .size(28., 28.),
        );
    let body = col()
        .key("permissions/list")
        .w_full()
        .grow(1.)
        .shrink()
        .min_h(0.)
        .scroll(ScrollSpec::default())
        .child(
            col()
                .w_full()
                .px(24.)
                .pt(6.)
                .pb(12.)
                .shrink_by(0.)
                .child(
                    text(t("These permissions last until you close this window."))
                        .font(k.ty.ui)
                        .color(k.c.text_muted)
                        .wrap(),
                )
                .child(settings::default_access(s, "permissions/access").mt(34.))
                .child(copy_folders(s).mt(42.))
                .child(library_files(s).mt(32.)),
        );
    let footer = row()
        .w_full()
        .pr(24.)
        .pb(22.)
        .pt(12.)
        .shrink_by(0.)
        .child(el().grow(1.))
        .child(
            Button::new(t("Done"))
                .variant(ButtonVariant::Contrast)
                .on_press(close_permissions)
                .build(k)
                .key("permissions/done")
                .size(64., 26.),
        );
    let mut dialog = Dialog::new("permissions", title)
        .width(648.)
        .height(484.)
        .header(false)
        .child(header)
        .child(k.scroll_bar(body))
        .child(footer)
        .on_close(close_permissions)
        .open(true);
    if settings::is_open(s) {
        dialog = dialog.focus_return("agents/permissions");
    } else if s.open == Some(Open::Activity) {
        dialog = dialog.focus_return("activity/permissions");
    }
    dialog.build(k, layer);
}

fn permission_section(title: &str, description: &str, allow: El) -> El {
    let k = &*kit();
    col()
        .w_full()
        .child(
            row()
                .w_full()
                .gap(12.)
                .items_start()
                .child(text(t(title)).font(ink().title).grow(1.).min_w(0.).wrap())
                .child(allow.size(128., 26.).shrink_by(0.)),
        )
        .child(
            text(t(description))
                .font(k.ty.ui)
                .color(k.c.text_muted)
                .wrap()
                .mb(14.),
        )
}

fn permission_row(glyph: &'static Icon, label: &str, grant: Option<(String, El)>) -> El {
    let k = &*kit();
    let item = row()
        .w_full()
        .min_h(40.)
        .items_center()
        .pl(12.)
        .pr(10.)
        .gap(10.)
        .fill(ink().field)
        .child(icon(glyph, 16.).color(k.c.icon_muted));
    let name = text(label)
        .font(k.ty.ui_medium)
        .color(k.c.text_base)
        .min_w(0.);
    let Some((path, revoke)) = grant else {
        return item.child(name.grow(1.).wrap());
    };
    item.child(name.w(126.).truncate().help(label))
        .child(
            text(&path)
                .font(k.ty.ui)
                .color(k.c.text_muted)
                .truncate()
                .help(path)
                .min_w(0.)
                .grow(1.),
        )
        .child(
            revoke
                .label(tf("Revoke access to {0}", &[label]))
                .shrink_by(0.),
        )
}

fn copy_folders(s: &Ink) -> El {
    let allow = Button::new(t("Allow folder…"))
        .variant(ButtonVariant::Neutral)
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
        .build(&kit())
        .key("permissions/allow-folder");
    let mut section = permission_section(
        "Folders for saving copies",
        "Agents can save new copies only in folders you allow.",
        allow,
    );
    let folders = s.access.copy_folders();
    if folders.is_empty() {
        return section.child(permission_row(
            &glyphs::FOLDER,
            t("No folders allowed"),
            None,
        ));
    }
    for (name, path) in folders {
        let display = crate::files::display(&path);
        let revoke = mini(
            format!("revoke/{name}"),
            &icons::MINUS,
            "Revoke access",
            move |s, _| s.access.revoke_copies(&path),
        );
        section = section.child(permission_row(
            &glyphs::FOLDER,
            &name,
            Some((display, revoke)),
        ));
    }
    section
}

fn library_files(s: &Ink) -> El {
    let allow = Button::new(t("Allow library…"))
        .variant(ButtonVariant::Neutral)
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
        .build(&kit())
        .key("permissions/allow-library");
    let mut section = permission_section(
        "Library files",
        "Agents can link and refresh these files. They see only the file names.",
        allow,
    );
    let files = s.access.library_files();
    if files.is_empty() {
        return section.child(permission_row(
            &icons::PANEL_LEFT,
            t("No library files allowed"),
            None,
        ));
    }
    for file in files {
        let display = crate::files::display(&file.path);
        let id = file.id;
        let revoke = mini(
            format!("revoke-library/{id}"),
            &icons::MINUS,
            "Revoke access",
            move |s, _| s.access.revoke_library(&id),
        );
        section = section.child(permission_row(
            &icons::PANEL_LEFT,
            &file.name,
            Some((display, revoke)),
        ));
    }
    section
}
