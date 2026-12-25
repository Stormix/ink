//! The floating bars, menus, activity, messages and dialogs around the canvas.

use ink_engine::Entry;
use rune::{Cx, El, ScrollSpec, col, el, icon, row, text};
use rune_kit::{Button, ButtonVariant, ControlSize, Dialog, Menu, MenuItem, Placement, Popover};
use serde_json::json;

use crate::{
    appearance, brand, canvas, extensions, files, icons, layers, onboarding,
    settings::{self, Action, t, tf, tn},
    state::{Confirm, HUMAN, Ink, Open, patch},
    tabs, tabs_home, tabs_pages,
    theme::{ink, kit, menu_kit},
    updates,
    widgets::{avatar, bar, dot, mini, separator, surface, tool_button},
};

pub const TITLEBAR: f32 = 40.;
/// Recent edits listed under Activity.
const RECENT: usize = 40;
/// The illustration beside trouble with a file. Its sides are empty, so it is pulled in.
const DISK_ART: f32 = 96.;

pub fn view(s: &Ink, cx: &mut Cx<Ink>) -> El {
    if let Some(screen) = extensions::screen(s, cx) {
        return if s.confirm.is_some() {
            finish(s, screen, vec![])
        } else {
            screen
        };
    }
    extensions::frame(s, cx);
    brand::frame(cx);
    let k = &*kit();
    let ink = ink();
    cx.caption_color(k.c.text_base);
    cx.foreground(k.c.text_base);
    // Shortcuts keep working after a button is pressed.
    cx.keyboard_focus_only();
    let mut layer = vec![];
    let gutter = ink.gutter;
    if let Some(setup) = onboarding::view(s, cx) {
        let messages = bottom(gutter).children(notice(s));
        return finish(s, setup.child(messages), layer);
    }
    let strip = tabs::strip(s, cx, &mut layer);
    let base = el()
        .key("workspace")
        .w_full()
        .h_full()
        .fill(ink.canvas)
        .color(k.c.text_base)
        .font(k.ty.ui);
    if s.at_home {
        let base = base
            .child(tabs_home::view(s, &mut layer))
            .child(strip)
            .child(bottom(gutter).children(notice(s)));
        return finish(s, base, layer);
    }

    let top = row()
        .key("top")
        .pin(Some(gutter), Some(TITLEBAR + gutter), Some(gutter), None)
        .gap(8.)
        .items_start()
        .child(row().grow(1.).min_w(0.).child(document_bar(s, &mut layer)))
        .child(settings::toolbar::tools(s, &mut layer))
        .child(
            row()
                .grow(1.)
                .min_w(0.)
                .justify_end()
                .child(status_bar(s, &mut layer)),
        );
    let panels = TITLEBAR + gutter * 2. + ink.bar_height;

    let mut base = base.child(canvas_region(s)).child(top).child(strip);
    if s.layers_open {
        base = base.child(layers::panel(s).pin(Some(gutter), Some(panels), None, None));
    }
    if s.inspector_open {
        let inspector = crate::inspector::panel(s, &mut layer);
        base = base.child(inspector.pin(None, Some(panels), Some(gutter), None));
    }
    base = base.child(
        bottom(gutter)
            .children(disk(s))
            .children(appearance::changed_images(s))
            .children(notice(s))
            .children(footer(s)),
    );
    layers::context_menu(s, &mut layer);
    finish(s, base, layer)
}

/// The canvas, filling the window. Pinned so that Rune can lay it out without the rest.
fn canvas_region(s: &Ink) -> El {
    let region = &s.ext.settings.regions.canvas;
    region
        .view("canvas-region", |s: &Ink, _: &mut Cx<Ink>| {
            crate::overlay::build(s)
        })
        .pin(Some(0.), Some(0.), Some(0.), Some(0.))
}

/// Redraws the canvas without the rest of the window, for a change only it shows. False when it is
/// not on screen, so the whole view has to be built instead.
pub fn refresh_canvas(s: &Ink) -> bool {
    s.ext.settings.regions.canvas.invalidate()
}

/// Messages, stacked above the bottom edge.
fn bottom(gutter: f32) -> El {
    col()
        .key("bottom")
        .pin(Some(0.), None, Some(0.), Some(gutter))
        .gap(8.)
        .items_center()
}

fn finish(s: &Ink, base: El, mut layer: Vec<El>) -> El {
    if s.confirm.is_some() {
        layer.clear();
        confirm(s, &mut layer);
    } else {
        extensions::overlay(s, &mut layer);
    }
    rune_kit::root(base, layer)
}

fn document_bar(s: &Ink, layer: &mut Vec<El>) -> El {
    let k = &*kit();
    let open = s.open == Some(Open::Main);
    let brand = k
        .overlay_state(row().key("brand"), rune_kit::State::Rest, open, true)
        .h(28.)
        .px(6.)
        .gap(6.)
        .items_center()
        .radius(k.radius.sm)
        .role("button")
        .label(t("Menu"))
        .child(brand::document_mark(s, 17.))
        .child(
            text("Ink")
                .font(rune::TextStyle::new(14.5, 650.).tracking(-0.3))
                .color(k.c.text_base),
        );
    let command = |glyph, label: &str, keys: &str, run: fn(&mut Ink, &mut rune::Tx)| {
        item(label, keys, run).icon(glyph)
    };
    let menu = Menu::new("main-menu")
        .label(t("Menu"))
        .open(open)
        .trigger(brand)
        .min_width(264.)
        .on_toggle(|s: &mut Ink| {
            s.open = if s.open == Some(Open::Main) {
                None
            } else {
                Some(Open::Main)
            }
        })
        .on_close(|s: &mut Ink| s.open = None)
        .item(command(
            &icons::HOME,
            "Home",
            Action::binding("home"),
            tabs::home,
        ))
        .separator()
        .item(command(
            &icons::NEW_DESIGN,
            "New design",
            Action::binding("new"),
            tabs::new,
        ))
        .item(command(&icons::OPEN, "Open…", "Ctrl+O", files::open))
        .item(command(&icons::SAVE, "Save", "Ctrl+S", |s, tx| {
            files::save(s, tx, |_, _| {})
        }))
        .item(command(
            &icons::SAVE_AS,
            "Save as…",
            "Ctrl+Shift+S",
            |s, tx| files::save_as(s, tx, |_, _| {}),
        ))
        .item(command(
            &icons::RENAME,
            "Rename design…",
            "F2",
            tabs::rename_design,
        ))
        .separator()
        .item(command(
            &icons::IMAGE,
            "Place image…",
            "",
            files::choose_image,
        ))
        .item(command(
            &icons::EXPORT,
            "Export for Pen…",
            "",
            files::export_pen,
        ))
        .separator();
    let menu = extensions::menu(menu)
        .item(command(&icons::UNDO, "Undo", "Ctrl+Z", |s, _| s.undo(None)))
        .item(command(&icons::REDO, "Redo", "Ctrl+Shift+Z", |s, _| {
            s.redo(None)
        }))
        .separator()
        .item(command(
            &icons::SEARCH,
            "Commands…",
            Action::binding("palette"),
            |s, tx| settings::open(s, settings::Panel::Palette, tx),
        ))
        .item(command(
            &icons::PREFERENCES,
            "Preferences…",
            "Ctrl+,",
            |s, tx| settings::open(s, settings::Panel::Preferences, tx),
        ))
        .item(command(
            &icons::KEYBOARD,
            "Keyboard shortcuts",
            "?",
            |s, tx| settings::open(s, settings::Panel::Shortcuts, tx),
        ))
        .item(command(&icons::INFO, "About Ink", "", |s, tx| {
            settings::open(s, settings::Panel::About, tx)
        }));

    bar("document")
        .shrink()
        .min_w(0.)
        .child(menu.build(&menu_kit(), layer))
        .child(separator())
        .child(tabs_pages::button(s, layer))
        .child(tool_button(
            "toggle-layers",
            &icons::PANEL_LEFT,
            t("Layers"),
            &[crate::settings::PRIMARY, "\\"],
            s.layers_open,
            |s, _| settings::toggle_layers(s),
        ))
}

fn status_bar(s: &Ink, layer: &mut Vec<El>) -> El {
    let k = &*kit();
    let agents = canvas::others(s).count();
    let (indicator, label) = match &s.following {
        Some(session) => {
            let who = name(s, session);
            (avatar(s, session, who), tf("Following {0}", &[who]))
        }
        None => {
            let (light, label) = match (s.server.is_some(), agents) {
                (false, _) => (k.c.danger.icon, t("Agents can’t connect").to_owned()),
                (true, 0) => (k.c.text_faint, t("No agents").to_owned()),
                (true, n) => (ink().live, tn(n, "{0} agent", "{0} agents")),
            };
            (dot(light, 7.), label)
        }
    };
    let open = s.open == Some(Open::Activity);
    let trigger = k
        .overlay_state(
            row().key("activity-button"),
            rune_kit::State::Rest,
            open,
            true,
        )
        .h(28.)
        .px(7.)
        .gap(7.)
        .shrink()
        .clip_x()
        .items_center()
        .radius(k.radius.sm)
        .role("button")
        .label(t("Activity"))
        .on_press(|s: &mut Ink| {
            s.open = if s.open == Some(Open::Activity) {
                None
            } else {
                Some(Open::Activity)
            };
        })
        .child(indicator)
        .child(
            text(label.clone())
                .font(k.ty.ui)
                .color(k.c.text_base)
                .truncate()
                .help_when_truncated(label),
        );
    let mut activity = Popover::new("activity")
        .label(t("Activity"))
        .open(open)
        .placement(Placement::BottomEnd)
        .gutter(10.)
        .width(if agents > 0 { 404. } else { 334. })
        .padding(0.)
        .trigger(trigger)
        .on_close(|s: &mut Ink| s.open = None);
    if open {
        activity = activity.child(activity_list(s));
    }

    let zoom = s.open == Some(Open::Zoom);
    let percent = k
        .overlay_state(row().key("zoom"), rune_kit::State::Rest, zoom, true)
        .h(28.)
        .w(52.)
        .center()
        .radius(k.radius.sm)
        .role("button")
        .label(t("Zoom"))
        .child(
            s.ext
                .settings
                .regions
                .zoom
                .view("zoom-level", |s: &Ink, _: &mut Cx<Ink>| zoom_level(s))
                .size(52., 28.)
                .shrink_by(0.),
        );
    let menu = Menu::new("zoom-menu")
        .label(t("Zoom"))
        .open(zoom)
        .trigger(percent)
        .placement(Placement::BottomEnd)
        .min_width(220.)
        .on_toggle(|s: &mut Ink| {
            s.open = if s.open == Some(Open::Zoom) {
                None
            } else {
                Some(Open::Zoom)
            }
        })
        .on_close(|s: &mut Ink| s.open = None)
        .item(item("Zoom in", "Ctrl+=", |s, _| s.zoom_by(1.25)))
        .item(item("Zoom out", "Ctrl+-", |s, _| s.zoom_by(0.8)))
        .item(item("Actual size", "Ctrl+0", |s, _| {
            let zoom = s.view.camera.zoom;
            s.zoom_by(1. / zoom);
        }))
        .item(item("200%", "", |s, _| {
            let zoom = s.view.camera.zoom;
            s.zoom_by(2. / zoom);
        }))
        .separator()
        .item(item("Fit everything", "Shift+1", |s, _| {
            s.zoom_to(None, 1.)
        }))
        .item(item("Fit selection", "Shift+2", |s, _| {
            let ids = s.selection.clone();
            s.zoom_to(Some(&ids), 4.);
        }));

    bar("status")
        .shrink()
        .child(activity.build(k, layer).shrink())
        .child(extensions::button(s))
        .child(separator())
        .child(menu.build(&menu_kit(), layer))
        .child(tool_button(
            "toggle-inspector",
            &icons::PANEL_RIGHT,
            t("Inspector"),
            &[crate::settings::PRIMARY, "\\"],
            s.inspector_open,
            |s, _| settings::toggle_inspector(s),
        ))
}

fn zoom_level(s: &Ink) -> El {
    let k = &*kit();
    row().w_full().h_full().center().child(
        text(format!("{:.0}%", s.view.camera.zoom * 100.))
            .font(k.ty.ui.features("'tnum' 1"))
            .color(k.c.text_base),
    )
}

fn item(label: &str, keys: &str, run: impl Fn(&mut Ink, &mut rune::Tx) + 'static) -> MenuItem {
    let item = MenuItem::new(t(label)).on_select_tx(move |s: &mut Ink, tx| {
        s.open = None;
        run(s, tx);
    });
    if keys.is_empty() {
        item
    } else {
        item.shortcut(crate::settings::shortcut_label(keys))
    }
}

/// A participant's name, also after they disconnect.
pub fn name<'a>(s: &'a Ink, session: &str) -> &'a str {
    if session == HUMAN {
        return t("You");
    }
    s.names.get(session).map_or(t("An agent"), String::as_str)
}

/// The names of layers an edit touched.
fn touched(s: &Ink, revision: u64) -> String {
    let Some(change) = s.changes.iter().find(|change| change.revision == revision) else {
        return String::new();
    };
    let mut names: Vec<&str> = change
        .affected
        .iter()
        .filter_map(|id| s.committed().node(id))
        .map(|n| n.name.as_str())
        .collect();
    names.dedup();
    match names.as_slice() {
        [] => String::new(),
        [one] => (*one).to_owned(),
        [one, two] => tf("{0} and {1}", &[one, two]),
        [one, two, rest @ ..] => tf(
            "{0}, {1} and {2} more",
            &[one, two, &rest.len().to_string()],
        ),
    }
}

fn activity_list(s: &Ink) -> El {
    let k = &*kit();
    let heading = |label: &str| {
        row()
            .px(12.)
            .pt(12.)
            .pb(5.)
            .child(text(label).font(k.ty.small_medium).color(k.c.text_muted))
    };
    let mut people = col().w_full().pb(8.);
    for other in canvas::others(s) {
        let following = s.following.as_ref() == Some(&other.session);
        let session = other.session.clone();
        let target = session.clone();
        let (permission, next) = match s.access.level(&session) {
            ink_agent::Level::Edit => ("Can edit", ink_agent::Level::Review),
            ink_agent::Level::Review => ("Comments only", ink_agent::Level::Edit),
        };
        let page = s
            .full()
            .pages
            .iter()
            .find(|page| page.id == other.page_id && page.id != s.page_id);
        let on = match other.selection.as_slice() {
            _ if page.is_some() => tf("On page {0}", &[page.map_or("", |page| page.name.as_str())]),
            [] => t("Nothing selected").to_owned(),
            [id] => s
                .shown()
                .node(id)
                .map_or_else(|| t("Editing").to_owned(), |n| tf("On {0}", &[&n.name])),
            ids => tn(ids.len(), "On {0} layer", "On {0} layers"),
        };
        people = people.child(
            row()
                .key(format!("person/{session}"))
                .h(38.)
                .px(12.)
                .gap(9.)
                .items_center()
                .child(avatar(s, &other.session, &other.name))
                .child(
                    col()
                        .grow(1.)
                        .min_w(0.)
                        .child(
                            text(other.name.as_str())
                                .font(k.ty.ui_medium)
                                .color(k.c.text_base)
                                .truncate(),
                        )
                        .child(text(on).font(k.ty.small).color(k.c.text_muted).truncate()),
                )
                .child(
                    Button::new(t(permission))
                        .variant(ButtonVariant::Ghost)
                        .control_size(ControlSize::Small)
                        .on_press(move |s: &mut Ink| s.access.set_level(&target, next))
                        .build(k),
                )
                .child(
                    Button::new(t(if following { "Stop" } else { "Follow" }))
                        .variant(ButtonVariant::Ghost)
                        .control_size(ControlSize::Small)
                        .on_press(move |s: &mut Ink| {
                            s.following = if s.following.as_ref() == Some(&session) {
                                None
                            } else {
                                s.open = None;
                                Some(session.clone())
                            };
                        })
                        .build(k),
                ),
        );
    }
    let connected = canvas::others(s).next().is_some();
    let mut body = col().w_full();
    if connected {
        body = body.child(heading(t("Connected"))).child(
            k.scroll_bar(
                people
                    .key("connected-agents")
                    .max_h(164.)
                    .scroll(ScrollSpec::default()),
            ),
        );
    } else {
        let (art, title, detail) = if s.server.is_some() {
            (
                brand::Art::Ready,
                t("Ready for connections"),
                t("New agents appear here."),
            )
        } else {
            (
                brand::Art::CantConnect,
                t("Agents can’t connect"),
                t(
                    "This document is unavailable to agents. Check the pipe name and reopen the document.",
                ),
            )
        };
        body = body.child(
            brand::empty(art, 192., title, detail)
                .px(12.)
                .pt(10.)
                .pb(14.),
        );
    }
    body = body.child(
        row()
            .w_full()
            .px(12.)
            .pb(10.)
            .items_center()
            .child(settings::connect_button("activity/connect"))
            .child(el().grow(1.))
            .child(
                Button::new(t("Permissions"))
                    .variant(ButtonVariant::Ghost)
                    .on_press(extensions::open_extensions)
                    .build(k)
                    .key("activity/permissions"),
            ),
    );
    if !s.history.is_empty() {
        let edits = col()
            .key("edits")
            .w_full()
            .max_h(286.)
            .scroll(ScrollSpec::default())
            .child(
                col().w_full().pb(6.).children(
                    s.history
                        .iter()
                        .rev()
                        .take(RECENT)
                        .map(|entry| edit_row(s, entry)),
                ),
            );
        body = body
            .child(el().h(1.).w_full().fill(k.c.border_base))
            .child(heading(t("Edits")))
            .child(k.scroll_bar(edits));
    }
    body.child(el().h(1.).w_full().fill(k.c.border_base)).child(
        row()
            .px(12.)
            .py(9.)
            .gap(6.)
            .child(text(t("Pipe")).font(k.ty.small).color(k.c.text_muted))
            .child(
                text(s.pipe.as_str())
                    .font(k.ty.mono)
                    .color(k.c.text_base)
                    .min_w(0.)
                    .truncate()
                    .selectable(true),
            ),
    )
}

fn edit_row(s: &Ink, entry: &Entry) -> El {
    let k = &*kit();
    let (revision, undone) = (entry.revision, entry.undone);
    let who = name(s, &entry.author);
    let layers = touched(s, revision);
    let detail = if layers.is_empty() {
        who.to_owned()
    } else {
        format!("{who} · {layers}")
    };
    let label = if entry.label.is_empty() {
        t("Edit")
    } else {
        t(&entry.label)
    };
    let mark = if entry.author == HUMAN {
        dot(k.c.text_faint, 7.).mx(5.)
    } else {
        avatar(s, &entry.author, who)
    };
    let button = if undone {
        mini(
            format!("redo/{revision}"),
            &icons::REDO,
            "Redo this edit",
            move |s, _| s.redo(Some(revision)),
        )
    } else {
        mini(
            format!("undo/{revision}"),
            &icons::UNDO,
            "Undo this edit",
            move |s, _| s.undo(Some(revision)),
        )
    };
    row()
        .key(format!("edit/{revision}"))
        .h(38.)
        .pl(12.)
        .pr(9.)
        .gap(9.)
        .items_center()
        .child(mark)
        .child(
            col()
                .grow(1.)
                .min_w(0.)
                .child(
                    text(if undone {
                        tf("{0} (undone)", &[label])
                    } else {
                        label.to_owned()
                    })
                    .font(k.ty.ui)
                    .color(if undone {
                        k.c.text_muted
                    } else {
                        k.c.text_base
                    })
                    .truncate(),
                )
                .child(
                    text(detail)
                        .font(k.ty.small)
                        .color(k.c.text_muted)
                        .truncate(),
                ),
        )
        .child(button)
}

/// The latest edit, whoever made it, with a way to take it back.
fn footer(s: &Ink) -> Option<El> {
    let k = &*kit();
    let entry = s.history.last()?;
    let (revision, undone) = (entry.revision, entry.undone);
    let who = name(s, &entry.author);
    let label = if entry.label.is_empty() {
        t("Edit")
    } else {
        t(&entry.label)
    };
    let layers = touched(s, revision);
    let mark = if entry.author == HUMAN {
        icon(&icons::SELECT, 17.).color(k.c.icon_muted)
    } else {
        icon(&icons::AGENT, 18.).color(s.colors.color(&entry.author))
    };
    let detail = if layers.is_empty() {
        who.to_owned()
    } else {
        format!("{who} · {layers}")
    };
    let (glyph, action) = if undone {
        (&icons::REDO, t("Redo"))
    } else {
        (&icons::UNDO, t("Undo"))
    };
    Some(
        surface(row().key("latest"))
            .pl(13.)
            .pr(7.)
            .py(6.)
            .gap(12.)
            .items_center()
            .child(mark)
            .child(
                col()
                    .max_w(300.)
                    .child(
                        text(if undone {
                            tf("Undid “{0}”", &[label])
                        } else {
                            label.to_owned()
                        })
                        .font(k.ty.ui_medium)
                        .color(k.c.text_base)
                        .truncate(),
                    )
                    .child(
                        text(detail)
                            .font(k.ty.small)
                            .color(k.c.text_muted)
                            .truncate(),
                    ),
            )
            .child(
                Button::new(action)
                    .leading_with(move |color| icon(glyph, 14.).color(color))
                    .on_press(move |s: &mut Ink| {
                        if undone {
                            s.redo(Some(revision))
                        } else {
                            s.undo(Some(revision))
                        }
                    })
                    .build(k)
                    .key("latest-action"),
            ),
    )
}

fn notice(s: &Ink) -> Option<El> {
    let k = &*kit();
    let notice = s.notice.as_ref()?;
    if let Some(import) = &notice.import {
        if s.confirm.is_some() || import.ask {
            return None;
        }
        return Some(crate::interchange::notice(
            import,
            &notice.title,
            &notice.detail,
        ));
    }
    let color = if notice.error {
        k.c.danger.icon
    } else {
        ink().live
    };
    let mut words = col().max_w(420.).child(
        text(t(&notice.title))
            .font(k.ty.ui_medium)
            .color(k.c.text_base)
            .wrap(),
    );
    if !notice.detail.is_empty() {
        words = words.child(
            text(t(&notice.detail))
                .font(k.ty.small)
                .color(k.c.text_muted)
                .wrap_anywhere(),
        );
    }
    let mut out = surface(row().key("notice"))
        .pl(14.)
        .pr(7.)
        .py(8.)
        .gap(12.)
        .items_center()
        .role(if notice.error { "alert" } else { "status" })
        .child(dot(color, 7.))
        .child(words);
    if notice
        .retry
        .as_ref()
        .is_some_and(|retry| retry.page == s.page_id)
    {
        out = out.child(
            Button::new(t("Apply anyway"))
                .on_press(|s: &mut Ink| {
                    if let Some(retry) = s.notice.take().and_then(|notice| notice.retry)
                        && retry.page == s.page_id
                    {
                        s.settle_nudge();
                        s.apply_from(retry.revision, &retry.label, retry.commands);
                    }
                })
                .build(k),
        );
    }
    Some(
        out.child(mini("dismiss".into(), &icons::CLOSE, "Dismiss", |s, _| {
            s.notice = None
        })),
    )
}

/// Sets a switch on every selected layer.
pub fn toggle(s: &mut Ink, label: &str, key: &str, on: bool) {
    let commands = s
        .selection
        .iter()
        .flat_map(|id| s.set(id, patch([(key, json!(on))])))
        .collect();
    s.apply(label, commands);
}

fn dismiss(s: &mut Ink) {
    if matches!(s.confirm.take(), Some(Confirm::Quit(_))) {
        updates::hold_back(s);
    }
}

fn confirm(s: &Ink, layer: &mut Vec<El>) {
    let k = &*kit();
    let Some(action) = &s.confirm else { return };
    let cancel = Button::new(t("Cancel")).on_press(dismiss).build(k);
    if let Confirm::ExportPen(document, notes) = action {
        let export = Button::new(t("Export copy"))
            .variant(ButtonVariant::Contrast)
            .on_press(|s: &mut Ink, tx: &mut rune::Tx| {
                if let Some(Confirm::ExportPen(document, _)) = s.confirm.take() {
                    files::save_pen_copy(s, tx, document);
                }
            })
            .build(k);
        Dialog::new("pen-copy", t("Review changes for Pen"))
            .description(tf(
                "These changes affect only the exported copy of revision {0}.",
                &[&document.revision.to_string()],
            ))
            .open(true)
            .width(460.)
            .fit()
            .body_scrollable(true)
            .child(
                text(notes.join("\n"))
                    .font(k.ty.ui_medium)
                    .color(k.c.text_base)
                    .wrap(),
            )
            .on_close(dismiss)
            .footer(
                row()
                    .w_full()
                    .gap(8.)
                    .child(el().grow(1.))
                    .child(cancel)
                    .child(export),
            )
            .build(k, layer);
        return;
    }
    let (title, detail, discard, act) = match action {
        Confirm::ExportPen(..) => return,
        Confirm::CloseTab(id) => (
            tabs::unsaved_text(s, &[*id]),
            t(LOSES).to_owned(),
            Some(t("Discard")),
            t("Save"),
        ),
        Confirm::Quit(open) => (
            tabs::unsaved_text(s, open),
            tf(
                "{0}\n\n{1}",
                &[
                    &open
                        .iter()
                        .map(|id| tabs::title(s, *id))
                        .collect::<Vec<_>>()
                        .join(", "),
                    t(LOSES),
                ],
            ),
            Some(t("Discard")),
            if open.len() == 1 {
                t("Save")
            } else {
                t("Save all")
            },
        ),
        Confirm::DeleteDraft { name, .. } => (
            tf("Delete {0}?", &[name]),
            t("The draft is deleted from this computer. This can’t be undone.").to_owned(),
            None,
            t("Delete draft"),
        ),
        Confirm::DiscardRecovery { name, .. } => (
            tf("Discard recovered work on {0}?", &[name]),
            t("The unsaved edits are deleted. A saved file stays as it is.").to_owned(),
            None,
            t("Discard"),
        ),
        Confirm::Overwrite(change) => (
            tf("Replace {0}?", &[&s.file_name()]),
            tf(
                "Changes made outside Ink are lost.\n\n{0}",
                &[&files::display(&change.path)],
            ),
            None,
            t("Replace"),
        ),
        Confirm::LoadImages(pending) => (pending.title(), String::new(), None, t("Load")),
    };
    let saves = discard.is_some();
    let destroys = !saves && !matches!(action, Confirm::LoadImages(_));
    let mut footer = row().w_full().gap(8.);
    footer = footer
        .children(discard.map(|label| {
            Button::new(label)
                .variant(ButtonVariant::Ghost)
                .on_press(|s: &mut Ink| match s.confirm.take() {
                    Some(Confirm::CloseTab(id)) => tabs::discard(s, id),
                    Some(Confirm::Quit(open)) => tabs::quit_without(s, &open),
                    other => s.confirm = other,
                })
                .build(k)
        }))
        .child(el().grow(1.))
        .child(cancel);
    let act = Button::new(act)
        .variant(if destroys {
            ButtonVariant::Danger
        } else {
            ButtonVariant::Contrast
        })
        .on_press(accept)
        .build(k);
    // Return saves. Destroying work or reaching the web takes a press on its own button.
    footer = footer.child(if saves {
        act.default_button()
    } else if matches!(action, Confirm::LoadImages(_)) {
        act.key("load-images")
    } else {
        act
    });
    let dialog = Dialog::new("confirm", title);
    let dialog = if let Confirm::LoadImages(pending) = action {
        dialog
            .description(t("Ink will save a copy of each image in this design."))
            .body_scrollable(true)
            .child(
                col()
                    .w_full()
                    .px(16.)
                    .pb(16.)
                    .gap(8.)
                    .children(pending.sources()),
            )
    } else {
        dialog.description(detail)
    };
    dialog
        .open(true)
        .width(400.)
        .fit()
        .on_close(dismiss)
        .footer(footer)
        .build(k, layer);
}

const LOSES: &str = "Edits made by you and connected agents will be lost if you don’t save them.";

fn accept(s: &mut Ink, tx: &mut rune::Tx) {
    match s.confirm.take() {
        Some(Confirm::CloseTab(id)) => {
            if tabs::activate(s, id) {
                files::save(s, tx, move |s, _| tabs::close(s, id));
            }
        }
        Some(Confirm::Quit(open)) => tabs::save_and_quit(s, open, tx),
        Some(Confirm::DeleteDraft { id, .. }) => tabs_home::delete_draft(s, id),
        Some(Confirm::DiscardRecovery { id, .. }) => tabs_home::discard_recovery(s, id),
        Some(Confirm::Overwrite(change)) => files::overwrite(s, change),
        Some(Confirm::LoadImages(pending)) => appearance::load_pending(s, pending),
        other => s.confirm = other,
    }
}

/// Trouble with the file on disk, for as long as it lasts, with what can be done about it.
fn disk(s: &Ink) -> Option<El> {
    let k = &*kit();
    let status = tabs::status(s)?;
    let bar = |lead: El, title: &str, detail: &str| {
        surface(row().key("disk"))
            .pl(14.)
            .pr(7.)
            .py(8.)
            .gap(12.)
            .items_center()
            .role("alert")
            .child(lead)
            .child(
                col()
                    .max_w(420.)
                    .child(text(title).font(k.ty.ui_medium).color(k.c.text_base).wrap())
                    .child(text(detail).font(k.ty.small).color(k.c.text_muted).wrap()),
            )
    };
    let Some(change) = &status.external else {
        let error = status.error.as_ref()?;
        let mut warning = bar(
            dot(k.c.danger.icon, 7.),
            t("Your latest edits aren’t on disk yet"),
            t(error),
        );
        if s.owner.path().is_some() && !s.saving {
            warning = warning.child(
                Button::new(t("Try again"))
                    .variant(ButtonVariant::Ghost)
                    .on_press(|s: &mut Ink, tx: &mut rune::Tx| files::save(s, tx, |_, _| {}))
                    .build(k),
            );
        }
        return Some(
            warning.child(
                Button::new(t("Save as…"))
                    .on_press(|s: &mut Ink, tx: &mut rune::Tx| files::save_as(s, tx, |_, _| {}))
                    .build(k),
            ),
        );
    };
    let save_as = Button::new(t("Save as…"))
        .variant(ButtonVariant::Ghost)
        .on_press(|s: &mut Ink, tx: &mut rune::Tx| files::save_as(s, tx, |_, _| {}))
        .build(k);
    let change = change.clone();
    if change.missing {
        let again = Button::new(t("Save it again"))
            .on_press(move |s: &mut Ink| files::overwrite(s, change.clone()))
            .build(k);
        return Some(
            bar(
                brand::picture(brand::Art::FileGone, DISK_ART).mx(-14.),
                t("The file is gone"),
                t("It was moved or deleted outside Ink. Your design is still open here."),
            )
            .child(save_as)
            .child(again),
        );
    }
    let replace = Button::new(t("Replace…"))
        .variant(ButtonVariant::Ghost)
        .on_press(move |s: &mut Ink| s.confirm = Some(Confirm::Overwrite(change.clone())))
        .build(k);
    let reload = Button::new(t("Reload")).on_press(files::reload).build(k);
    Some(
        bar(
            brand::picture(brand::Art::FileChanged, DISK_ART).mx(-14.),
            t("The file changed outside Ink"),
            t("Reload it, or keep your version by saving it elsewhere or replacing the file."),
        )
        .child(save_as)
        .child(replace)
        .child(reload),
    )
}
