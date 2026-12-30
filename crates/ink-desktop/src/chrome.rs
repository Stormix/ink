//! The floating bars, menus, activity, messages and dialogs around the canvas.

mod access;
pub(crate) use access::GrantClock;

use rune::{Cx, El, Key, ScrollSpec, TextEdit, Tx, col, el, row, text};
use rune_kit::{
    Button, ButtonVariant, ControlSize, Dialog, Menu, MenuItem, Placement, Popover, TextInput,
};
use serde_json::json;

use crate::{
    appearance, brand, canvas,
    chat::place,
    design, extensions, files, icons,
    icons::icon,
    layers, onboarding, requests,
    settings::{self, Action, Panel, Section, t, tf, tn},
    state::{Confirm, HUMAN, Ink, Offer, Open, patch},
    tabs, tabs_home, tabs_pages,
    theme::{ink, kit, menu_kit, space},
    updates, voice,
    widgets::{avatar, bar, dot, is_tight, mini, surface, tool_button},
};

pub const TITLEBAR: f32 = place::CAPTION;
pub const CONTENT_TOP: f32 = 64.;
/// The illustration beside trouble with a file. Its sides are empty, so it is pulled in.
const DISK_ART: f32 = 96.;

pub fn view(s: &Ink, cx: &mut Cx<Ink>) -> El {
    let native = cx.chrome_insets();
    s.window_controls.set([native.leading, native.trailing]);
    cx.help_look(crate::theme::tooltip(&kit()));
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
        let messages = bottom([0.; 2], gutter).children(notice(s));
        return finish(s, setup.child(messages), layer);
    }
    // Otherwise a control that goes away hands the keyboard to the nearest text field.
    cx.no_focus_rescue();
    tabs::tab_menu(s, &mut layer);
    s.window_labels
        .set([tabs::strip_width(s), tabs_pages::button_width(s)]);
    let at = s.place();
    let strip = tabs::strip(s, cx, document_menu(s, &mut layer));
    let drag = el()
        .key("window-drag")
        .hit()
        .window_drag()
        .pin(Some(0.), Some(0.), Some(at.caption.w), None)
        .h(20.);
    let actions = status_bar(s, &mut layer).pin(
        None,
        Some(at.actions.y),
        Some(s.view.size[0] - at.actions.end()),
        None,
    );
    let base = el()
        .key("workspace")
        .w_full()
        .h_full()
        .fill(ink.canvas)
        .color(k.c.text_base)
        .font(k.ty.ui);
    if s.at_home {
        let base = base
            // There is no canvas here to measure the window, which drawers and dialogs fit into.
            .on_layout(|s: &mut Ink, [_, _, w, h]| s.view.size = [w, h])
            .child(tabs_home::view(s, &mut layer))
            .child(drag)
            .child(strip)
            .child(actions)
            .child(bottom([0.; 2], gutter).children(notice(s)));
        return finish(s, base, layer);
    }

    let mut base = base.child(canvas_region(s)).child(drag);
    if at.left_width > 0. {
        base = base.child(layers::panel(s, &mut layer).pin(Some(0.), Some(0.), None, None));
    }
    if !extensions::drawer_open(s) && !crate::browser::panel::is_open(s) && s.inspector_open {
        let panel = if requests::review_open(s) {
            requests::review_panel(s)
        } else {
            crate::inspector::panel(s, &mut layer)
        };
        base = base.child(panel.pin(None, Some(0.), Some(0.), None));
    }
    base = base
        .children(crate::browser::panel::build(s, &mut layer))
        .children(crate::browser::bars(s, &mut layer))
        .child(strip)
        .child(actions)
        .children(crate::chat::card(s, &mut layer));
    let expanded = crate::browser::panel::is_expanded(s);
    if !expanded {
        base = base
            .children(
                extensions::back_button(s)
                    .or_else(|| crate::prototype::posing::banner(s))
                    .or_else(|| crate::motion::controls(s)),
            )
            .children(crate::motion::timeline::panel(s, &mut layer))
            .children(crate::prototype::panel(s, &mut layer));
    }
    if let Some(foot) = at.foot {
        let pin = |el: El, r: place::Rect| el.size(r.w, r.h).pin(Some(r.x), Some(r.y), None, None);
        base = base
            .child(pin(
                settings::toolbar::tools(s, &foot.tools, &mut layer),
                foot.tools.bounds,
            ))
            .child(pin(tabs_pages::button(s, &mut layer), foot.page).fill(ink.context.glass))
            .child(pin(zoom_bar(s, &mut layer), foot.zoom).fill(ink.context.glass));
    }
    let ([left, right], above) = messages_area(s);
    base = base.child(
        bottom([left, right], above)
            .children(
                (!has_dialog(s))
                    .then(|| voice::indicator(s, expanded))
                    .flatten(),
            )
            .children(disk(s, s.view.size[0] - left - right))
            .children(appearance::changed_images(s))
            .children(
                (!is_covered(s) && crate::overlay::conflict::visible(s).is_none())
                    .then(|| notice(s))
                    .flatten(),
            ),
    );
    tabs_pages::overlays(s, &mut layer);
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
fn bottom([left, right]: [f32; 2], gutter: f32) -> El {
    col()
        .key("bottom")
        .pin(Some(left), None, Some(right), Some(gutter))
        .gap(8.)
        .items_center()
}

/// Whether something over the whole window would hide a message below it.
fn is_covered(s: &Ink) -> bool {
    !design::manager::is_closed(s) || s.chat.is_viewing()
}

fn finish(s: &Ink, base: El, mut layer: Vec<El>) -> El {
    if s.confirm.is_some() {
        layer.clear();
        confirm(s, &mut layer);
    } else {
        extensions::overlay(s, &mut layer);
        crate::chat::viewer::build(s, &mut layer);
        if is_covered(s) {
            let notice = notice(s).map(|notice| notice.modal_exempt(true));
            layer.push(bottom([0.; 2], ink().gutter).children(notice));
        }
    }
    if s.at_home || has_dialog(s) {
        // Stopping a recording has to stay possible while a dialog is open.
        layer.extend(voice::indicator(s, false).map(|pill| {
            pill.pin(None, None, Some(ink().gutter), Some(ink().gutter))
                .modal_exempt(true)
        }));
    }
    rune_kit::root(base, layer)
}

fn document_menu(s: &Ink, layer: &mut Vec<El>) -> El {
    let k = &*kit();
    let open = s.open == Some(Open::Main);
    let brand = k
        .overlay_state(row().key("brand"), rune_kit::State::Rest, open, true)
        .size(34., 32.)
        .center()
        .wheel_passes_below()
        .role("button")
        .label(t("Menu"))
        .help(t("Menu"))
        .child(brand::document_mark(s, 20.));
    let command = |glyph, label: &str, keys: &str, run: fn(&mut Ink, &mut rune::Tx)| {
        item(label, keys, run).icon(glyph)
    };
    let menu = Menu::new("main-menu")
        .label(t("Menu"))
        .open(open)
        .trigger(brand)
        .gutter(16.)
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
        .item(command(&icons::OPEN, "Open…", "Ctrl+O", files::open));
    let menu = if s.at_home {
        menu
    } else {
        let menu = menu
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
        extensions::menu(menu)
            .item(command(&icons::UNDO, "Undo", "Ctrl+Z", |s, _| s.undo(None)))
            .item(command(&icons::REDO, "Redo", "Ctrl+Shift+Z", |s, _| {
                s.redo(None)
            }))
            .item(command(
                &icons::HISTORY,
                "History",
                "",
                extensions::open_history,
            ))
            .separator()
    };
    let menu = menu
        .item(command(
            &icons::SEARCH,
            "Commands…",
            Action::binding("palette"),
            |s, tx| settings::open(s, settings::Panel::Palette, tx),
        ))
        .item(command(
            &icons::PREFERENCES,
            "Settings…",
            "Ctrl+,",
            settings::open_settings,
        ))
        .item(command(
            &icons::KEYBOARD,
            "Keyboard shortcuts",
            "?",
            |s, tx| settings::open(s, Panel::Settings(Section::Shortcuts), tx),
        ))
        .separator()
        .item(command(&icons::NEWS, "What’s new", "", |s, tx| {
            settings::open(s, Panel::Settings(Section::News), tx)
        }));
    let menu = if crate::updates::ready().is_ok() {
        menu.item(command(
            &icons::UPDATES,
            "Check for updates…",
            "",
            crate::updates::show,
        ))
    } else {
        menu
    };
    let menu = menu.item(command(&icons::INFO, "About Ink", "", |s, tx| {
        settings::open(s, Panel::Settings(Section::About), tx)
    }));

    menu.build(&menu_kit(), layer)
}

pub fn panel_top() -> f32 {
    CONTENT_TOP
}

/// Whether something covers the window, title bar included.
pub fn has_dialog(s: &Ink) -> bool {
    s.confirm.is_some()
        || onboarding::is_open(s)
        || settings::is_open(s)
        || s.chat.is_viewing()
        || !design::manager::is_closed(s)
}

/// How far messages stay from the left, right and bottom edges of the window, so they cover neither
/// the browser nor the tools and the chat above them.
fn messages_area(s: &Ink) -> ([f32; 2], f32) {
    let [left, _, right, bottom] = s.place().insets;
    ([left, right], bottom + 12.)
}

pub fn right_header_space(s: &Ink) -> f32 {
    if s.window_controls.get()[1] > 0. {
        TITLEBAR
    } else {
        0.
    }
}

pub fn show_design(s: &mut Ink) {
    extensions::close_drawer(s);
    requests::set_review(s, false);
}

pub fn show_requests(s: &mut Ink, tx: &mut Tx) {
    if !s.finish_drafts() {
        return;
    }
    crate::browser::panel::put_away(s);
    extensions::close_drawer(s);
    s.inspector_open = true;
    requests::set_review(s, true);
    tx.blur();
}

pub fn panel_tabs(s: &Ink) -> El {
    let history = extensions::history_open(s);
    let review = requests::review_open(s);
    let compact = is_tight();
    let mut tabs = row().gap(if compact { 0. } else { space::HAIR });
    let choices: [(&str, &str, bool, fn(&mut Ink, &mut Tx)); 3] = [
        ("design-tab", "Design", !history && !review, |s, tx| {
            show_design(s);
            s.inspector_open = true;
            tx.blur();
        }),
        ("requests-tab", "Review", review, show_requests),
        ("history-tab", "History", history, extensions::open_history),
    ];
    for (key, title, active, press) in choices {
        let tab = crate::widgets::panel_tab(t(title), active, compact, None)
            .key(key)
            .on_press(move |s: &mut Ink, tx: &mut Tx| {
                if !active {
                    press(s, tx);
                }
            });
        tabs = tabs.child(tab);
    }
    let toggle = mini(
        "toggle-inspector".into(),
        &icons::PANEL_RIGHT,
        "Show or hide the inspector",
        |s, _| settings::toggle_inspector(s),
    );
    if right_header_space(s) == 0. {
        return crate::widgets::panel_header(tabs, Some(toggle), compact);
    }
    let name = s
        .selection
        .first()
        .and_then(|id| s.shown().node(id))
        .map_or_else(|| t("Page"), |node| node.name.as_str());
    col()
        .w_full()
        .shrink_by(0.)
        .child(
            row()
                .h(TITLEBAR)
                .w_full()
                .pl(10.)
                .pr(s.window_controls.get()[1] + 4.)
                .gap(4.)
                .items_center()
                .child(toggle.size(24., 24.).mt(8.))
                .child(text(name).font(ink().tab_label).min_w(0.).truncate().mt(8.)),
        )
        .child(crate::widgets::panel_header(tabs, None, compact))
}

fn status_bar(s: &Ink, layer: &mut Vec<El>) -> El {
    let k = &*kit();
    let at = s.place();
    let shell = bar("window-actions-bar")
        .role("toolbar")
        .label(t("Window actions"));
    if s.at_home {
        return shell.child(
            tool_button(
                "home-settings",
                &icons::SETTINGS,
                "Settings…",
                &[],
                false,
                settings::open_settings,
            )
            .size(34., 32.),
        );
    }
    let compact = at.actions.w == place::TOOL;
    let play = Action::find("play-prototype").unwrap();
    let chatting = crate::chat::conversation_shown(s);
    let chat_label = if chatting { "Hide chat" } else { "Show chat" };
    let agents = s.open == Some(Open::Activity);
    let controls = if compact && !agents {
        let open = s.open == Some(Open::Select("window-actions"));
        let trigger = k
            .interactive(row().key("more-actions"))
            .size(34., 32.)
            .center()
            .role("button")
            .label(t("More actions"))
            .help(t("More actions"))
            .child(icon(&icons::MORE, 16.).color(k.c.icon_base));
        let popup = at.overflow();
        let mut menu = Menu::new("window-actions")
            .label(t("More actions"))
            .open(open)
            .trigger(trigger)
            .placement(Placement::BottomEnd)
            .gutter(popup.y - at.actions.y - at.actions.h)
            .min_width(popup.w)
            .max_width(popup.w)
            .on_toggle(move |s: &mut Ink| {
                s.ext.settings.listed.submenu = None;
                s.open = (!open).then_some(Open::Select("window-actions"));
            })
            .on_close(|s: &mut Ink| s.open = None)
            .item(play.menu_item("Play prototype"))
            .item(item(
                if crate::browser::panel::is_open(s) {
                    "Close browser"
                } else {
                    "Browser"
                },
                "",
                crate::browser::panel::toggle,
            ))
            .separator()
            .item(item(
                if s.inspector_open && !crate::browser::panel::is_open(s) {
                    "Hide inspector"
                } else {
                    "Show inspector"
                },
                "",
                |s, _| settings::toggle_inspector(s),
            ))
            .item(item(
                chat_label,
                Action::binding("show-chat"),
                crate::chat::toggle,
            ))
            .item(item("Agents", "", |s, _| {
                s.ext.settings.access_menu = None;
                s.open = Some(Open::Activity);
            }))
            .separator()
            .item(item("History", "", extensions::open_history));
        if requests::has_assignments(s) {
            menu = menu.item(item("Review", "", show_requests));
        }
        let entries = [
            ("export", "Image…"),
            ("export-code-css", "HTML and CSS…"),
            ("export-code-tailwind", "Tailwind CSS…"),
            ("export-clickable", "Clickable HTML…"),
        ]
        .map(|(id, label)| rune_kit::MenuEntry::item(Action::find(id).unwrap().menu_item(label)));
        let export = MenuItem::new(t("Export"))
            .key("export")
            .submenu(
                entries.into(),
                s.ext.settings.listed.submenu == Some("Export"),
            )
            .on_submenu(|s: &mut Ink, open| {
                s.ext.settings.listed.submenu = open.then_some("Export")
            });
        let mut style = menu_kit();
        if open {
            // The Export submenu reserves a trailing chevron column on every row.
            let style = std::sync::Arc::make_mut(&mut style);
            style.ty.small_medium = k.ty.text_xsmall_medium;
            if let Some(metrics) = &mut style.metrics.menu {
                metrics.separator_above = 1.;
                metrics.separator_below = 2.;
            }
        }
        shell.child(menu.item(export).build(&style, layer))
    } else {
        let review = at.right_panel.is_none() && requests::has_assignments(s);
        let button_width = if review {
            at.actions.w / 8.
        } else {
            place::TOOL
        };
        let (indicator, label) = match &s.following {
            Some(session) => {
                let who = name(s, session);
                (
                    avatar(s, session, who).size(22., 22.),
                    tf("Following {0}", &[who]),
                )
            }
            None if !served(s) => (
                dot(k.c.danger.icon, 7.),
                t("Agents can’t connect").to_owned(),
            ),
            None => match canvas::others(s).next() {
                Some(other) => (
                    avatar(s, &other.session, &other.name).size(22., 22.),
                    tn(canvas::others(s).count(), "{0} agent", "{0} agents"),
                ),
                None => (
                    icon(&icons::AGENT, 16.)
                        .key("agents-empty")
                        .color(k.c.icon_base),
                    t("Agents").to_owned(),
                ),
            },
        };
        let trigger = k
            .overlay_state(
                row().key("activity-button"),
                rune_kit::State::Rest,
                agents,
                true,
            )
            .size(button_width, place::BAR)
            .center()
            .role("button")
            .label(t("Agents"))
            .help(label)
            .keyboard_focus_only()
            .press_on_return()
            .on_press(|s: &mut Ink| {
                s.ext.settings.access_menu = None;
                s.open = (s.open != Some(Open::Activity)).then_some(Open::Activity);
            })
            .child(indicator);
        let mut popover = Popover::new("activity")
            .label(t("Agents"))
            .open(agents)
            .placement(Placement::BottomEnd)
            .gutter(6.)
            .width(490.)
            .padding(0.)
            .trigger(trigger)
            .on_close(|s: &mut Ink| s.open = None);
        let mut roles = vec![];
        if agents {
            popover = popover.child(activity_list(s, &mut roles));
        }
        let activity = popover.build(k, layer);
        layer.extend(roles);
        if compact {
            shell.child(activity)
        } else {
            let export = k
                .interactive(row().key("export"))
                .size(button_width, place::BAR)
                .center()
                .role("button")
                .label(t("Export"))
                .help(t("Export"))
                .child(icon(&icons::EXPORT, 16.).color(k.c.icon_base));
            let chat = tool_button(
                "chat-button",
                &icons::MESSAGE,
                chat_label,
                &Action::find("show-chat").unwrap().caps(),
                chatting,
                crate::chat::toggle,
            )
            .size(button_width, place::BAR)
            .label(t("Chat"));
            shell
                .child(
                    tool_button(
                        "play-prototype-button",
                        &icons::PLAY,
                        "Play prototype",
                        &play.caps(),
                        false,
                        move |s, tx| play.perform(s, tx),
                    )
                    .size(button_width, place::BAR),
                )
                .child(crate::browser::panel::button(s).w(button_width))
                .child(activity)
                .child(chat)
                .child(extensions::history_button(s).size(button_width, place::BAR))
                .child(crate::exports::menu(s, layer, export))
                .children(review.then(|| {
                    tool_button(
                        "requests-tab",
                        &icons::INBOX,
                        "Review",
                        &[],
                        false,
                        show_requests,
                    )
                    .size(button_width, place::BAR)
                }))
                .children(at.right_panel.is_none().then(|| {
                    tool_button(
                        "toggle-inspector",
                        &icons::PANEL_RIGHT,
                        "Show inspector",
                        &[],
                        false,
                        |s, _| settings::toggle_inspector(s),
                    )
                    .size(button_width, place::BAR)
                }))
        }
    };
    crate::widgets::pass_wheel(controls.w(at.actions.w))
}

fn zoom_bar(s: &Ink, layer: &mut Vec<El>) -> El {
    let k = &*kit();
    let zoom = s.open == Some(Open::Zoom);
    let percent = k
        .overlay_state(row().key("zoom"), rune_kit::State::Rest, zoom, true)
        .size(48., 32.)
        .items_center()
        .radius(k.radius.sm)
        .role("button")
        .label(t("Zoom"))
        .child(
            s.ext
                .settings
                .regions
                .zoom
                .view("zoom-level", |s: &Ink, _: &mut Cx<Ink>| zoom_level(s))
                .size(48., 28.)
                .shrink_by(0.),
        );
    let menu = Menu::new("zoom-menu")
        .label(t("Zoom"))
        .open(zoom)
        .trigger(percent)
        .placement(Placement::TopEnd)
        .gutter(17.)
        .min_width(220.)
        .on_toggle(|s: &mut Ink| {
            s.open = if s.open == Some(Open::Zoom) {
                None
            } else {
                Some(Open::Zoom)
            }
        })
        .on_close(|s: &mut Ink| s.open = None)
        .item(item("Zoom in", "Ctrl+=", |s, _| s.zoom_by(1.25)).icon(&icons::PLUS))
        .item(item("Zoom out", "Ctrl+-", |s, _| s.zoom_by(0.8)).icon(&icons::MINUS))
        .separator()
        .item(
            item("Actual size", "Ctrl+0", |s, _| {
                let zoom = s.view.camera.zoom;
                s.zoom_by(1. / zoom);
            })
            .icon(&icons::ACTUAL_SIZE),
        )
        .item(
            item("200%", "", |s, _| {
                let zoom = s.view.camera.zoom;
                s.zoom_by(2. / zoom);
            })
            .icon(&icons::EXPAND),
        )
        .separator()
        .item(item("Fit everything", "Shift+1", |s, _| s.zoom_to(None, 1.)).icon(&icons::FIT))
        .item(
            item("Fit selection", "Shift+2", |s, _| {
                let ids = s.selection.clone();
                s.zoom_to(Some(&ids), 4.);
            })
            .icon(&icons::PICK_ELEMENT),
        );

    let step = |key: &'static str, glyph, label, factor| {
        mini(key.into(), glyph, label, move |s, _| s.zoom_by(factor))
            .size(30., 32.)
            .help_above()
    };
    crate::widgets::pass_wheel(
        bar("zoom-bar")
            .child(step("zoom-out", &icons::MINUS, "Zoom out", 0.8))
            .child(menu.build(&menu_kit(), layer))
            .child(step("zoom-in", &icons::PLUS, "Zoom in", 1.25)),
    )
}

fn zoom_level(s: &Ink) -> El {
    let k = &*kit();
    row().w_full().h_full().center().child(
        text(format!("{:.0}%", s.view.camera.zoom * 100.))
            .font(ink().tab_label.features("'tnum' 1"))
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

/// Whether agents can connect. A closing design still counts, because it disconnects them first.
fn served(s: &Ink) -> bool {
    s.server.is_some() || tabs::is_leaving(s)
}

fn finish_agent_name(s: &mut Ink) {
    let state = &mut s.ext.settings;
    if let Some(id) = state.renaming_agent.take()
        && s.names.get(&id) != Some(&state.agent_name.text)
        && let Some(server) = &s.server
    {
        server.rename(&id, &state.agent_name.text);
    }
}

fn agent_label(s: &Ink, session: &str, name: &str, detail: String) -> El {
    const INPUT: &str = "activity/name";
    let k = &*kit();
    let state = &s.ext.settings;
    if state.renaming_agent.as_deref() == Some(session) {
        return TextInput::new(&state.agent_name)
            .label(t("Agent name"))
            .placeholder(t("Automatic"))
            .select_all_on_focus(true)
            .width(None)
            .on_edit(|s: &mut Ink| &mut s.ext.settings.agent_name)
            .on_submit(|s: &mut Ink, tx| {
                finish_agent_name(s);
                tx.blur();
            })
            .on_blur(|s: &mut Ink, _| finish_agent_name(s))
            .on_key(|s: &mut Ink, e, tx| {
                if e.key != Key::Escape {
                    return false;
                }
                s.ext.settings.renaming_agent = None;
                tx.blur();
                true
            })
            .build(k)
            .key(INPUT)
            .grow(1.)
            .min_w(0.);
    }
    let id = session.to_owned();
    let current = name.to_owned();
    k.interactive(
        col()
            .key(format!("rename/{id}"))
            .role("button")
            .radius(k.radius.sm),
    )
    .keyboard_focus_only()
    .grow(1.)
    .min_w(0.)
    .label(tf("Rename {0}", &[name]))
    .help(tf("Rename {0}. Clear the name to reset it.", &[name]))
    .on_press(move |s: &mut Ink, tx: &mut Tx| {
        let state = &mut s.ext.settings;
        state.renaming_agent = Some(id.clone());
        state.agent_name = TextEdit::new(&current);
        tx.focus(INPUT, true);
        crate::widgets::select_on_entry(s, tx, |s| Some(&mut s.ext.settings.agent_name));
    })
    .child(
        text(name)
            .font(k.ty.ui_medium)
            .color(k.c.text_base)
            .truncate(),
    )
    .child(
        text(&detail)
            .font(k.ty.small)
            .color(k.c.text_muted)
            .truncate()
            .help_when_truncated(detail.clone()),
    )
}

fn activity_list(s: &Ink, layer: &mut Vec<El>) -> El {
    let k = &*kit();
    let show_client = settings::prefs().show_client;
    let mut people = col().w_full();
    for other in canvas::others(s) {
        let following = s.following.as_ref() == Some(&other.session);
        let session = other.session.clone();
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
        let detail = match s
            .server
            .as_ref()
            .and_then(|server| server.client_name(&session))
        {
            Some(client) if show_client && client != other.name => format!("{client}, {on}"),
            _ => on,
        };
        let grant = s.access.grant(&session, &s.owner);
        let status = access::status(s, &session, grant.as_ref());
        people = people
            .child(
                row()
                    .key(format!("person/{session}"))
                    .h(38.)
                    .px(12.)
                    .gap(8.)
                    .items_center()
                    .child(avatar(s, &other.session, &other.name))
                    .child(agent_label(s, &session, &other.name, detail))
                    .child(access::picker(s, &session, grant.as_ref(), layer))
                    .child(
                        Button::new(t(if following { "Stop" } else { "Follow" }))
                            .variant(ButtonVariant::Ghost)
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
            )
            .children(status);
    }
    let mut body = col()
        .w_full()
        .child(
            row()
                .w_full()
                .px(12.)
                .py(12.)
                .gap(8.)
                .items_center()
                .child(settings::connect_button("activity/connect"))
                .child(el().grow(1.))
                .child(
                    Button::new(t("Defaults & files"))
                        .variant(ButtonVariant::Ghost)
                        .leading_with(|c| icon(&icons::SHIELD, 16.).color(c))
                        .on_press(extensions::open_extensions)
                        .build(k)
                        .help(t("Agent permissions for this window"))
                        .key("activity/permissions"),
                ),
        )
        .child(el().h(1.).w_full().fill(k.c.border_base));
    if !served(s) {
        body = body
            .child(
                text(t("This document is unavailable to agents. Check the pipe name and reopen the document."))
                    .font(k.ty.ui)
                    .color(k.c.text_base)
                    .wrap()
                    .px(12.)
                    .pt(12.),
            )
            .child(pipe_name(s));
    } else if canvas::others(s).next().is_none() {
        return body.child(
            text(t("No agents connected. Connect an external client to work on this design, or open Chat to message a provider in Ink."))
                .font(k.ty.ui)
                .color(k.c.text_muted)
                .wrap()
                .px(12.)
                .py(12.),
        );
    }
    body.child(
        k.scroll_bar(
            people
                .key("connected-agents")
                .py(6.)
                .max_h(171.)
                .scroll(ScrollSpec::default()),
        ),
    )
}

fn pipe_name(s: &Ink) -> El {
    let k = &*kit();
    row()
        .px(12.)
        .py(8.)
        .gap(6.)
        .child(text(t("Pipe")).font(k.ty.small).color(k.c.text_muted))
        .child(
            text(s.pipe.as_str())
                .font(k.ty.mono)
                .color(k.c.text_base)
                .min_w(0.)
                .truncate()
                .selectable(true),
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
    let symbol = if notice.error {
        &icons::ALERT
    } else {
        &icons::CHECK
    };
    let mut words = col().max_w(420.).min_w(0.).shrink().child(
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
        .fill(k.c.layer_01)
        .border(0., k.c.border_base)
        .min_h(36.)
        .pl(12.)
        .pr(8.)
        .py(4.)
        .gap(8.)
        .items_center()
        .role(if notice.error { "alert" } else { "status" })
        .child(icon(symbol, 16.).color(k.c.text_base))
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
                        s.commit(retry.revision, &retry.label, retry.commands);
                    }
                })
                .build(k),
        );
    }
    if let Some((start, name)) = notice.watch.clone() {
        out = out.child(
            Button::new(t("Watch"))
                .on_press(move |s: &mut Ink, tx: &mut Tx| {
                    crate::prototype::watch(s, tx, &start, &name);
                })
                .build(k),
        );
    }
    if let Some(offer) = notice.offer {
        let label = match offer {
            Offer::Undo(_) => "Undo",
            Offer::Directions => "Show",
            Offer::News => "What’s new",
            Offer::CrashReport => "Show report",
        };
        out = out.child(
            Button::new(t(label))
                .variant(ButtonVariant::Ghost)
                .on_press(move |s: &mut Ink, tx: &mut Tx| {
                    s.notice = None;
                    match offer {
                        Offer::Undo(revision) => s.undo(Some(revision)),
                        Offer::Directions => requests::directions::show(s),
                        Offer::News => settings::open(s, Panel::Settings(Section::News), tx),
                        Offer::CrashReport => crate::crash::reveal(s, tx),
                    }
                })
                .build(k)
                .key("notice/offer"),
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
    let cancel = crate::widgets::soft_button(t("Cancel"))
        .on_press(dismiss)
        .build(k)
        .key("confirm/cancel");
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
            .width(space::DIALOG_MEDIUM)
            .fit()
            .body_scrollable(true)
            .child(
                col().w_full().px(16.).pb(16.).child(
                    text(notes.join("\n"))
                        .font(k.ty.ui_medium)
                        .color(k.c.text_base)
                        .wrap(),
                ),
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
            if open.len() == 1 {
                t(LOSES).to_owned()
            } else {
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
                )
            },
            Some(t("Discard")),
            if open.len() == 1 {
                t("Save")
            } else {
                t("Save all")
            },
        ),
        Confirm::DeleteDraft { name, .. } => (
            tf("Delete {0}?", &[name]),
            t("This permanently deletes the draft from this computer. Its checkpoints stay on Home.").to_owned(),
            None,
            t("Delete draft"),
        ),
        Confirm::DeleteCheckpoint { name, .. } => (
            tf("Delete checkpoint “{0}”?", &[name]),
            t("This can’t be undone. The original design and restored drafts stay as they are.").to_owned(),
            None,
            t("Delete checkpoint"),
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
    let mut footer = row().w_full().gap(space::LABEL);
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
                .key("confirm/discard")
        }))
        .child(el().grow(1.))
        .child(cancel);
    let variant = if destroys {
        ButtonVariant::Danger
    } else {
        ButtonVariant::Contrast
    };
    let act = Button::new(act)
        .variant(variant)
        .skin_with(|skin| skin.sheen(None))
        .on_press(accept)
        .build(&crate::theme::action_kit(variant));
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
        .width(space::DIALOG_SMALL)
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
        Some(Confirm::DeleteCheckpoint { id, .. }) => tabs_home::checkpoints::delete(s, id),
        Some(Confirm::DiscardRecovery { id, .. }) => tabs_home::discard_recovery(s, id),
        Some(Confirm::Overwrite(change)) => files::overwrite(s, change),
        Some(Confirm::LoadImages(pending)) => appearance::load_pending(s, pending),
        other => s.confirm = other,
    }
}

/// Trouble with the file on disk, for as long as it lasts, with what can be done about it.
fn disk(s: &Ink, width: f32) -> Option<El> {
    let k = &*kit();
    let status = tabs::status(s)?;
    let bar = |lead: El, title: &str, detail: &str, buttons: Vec<El>| {
        surface(row().key("disk"))
            .max_w(width)
            .px(16.)
            .py(8.)
            .gap(12.)
            .items_center()
            .role("alert")
            .child(lead)
            .child(
                col()
                    .max_w(420.)
                    .min_w(0.)
                    .shrink()
                    .child(text(title).font(k.ty.ui_medium).color(k.c.text_base).wrap())
                    .child(text(detail).font(k.ty.small).color(k.c.text_muted).wrap()),
            )
            .child(row().gap(4.).shrink_by(0.).children(buttons))
    };
    let Some(change) = &status.external else {
        if let Some(revision) = status.upgrade {
            let title = t("Custom columns need Ink v2");
            let warning = t("Older versions of Ink can’t open the upgraded file.");
            let failed = status
                .error
                .as_ref()
                .map(|error| format!("{warning} {error}"));
            let detail = failed.as_deref().unwrap_or(warning);
            let buttons = vec![
                Button::new(t("Save as…"))
                    .control_size(ControlSize::Large)
                    .on_press(|s: &mut Ink, tx: &mut rune::Tx| files::save_as(s, tx, |_, _| {}))
                    .build(k)
                    .min_w(88.)
                    .key("grid/save-as"),
                Button::new(t("Save as v2"))
                    .control_size(ControlSize::Large)
                    .on_press(move |s: &mut Ink| files::upgrade(s, revision))
                    .build(k)
                    .min_w(102.)
                    .key(ink_agent::operations::Operation::UpgradeGrid.id()),
            ];
            let compact = width < space::DIALOG_MEDIUM;
            let notice = if compact {
                col().w(width.min(240.)).gap(space::ROW)
            } else {
                row()
                    .w(width.min(584.))
                    .min_h(54.)
                    .gap(space::FIELD)
                    .items_center()
                    .child(dot(k.c.text_muted, 7.))
            };
            let message = col()
                .child(
                    text(title)
                        .font(k.ty.ui_medium.lh(18.))
                        .color(k.c.text_base)
                        .wrap(),
                )
                .child(text(detail).font(k.ty.small).color(k.c.text_muted).wrap());
            return Some(
                surface(notice.key("disk"))
                    .px(space::EDGE)
                    .py(space::ROW)
                    .role("alert")
                    .child(if compact {
                        message.w_full().min_h(58.)
                    } else {
                        message.min_w(0.).grow(1.)
                    })
                    .child(row().gap(space::TIGHT).shrink_by(0.).children(buttons)),
            );
        }
        let error = status.error.as_ref()?;
        let mut buttons = vec![];
        if s.owner.path().is_some() && !s.saving {
            buttons.push(
                Button::new(t("Try again"))
                    .variant(ButtonVariant::Ghost)
                    .on_press(|s: &mut Ink, tx: &mut rune::Tx| files::save(s, tx, |_, _| {}))
                    .build(k),
            );
        }
        buttons.push(
            Button::new(t("Save as…"))
                .on_press(|s: &mut Ink, tx: &mut rune::Tx| files::save_as(s, tx, |_, _| {}))
                .build(k),
        );
        return Some(bar(
            dot(k.c.danger.icon, 7.),
            t("Your latest edits aren’t on disk yet"),
            t(error),
            buttons,
        ));
    };
    let save_as = Button::new(t("Save as…"))
        .variant(ButtonVariant::Ghost)
        .on_press(|s: &mut Ink, tx: &mut rune::Tx| files::save_as(s, tx, |_, _| {}))
        .build(k);
    let change = change.clone();
    if status.upgrade.is_some() {
        let mut actions = vec![save_as];
        if !change.missing {
            actions.push(Button::new(t("Reload")).on_press(files::reload).build(k));
        }
        return Some(bar(
            dot(k.c.danger.icon, 7.),
            t("The file changed outside Ink"),
            t(
                "Save a separate v2 file to keep your custom columns. Older versions of Ink can’t open it.",
            ),
            actions,
        ));
    }
    if change.missing {
        let again = Button::new(t("Save it again"))
            .on_press(move |s: &mut Ink| files::overwrite(s, change.clone()))
            .build(k);
        return Some(bar(
            brand::picture(brand::Art::FileGone, DISK_ART)
                .ml(-31.)
                .mr(-28.),
            t("The file is gone"),
            t("It was moved or deleted outside Ink. Your design is still open here."),
            vec![save_as, again],
        ));
    }
    let replace = Button::new(t("Replace…"))
        .variant(ButtonVariant::Ghost)
        .on_press(move |s: &mut Ink| s.confirm = Some(Confirm::Overwrite(change.clone())))
        .build(k);
    let reload = Button::new(t("Reload")).on_press(files::reload).build(k);
    Some(bar(
        brand::picture(brand::Art::FileChanged, DISK_ART)
            .ml(-22.)
            .mr(-20.),
        t("The file changed outside Ink"),
        t("Reload it, or keep your version by saving it elsewhere or replacing the file."),
        vec![save_as, replace, reload],
    ))
}
