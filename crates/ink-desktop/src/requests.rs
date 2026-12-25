//! Requests to agents: comments pinned to a layer that a connected agent can take and answer.

mod panel;
pub mod variations;

pub use panel::{review_count, review_open, review_panel, set_review};

use std::time::{SystemTime, UNIX_EPOCH};

use ink_model::{Command, Comment, Point, Presence};
use rune::{Color, El, Key, KeyEvent, ScrollSpec, TextEdit, Tx, col, icon, row, text};
use rune_kit::{Button, ButtonVariant, RadioGroup, RadioItem, TextArea};
use serde_json::json;

use crate::{
    canvas::{self, Gesture},
    chrome,
    geometry::point,
    icons,
    settings::{self, Action, Group, ready, t, tf},
    shapes,
    state::{HUMAN, Ink, new_id, patch},
    theme::{ink, kit},
    widgets::{dot, header, mini, surface},
};

const EDITOR: &str = "request-text";
const CARD_WIDTH: f32 = 272.;
const CARD_HEADER: f32 = 38.;
const CARD_FOOTER: f32 = 46.;
const PIN: f32 = 22.;
/// From a layer's corner to its pin, which leaves the resize handle free.
const PIN_OFFSET: [f32; 2] = [8., -30.];
/// Between pins at the same place.
const STACKED: f32 = 26.;
/// How often an edit is rebuilt when someone else changes the same request first.
const ATTEMPTS: usize = 4;

#[derive(Default)]
pub struct State {
    review_tab: Option<u64>,
    variations: variations::State,
    card: Option<Card>,
    /// The request being written, and the session it goes to. Empty means any agent.
    edit: TextEdit,
    to: String,
}

enum Card {
    New {
        tab: u64,
        page: String,
        node: String,
        position: Point,
    },
    /// The request with this comment id.
    Pinned(String),
}

pub const ACTIONS: &[Action] = &[
    Action {
        id: "ask-agent",
        title: "Ask an agent…",
        group: Group::Agents,
        keys: "Ctrl+Shift+A",
        words: "request comment pin assign delegate task",
        ready: ready::single,
        run: ask,
    },
    variations::EXPLORE,
];

/// Starts a request about the selected layer. Text that was not sent yet is kept.
fn ask(s: &mut Ink, tx: &mut Tx) {
    if !s.finish_drafts() {
        return;
    }
    let Some(node) = s.single().map(str::to_owned) else {
        return;
    };
    let Some(local) = s.shown().local(&node) else {
        return;
    };
    s.ext.requests.to.clear();
    s.ext.requests.card = Some(Card::New {
        tab: s.tab_id,
        page: s.page_id.clone(),
        node,
        position: point(local.width, 0.),
    });
    tx.focus_when_shown(EDITOR, false);
}

fn close(s: &mut Ink) {
    s.ext.requests = State {
        review_tab: s.ext.requests.review_tab,
        ..State::default()
    };
}

pub fn dismiss_pin(s: &mut Ink) {
    if matches!(s.ext.requests.card, Some(Card::Pinned(_))) {
        s.ext.requests.card = None;
    }
}

pub fn key(s: &mut Ink, e: &KeyEvent, tx: &mut Tx) -> bool {
    let covered = s.at_home
        || s.open.is_some()
        || s.confirm.is_some()
        || settings::is_open(s)
        || shapes::icons_open(s);
    if e.key != Key::Escape
        || covered
        || tx.text_focused()
        || !matches!(s.gesture, Gesture::Idle)
        || !is_open(s)
    {
        return false;
    }
    close(s);
    true
}

fn is_open(s: &Ink) -> bool {
    match &s.ext.requests.card {
        Some(Card::New { tab, page, .. }) => *tab == s.tab_id && *page == s.page_id,
        Some(Card::Pinned(id)) => open_requests(s).any(|comment| comment.id == *id),
        None => false,
    }
}

// Editing

/// Commits a change to the comments, on top of what others did to them meanwhile.
fn commit(s: &mut Ink, label: &str, edit: impl Fn(&mut Vec<Comment>) -> Option<()>) -> bool {
    if !s.finish_drafts() {
        return false;
    }
    for attempt in 1..=ATTEMPTS {
        let mut comments = s.full().comments.clone();
        if edit(&mut comments).is_none() {
            return false;
        }
        let patch = patch([("comments", json!(comments))]);
        if s.apply(label, vec![Command::SetDocument { patch }]) {
            return true;
        }
        // "Apply anyway" would put the whole list back and drop replies that arrived since.
        let retry = s.notice.as_mut().and_then(|notice| notice.retry.take());
        if retry.is_none() || attempt == ATTEMPTS {
            return false;
        }
        s.notice = None;
    }
    false
}

fn send(s: &mut Ink, tx: &mut Tx) {
    let State {
        card: Some(Card::New { node, position, .. }),
        edit,
        to,
        ..
    } = &s.ext.requests
    else {
        return;
    };
    let words = edit.text.trim();
    if words.is_empty() {
        return;
    }
    let now = now();
    let comment = Comment {
        id: new_id("comment"),
        page_id: s.page_id.clone(),
        node_id: Some(node.clone()),
        position: *position,
        author: "User".into(),
        session: HUMAN.into(),
        text: words.into(),
        request_to: Some(to.clone()),
        created_at: now,
        updated_at: now,
        ..Comment::default()
    };
    if s.shown().node(node).is_none() {
        s.fail(
            t("That layer was deleted"),
            t("Copy your request and ask from another layer"),
        );
        return;
    }
    let sent = commit(s, "Ask agent", |comments| {
        comments.push(comment.clone());
        Some(())
    });
    if sent {
        close(s);
        tx.blur();
    }
}

fn reassign(s: &mut Ink, id: &str, to: &str) {
    commit(s, "Reassign request", |comments| {
        let comment = comments.iter_mut().find(|comment| comment.id == id)?;
        if comment.request_to.as_deref() == Some(to) || !comment.pending_request() {
            return None;
        }
        comment.request_to = Some(to.into());
        comment.updated_at = now();
        Some(())
    });
}

fn resolve(s: &mut Ink, id: &str) {
    let resolved = commit(s, "Resolve request", |comments| {
        let comment = comments.iter_mut().find(|comment| comment.id == id)?;
        comment.resolved = true;
        comment.updated_at = now();
        Some(())
    });
    if resolved && matches!(&s.ext.requests.card, Some(Card::Pinned(open)) if open == id) {
        s.ext.requests.card = None;
    }
}

pub(crate) fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |time| time.as_millis() as u64)
}

// Reading

/// Requests on the page in view that nobody resolved.
fn open_requests(s: &Ink) -> impl Iterator<Item = &Comment> {
    let document = s.full();
    document.comments.iter().filter(move |comment| {
        comment.request_to.is_some()
            && !comment.resolved
            && comment.page(document) == s.page_id.as_str()
    })
}

fn agents(s: &Ink) -> impl Iterator<Item = &Presence> {
    canvas::others(s).filter(|other| !other.human)
}

/// The agent that took a request. Nobody holds it once that agent disconnects.
fn holder<'a>(s: &'a Ink, comment: &Comment) -> Option<&'a Presence> {
    agents(s).find(|agent| agent.request.as_ref() == Some(&comment.id))
}

/// Where a request stands, with a colour for it.
fn status(s: &Ink, comment: &Comment) -> (Color, String) {
    let waiting = kit().c.text_faint;
    if let Some(agent) = holder(s, comment) {
        let color = s.colors.color(&agent.session);
        return (color, tf("{0} is working on it", &[&agent.name]));
    }
    if comment.variation.as_ref().is_some_and(|v| v.stopped) {
        return (waiting, t("Stopped").into());
    }
    if !comment.pending_request() {
        let answered = t("Answered. Resolve it once you’ve checked the work.");
        return (ink().live, answered.into());
    }
    let to = comment.request_to.as_deref().unwrap_or_default();
    let name = chrome::name(s, to);
    let words = if to.is_empty() {
        t("Waiting for any agent").into()
    } else if agents(s).any(|agent| agent.session == to) {
        tf("Waiting for {0}", &[name])
    } else {
        tf(
            "{0} isn’t connected. You can send this to another agent.",
            &[name],
        )
    };
    (waiting, words)
}

/// A place on a layer, on screen. `None` when the layer is gone.
fn on_layer(s: &Ink, node: &str, position: Point) -> Option<[f32; 2]> {
    let shown = s.shown();
    shown.node(node)?;
    let [x, y] = s.view.to_screen(shown.world(node).apply(position));
    Some([x + PIN_OFFSET[0], y + PIN_OFFSET[1]])
}

/// Requests with the places of their pins. Those that lost their layer wait in the corner.
fn placed(s: &Ink) -> Vec<(&Comment, [f32; 2])> {
    let [left, top, ..] = s.insets();
    let mut out: Vec<(&Comment, [f32; 2])> = vec![];
    for comment in open_requests(s) {
        let at = match &comment.node_id {
            Some(node) => on_layer(s, node, comment.position),
            None => Some(s.view.to_screen(comment.position)),
        };
        let step = if at.is_some() { -STACKED } else { STACKED };
        let [x, mut y] = at.unwrap_or([left, top]);
        while y >= -PIN
            && y < s.view.size[1]
            && out
                .iter()
                .any(|(_, [a, b])| (a - x).abs() < STACKED && (b - y).abs() < PIN)
        {
            y += step;
        }
        out.push((comment, [x, y]));
    }
    out
}

// Drawing

/// The pins on the page in view, and the card of the one that is open.
pub fn overlay(s: &Ink) -> Vec<El> {
    let placed = placed(s);
    let [width, height] = s.view.size;
    let mut out: Vec<El> = placed
        .iter()
        .filter(|(_, [x, y])| *x > -200. && *y > -PIN && *x < width && *y < height)
        .map(|(comment, at)| pin(s, comment, *at))
        .collect();
    match &s.ext.requests.card {
        Some(Card::New { node, position, .. }) if is_open(s) => {
            let [left, top, ..] = s.insets();
            let at = on_layer(s, node, *position).unwrap_or([left, top]);
            out.push(card(s, at, "Ask an agent", compose(s, node)));
        }
        Some(Card::Pinned(id)) => {
            if let Some((comment, at)) = placed.iter().find(|(comment, _)| comment.id == *id) {
                out.push(card(s, *at, "Request", review(s, comment)));
            }
        }
        _ => {}
    }
    out
}

fn pin(s: &Ink, comment: &Comment, [x, y]: [f32; 2]) -> El {
    let k = &*kit();
    let ink = ink();
    let (caption, session) = match (holder(s, comment), comment.replies.last()) {
        (Some(agent), _) => (Some(agent.name.clone()), Some(&agent.session)),
        (None, Some(reply)) => (
            Some(comment.replies.len().to_string()),
            Some(&reply.session),
        ),
        (None, None) => (None, None),
    };
    let (fill, color) = match session {
        Some(session) => (s.colors.color(session), ink.on_presence),
        None => (k.c.bg_base, k.c.text_base),
    };
    let (left, right) = if caption.is_some() {
        (5., 8.)
    } else {
        (4., 4.)
    };
    let open = matches!(&s.ext.requests.card, Some(Card::Pinned(id)) if *id == comment.id);
    let (width, edge) = if open {
        (2., ink.selection)
    } else if session.is_some() {
        (1., ink.presence_edge)
    } else {
        (1., k.c.border_strong)
    };
    let (_, status) = status(s, comment);
    let id = comment.id.clone();
    k.interactive(row())
        .key(format!("request/{id}"))
        .absolute(x, y)
        .h(PIN)
        .min_w(PIN)
        .max_w(160.)
        .pl(left)
        .pr(right)
        .gap(4.)
        .center()
        .radius(PIN / 2.)
        .fill(fill)
        .border(width, edge)
        .cursor(rune::Cursor::Default)
        .role("button")
        .label(tf("Request: {0}", &[&status]))
        .help(status)
        .expanded(open)
        .on_press(move |s: &mut Ink| {
            s.ext.requests.card = (!open).then(|| Card::Pinned(id.clone()));
        })
        .child(icon(&icons::AGENT, 13.).color(color))
        .children(caption.map(|caption| {
            text(caption)
                .font(k.ty.small_medium)
                .color(color)
                .truncate()
        }))
}

/// A panel under a pin, or over it in the lower half of the canvas.
fn card(s: &Ink, [x, y]: [f32; 2], title: &str, (content, button): (El, El)) -> El {
    let [left, top, right, bottom] = s.insets();
    let [width, height] = s.view.size;
    let wide = CARD_WIDTH.min(width - left - right).max(200.);
    let x = x.min(width - right - wide).max(left);
    let y = y.clamp(top, (height - bottom).max(top));
    let under = y < height / 2.;
    let (from, to, room) = if under {
        let from = y + PIN + 6.;
        (Some(from), None, height - bottom - from)
    } else {
        let to = height - y + 6.;
        (None, Some(to), height - to - top)
    };
    let dismiss = mini("request-close".into(), &icons::CLOSE, "Close", |s, tx| {
        close(s);
        tx.blur();
    });
    let body = kit().scroll_bar(
        col()
            .key("request-body")
            .w_full()
            .max_h((room - CARD_HEADER).clamp(96., 380.) - CARD_FOOTER)
            .scroll(ScrollSpec::default())
            .child(content),
    );
    surface(
        col()
            .key("request-card")
            .w(wide)
            .cursor(rune::Cursor::Default)
            .child(header(title, vec![dismiss]))
            .child(body)
            .child(
                row()
                    .h(CARD_FOOTER)
                    .shrink_by(0.)
                    .px(12.)
                    .pt(10.)
                    .pb(12.)
                    .child(button),
            ),
    )
    // The card is part of the canvas, which would pan instead.
    .on_pointer_move_local(|s: &mut Ink, _, _| s.hover = canvas::Hover::default())
    .on_secondary_press(|_: &mut Ink, _, _| {})
    .on_wheel(|_: &mut Ink, _, tx| {
        tx.forward_wheel_to("request-body");
        false
    })
    .pin(Some(x), from, None, to)
}

fn layer_name(s: &Ink, node: &str) -> El {
    let k = &*kit();
    let name = match s.shown().node(node) {
        Some(node) => tf("On {0}", &[&node.name]),
        None => t("The layer was deleted").into(),
    };
    text(name).font(k.ty.small).color(k.c.text_muted).truncate()
}

fn compose(s: &Ink, node: &str) -> (El, El) {
    let k = &*kit();
    let State { edit, to, .. } = &s.ext.requests;
    let field = TextArea::new(edit)
        .label(t("Request"))
        .placeholder(t("What should the agent do?"))
        .width(None)
        .auto_grow(3, 8)
        .on_edit(|s: &mut Ink| &mut s.ext.requests.edit)
        .on_submit(send)
        .on_key(|s: &mut Ink, e, tx| {
            let done = e.key == Key::Escape;
            if done {
                close(s);
                tx.blur();
            }
            done
        })
        .build(k);
    let body = col()
        .w_full()
        .px(12.)
        .pt(12.)
        .gap(10.)
        .child(layer_name(s, node))
        .child(
            col()
                .key(EDITOR)
                .w_full()
                .child(field)
                .on_wheel(|_: &mut Ink, _, tx| {
                    tx.forward_wheel_to("scroll");
                    false
                }),
        )
        .child(recipients(s, to, false, |s, to| {
            s.ext.requests.to = to.into()
        }));
    let send = Button::new(t("Send request"))
        .variant(ButtonVariant::Contrast)
        .disabled(edit.text.trim().is_empty())
        .on_press(send)
        .build(k)
        .key("request-send");
    (body, send)
}

fn review(s: &Ink, comment: &Comment) -> (El, El) {
    let k = &*kit();
    let (color, words) = status(s, comment);
    let said = |session: &str, author: &str, words: &str| {
        let who = if session == HUMAN { t("You") } else { author };
        col()
            .w_full()
            .gap(2.)
            .child(
                text(who.to_owned())
                    .font(k.ty.small_medium)
                    .color(k.c.text_muted)
                    .truncate(),
            )
            .child(
                text(words.to_owned())
                    .font(k.ty.ui)
                    .color(k.c.text_base)
                    .wrap_anywhere(),
            )
    };
    let reassigns = comment.pending_request().then(|| {
        let id = comment.id.clone();
        let to = comment.request_to.as_deref().unwrap_or_default();
        recipients(s, to, comment.variation.is_some(), move |s, to| {
            reassign(s, &id, to)
        })
    });
    let id = comment.id.clone();
    let body = col()
        .w_full()
        .px(12.)
        .pt(12.)
        .gap(10.)
        .children(comment.node_id.as_deref().map(|node| layer_name(s, node)))
        .child(
            row()
                .w_full()
                .gap(7.)
                .items_start()
                .child(dot(color, 7.).mt(4.))
                .child(
                    text(words)
                        .font(k.ty.small)
                        .color(k.c.text_muted)
                        .grow(1.)
                        .min_w(0.)
                        .wrap(),
                ),
        )
        .child(said(&comment.session, &comment.author, &comment.text))
        .children(
            comment
                .replies
                .iter()
                .map(|reply| said(&reply.session, &reply.author, &reply.text)),
        )
        .children(reassigns);
    let resolve = Button::new(t("Resolve"))
        .on_press(move |s: &mut Ink| resolve(s, &id))
        .build(k)
        .key("request-resolve");
    (body, resolve)
}

/// Who a request goes to: anyone, or one agent by name.
fn recipients(
    s: &Ink,
    current: &str,
    editors: bool,
    pick: impl Fn(&mut Ink, &str) + Clone + 'static,
) -> El {
    let mut options = vec![(
        "",
        t(if editors { "Any editor" } else { "Any agent" }).to_owned(),
    )];
    options.extend(
        agents(s)
            .filter(|p| !editors || s.access.level(&p.session) == ink_agent::Level::Edit)
            .map(|agent| (agent.session.as_str(), agent.name.clone())),
    );
    // Someone who left is still named, or the request would look unaddressed.
    if !options.iter().any(|(session, _)| *session == current) {
        let name = tf("{0} (not connected)", &[chrome::name(s, current)]);
        options.push((current, name));
    }
    let group = RadioGroup::new()
        .key("request-to")
        .label(t("Send to"))
        .gap(8.);
    options
        .into_iter()
        .fold(group, |group, (session, name)| {
            let (to, pick) = (session.to_owned(), pick.clone());
            group.item(
                RadioItem::new(name, session == current)
                    .key(format!("request-to/{session}"))
                    .on_select(move |s: &mut Ink| pick(s, &to)),
            )
        })
        .build(&kit())
}
