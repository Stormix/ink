use crate::{
    icons::{self, icon},
    settings::back,
    theme::weighted,
    widgets,
};
use ink_agent::Level;
use ink_connect::{Kind, Plan, State, Status};
use rune::{Align, El, Orientation, ScrollSpec, Tx, col, el, row, text};
use rune_kit::{
    Button, ButtonVariant, SegmentedControl, Select, SelectAppearance, SelectOption, TextInput,
};

use super::{CLIENTS, Client, Ink, Setup, choose, copy, files, ink, kit, locate, t, tf};

const GUIDE: &str = "https://github.com/Stormix/ink/blob/main/docs/agents.md#connect-a-harness";
const DETAILS: &str = "connect/details";
const PREVIEW: &str = "connect/preview";

fn condition(state: &State) -> &'static str {
    match state {
        State::NotInstalled => "Not found",
        State::NotConnected => "Not connected",
        State::Connected => "Connected",
        State::Outdated => "Outdated",
        State::Edited => "Changed outside Ink",
        State::Unreadable(_) => "Unreadable file",
    }
}

pub(super) fn page(s: &Ink, popups: &mut Vec<El>) -> El {
    let k = &*kit();
    let (width, _) = rune::memo::window_size().unwrap_or_default();
    let compact = width < 960.;
    let title = t("Connect an agent");
    let arrow = widgets::mini(
        "connect/close".into(),
        &icons::CHEVRON_LEFT,
        "Back",
        |s, _| back(s),
    )
    .size(28., 28.);
    let guide = Button::new(t("Connection guide"))
        .variant(ButtonVariant::GhostMuted)
        .on_press(|s: &mut Ink, tx: &mut Tx| {
            if tx.open_url(GUIDE).is_err() {
                s.ext.settings.connection.error = Some(
                    t("Ink couldn’t open the connection guide. Check your browser and try again.")
                        .into(),
                );
            }
        })
        .build(k)
        .key("connect/guide")
        .role("link")
        .press_on_return()
        .size(148., 26.);
    let details = details(s, compact);
    let scroll = col()
        .key("connect/body")
        .grow(1.)
        .min_h(0.)
        .min_w(0.)
        .scroll(ScrollSpec::default())
        .scroll_margin(16.)
        .px(if compact { 20. } else { 52. })
        .pt(if compact { 12. } else { 64. })
        .pb(28.)
        .child(details);
    let [leading, trailing] = s.window_controls.get();
    let content = if compact {
        col()
            .child(
                row()
                    .h(44.)
                    .shrink_by(0.)
                    .items_center()
                    .gap(12.)
                    .pl(leading + 8.)
                    .pr(trailing)
                    .fill(k.c.bg_base)
                    .child(arrow)
                    .child(compact_picker(s, popups))
                    .child(guide)
                    .child(el().grow(1.).h_full().hit().window_drag()),
            )
            .child(k.scroll_bar(scroll.w_full()))
    } else {
        let sidebar = col()
            .w(264.)
            .h_full()
            .shrink_by(0.)
            .px(8.)
            .pb(34.)
            .fill(k.c.bg_base)
            .child(el().h(40.).hit().window_drag())
            .child(
                row()
                    .items_center()
                    .pl(2.)
                    .gap(6.)
                    .child(arrow)
                    .child(text(title).font(ink().panel_title)),
            )
            .child(
                k.scroll_bar(
                    sidebar(s)
                        .mt(28.)
                        .min_h(0.)
                        .grow(1.)
                        .scroll(ScrollSpec::default()),
                ),
            )
            .child(guide.ml(4.).mt(12.));
        row()
            .child(sidebar)
            .child(k.scroll_bar(scroll.h_full()))
            .child(
                el().pin(Some(264.), Some(0.), Some(trailing), None)
                    .h(40.)
                    .hit()
                    .window_drag(),
            )
    };
    content
        .key("agent-setup-dialog")
        .pin(Some(0.), Some(0.), Some(0.), Some(0.))
        .role("dialog")
        .label(title)
        .modal(true, back)
        .fill(k.c.layer_01)
        .color(k.c.text_base)
        .font(k.ty.ui)
}

fn sidebar(s: &Ink) -> El {
    let k = &*kit();
    let setup = &s.ext.settings.connection;
    col()
        .key("connect/client")
        .w_full()
        .gap(2.)
        .role("tablist")
        .orientation(Orientation::Vertical)
        .label(t("MCP client"))
        .focus_group()
        .focus_follows()
        .children(CLIENTS.iter().enumerate().map(|(index, &client)| {
            let on = client == setup.client;
            let words = match setup.status(client) {
                Some(status) => condition(&status.state),
                None if client.file().is_some() => "Unavailable",
                None => "Manual setup",
            };
            let item = row()
                .key(format!("connect/client/{index}"))
                .role("tab")
                .label(client.name())
                .controls(DETAILS)
                .focusable(true)
                .focus_selected(on)
                .focus_ring(1., -1., k.c.border_focus)
                .w_full()
                .shrink_by(0.)
                .h(48.)
                .px(12.)
                .items_center();
            let item = if on { item.fill(ink().row) } else { item };
            k.interactive(item)
                .keyboard_focus_only()
                .press_on_return()
                .on_press(move |s: &mut Ink| choose(s, client))
                .description(t(words))
                .child(
                    col()
                        .grow(1.)
                        .min_w(0.)
                        .gap(3.)
                        .child(
                            text(client.name())
                                .font(if on { weighted(k.ty.ui, 500.) } else { k.ty.ui })
                                .truncate(),
                        )
                        .child(
                            text(t(words))
                                .font(k.ty.ui)
                                .color(k.c.text_muted)
                                .truncate(),
                        ),
                )
                .children(on.then(|| icon(&icons::CHEVRON_RIGHT, 12.).color(k.c.icon_muted)))
        }))
}

fn compact_picker(s: &Ink, popups: &mut Vec<El>) -> El {
    let names: Vec<String> = (0..CLIENTS.len()).map(|index| index.to_string()).collect();
    let options = CLIENTS
        .iter()
        .zip(&names)
        .map(|(client, id)| SelectOption::new(id.as_str(), client.name()));
    let current = CLIENTS
        .iter()
        .position(|c| *c == s.ext.settings.connection.client);
    Select::options("connect/client", options)
        .label(t("MCP client"))
        .appearance(SelectAppearance::Field)
        .width(210.)
        .menu_min_width(210.)
        .press_on_return(true)
        .current(current.map(|index| names[index].as_str()))
        .open_state(&s.ext.settings.connection.menu, |s: &mut Ink| {
            &mut s.ext.settings.connection.menu
        })
        .on_choose(|s: &mut Ink, id, _| {
            if let Some(client) = id.parse().ok().and_then(|index: usize| CLIENTS.get(index)) {
                choose(s, *client);
            }
        })
        .build(&crate::theme::menu_kit(), popups)
}

fn details(s: &Ink, compact: bool) -> El {
    let k = &*kit();
    let setup = &s.ext.settings.connection;
    let client = setup.client;
    let name = client.name();
    let (heading, section) = match (&setup.adapter, setup.status(client)) {
        (None, _) => (name.to_owned(), missing_adapter()),
        (Some(_), Some(found)) if !setup.expanded => file_setup(s, found, compact),
        (Some(path), _) => {
            let title = if client == Client::T3 {
                t("Add Ink to your project").to_owned()
            } else {
                tf("Manual setup for {0}", &[name])
            };
            (title, manual_setup(s, &files::display(path)))
        }
    };
    col()
        .key(DETAILS)
        .role("tabpanel")
        .label(name)
        .w_full()
        .max_w(960.)
        .shrink_by(0.)
        .child(text(heading).key("connect/heading")
            .font(if compact { ink().panel_title } else { ink().display }).wrap())
        .child(text(t("A connected client can read open designs and may send their contents to its model provider."))
            .key("connect/privacy")
            .font(if compact { k.ty.ui } else { ink().reading })
            .color(k.c.text_muted).wrap().mt(if compact { 6. } else { 15. }))
        .child(default_access(s, "connect/access")
            .key("connect/access-section").mt(if compact { 12. } else { 37. }))
        .child(section.w_full().mt(if compact { 14. } else { 40. }).key("connect/setup"))
        .children(setup.error.as_ref().map(|message| alert(message).mt(12.)))
}

pub(crate) fn default_access(s: &Ink, key: &'static str) -> El {
    let k = &*kit();
    let label = t("Default access for agents");
    let (width, hint) = if key == "permissions/access" {
        (196., "Per-design choices still apply.")
    } else {
        (188., "Applies to new agents in this window.")
    };
    let control = SegmentedControl::new(
        &[t("Review"), t("Edit")],
        Some(usize::from(s.access.usual_level() == Level::Edit)),
    )
    .key(key)
    .label(label)
    .segment_size(width / 2., 28.)
    .width(Some(width))
    .on_pick(|s: &mut Ink, index, _| {
        s.access.set_usual_level(if index == 0 {
            Level::Review
        } else {
            Level::Edit
        });
    })
    .build(k);
    row()
        .w_full()
        .gap(12.)
        .items_center()
        .flex_wrap()
        .child(
            col()
                .grow(1.)
                .min_w(128.)
                .gap(2.)
                .child(strong(label))
                .child(detail(t(hint))),
        )
        .child(control)
}

fn strong(words: &str) -> El {
    text(words).font(weighted(kit().ty.ui, 500.)).wrap()
}

fn detail(words: &str) -> El {
    text(words)
        .font(kit().ty.ui)
        .color(kit().c.text_muted)
        .wrap()
}

fn alert(words: &str) -> El {
    row()
        .w_full()
        .gap(8.)
        .items_start()
        .role("alert")
        .child(
            icon(&icons::ALERT, 16.)
                .color(kit().c.icon_muted)
                .shrink_by(0.),
        )
        .child(detail(words).grow(1.).min_w(0.))
}

fn missing_adapter() -> El {
    let name = format!("ink-mcp{}", std::env::consts::EXE_SUFFIX);
    col()
        .child(text(t("Ink couldn’t find ink-mcp")).font(ink().panel_title))
        .child(
            detail(&tf(
                "Locate {0} beside the editor or select it from your Ink build.",
                &[&name],
            ))
            .mt(16.),
        )
        .child(
            Button::new(t("Locate ink-mcp"))
                .variant(ButtonVariant::Contrast)
                .on_press(locate)
                .build(&kit())
                .key("connect/locate")
                .press_on_return()
                .size(148., 26.)
                .mt(32.),
        )
}

fn manual_setup(s: &Ink, path: &str) -> El {
    let k = &*kit();
    let setup = &s.ext.settings.connection;
    let client = setup.client;
    let label = match (setup.copied, client) {
        (true, _) => "Copied",
        (_, Client::T3) => "Copy setup request",
        _ => client.copy_label(),
    };
    col()
        .child(text(client.directions()).font(ink().panel_title).wrap())
        .child(
            detail(t(
                "Start a new session and ask the agent to list your open designs.",
            ))
            .mt(10.),
        )
        .children(setup.expanded.then(|| {
            client
                .snippet(path, &s.pipe)
                .preview(k.ty.mono)
                .key(PREVIEW)
                .px(16.)
                .py(14.)
                .mt(28.)
        }))
        .child(
            row()
                .w_full()
                .items_center()
                .child(
                    Button::new(t(label))
                        .variant(ButtonVariant::Contrast)
                        .on_press(copy)
                        .build(k)
                        .key("connect/copy")
                        .press_on_return()
                        .size(176., 26.),
                )
                .child(el().grow(1.))
                .child(disclosure(setup))
                .mt(26.),
        )
}

fn disclosure(setup: &Setup) -> El {
    let label = match (setup.expanded, setup.client.file()) {
        (true, _) => "Hide preview",
        (false, None) => "Show preview",
        (false, Some(_)) => "Set up by hand",
    };
    Button::new(t(label))
        .variant(ButtonVariant::GhostMuted)
        .on_press(|s: &mut Ink| {
            let state = &mut s.ext.settings.connection;
            state.expanded = !state.expanded;
            state.copied = false;
            state.error = None;
        })
        .build(&kit())
        .key("connect/toggle")
        .press_on_return()
        .expanded(setup.expanded)
        .controls(PREVIEW)
        .size(138., 26.)
}

fn form(s: &mut Ink, change: impl FnOnce(&mut Setup)) {
    let setup = &mut s.ext.settings.connection;
    change(setup);
    setup.failed = None;
    setup.replan(&s.pipe);
}

fn options(setup: &Setup, compact: bool) -> El {
    let k = &*kit();
    let f = &setup.form;
    let toggle = |title: &'static str, hint: &'static str, on: bool, set: fn(&mut Setup, bool)| {
        let control = widgets::switch(on, t(title))
            .on_toggle(move |s: &mut Ink| form(s, |setup| set(setup, !on)))
            .build()
            .key(format!("switch/{title}"))
            .description(t(hint))
            .size(36., 28.)
            .center();
        col()
            .w(0.)
            .grow(1.)
            .min_w(0.)
            .child(
                row()
                    .w_full()
                    .items_start()
                    .child(strong(t(title)).grow(1.).min_w(0.))
                    .child(control),
            )
            .children((!compact).then(|| detail(t(hint))))
    };
    let mut rows = col().w_full().child(
        row()
            .w_full()
            .gap(24.)
            .min_h(if compact { 28. } else { 54. })
            .child(toggle(
                "One tool for each operation",
                "By default, agents use five tools to run programs.",
                f.granular,
                |setup, on| setup.form.granular = on,
            ))
            .child(toggle(
                "Web pages",
                "Open only listed addresses in a browser without your logins.",
                f.web,
                |setup, on| setup.form.web = on,
            )),
    );
    if f.web {
        const BROWSERS: [&str; 2] = ["edge", "chrome"];
        let browser = SegmentedControl::new(
            &["Edge", "Chrome"],
            BROWSERS.iter().position(|name| *name == f.browser),
        )
        .key("connect/browser")
        .label(t("Browser"))
        .segment_size(94., 28.)
        .width(Some(188.))
        .on_pick(|s: &mut Ink, index, _| {
            form(s, |setup| setup.form.browser = BROWSERS[index].into())
        })
        .build(k);
        let label = t("Allowed addresses and folders, separated by commas");
        let allow = TextInput::new(&f.allow)
            .label(label)
            .placeholder("http://localhost:3000, C:\\sites\\demo")
            .width(None)
            .on_edit(|s: &mut Ink| &mut s.ext.settings.connection.form.allow)
            .on_change(|s: &mut Ink, _| form(s, |_| {}))
            .build(k)
            .key("connect/allow");
        rows = rows.child(
            row()
                .w_full()
                .items_start()
                .gap(30.)
                .mt(if compact { 8. } else { 24. })
                .child(browser)
                .child(
                    col()
                        .key("connect/may-open")
                        .min_w(0.)
                        .grow(1.)
                        .gap(6.)
                        .child(allow)
                        .child(detail(label)),
                ),
        );
    }
    rows
}

fn change(plan: &Plan, compact: bool) -> El {
    let k = &*kit();
    let mono = k.ty.mono;
    let ink = ink();
    col()
        .key("connect/change")
        .w_full()
        .py(if compact { 6. } else { 12. })
        .fill(k.c.bg_base)
        .children(plan.lines.iter().map(|line| {
            let (mark, label, color) = match line.kind {
                Kind::Context => ("", t("Stays"), k.c.text_muted),
                Kind::Added => ("+", t("Added"), ink.context.added.fg),
                Kind::Removed => ("−", t("Removed"), ink.context.removed.fg),
            };
            row()
                .w_full()
                .min_h(if compact { 18. } else { 22. })
                .pl(8.)
                .pr(16.)
                .gap(10.)
                .items_start()
                .label(label)
                .child(
                    text(line.number.to_string())
                        .font(mono)
                        .color(k.c.text_muted)
                        .align(Align::End)
                        .min_w(20.)
                        .shrink_by(0.)
                        .a11y_hidden(),
                )
                .child(text(mark).font(mono).color(color).w(8.).shrink_by(0.))
                .child(
                    text(line.text.as_str())
                        .font(mono)
                        .color(color)
                        .grow(1.)
                        .min_w(0.)
                        .wrap()
                        .selectable(true),
                )
        }))
}

fn file_setup(s: &Ink, found: &Status, compact: bool) -> (String, El) {
    let k = &*kit();
    let setup = &s.ext.settings.connection;
    let client = setup.client;
    let name = client.name();
    let unusable = match &found.state {
        State::NotInstalled => {
            let folder = found.file.parent().unwrap_or(&found.file);
            Some((
                tf("{0} wasn’t found", &[name]),
                tf(
                    "Install {0}, then check again. Ink looked in {1}.",
                    &[name, &files::display(folder)],
                ),
            ))
        }
        State::Unreadable(_) => Some((
            t("Ink can’t read the file").to_owned(),
            tf(
                "Check the format and permissions of {0}, then try again.",
                &[&files::display(&found.file)],
            ),
        )),
        _ => None,
    };
    if let Some((heading, words)) = unusable {
        let check = Button::new(t("Check again"))
            .variant(ButtonVariant::Contrast)
            .on_press(|s: &mut Ink| s.ext.settings.connection.look(&s.pipe))
            .build(k)
            .key("connect/check")
            .press_on_return()
            .size(148., 26.);
        return (
            name.to_owned(),
            col()
                .child(text(heading).font(ink().panel_title).wrap())
                .child(detail(&words).key("connect/why").mt(16.))
                .child(
                    row()
                        .gap(12.)
                        .child(check)
                        .child(disclosure(setup))
                        .mt(32.)
                        .key("connect/actions"),
                ),
        );
    }
    let plan = setup.plan.as_ref().and_then(|plan| plan.as_ref().ok());
    let refused = setup.plan.as_ref().and_then(|plan| plan.as_ref().err());
    let pending = plan.is_some_and(Plan::changes);
    let heading = match (&found.state, setup.removing) {
        (_, true) => "Remove Ink from {0}",
        (State::Outdated, _) => "Update Ink in {0}",
        (State::Edited, _) => "Replace the entry in {0}",
        (State::Connected, _) if pending || refused.is_some() => "Update Ink in {0}",
        (State::Connected, _) => "Ink is in {0}",
        _ => "Add Ink to {0}",
    };
    let caption = match (plan, setup.removing, &found.state) {
        (Some(plan), _, _) if plan.deletes_file() => {
            "Ink created this file. Removing the entry will delete the entire file."
        }
        (Some(plan), _, _) if plan.creates_file() => "Ink will create this file.",
        (_, true, _) => "Only the marked lines will be removed.",
        (_, _, State::NotConnected) => "Review the lines Ink will add.",
        (_, _, State::Edited) => {
            "This entry was changed by hand. Replacing it changes only the marked lines."
        }
        (_, _, State::Outdated) => "The current entry starts a different copy of Ink.",
        (_, _, _) if pending || refused.is_some() => "Review the marked changes.",
        _ => client
            .file()
            .map_or("This file starts Ink.", |file| file.after()),
    };
    let note = plan.filter(|plan| plan.changes()).and_then(|plan| {
        let backup = plan
            .backup
            .file_name()
            .unwrap_or_default()
            .to_string_lossy();
        if plan.backs_up() {
            Some(tf(
                "Ink keeps a backup beside this file as {0}.",
                &[&backup],
            ))
        } else if plan.restores_backup() {
            Some(tf(
                "Ink will restore the original file from {0}.",
                &[&backup],
            ))
        } else if setup.removing && !plan.deletes_file() {
            Some(t("Ink will leave the existing backup in place.").to_owned())
        } else {
            None
        }
    });
    let preview = setup.preview;
    let write = |label: &str| {
        Button::new(t(label))
            .variant(ButtonVariant::Contrast)
            .disabled(!pending)
            .on_press(move |s: &mut Ink| s.ext.settings.connection.write(&s.pipe, preview))
            .build(k)
            .key("connect/write")
            .press_on_return()
            .size(144., 26.)
    };
    let plain = |label: &str, key: &'static str, removing: bool| {
        Button::new(t(label))
            .variant(ButtonVariant::Neutral)
            .on_press(move |s: &mut Ink| form(s, |setup| setup.removing = removing))
            .build(k)
            .key(key)
            .press_on_return()
            .size(112., 26.)
    };
    let mut actions = row()
        .key("connect/actions")
        .w_full()
        .gap(12.)
        .items_center()
        .flex_wrap();
    if setup.removing {
        actions =
            actions
                .child(write("Remove Ink"))
                .child(plain("Cancel", "connect/cancel", false));
    } else {
        if pending || refused.is_some() {
            actions = actions.child(write(match &found.state {
                State::Edited => "Replace entry",
                _ if setup.failed.is_some() => "Try again",
                State::NotConnected => "Connect",
                _ => "Update",
            }));
        }
        if !matches!(found.state, State::NotConnected) {
            actions = actions.child(plain("Remove…", "connect/remove", true));
        }
        actions = actions.child(el().grow(1.)).child(disclosure(setup));
    }
    let content = col()
        .children((!setup.removing).then(|| {
            options(setup, compact)
                .key("connect/options")
                .mb(if compact { 8. } else { 24. })
        }))
        .child(strong(t(caption)).key("connect/target"))
        .child(
            text(files::display(&found.file))
                .key("connect/file")
                .font(k.ty.mono)
                .color(k.c.text_muted)
                .wrap()
                .selectable(true)
                .mt(if compact { 3. } else { 12. }),
        )
        .children(
            plan.filter(|plan| plan.changes())
                .map(|plan| change(plan, compact).mt(if compact { 8. } else { 17. })),
        )
        .children(refused.or(setup.failed.as_ref()).map(|message| {
            alert(message)
                .mt(if compact { 6. } else { 18. })
                .key("connect/problem")
        }))
        .children(note.map(|words| {
            detail(&words)
                .mt(if compact { 6. } else { 18. })
                .key("connect/note")
        }))
        .child(actions.mt(if compact { 8. } else { 26. }));
    (tf(heading, &[name]), content)
}
