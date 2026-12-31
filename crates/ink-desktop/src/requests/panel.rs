//! Open requests across this design. Their pins still own the conversation and assignment.

use std::{cmp::Reverse, collections::HashMap};

use crate::widgets::Button;
use ink_engine::Entry;
use ink_model::Comment;
use rune::{El, Icon, ScrollSpec, Tx, col, row, text};
use rune_kit::ButtonVariant;

use super::{dismiss_pin, holder, resolve};
use crate::{
    chrome,
    extensions::history,
    icons,
    icons::icon,
    settings::{self, t, tf},
    state::Ink,
    theme::space::{self, EDGE},
    theme::{ink, kit, weighted},
    widgets::{avatar, dot, right_panel, row_chevron, surface},
};

static CHECK: Icon = Icon {
    name: "request-resolve",
    view: 24.,
    body: r#"<path fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round" d="M4 12L9 17L20 6"/>"#,
};

#[derive(Default)]
pub struct ReviewPanel {
    pub(super) memory: super::memory::Memory,
    pub(super) changes: Option<super::changes::Review>,
    scroll_y: f32,
    pub(super) checks: Option<super::lint::Run>,
}

pub fn review_open(s: &Ink) -> bool {
    s.request_review.is_some()
}

pub fn set_review(s: &mut Ink, open: bool) {
    if open {
        s.request_review.get_or_insert_default().changes = None;
    } else {
        s.request_review = None;
    }
}

fn requests(s: &Ink) -> impl Iterator<Item = &Comment> {
    s.full()
        .comments
        .iter()
        .filter(|c| c.request_to.is_some() && !c.resolved)
}

pub fn has_assignments(s: &Ink) -> bool {
    requests(s).next().is_some()
}

pub(super) fn open_pin(s: &mut Ink, id: &str) {
    let Some(c) = requests(s).find(|c| c.id == id) else {
        return;
    };
    let page = c.page(s.full()).to_owned();
    let target = c.node_id.clone().filter(|id| s.resting_node(id).is_some());
    if let Some(target) = target {
        if !history::inspect(s, &target) {
            return;
        }
    } else if !s.show_page(&page) {
        return;
    }
    dismiss_pin(s);
    s.pins.card = Some(id.to_owned());
}

pub fn review_panel(s: &Ink) -> El {
    if let Some(review) = super::changes::active(s) {
        return super::changes::panel(s, review);
    }
    let k = &*kit();
    let scroll_y = s.request_review.as_ref().map_or(0., |r| r.scroll_y);
    let tab = s.tab_id;
    let list = k.scroll_bar(
        col()
            .key("request-list")
            .w_full()
            .h(s.right_panel_height())
            .scroll(ScrollSpec::default())
            .on_mount_any(move |tx| {
                if scroll_y > 0. {
                    tx.scroll_to_instant("request-list", 0., scroll_y);
                }
            })
            .on_scroll_offset_state(move |s: &mut Ink, pos, tx| {
                if s.tab_id == tab
                    && let Some(review) = &mut s.request_review
                {
                    review.scroll_y = pos.offset[1];
                }
                tx.live_only();
            })
            .role("list")
            .label(t("Review"))
            .child(super::lint::panel(s))
            .child(super::memory::panel(s))
            .child(contents(s)),
    );
    right_panel(
        s,
        surface(
            col()
                .key("requests")
                .child(chrome::panel_tabs(s))
                .child(list),
        )
        .clip_rounded(k.radius.xl),
    )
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
    if !sets.is_empty() || !answered.is_empty() {
        body = body.pt(12.);
    }
    for (i, set) in sets.iter().rev().enumerate() {
        let group = super::variations::group(s, set);
        body = body.child(if i == 0 { group } else { group.pt(12.) });
    }
    let mut ruled = answered.is_empty();
    if !ruled {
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
        let top = if std::mem::take(&mut ruled) { 0. } else { 1. };
        body = body.child(
            col()
                .w_full()
                .px(8.)
                .py(16.)
                .gap(8.)
                .border_sides([top, 0., 0., 0.], k.c.border_base)
                .child(
                    text(t(heading))
                        .font(ink().title)
                        .color(k.c.text_base)
                        .mx(8.),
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
        row()
            .size(22., 22.)
            .center()
            .child(icon(&icons::QUEUED, 16.).color(k.c.icon_muted))
    } else {
        avatar(s, session, name).size(22., 22.)
    };
    let context = c
        .node_id
        .as_deref()
        .and_then(|id| s.resting_node(id))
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
                .max_w(0.55 * (settings::inspector_width() - 96.))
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
        .child(row_chevron())
}

fn pending(s: &Ink, c: &Comment) -> El {
    let k = &*kit();
    let id = c.id.clone();
    k.interactive(
        col()
            .key(format!("review/{id}"))
            .w_full()
            .px(8.)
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
                .px(8.)
                .mx(-8.)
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
        .gap(8.)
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
        .px(EDGE)
        .pb(24.)
        .gap(16.)
        .child(status)
        .child(
            text(c.text.as_str())
                .font(weighted(ink().reading, 600.))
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
        .child(super::memory::from_comment(c))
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
        .find(|id| s.resting_node(id).is_some())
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
                .skin_with(move |skin| skin.ink(accent).icon(accent))
                .leading_with(|color| icon(&icons::EYE, 16.).color(color))
                .on_press(move |s: &mut Ink, tx: &mut Tx| {
                    if history::inspect(s, &target) {
                        dismiss_pin(s);
                        tx.blur();
                    }
                })
                .build(k)
                .h(space::SMALL)
                .px(space::ROW)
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
                .leading_with(move |color| icon(glyph, 16.).color(color))
                .on_press(move |s: &mut Ink| {
                    if undone {
                        s.redo(Some(revision))
                    } else {
                        s.undo(Some(revision))
                    }
                })
                .build(k)
                .h(space::SMALL)
                .px(space::ROW)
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
        .leading_with(|color| icon(&icons::MESSAGE, 16.).color(color))
        .on_press(move |s: &mut Ink| open_pin(s, &id))
        .build(k)
        .key("replies")
        .h(34.);
    let id = c.id.clone();
    let resolve = Button::new(t("Resolve"))
        .variant(ButtonVariant::Contrast)
        .leading_with(|color| icon(&CHECK, 16.).color(color))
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
