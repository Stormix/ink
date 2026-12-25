//! Open requests across this design. Their pins still own the conversation and assignment.

use std::{cmp::Reverse, collections::HashMap};

use ink_engine::Entry;
use ink_model::Comment;
use rune::{El, Icon, ScrollSpec, TextStyle, Tx, col, icon, row, text};
use rune_kit::{Button, ButtonVariant, ControlSize};

use super::{Card, dismiss_pin, holder, resolve};
use crate::{
    chrome,
    extensions::history,
    icons,
    settings::{self, Action, ready, t, tf},
    state::Ink,
    theme::{ink, kit},
    widgets::{Side, avatar, dot, mini_action, resizable, surface},
};

static CHECK: Icon = Icon {
    name: "request-resolve",
    view: 24.,
    body: r#"<path fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round" d="M4 12L9 17L20 6"/>"#,
};

pub fn review_open(s: &Ink) -> bool {
    s.ext.requests.review_tab == Some(s.tab_id)
}

pub fn set_review(s: &mut Ink, open: bool) {
    s.ext.requests.review_tab = open.then_some(s.tab_id);
}

fn requests(s: &Ink) -> impl Iterator<Item = &Comment> {
    s.full()
        .comments
        .iter()
        .filter(|c| c.request_to.is_some() && !c.resolved)
}

pub fn review_count(s: &Ink) -> usize {
    requests(s)
        .filter(|c| !c.pending_request() && !c.replies.is_empty())
        .count()
}

pub(super) fn open_pin(s: &mut Ink, id: &str) {
    let Some(c) = requests(s).find(|c| c.id == id) else {
        return;
    };
    let page = c.page(s.full()).to_owned();
    let target = c
        .node_id
        .clone()
        .filter(|id| s.expanded_document.nodes.contains_key(id));
    if let Some(target) = target {
        if !history::inspect(s, &target) {
            return;
        }
    } else if !s.show_page(&page) {
        return;
    }
    s.ext.requests.card = Some(Card::Pinned(id.to_owned()));
}

pub fn review_panel(s: &Ink) -> El {
    const FOOTER: f32 = 68.;
    let k = &*kit();
    let width = s.right_width();
    let reason = ready::single(s).err();
    let empty = requests(s).next().is_none();
    let heading_height = if empty { 50. } else { 62. };
    let heading = row()
        .w_full()
        .h(heading_height)
        .pt(if empty { 8. } else { 0. })
        .px(17.)
        .items_center()
        .child(
            text(t("Requests"))
                .font(ink().panel_title)
                .color(k.c.text_base)
                .grow(1.),
        )
        .children(
            mini_action(&icons::PLUS, "ask-agent").map(|plus| plus.disabled(reason.is_some())),
        );
    let list = k.scroll_bar(
        col()
            .key("request-list")
            .w_full()
            .h((s.panel_height() - heading_height - FOOTER).max(40.))
            .scroll(ScrollSpec::default())
            .role("list")
            .label(t("Requests"))
            .child(contents(s)),
    );
    let ask = Button::new(t("Ask an agent"))
        .leading_with(|color| icon(&icons::MESSAGE, 15.).color(color))
        .disabled(reason.is_some())
        .on_press(|s: &mut Ink, tx: &mut rune::Tx| {
            if let Some(action) = Action::find("ask-agent") {
                action.perform(s, tx);
            }
        })
        .build(k)
        .key("request-compose")
        .help(t(reason.unwrap_or("Ask an agent…")))
        .h(34.)
        .w_full();
    let footer = row()
        .w_full()
        .h(FOOTER)
        .px(17.)
        .items_center()
        .border_sides([1., 0., 0., 0.], k.c.border_base)
        .child(ask);
    let panel = surface(
        col()
            .key("requests")
            .child(chrome::panel_tabs(s))
            .child(heading)
            .child(list)
            .child(footer),
    )
    .clip_rounded(k.radius.xl);
    if settings::prefs().compact {
        panel.w(width)
    } else {
        resizable(panel, Side::Right, width)
    }
}

fn contents(s: &Ink) -> El {
    let k = &*kit();
    let mut answered = vec![];
    let mut working = vec![];
    let mut waiting = vec![];
    let mut sets = Vec::new();
    for c in requests(s) {
        if let Some(v) = &c.variation {
            if !sets.contains(&v.set.as_str()) {
                sets.push(v.set.as_str());
            }
            continue;
        }
        if !c.pending_request() {
            answered.push(c);
        } else if holder(s, c).is_some() {
            working.push(c);
        } else {
            waiting.push(c);
        }
    }
    let mut body = col().w_full();
    for set in &sets {
        body = body.child(super::variations::group(s, set));
    }
    if sets.is_empty() && answered.is_empty() && working.is_empty() && waiting.is_empty() {
        return body
            .px(17.)
            .gap(4.)
            .child(
                text(t("No open requests"))
                    .font(k.ty.ui_medium)
                    .color(k.c.text_base),
            )
            .child(
                text(t("Select a layer and ask an agent to make a change."))
                    .font(k.ty.ui)
                    .color(k.c.text_muted)
                    .wrap(),
            );
    }
    if !answered.is_empty() {
        // A reply also creates a revision. Only show edits with an actual layer change.
        let mut latest = HashMap::new();
        for entry in s.history.iter() {
            if let Some(id) = entry.request.as_deref()
                && entry.target.is_some()
            {
                latest.insert((id, entry.author.as_str()), entry);
            }
        }
        answered.sort_by_key(|c| Reverse(c.updated_at));
        for (i, c) in answered.into_iter().enumerate() {
            let edit = c
                .replies
                .last()
                .and_then(|r| latest.get(&(c.id.as_str(), r.session.as_str())))
                .copied();
            let section = answer(s, c, edit);
            body = body.child(if i == 0 && !sets.is_empty() {
                section.pt(16.)
            } else {
                section
            });
        }
    }
    for (heading, mut group) in [("In progress", working), ("Waiting", waiting)] {
        if group.is_empty() {
            continue;
        }
        group.sort_by_key(|c| Reverse(c.updated_at));
        body = body.child(
            col()
                .w_full()
                .px(11.)
                .py(16.)
                .gap(9.)
                .border_sides([1., 0., 0., 0.], k.c.border_base)
                .child(
                    text(t(heading))
                        .font(k.ty.ui_medium)
                        .color(k.c.text_base)
                        .mx(6.),
                )
                .children(group.into_iter().map(|c| pending(s, c))),
        );
    }
    body
}

fn byline(s: &Ink, c: &Comment) -> El {
    let k = &*kit();
    let (session, name) = if let Some(agent) = holder(s, c) {
        (agent.session.as_str(), agent.name.as_str())
    } else if let Some(reply) = c.replies.last().filter(|_| !c.pending_request()) {
        (reply.session.as_str(), reply.author.as_str())
    } else {
        let session = c.request_to.as_deref().unwrap_or_default();
        (
            session,
            if session.is_empty() {
                t("Any agent")
            } else {
                chrome::name(s, session)
            },
        )
    };
    let portrait = if session.is_empty() {
        icon(&icons::HISTORY, 16.).color(k.c.icon_muted)
    } else {
        avatar(s, session, name).size(22., 22.).radius(11.)
    };
    let context = c
        .node_id
        .as_deref()
        .and_then(|id| s.expanded_document.nodes.get(id))
        .map_or_else(
            || t("The layer was deleted").to_owned(),
            |node| tf("on {0}", &[&node.name]),
        );
    row()
        .h(26.)
        .gap(6.)
        .items_center()
        .child(portrait)
        .child(
            text(name)
                .font(k.ty.ui_medium)
                .color(k.c.text_base)
                .shrink()
                .min_w(0.)
                .truncate()
                .help_when_truncated(name),
        )
        .child(
            text(context.as_str())
                .font(k.ty.ui)
                .color(k.c.text_muted)
                .grow(1.)
                .min_w(0.)
                .truncate()
                .help_when_truncated(context),
        )
        .child(
            row()
                .size(22., 22.)
                .shrink_by(0.)
                .center()
                .child(icon(&icons::CHEVRON_RIGHT, 14.).color(k.c.icon_muted)),
        )
}

fn pending(s: &Ink, c: &Comment) -> El {
    let k = &*kit();
    let id = c.id.clone();
    k.interactive(
        col()
            .key(format!("review/{id}"))
            .w_full()
            .px(6.)
            .py(8.)
            .gap(8.)
            .role("button")
            .label(tf("Request: {0}", &[&c.text]))
            .radius(k.radius.sm)
            .child(byline(s, c))
            .child(
                text(c.text.as_str())
                    .font(k.ty.ui)
                    .color(k.c.text_muted)
                    .wrap_anywhere()
                    .max_lines(3),
            ),
    )
    .keyboard_focus_only()
    .press_on_return()
    .on_press(move |s: &mut Ink| open_pin(s, &id))
}

fn answer(s: &Ink, c: &Comment, edit: Option<&Entry>) -> El {
    let k = &*kit();
    let id = c.id.clone();
    let who = k
        .interactive(
            byline(s, c)
                .key("details")
                .h(34.)
                .px(6.)
                .mx(-6.)
                .my(-4.)
                .radius(k.radius.sm)
                .role("button")
                .label(t("Replies")),
        )
        .keyboard_focus_only()
        .press_on_return()
        .on_press(move |s: &mut Ink| open_pin(s, &id));
    let age = crate::tabs_home::ago(c.updated_at);
    let status = row()
        .w_full()
        .items_center()
        .gap(7.)
        .child(dot(ink().live, 7.))
        .child(
            text(t("Ready to review"))
                .font(k.ty.small_medium)
                .color(ink().live)
                .grow(1.),
        )
        .child(
            text(age.as_str())
                .font(k.ty.small)
                .color(k.c.text_muted)
                .min_w(0.)
                .shrink()
                .truncate()
                .help_when_truncated(age),
        );
    let mut section = col()
        .key(format!("review/{}", c.id))
        .w_full()
        .px(17.)
        .pb(22.)
        .gap(14.)
        .child(status)
        .child(
            text(c.text.as_str())
                .font(TextStyle::new(15., 560.).lh(21.))
                .color(k.c.text_base)
                .wrap_anywhere()
                .max_lines(4),
        )
        .child(who);
    if let Some(edit) = edit {
        section = section.child(comparison(edit));
    } else if let Some(reply) = c.replies.last() {
        section = section.child(
            text(reply.text.as_str())
                .font(k.ty.ui)
                .color(k.c.text_muted)
                .wrap_anywhere()
                .max_lines(4),
        );
    }
    section
        .children(edit_actions(s, c, edit))
        .child(resolution(c))
}

fn comparison(edit: &Entry) -> El {
    let k = &*kit();
    let (label, detail) = if let Some((before, after)) = &edit.fill_change {
        (t("Fill"), history::fill_change(before, after))
    } else {
        (
            t("Latest edit"),
            text(edit.label.as_str())
                .font(k.ty.ui_medium)
                .color(k.c.text_base)
                .wrap_anywhere()
                .max_lines(3),
        )
    };
    let label = if edit.undone {
        format!("{label}: {}", t("Undone"))
    } else {
        label.to_owned()
    };
    col()
        .w_full()
        .gap(8.)
        .padding(12.)
        .fill(ink().field)
        .radius(k.radius.md)
        .child(text(label).font(k.ty.small).color(k.c.text_muted))
        .child(detail)
        .help(format!("{}, r{}", edit.label, edit.revision))
}

fn edit_actions(s: &Ink, c: &Comment, edit: Option<&Entry>) -> Option<El> {
    let k = &*kit();
    let target = edit
        .and_then(|e| e.target.as_ref())
        .into_iter()
        .chain(c.node_id.as_ref())
        .find(|id| s.expanded_document.nodes.contains_key(*id))
        .cloned();
    if target.is_none() && edit.is_none() {
        return None;
    }
    let mut actions = row()
        .w_full()
        .items_center()
        .justify_between()
        .gap(4.)
        .flex_wrap();
    if let Some(target) = target {
        let accent = k.c.text_accent;
        actions = actions.child(
            Button::new(t("Show on canvas"))
                .variant(ButtonVariant::Ghost)
                .control_size(ControlSize::Small)
                .skin_with(move |skin| skin.ink(accent).icon(accent))
                .leading_with(|color| icon(&icons::EYE, 15.).color(color))
                .on_press(move |s: &mut Ink, tx: &mut Tx| {
                    if history::inspect(s, &target) {
                        dismiss_pin(s);
                        tx.blur();
                    }
                })
                .build(k)
                .key("locate"),
        );
    }
    if let Some(edit) = edit {
        let (revision, undone) = (edit.revision, edit.undone);
        let (label, glyph) = if undone {
            (t("Redo"), &icons::REDO)
        } else {
            (t("Undo"), &icons::UNDO)
        };
        actions = actions.child(
            Button::new(label)
                .variant(ButtonVariant::GhostMuted)
                .control_size(ControlSize::Small)
                .leading_with(move |color| icon(glyph, 14.).color(color))
                .on_press(move |s: &mut Ink| {
                    if undone {
                        s.redo(Some(revision))
                    } else {
                        s.undo(Some(revision))
                    }
                })
                .build(k)
                .key(format!("edit/{revision}"))
                .help(format!("{label} {}, r{revision}", edit.label)),
        );
    }
    Some(actions)
}

fn resolution(c: &Comment) -> El {
    let k = &*kit();
    let id = c.id.clone();
    let replies = Button::new(t("Replies"))
        .leading_with(|color| icon(&icons::MESSAGE, 14.).color(color))
        .on_press(move |s: &mut Ink| open_pin(s, &id))
        .build(k)
        .key("replies")
        .h(34.);
    let id = c.id.clone();
    let resolve = Button::new(t("Resolve"))
        .variant(ButtonVariant::Contrast)
        .leading_with(|color| icon(&CHECK, 15.).color(color))
        .on_press(move |s: &mut Ink| resolve(s, &id))
        .build(k)
        .key("resolve")
        .grow(1.)
        .h(34.);
    row()
        .w_full()
        .gap(6.)
        .flex_wrap()
        .child(replies)
        .child(resolve)
}
