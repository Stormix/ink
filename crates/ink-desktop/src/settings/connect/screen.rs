use std::f32::consts::{FRAC_PI_4, PI};
use std::path::Path;

use crate::icons::icon;
use crate::theme::weighted;
use ink_agent::Level;
use ink_connect::{Kind, Plan, State, Status};
use rune::{Align, Color, El, Icon, Orientation, ScrollSpec, Tx, col, el, row, text};
use rune_kit::{
    Button, ButtonVariant, ControlSize, SegmentedControl, Select, SelectAppearance, SelectOption,
    TextInput, glyphs, legible_on_all,
};

use super::super::preferences::{setting, toggle};
use super::{
    CLIENTS, Client, Ink, Setup, Text, choose, close, copy, files, guide, ink, kit, status, t, tf,
};
use crate::{chrome, icons, widgets::dot};

const GUIDE: &str = "https://github.com/Stormix/ink/blob/main/docs/agents.md#connect-a-harness";
const DETAILS: &str = "connect/details";
const PREVIEW: &str = "connect/preview";

static WINDOW: Icon = Icon {
    name: "ink-connect-window",
    view: 24.,
    body: r#"<path fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round" d="M5 4H19Q22 4 22 7V17Q22 20 19 20H5Q2 20 2 17V7Q2 4 5 4ZM2 9H22M14 4V9M18 4V9"/>"#,
};

static BOOK: Icon = Icon {
    name: "ink-connect-book",
    view: 24.,
    body: r#"<path fill="none" stroke="currentColor" stroke-width="1.8" stroke-linejoin="round" d="M12 5Q8 2 2 4V19Q8 17 12 20Q16 17 22 19V4Q16 2 12 5V20"/>"#,
};

static ALERT: Icon = Icon {
    name: "ink-connect-alert",
    view: 24.,
    body: r#"<path fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round" d="M12 4L21.5 20H2.5ZM12 10V14.5M12 17.2V17.3"/>"#,
};

/// The dot and the words for what a client's file holds.
fn condition(state: &State) -> (Option<Color>, &'static str) {
    let k = &*kit();
    match state {
        State::NotInstalled => (None, "Not found on this computer"),
        State::NotConnected => (Some(k.c.text_faint), "Not connected"),
        State::Connected => (Some(ink().live), "Connected"),
        State::Outdated => (Some(k.c.warning.icon), "Outdated"),
        State::Edited => (Some(k.c.warning.icon), "Changed outside Ink"),
        State::Unreadable(_) => (Some(k.c.danger.icon), "Ink can’t read its file"),
    }
}

pub(super) fn page(s: &Ink, popups: &mut Vec<El>) -> El {
    let k = &*kit();
    let (width, height) = rune::memo::window_size().unwrap_or_default();
    let compact = width < 760.;
    let short = compact || height < 820.;
    let title = t("Connect an agent");
    let back = Button::new(t(if s.at_home { "Home" } else { "Back" }))
        .variant(ButtonVariant::GhostMuted)
        .leading_with(|c| icon(&glyphs::ARROW_RIGHT, 16.).rotate(PI).color(c))
        .on_press(close)
        .build(k)
        .key("connect/close")
        .press_on_return()
        .px(8.)
        .ml(-12.)
        .gap(8.)
        .h(32.);
    let split = if compact {
        col()
            .child(compact_picker(s, popups))
            .child(details(s, true))
            .child(guide_link())
    } else {
        let wide = width >= 1040.;
        row()
            .child(sidebar(s, wide))
            .child(details(s, false).pl(if wide { 51. } else { 28. }))
    };
    let page = col()
        .w_full()
        .max_w(1056.)
        .px(if compact { 20. } else { 32. })
        .pt(if short { 16. } else { 44. })
        .pb(36.)
        .child(row().child(back))
        .child(
            text(title)
                .mt(if short { 12. } else { 28. })
                .font(ink().display)
                .color(k.c.text_base)
                .wrap(),
        )
        .child(
            text(t("Choose the coding tool you use with Ink."))
                .mt(if short { 8. } else { 16. })
                .font(ink().reading)
                .color(k.c.text_muted)
                .wrap(),
        )
        .child(
            split
                .w_full()
                .mt(if short { 20. } else { 36. })
                .border_sides([1., 0., 1., 0.], k.c.border_base),
        );
    let body = col()
        .key("connect/body")
        .w_full()
        .h_full()
        .scroll(ScrollSpec::default())
        .scroll_margin(16.)
        .items_center()
        .child(page);
    el().key("agent-setup-dialog")
        .pin(Some(0.), Some(chrome::TITLEBAR), Some(0.), Some(0.))
        .role("dialog")
        .label(title)
        .modal(true, close)
        .fill(k.c.bg_base)
        .color(k.c.text_base)
        .font(k.ty.ui)
        .child(k.scroll_bar(body))
}

fn sidebar(s: &Ink, wide: bool) -> El {
    let k = &*kit();
    let current = s.ext.settings.connection.client;
    let selected = ink().row;
    let active = legible_on_all(k.c.text_accent, &[selected], 4.5);
    let choices = col()
        .key("connect/client")
        .w_full()
        .gap(8.)
        .role("tablist")
        .orientation(Orientation::Vertical)
        .label(t("MCP client"))
        .focus_group()
        .focus_follows()
        .children(CLIENTS.iter().enumerate().map(|(index, &client)| {
            let on = client == current;
            let state = s
                .ext
                .settings
                .connection
                .status(client)
                .map(|found| &found.state);
            let missing = state == Some(&State::NotInstalled);
            let (mark, words) = state.map_or((None, ""), condition);
            let mark = mark.filter(|_| !matches!(state, Some(State::NotConnected)));
            let glyph = if client == Client::Json {
                &glyphs::FILE
            } else {
                &WINDOW
            };
            let item = row()
                .key(format!("connect/client/{index}"))
                .role("tab")
                .label(client.name())
                .controls(DETAILS)
                .focusable(true)
                .focus_selected(on)
                .focus_ring(2., 1., k.c.border_focus)
                .w_full()
                .h(44.)
                .px(16.)
                .gap(16.)
                .items_center()
                .radius(k.radius.md);
            let item = if on { item.fill(selected) } else { item };
            k.interactive(item)
                .keyboard_focus_only()
                .press_on_return()
                .on_press(move |s: &mut Ink| choose(s, client))
                .description(t(words))
                .child(icon(glyph, 20.).color(match (on, missing) {
                    (true, _) => active,
                    (false, true) => k.c.icon_weaker,
                    (false, false) => k.c.icon_muted,
                }))
                .child(
                    text(client.name())
                        .font(weighted(ink().reading, if on { 600. } else { 500. }))
                        .color(match (on, missing) {
                            (true, _) => active,
                            (false, true) => k.c.text_muted,
                            (false, false) => k.c.text_base,
                        })
                        .grow(1.)
                        .min_w(0.)
                        .truncate(),
                )
                .children(mark.map(|color| dot(color, 8.).shrink_by(0.)))
                .children(on.then(|| icon(&icons::CHEVRON_RIGHT, 12.).color(active)))
        }));
    col()
        .w(if wide { 295. } else { 208. })
        .shrink_by(0.)
        .pt(39.)
        .pr(if wide { 40. } else { 16. })
        .pb(29.)
        .gap(24.)
        .border_sides([0., 1., 0., 0.], k.c.border_base)
        .child(choices)
        .child(el().grow(1.))
        .child(guide_link())
}

/// The clients as a menu, for a window too narrow for the list.
fn compact_picker(s: &Ink, popups: &mut Vec<El>) -> El {
    let names: Vec<String> = (0..CLIENTS.len()).map(|index| index.to_string()).collect();
    let options = CLIENTS
        .iter()
        .zip(&names)
        .map(|(client, id)| SelectOption::new(id.as_str(), client.name()));
    let current = CLIENTS
        .iter()
        .position(|c| *c == s.ext.settings.connection.client);
    let menu = Select::options("connect/client", options)
        .label(t("MCP client"))
        .appearance(SelectAppearance::Field)
        .width(240.)
        .menu_min_width(240.)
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
        .build(&crate::theme::menu_kit(), popups);
    row().mt(16.).child(menu)
}

fn guide_link() -> El {
    row().child(
        Button::new(t("Connection guide"))
            .variant(ButtonVariant::GhostMuted)
            .icon(&BOOK)
            .trailing_with(|c| icon(&glyphs::ARROW_RIGHT, 16.).rotate(-FRAC_PI_4).color(c))
            .control_size(ControlSize::ExtraLarge)
            .on_press(|s: &mut Ink, tx: &mut Tx| {
                if let Err(error) = tx.open_url(GUIDE) {
                    s.ext.settings.connection.error =
                        Some(format!("{} ({error})", t("The page couldn’t be opened")));
                }
            })
            .build(&kit())
            .key("connect/guide")
            .role("link")
            .press_on_return()
            .px(16.)
            .gap(16.)
            .radius(kit().radius.md),
    )
}

fn paragraph(words: &str) -> El {
    text(words)
        .w_full()
        .max_w(486.)
        .font(ink().reading)
        .color(kit().c.text_muted)
        .wrap()
}

fn details(s: &Ink, compact: bool) -> El {
    let k = &*kit();
    let setup = &s.ext.settings.connection;
    let client = setup.client;
    let found = setup.status(client).map(|found| condition(&found.state));
    let rule = |section: El| {
        section
            .w_full()
            .mt(32.)
            .pt(30.)
            .border_sides([1., 0., 0., 0.], k.c.border_base)
    };
    let panel = col()
        .key(DETAILS)
        .role("tabpanel")
        .label(client.name())
        .min_w(0.)
        .pt(if compact { 22. } else { 39. })
        .pb(if compact { 16. } else { 42. })
        .child(text(client.name()).font(ink().panel_title).wrap().key("connect/name"))
        .children(found.map(|(mark, words)| {
            row()
                .key("connect/found")
                .role("status")
                .mt(8.)
                .gap(8.)
                .items_center()
                .children(mark.map(|color| dot(color, 8.).shrink_by(0.)))
                .child(text(t(words)).font(k.ty.ui).color(k.c.text_muted).wrap())
        }))
        .child(paragraph(t("Ink saves files locally. A connected client can read open designs and may send their contents to its model provider.")).mt(12.).key("connect/privacy"))
        .child(
            rule(match setup.status(client) {
                Some(found) if setup.adapter.is_some() => file_setup(s, found),
                _ => manual_setup(s),
            })
            .key("connect/setup"),
        )
        .child(rule(default_access(s, "connect/access")).key("connect/access-section"));
    if compact { panel } else { panel.grow(1.) }
}

pub(crate) fn default_access(s: &Ink, key: &'static str) -> El {
    let k = &*kit();
    let level = s.access.usual_level();
    let label = t("Default access for agents");
    let explanation = match level {
        Level::Review => {
            t("Agents can inspect layers and comment. Individual access settings still apply.")
        }
        Level::Edit => {
            t("Agents can edit and save open designs. Individual access settings still apply.")
        }
    };
    let control = SegmentedControl::new(
        &[t("Review only"), t("Can edit")],
        Some(usize::from(level == Level::Edit)),
    )
    .key(key)
    .label(label)
    .icons(&[Some(&icons::EYE), Some(&icons::PEN)])
    .icon_size(16.)
    .segment_size(152., 40.)
    .width(None)
    .segment_active_ink(0, k.c.text_accent)
    .segment_active_ink(1, k.c.text_accent)
    .on_pick(|s: &mut Ink, index, _| {
        s.access.set_usual_level(if index == 0 {
            Level::Review
        } else {
            Level::Edit
        });
    })
    .build(k);
    col()
        .w_full()
        .gap(16.)
        .child(text(label).font(weighted(ink().reading, 600.)).wrap())
        .child(row().w_full().max_w(310.).child(control))
        .child(text(explanation).font(k.ty.ui).color(k.c.text_muted).wrap())
}

/// Instructions to paste, for a client whose file Ink does not change.
fn manual_setup(s: &Ink) -> El {
    let k = &*kit();
    let state = &s.ext.settings.connection;
    let client = state.client;
    let heading = match client {
        Client::T3 => "Add Ink to your project",
        _ => "Add Ink to your client",
    };
    let section = col().child(text(t(heading)).font(weighted(ink().reading, 600.)).wrap());
    let Some(path) = &state.adapter else {
        let sizes = Text {
            words: ink().reading,
            code: k.ty.mono,
        };
        return section
            .child(guide(s, &sizes).mt(12.))
            .child(connection(s).mt(16.));
    };
    let instructions = if client == Client::T3 {
        t("Paste the setup request into your T3 Code thread. Start a new session and ask the agent to list your open designs.").to_owned()
    } else {
        format!(
            "{} {}",
            client.directions(),
            t("Start a new session and ask the agent to list your open designs.")
        )
    };
    section
        .child(paragraph(&instructions).mt(12.))
        .child(actions(s).mt(36.))
        .child(connection(s).mt(16.))
        .children(state.error.as_ref().map(|message| alert(message).mt(12.)))
        .children(state.expanded.then(|| {
            client
                .snippet(&files::display(path), &s.pipe)
                .preview(k.ty.mono)
                .key(PREVIEW)
                .mt(16.)
        }))
}

fn alert(message: &str) -> El {
    let k = &*kit();
    row()
        .w_full()
        .max_w(486.)
        .gap(8.)
        .items_start()
        .role("alert")
        .child(
            icon(&ALERT, 16.)
                .color(k.c.danger.icon)
                .mt(2.)
                .shrink_by(0.),
        )
        .child(
            text(message)
                .font(ink().reading)
                .color(k.c.danger.fg)
                .grow(1.)
                .min_w(0.)
                .wrap(),
        )
}

fn form(s: &mut Ink, change: impl FnOnce(&mut Setup)) {
    let setup = &mut s.ext.settings.connection;
    change(setup);
    setup.failed = None;
    setup.replan(&s.pipe);
}

/// The settings that end up in the entry.
fn options(setup: &Setup) -> El {
    let k = &*kit();
    let f = &setup.form;
    let mut rows = col()
        .w_full()
        .child(toggle(
            "One tool for each operation",
            "Agents get five tools that run programs unless you turn this on.",
            f.granular,
            |s, on| form(s, |setup| setup.form.granular = on),
            None,
        ))
        .child(toggle(
            "Web pages",
            "Agents open the addresses you list in a separate browser without your logins.",
            f.web,
            |s, on| form(s, |setup| setup.form.web = on),
            None,
        ));
    if f.web {
        const BROWSERS: [&str; 2] = ["edge", "chrome"];
        let browser = SegmentedControl::new(
            &["Edge", "Chrome"],
            BROWSERS.iter().position(|name| *name == f.browser),
        )
        .key("connect/browser")
        .label(t("Browser"))
        .on_pick(|s: &mut Ink, index, _| {
            form(s, |setup| setup.form.browser = BROWSERS[index].into())
        })
        .build(k);
        let label = t("Addresses and folders it may open");
        let allow = TextInput::new(&f.allow)
            .label(label)
            .placeholder("http://localhost:3000, C:\\sites\\demo")
            .width(None)
            .on_edit(|s: &mut Ink| &mut s.ext.settings.connection.form.allow)
            .on_submit(|s: &mut Ink, _| form(s, |_| {}))
            .on_blur(|s: &mut Ink, _| form(s, |_| {}))
            .build(k)
            .key("connect/allow");
        rows = rows
            .child(setting(
                "Browser",
                "Ink starts it hidden with an empty profile.",
                browser,
            ))
            .child(
                col()
                    .key("connect/may-open")
                    .w_full()
                    .py(6.)
                    .gap(6.)
                    .child(text(label).font(k.ty.ui).color(k.c.text_base))
                    .child(allow),
            );
    }
    rows
}

/// The lines a write changes, as `ink-connect` worked them out.
fn change(plan: &Plan) -> El {
    let k = &*kit();
    let mono = k.ty.mono;
    let ink = ink();
    col()
        .key("connect/change")
        .w_full()
        .py(8.)
        .radius(k.radius.md)
        .fill(ink.field)
        .border(1., k.c.border_base)
        .children(plan.lines.iter().map(|line| {
            let (mark, color, band) = match line.kind {
                Kind::Context => ("", k.c.text_muted, None),
                Kind::Added => ("+", ink.context.added.fg, Some(ink.context.added.bg)),
                Kind::Removed => ("-", ink.context.removed.fg, Some(ink.context.removed.bg)),
            };
            let label = match line.kind {
                Kind::Context => t("Stays"),
                Kind::Added => t("Added"),
                Kind::Removed => t("Removed"),
            };
            let line = row()
                .w_full()
                .pl(12.)
                .pr(16.)
                .py(2.)
                .gap(8.)
                .items_start()
                .label(label)
                .child(
                    text(line.number.to_string())
                        .font(mono)
                        .color(k.c.text_faint)
                        .align(Align::End)
                        .w(20.)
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
                );
            match band {
                Some(band) => line.fill(band),
                None => line,
            }
        }))
}

/// Adds Ink to a client by changing the client's own file, after showing the change.
fn file_setup(s: &Ink, found: &Status) -> El {
    let k = &*kit();
    let setup = &s.ext.settings.connection;
    let client = setup.client;
    let name = client.name();
    let strong = weighted(ink().reading, 600.);
    let section = col().gap(12.);
    let small = |words: &str| text(words).font(k.ty.small).color(k.c.text_muted).wrap();
    let unusable = match &found.state {
        State::NotInstalled => {
            let folder = found.file.parent().unwrap_or(&found.file);
            Some(tf(
                "Ink didn’t find {0} on this computer. It looked for {1}. Install {0} and check again, or add Ink by hand.",
                &[name, &files::display(folder)],
            ))
        }
        State::Unreadable(why) => Some(tf(
            "Ink can’t read {0} safely, so it leaves the file alone ({1}). Fix the file and check again, or add Ink by hand.",
            &[&files::display(&found.file), why],
        )),
        _ => None,
    };
    if let Some(words) = unusable {
        let check = Button::new(t("Check again"))
            .variant(ButtonVariant::Neutral)
            .control_size(ControlSize::ExtraLarge)
            .on_press(|s: &mut Ink| s.ext.settings.connection.look(&s.pipe))
            .build(k)
            .key("connect/check")
            .press_on_return();
        return section
            .child(
                text(tf("Add Ink to {0}", &[name]))
                    .font(strong)
                    .wrap()
                    .key("connect/heading"),
            )
            .child(paragraph(&words).key("connect/why"))
            .child(buttons(vec![check], setup).mt(12.).key("connect/actions"))
            .child(connection(s).mt(4.))
            .children(setup.expanded.then(|| by_hand(s)));
    }
    let plan = setup.plan.as_ref().and_then(|plan| plan.as_ref().ok());
    let refused = setup.plan.as_ref().and_then(|plan| plan.as_ref().err());
    let pending = plan.is_some_and(Plan::changes);
    let (heading, explanation) = match (&found.state, setup.removing) {
        (_, true) => ("Remove Ink from {0}", None),
        (State::Outdated, _) => (
            "Update Ink in {0}",
            found.command.as_ref().map(|command| {
                let folder = Path::new(command).parent();
                let folder = folder.map_or(command.clone(), |f| files::display(f));
                tf("The entry starts ink-mcp from {0}, which is not this copy of Ink.", &[&folder])
            }),
        ),
        (State::Edited, _) => (
            "Replace the entry in {0}",
            Some(t("This entry was written or changed by hand, and Ink doesn’t recognise it. Replacing it changes only the marked lines.").to_owned()),
        ),
        (State::Connected, _) if pending => ("Update Ink in {0}", None),
        (State::Connected, _) => ("Ink is in {0}", None),
        _ => ("Add Ink to {0}", None),
    };
    let caption = match (plan, setup.removing, &found.state) {
        (Some(plan), _, _) if plan.deletes_file() => "Ink made this file and takes it away again",
        (Some(plan), _, _) if plan.creates_file() => "Ink creates this file",
        (_, true, _) => "Ink takes the red lines out of this file",
        (_, _, State::NotConnected) => "Ink adds the green lines to this file",
        (_, _, _) if pending => "Ink changes the marked lines in this file",
        _ => "This file starts Ink",
    };
    let note = match plan {
        Some(plan) if plan.backs_up() => Some(tf(
            "The file as it is now is kept beside it as {0}.",
            &[&plan
                .backup
                .file_name()
                .unwrap_or_default()
                .to_string_lossy()],
        )),
        _ if found.state == State::Connected && !pending => {
            client.file().map(|file| t(file.after()).to_owned())
        }
        _ => None,
    };
    let write = |label: &str| {
        accent(label)
            .disabled(refused.is_some())
            .on_press(|s: &mut Ink| s.ext.settings.connection.write(&s.pipe))
            .build(k)
            .key("connect/write")
            .press_on_return()
            .min_w(160.)
            .h(40.)
    };
    let plain = |label: &str, key: &'static str, removing: bool| {
        Button::new(t(label))
            .variant(ButtonVariant::Neutral)
            .control_size(ControlSize::ExtraLarge)
            .on_press(move |s: &mut Ink| form(s, |setup| setup.removing = removing))
            .build(k)
            .key(key)
            .press_on_return()
            .h(40.)
    };
    let has_entry = !matches!(found.state, State::NotConnected);
    let mut acts = Vec::new();
    if setup.removing {
        acts.push(write("Remove Ink"));
        acts.push(plain("Cancel", "connect/cancel", false));
    } else {
        if pending || refused.is_some() {
            acts.push(write(match &found.state {
                _ if setup.failed.is_some() => "Try again",
                State::NotConnected => "Connect",
                State::Edited => "Replace entry",
                _ => "Update",
            }));
        }
        if has_entry {
            acts.push(plain("Remove…", "connect/remove", true));
        }
    }
    let problem = match (&setup.failed, refused) {
        (Some(why), _) => Some(format!("{why} {}", t("The file was not changed."))),
        (None, Some(why)) => Some(why.clone()),
        (None, None) => None,
    };
    section
        .child(
            text(tf(heading, &[name]))
                .font(strong)
                .wrap()
                .key("connect/heading"),
        )
        .children(
            explanation.map(|words| paragraph(&words).color(k.c.text_base).key("connect/why")),
        )
        .children((!setup.removing).then(|| options(setup).key("connect/options")))
        .child(
            col()
                .key("connect/target")
                .w_full()
                .pt(10.)
                .gap(8.)
                .child(
                    col().w_full().gap(4.).child(small(t(caption))).child(
                        text(files::display(&found.file))
                            .key("connect/file")
                            .font(k.ty.mono)
                            .color(k.c.text_base)
                            .wrap()
                            .selectable(true),
                    ),
                )
                .children(plan.filter(|plan| plan.changes()).map(change)),
        )
        .children(note.map(|words| small(&words).key("connect/note")))
        .children(problem.map(|words| alert(&words).key("connect/problem")))
        .child(buttons(acts, setup).mt(4.).key("connect/actions"))
        .child(connection(s).mt(4.))
        .children(setup.expanded.then(|| by_hand(s)))
}

/// Opens and closes the instructions to paste.
fn disclosure(label: &str, expanded: bool) -> El {
    let chevron = if expanded {
        &icons::CHEVRON_UP
    } else {
        &icons::CHEVRON_DOWN
    };
    Button::new(t(label))
        .variant(ButtonVariant::GhostMuted)
        .trailing_with(move |c| icon(chevron, 12.).color(c))
        .on_press(|s: &mut Ink, tx: &mut Tx| {
            let state = &mut s.ext.settings.connection;
            state.expanded = !state.expanded;
            if state.expanded {
                tx.scroll_into_view(PREVIEW);
            }
        })
        .build(&kit())
        .key("connect/toggle")
        .press_on_return()
        .expanded(expanded)
        .controls(PREVIEW)
}

/// A button in the accent colour, for the one thing the screen is there to do.
fn accent(label: &str) -> Button {
    let fill = kit().c.bg_accent;
    let fg = legible_on_all(kit().c.submit_fg, &[fill], 4.5);
    Button::new(t(label))
        .variant(ButtonVariant::Contrast)
        .skin_with(move |skin| skin.fill(fill).icon(fg).ink(fg).sheen(None).shadows(vec![]))
        .control_size(ControlSize::ExtraLarge)
}

/// The buttons that act on the file, and at the far end the way to the instructions to paste.
fn buttons(acts: Vec<El>, setup: &Setup) -> El {
    let toggle = disclosure("Add by hand", setup.expanded).h(40.);
    row()
        .w_full()
        .items_center()
        .flex_wrap()
        .gap(12.)
        .children(acts)
        .child(el().grow(1.))
        .child(toggle)
}

/// What to paste where, for someone who would rather change the file themselves.
fn by_hand(s: &Ink) -> El {
    let k = &*kit();
    let setup = &s.ext.settings.connection;
    let client = setup.client;
    let Some(path) = &setup.adapter else {
        return el();
    };
    let copy = Button::new(t(if setup.copied {
        "Copied"
    } else {
        client.copy_label()
    }))
    .variant(ButtonVariant::Neutral)
    .icon(if setup.copied {
        k.glyph.check
    } else {
        k.glyph.copy
    })
    .on_press(copy)
    .build(k)
    .press_on_return()
    .key("connect/copy");
    col()
        .key(PREVIEW)
        .w_full()
        .gap(12.)
        .pt(4.)
        .child(paragraph(&client.directions()))
        .child(
            client
                .snippet(&files::display(path), &s.pipe)
                .preview(k.ty.mono)
                .child(copy),
        )
        .children(setup.error.as_ref().map(|message| alert(message)))
}

fn actions(s: &Ink) -> El {
    let k = &*kit();
    let state = &s.ext.settings.connection;
    let label = match (state.copied, state.client) {
        (true, _) => "Copied",
        (_, Client::T3) => "Copy setup request",
        (_, client) => client.copy_label(),
    };
    let copy = accent(label)
        .icon(if state.copied {
            k.glyph.check
        } else {
            k.glyph.copy
        })
        .on_press(copy)
        .build(k)
        .key("connect/copy")
        .press_on_return()
        .min_w(199.)
        .h(40.)
        .gap(12.);
    let (show, hide) = match state.client {
        Client::T3 => ("View request", "Hide request"),
        Client::Codex | Client::Claude => ("View command", "Hide command"),
        _ => ("View JSON", "Hide JSON"),
    };
    let toggle = disclosure(if state.expanded { hide } else { show }, state.expanded).h(36.);
    row()
        .w_full()
        .items_center()
        .flex_wrap()
        .gap(12.)
        .child(copy)
        .child(el().grow(1.))
        .child(toggle)
}

fn connection(s: &Ink) -> El {
    let (color, message) = status(s);
    row()
        .key("connect/status")
        .role("status")
        .items_center()
        .gap(8.)
        .child(dot(color, 8.).shrink_by(0.))
        .child(
            text(message)
                .font(kit().ty.ui)
                .color(kit().c.text_muted)
                .wrap(),
        )
}
