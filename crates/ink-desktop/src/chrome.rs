//! The floating bars, menus, activity, messages and dialogs around the canvas.

use rune::{Cx, El, Key, ScrollSpec, TextEdit, Tx, col, el, icon, row, text};
use rune_kit::{
    Button, ButtonVariant, ControlSize, Dialog, Menu, MenuItem, Placement, Popover, TextInput,
};
use serde_json::json;

use crate::{
    appearance, brand, canvas, design, extensions, files, icons, layers, onboarding, requests,
    settings::{self, Action, t, tf, tn},
    state::{Confirm, HUMAN, Ink, Open, patch},
    tabs, tabs_home, tabs_pages,
    theme::{ink, kit, menu_kit},
    updates,
    widgets::{avatar, bar, dot, is_tight, mini, separator, surface, tool_button},
};

pub const TITLEBAR: f32 = 56.;
const ZOOM_BAR: f32 = 114.;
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
        let messages = bottom([0.; 2], gutter).children(notice(s));
        return finish(s, setup.child(messages), layer);
    }
    // Otherwise a control that goes away hands the keyboard to the nearest text field.
    cx.no_focus_rescue();
    if !s.at_home && !settings::is_open(s) {
        crate::chat::build(s, &mut layer);
    }
    tabs::tab_menu(s, &mut layer);
    let strip = tabs::strip(
        s,
        cx,
        document_menu(s, &mut layer),
        status_bar(s, &mut layer),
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
            .child(strip)
            .child(bottom([0.; 2], gutter).children(notice(s)));
        return finish(s, base, layer);
    }

    let panels = panel_top();
    let mut base = base.child(canvas_region(s)).child(strip);
    if s.layers_open {
        base = base.child(layers::panel(s).pin(Some(gutter), Some(panels), None, None));
    } else {
        base = base.child(
            bar("page-bar")
                .h(38.)
                .px(5.)
                .child(
                    tool_button(
                        "toggle-layers",
                        &icons::PANEL_LEFT,
                        "Layers",
                        &[],
                        false,
                        |s, _| settings::toggle_layers(s),
                    )
                    .size(28., 28.),
                )
                .child(separator())
                .child(tabs_pages::button(s).max_w(130.))
                .pin(Some(gutter), Some(panels), None, None),
        );
    }
    if !extensions::drawer_open(s) {
        if s.inspector_open {
            let panel = if requests::review_open(s) {
                requests::review_panel(s)
            } else {
                crate::inspector::panel(s, &mut layer)
            };
            base = base.child(panel.pin(None, Some(panels), Some(gutter), None));
        } else {
            base = base.child(
                bar("inspector-bar")
                    .h(38.)
                    .px(5.)
                    .child(
                        tool_button(
                            "toggle-inspector",
                            &icons::PANEL_RIGHT,
                            "Inspector",
                            &[],
                            false,
                            |s, _| settings::toggle_inspector(s),
                        )
                        .size(28., 28.),
                    )
                    .pin(None, Some(panels), Some(gutter), None),
            );
        }
    }
    base = base.children(crate::prototype::posing::banner(s));
    // Under the tools and messages, which have to stay in reach.
    base = base.children(crate::prototype::panel(s, &mut layer));
    let [left, _, right, _] = s.insets();
    let room = s.view.size[0] - left - right;
    // The toolbar grows to the right, so its tools stay put when one of the extra ones is in use.
    let rest = settings::toolbar::WIDTH + ZOOM_BAR;
    let grown = settings::toolbar::width(s) - settings::toolbar::WIDTH;
    let (left, right, gap) = if wide_dock(s) {
        (left, right, ((room - rest) / 2. - 100.).clamp(16., 51.))
    } else {
        (gutter, gutter, 16.)
    };
    let dock = row()
        .key("dock")
        .pin(Some(left), None, Some(right), Some(gutter + 8.))
        .items_center()
        .justify_center()
        .pl(if wide_dock(s) {
            (room - rest - grown - gap).clamp(0., ZOOM_BAR + gap + grown)
        } else {
            grown
        })
        .gap(gap)
        .child(settings::toolbar::tools(s, &mut layer))
        .child(zoom_bar(s, &mut layer));
    base = base.child(dock);
    base = base.child(
        bottom([left, right], gutter * 2. + ink.bar_height + 8.)
            .children(disk(s, s.view.size[0] - left - right))
            .children(appearance::changed_images(s))
            .children(design::manager::is_closed(s).then(|| notice(s)).flatten()),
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

fn finish(s: &Ink, base: El, mut layer: Vec<El>) -> El {
    if s.confirm.is_some() {
        layer.clear();
        confirm(s, &mut layer);
    } else {
        extensions::overlay(s, &mut layer);
        if !design::manager::is_closed(s) {
            let notice = notice(s).map(|notice| notice.modal_exempt(true));
            layer.push(bottom([0.; 2], ink().gutter).children(notice));
        }
    }
    crate::voice::indicator(s, &mut layer);
    rune_kit::root(base, layer)
}

fn document_menu(s: &Ink, layer: &mut Vec<El>) -> El {
    let k = &*kit();
    let open = s.open == Some(Open::Main);
    let brand = k
        .overlay_state(row().key("brand"), rune_kit::State::Rest, open, true)
        .h(36.)
        .px(6.)
        .gap(6.)
        .items_center()
        .radius(k.radius.md)
        .role("button")
        .label(t("Menu"))
        .child(brand::document_mark(s, 24.).mr(2.))
        .children((s.view.size[0] >= 1000. || s.at_home).then(|| {
            text("Ink")
                .font(rune::TextStyle::new(19., 710.).tracking(-0.7))
                .color(k.c.text_base)
        }))
        .child(icon(&icons::CHEVRON_DOWN, 14.).color(k.c.icon_muted));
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

    menu.build(&menu_kit(), layer)
}

pub fn panel_top() -> f32 {
    TITLEBAR + ink().gutter + 2.
}

/// Leave room for the tool and zoom bars between the side panels.
pub fn wide_dock(s: &Ink) -> bool {
    let [left, _, right, _] = s.insets();
    s.view.size[0] - left - right >= settings::toolbar::WIDTH + ZOOM_BAR + 62.
}

pub fn show_design(s: &mut Ink) {
    extensions::close_drawer(s);
    requests::set_review(s, false);
}

pub fn show_requests(s: &mut Ink, tx: &mut Tx) {
    if !s.finish_drafts() {
        return;
    }
    extensions::close_drawer(s);
    s.inspector_open = true;
    requests::set_review(s, true);
    tx.blur();
}

pub fn panel_tabs(s: &Ink) -> El {
    let k = &*kit();
    let history = extensions::history_open(s);
    let review = requests::review_open(s);
    let compact = is_tight();
    let mut tabs = row().gap(if compact {
        0.
    } else if settings::inspector_width() < 292. {
        8.
    } else {
        16.
    });
    let choices: [(&str, &str, bool, fn(&mut Ink, &mut Tx)); 3] = [
        ("design-tab", "Design", !history && !review, |s, tx| {
            show_design(s);
            s.inspector_open = true;
            tx.blur();
        }),
        ("requests-tab", "Requests", review, show_requests),
        ("history-tab", "History", history, extensions::open_history),
    ];
    for (key, title, active, press) in choices {
        let mut tab = crate::widgets::panel_tab(t(title), active, compact, None)
            .key(key)
            .on_press(move |s: &mut Ink, tx: &mut Tx| {
                if !active {
                    press(s, tx);
                }
            });
        if key == "requests-tab" && !compact && requests::review_count(s) > 0 {
            tab = tab.child(dot(k.c.bg_accent, 6.));
        }
        let mut slot = row()
            .h(crate::widgets::PANEL_HEADER)
            .items_center()
            .min_w(0.)
            .shrink()
            .child(tab);
        if active {
            let inset = crate::widgets::panel_tab_inset(compact);
            slot = slot.child(
                el().pin(Some(inset), None, Some(inset), Some(0.))
                    .h(2.)
                    .fill(k.c.bg_accent),
            );
        }
        tabs = tabs.child(slot);
    }
    let toggle = mini(
        "toggle-inspector".into(),
        &icons::PANEL_RIGHT,
        "Show or hide the inspector",
        |s, _| settings::toggle_inspector(s),
    );
    crate::widgets::panel_header(tabs, Some(toggle), compact)
}

fn status_bar(s: &Ink, layer: &mut Vec<El>) -> El {
    let k = &*kit();
    if s.at_home {
        return row()
            .items_center()
            .gap(16.)
            .child(
                tool_button(
                    "home-settings",
                    &icons::SETTINGS,
                    "Preferences…",
                    &[],
                    false,
                    |s, tx| settings::open(s, settings::Panel::Preferences, tx),
                )
                .size(32., 32.),
            )
            .child(separator().h(24.).ml(0.).mr(3.));
    }
    let compact = s.view.size[0] < 1080.;
    let agents = canvas::others(s).count();
    let (indicator, label) = match &s.following {
        Some(session) => {
            let who = name(s, session);
            (
                avatar(s, session, who).size(23., 23.).radius(12.),
                tf("Following {0}", &[who]),
            )
        }
        None => {
            let served = served(s);
            let (light, label) = match (served, agents) {
                (false, _) => (k.c.danger.icon, t("Agents can’t connect").to_owned()),
                (true, 0) => (k.c.text_faint, t("No agents").to_owned()),
                (true, n) => (ink().live, tn(n, "{0} agent", "{0} agents")),
            };
            if served && agents > 0 {
                let people = canvas::others(s)
                    .take(if compact { 1 } else { 3 })
                    .map(|p| avatar(s, &p.session, &p.name).size(23., 23.).radius(12.));
                (
                    row().gap(3.).children(people),
                    if agents <= 3 && !compact {
                        t("Agents").to_string()
                    } else {
                        label
                    },
                )
            } else {
                (dot(light, 7.), label)
            }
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
        .h(32.)
        .max_w(if compact { 160. } else { 210. })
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
                .font(ink().tab_label)
                .color(k.c.text_base)
                .truncate()
                .help_when_truncated(label),
        )
        .children((!compact).then(|| icon(&icons::CHEVRON_DOWN, 13.).color(k.c.icon_muted)));
    let activity = if agents == 0 {
        let mut menu = Menu::new("activity")
            .label(t("Activity"))
            .open(open)
            .placement(Placement::BottomEnd)
            .gutter(18.)
            .min_width(208.)
            .trigger(trigger)
            .on_close(|s: &mut Ink| s.open = None);
        if open {
            menu = agent_menu(s, menu);
        }
        menu.build(&menu_kit(), layer)
    } else {
        let mut popover = Popover::new("activity")
            .label(t("Activity"))
            .open(open)
            .placement(Placement::BottomEnd)
            .gutter(18.)
            .width(450.)
            .padding(0.)
            .trigger(trigger)
            .on_close(|s: &mut Ink| s.open = None);
        if open {
            popover = popover.child(activity_list(s));
        }
        popover.build(k, layer)
    };

    let count = requests::review_count(s);
    let review = if !compact {
        let title = if count > 0 {
            tf("Review {0}", &[&count.to_string()])
        } else {
            t("Requests").to_owned()
        };
        let mut button = Button::new(title).control_size(ControlSize::Large);
        if count > 0 {
            let fill = k.c.bg_accent;
            let fg = rune_kit::legible_on_all(k.c.submit_fg, &[fill], 4.5);
            button = button
                .variant(ButtonVariant::Contrast)
                .skin_with(move |skin| {
                    skin.fill(fill).icon(fg).ink(fg).sheen(None).shadows(vec![])
                });
        }
        button
            .leading_with(|c| icon(&icons::INBOX, 16.).color(c))
            .on_press(show_requests)
            .build(k)
            .key("review")
            .min_w(113.)
            .h(32.)
    } else {
        let button = tool_button(
            "review",
            &icons::INBOX,
            "Requests",
            &[],
            requests::review_open(s),
            show_requests,
        )
        .size(32., 32.);
        if count > 0 {
            button.child(dot(k.c.bg_accent, 7.).pin(None, Some(5.), Some(5.), None))
        } else {
            button
        }
    };
    let export = Action::find("export").unwrap();
    let export_button = if compact {
        tool_button(
            "export",
            &icons::EXPORT,
            export.title,
            &export.caps(),
            false,
            move |s, tx| export.perform(s, tx),
        )
        .size(32., 32.)
    } else {
        Button::new(t("Export"))
            .control_size(ControlSize::Large)
            .variant(ButtonVariant::Neutral)
            .leading_with(|c| icon(&icons::EXPORT, 15.).color(c))
            .on_press(move |s: &mut Ink, tx: &mut Tx| export.perform(s, tx))
            .build(k)
            .key("export")
            .min_w(91.)
            .h(32.)
            .help(t(export.title))
            .help_keys(export.caps())
    };
    row()
        .key("status")
        .gap(if compact { 3. } else { 10. })
        .items_center()
        .child(activity.shrink())
        .child(review)
        .child(separator().h(24.).mx(if compact { 3. } else { 0. }))
        .child(extensions::history_button(s).size(32., 32.))
        .child(export_button)
        .child(separator().h(24.).ml(if compact { 2. } else { 6. }).mr(4.))
}

fn zoom_bar(s: &Ink, layer: &mut Vec<El>) -> El {
    let k = &*kit();
    let zoom = s.open == Some(Open::Zoom);
    let percent = k
        .overlay_state(row().key("zoom"), rune_kit::State::Rest, zoom, true)
        .h(28.)
        .w(72.)
        .px(6.)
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
        )
        .child(icon(&icons::CHEVRON_DOWN, 12.).color(k.c.icon_muted));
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

    bar("zoom-bar")
        .w(ZOOM_BAR)
        .h(38.)
        .px(5.)
        .justify_center()
        .child(
            mini("fit-all".into(), &icons::FIT, "Fit everything", |s, _| {
                s.zoom_to(None, 1.)
            })
            .size(28., 28.)
            .help_above()
            .help_keys(["Shift", "1"]),
        )
        .child(menu.build(&menu_kit(), layer))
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

fn agent_menu(s: &Ink, mut menu: Menu) -> Menu {
    if served(s) {
        menu = menu.group_label(t("Ready for connections"));
    } else {
        let k = &*menu_kit();
        let detail = t(
            "This document is unavailable to agents. Check the pipe name and reopen the document.",
        );
        let warning = col()
            .px(12.)
            .pt(8.)
            .gap(4.)
            .child(
                text(t("Agents can’t connect"))
                    .font(k.ty.ui_medium)
                    .color(k.c.text_base),
            )
            .child(text(detail).font(k.ty.ui).color(k.c.text_muted).wrap());
        menu = menu
            .min_width(288.)
            .max_width(288.)
            .custom(warning)
            .custom(pipe_name(s))
            .separator();
    }
    let action = |id, label, key, glyph| {
        Action::find(id)
            .unwrap()
            .menu_item(label)
            .key(key)
            .icon(glyph)
    };
    menu = menu.item(action(
        "agent-setup",
        "Connect an agent",
        "activity/connect",
        &icons::PLUS,
    ));
    if !s.at_home {
        menu = menu.item(action(
            "agent-chat",
            "Chat",
            "activity/chat",
            &icons::MESSAGE,
        ));
    }
    menu.item(action(
        "extensions",
        "Permissions",
        "activity/permissions",
        &icons::SHIELD,
    ))
}

fn activity_list(s: &Ink) -> El {
    let k = &*kit();
    let show_client = settings::prefs().show_client;
    let mut people = col().w_full();
    for other in canvas::others(s) {
        let following = s.following.as_ref() == Some(&other.session);
        let session = other.session.clone();
        let target = session.clone();
        let (permission, next, change) = match s.access.level(&session) {
            ink_agent::Level::Edit => (
                "Can edit",
                ink_agent::Level::Review,
                "Switch to comments only",
            ),
            ink_agent::Level::Review => (
                "Comments only",
                ink_agent::Level::Edit,
                "Let this agent edit",
            ),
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
        let detail = match s
            .server
            .as_ref()
            .and_then(|server| server.client_name(&session))
        {
            Some(client) if show_client && client != other.name => format!("{client} · {on}"),
            _ => on,
        };
        people = people.child(
            row()
                .key(format!("person/{session}"))
                .h(38.)
                .px(12.)
                .gap(9.)
                .items_center()
                .child(avatar(s, &other.session, &other.name))
                .child(agent_label(s, &session, &other.name, detail))
                .child(
                    Button::new(t(permission))
                        .variant(ButtonVariant::Neutral)
                        .on_press(move |s: &mut Ink| s.access.set_level(&target, next))
                        .build(k)
                        .help(t(change)),
                )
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
        );
    }
    let body = col()
        .w_full()
        .child(
            row().px(12.).pt(12.).pb(5.).child(
                text(t("Connected"))
                    .font(k.ty.small_medium)
                    .color(k.c.text_muted),
            ),
        )
        .child(
            col().w_full().pb(8.).child(
                k.scroll_bar(
                    people
                        .key("connected-agents")
                        .max_h(171.)
                        .scroll(ScrollSpec::default()),
                ),
            ),
        );
    let body = body.child(
        row()
            .w_full()
            .px(12.)
            .pb(10.)
            .items_center()
            .gap(4.)
            .children((!s.at_home).then(|| {
                Button::new(t("Chat"))
                    .variant(ButtonVariant::Contrast)
                    .on_press(crate::chat::open)
                    .build(k)
                    .key("activity/chat")
            }))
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
    if served(s) {
        return body;
    }
    body.child(el().h(1.).w_full().fill(k.c.border_base))
        .child(pipe_name(s))
}

fn pipe_name(s: &Ink) -> El {
    let k = &*kit();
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
                .variant(ButtonVariant::Neutral)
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
fn disk(s: &Ink, width: f32) -> Option<El> {
    let k = &*kit();
    let status = tabs::status(s)?;
    let bar = |lead: El, title: &str, detail: &str, buttons: Vec<El>| {
        surface(row().key("disk"))
            .max_w(width)
            .px(14.)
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
