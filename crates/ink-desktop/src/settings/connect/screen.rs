use std::f32::consts::{FRAC_PI_4, PI};

use ink_agent::Level;
use rune::{El, Icon, Orientation, ScrollSpec, TextStyle, Tx, col, el, icon, row, text};
use rune_kit::{Button, ButtonVariant, ControlSize, SegmentedControl, glyphs, legible_on_all};

use super::{
    CLIENTS, Client, Ink, Text, client_control, close, copy, files, guide, ink, kit, status, t,
};
use crate::{chrome, icons, widgets::dot};

const GUIDE: &str = "https://github.com/Stormix/ink/blob/main/docs/agents.md#connect-a-harness";
const DETAILS: &str = "connect/details";
const PREVIEW: &str = "connect/preview";

static WINDOW: Icon = Icon {
    name: "ink-connect-window",
    view: 24.,
    body: r#"<path fill="none" stroke="currentColor" stroke-width="1.6" stroke-linecap="round" stroke-linejoin="round" d="M5 4H19Q22 4 22 7V17Q22 20 19 20H5Q2 20 2 17V7Q2 4 5 4ZM2 9H22M14 4V9M18 4V9"/>"#,
};

static BOOK: Icon = Icon {
    name: "ink-connect-book",
    view: 24.,
    body: r#"<path fill="none" stroke="currentColor" stroke-width="1.6" stroke-linejoin="round" d="M12 5Q8 2 2 4V19Q8 17 12 20Q16 17 22 19V4Q16 2 12 5V20"/>"#,
};

pub(super) fn page(s: &Ink) -> El {
    let k = &*kit();
    let (width, height) = rune::memo::window_size().unwrap_or_default();
    let compact = width < 760.;
    let short = compact || height < 820.;
    let title = t("Connect an agent");
    let back = Button::new(t(if s.at_home { "Home" } else { "Back" }))
        .variant(ButtonVariant::GhostMuted)
        .leading_with(|c| icon(&glyphs::ARROW_RIGHT, 17.).rotate(PI).color(c))
        .on_press(close)
        .build(k)
        .key("connect/close")
        .press_on_return()
        .px(10.)
        .ml(-12.)
        .gap(9.)
        .h(32.);
    let split = if compact {
        col()
            .child(compact_picker(s))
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
                .font(TextStyle::new(32., 680.).lh(40.).tracking(-0.9))
                .color(k.c.text_base)
                .wrap(),
        )
        .child(
            text(t("Choose the coding tool you use with Ink."))
                .mt(if short { 8. } else { 16. })
                .font(TextStyle::new(15., 400.).lh(22.))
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
        .gap(10.)
        .role("tablist")
        .orientation(Orientation::Vertical)
        .label(t("MCP client"))
        .focus_group()
        .focus_follows()
        .children(CLIENTS.iter().enumerate().map(|(index, &client)| {
            let on = client == current;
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
                .px(15.)
                .gap(14.)
                .items_center()
                .radius(k.radius.md);
            let item = if on { item.fill(selected) } else { item };
            k.interactive(item)
                .keyboard_focus_only()
                .press_on_return()
                .on_press(move |s: &mut Ink| s.ext.settings.connection.select(client))
                .child(icon(glyph, 18.).color(if on { active } else { k.c.icon_muted }))
                .child(
                    text(client.name())
                        .font(TextStyle::new(14., if on { 600. } else { 450. }).lh(20.))
                        .color(if on { active } else { k.c.text_base })
                        .grow(1.)
                        .min_w(0.)
                        .truncate(),
                )
                .children(on.then(|| icon(&icons::CHEVRON_RIGHT, 14.).color(active)))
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

fn compact_picker(s: &Ink) -> El {
    let labels: Vec<_> = CLIENTS.iter().map(|client| client.name()).collect();
    client_control(s, &labels)
        .fit()
        .as_tabs()
        .build(&kit())
        .mt(20.)
}

fn guide_link() -> El {
    row().child(
        Button::new(t("Connection guide"))
            .variant(ButtonVariant::GhostMuted)
            .icon(&BOOK)
            .trailing_with(|c| icon(&glyphs::ARROW_RIGHT, 14.).rotate(-FRAC_PI_4).color(c))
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
            .gap(15.)
            .radius(kit().radius.md),
    )
}

fn paragraph(words: &str) -> El {
    text(words)
        .w_full()
        .max_w(486.)
        .font(TextStyle::new(14., 400.).lh(22.))
        .color(kit().c.text_muted)
        .wrap()
}

fn details(s: &Ink, compact: bool) -> El {
    let client = s.ext.settings.connection.client;
    let panel = col()
        .key(DETAILS)
        .role("tabpanel")
        .label(client.name())
        .min_w(0.)
        .pt(if compact { 22. } else { 39. })
        .pb(if compact { 16. } else { 42. })
        .child(
            text(client.name())
                .font(TextStyle::new(21., 660.).lh(28.).tracking(-0.4))
                .wrap(),
        )
        .child(paragraph(t("Ink saves files locally. A connected client can read open designs and may send their contents to its model provider.")).mt(14.))
        .child(default_access(s, "connect/access").mt(if compact { 22. } else { 38. }))
        .child(setup(s).mt(if compact { 22. } else { 32. }));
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
        .child(text(label).font(TextStyle::new(14., 600.).lh(20.)).wrap())
        .child(row().w_full().max_w(310.).child(control))
        .child(
            text(explanation)
                .font(TextStyle::new(13., 400.).lh(20.))
                .color(k.c.text_muted)
                .wrap(),
        )
}

fn setup(s: &Ink) -> El {
    let k = &*kit();
    let state = &s.ext.settings.connection;
    let client = state.client;
    let heading = match client {
        Client::Codex | Client::Json => "Add Ink to your client",
        _ => "Add Ink to your project",
    };
    let section = col()
        .w_full()
        .border_sides([1., 0., 0., 0.], k.c.border_base)
        .pt(30.)
        .child(
            text(t(heading))
                .font(TextStyle::new(16., 620.).lh(24.))
                .wrap(),
        );
    let Some(path) = &state.adapter else {
        let sizes = Text {
            words: TextStyle::new(14., 400.).lh(22.),
            code: k.ty.mono,
        };
        return section
            .child(guide(s, &sizes).mt(12.))
            .child(connection(s).mt(18.));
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
        .children(state.error.as_ref().map(|message| {
            paragraph(message)
                .color(k.c.danger.fg)
                .mt(12.)
                .role("alert")
        }))
        .children(state.expanded.then(|| {
            client
                .snippet(&files::display(path), &s.pipe)
                .preview(k.ty.mono)
                .key(PREVIEW)
                .mt(16.)
        }))
}

fn actions(s: &Ink) -> El {
    let k = &*kit();
    let state = &s.ext.settings.connection;
    let label = match (state.copied, state.client) {
        (true, _) => "Copied",
        (_, Client::T3) => "Copy setup request",
        (_, client) => client.copy_label(),
    };
    let fill = k.c.bg_accent;
    let fg = legible_on_all(k.c.submit_fg, &[fill], 4.5);
    let copy = Button::new(t(label))
        .variant(ButtonVariant::Contrast)
        .skin_with(move |skin| skin.fill(fill).icon(fg).ink(fg).sheen(None).shadows(vec![]))
        .control_size(ControlSize::ExtraLarge)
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
    let chevron = if state.expanded {
        k.glyph.chevron_up
    } else {
        k.glyph.chevron_down
    };
    let toggle = Button::new(t(if state.expanded { hide } else { show }))
        .variant(ButtonVariant::GhostMuted)
        .trailing_with(move |c| icon(chevron, 14.).color(c))
        .on_press(|s: &mut Ink, tx: &mut Tx| {
            let state = &mut s.ext.settings.connection;
            state.expanded = !state.expanded;
            if state.expanded {
                tx.scroll_into_view(PREVIEW);
            }
        })
        .build(k)
        .key("connect/toggle")
        .press_on_return()
        .expanded(state.expanded)
        .controls(PREVIEW)
        .h(36.);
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
        .gap(10.)
        .child(dot(color, 8.).shrink_by(0.))
        .child(
            text(message)
                .font(TextStyle::new(13., 450.).lh(20.))
                .color(kit().c.text_muted)
                .wrap(),
        )
}
