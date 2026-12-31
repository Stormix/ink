//! Canvas comments and requests that a connected agent can take and answer.

pub(crate) mod changes;
mod comments;
pub mod directions;
mod lint;
mod memory;
mod panel;
pub mod variations;

pub use comments::{Pins, commenting, local, place, visit};
pub use panel::{ReviewPanel, has_assignments, review_open, review_panel, set_review};

use std::time::{SystemTime, UNIX_EPOCH};

use crate::widgets::Button;
use ink_model::{Command, Comment, Point, Presence};
use rune::{Color, El, Key, KeyEvent, ScrollSpec, TextEdit, Tx, col, row, text};
use rune_kit::{ButtonVariant, TextArea};
use serde_json::json;

use crate::{
    canvas::{self, Gesture},
    chrome,
    geometry::point,
    icons,
    icons::icon,
    settings::{self, Action, Group, ready, t, tf},
    shapes,
    state::{HUMAN, Ink, new_id, patch},
    theme::{ink, kit},
    widgets::{dot, header, mini, surface},
};

const CARD_WIDTH: f32 = 272.;
const CARD_HEADER: f32 = 38.;
const CARD_FOOTER: f32 = 46.;
/// Layer name and five lines of input, including field padding.
const COMPOSER_HEIGHT: f32 = CARD_HEADER + 140. + CARD_FOOTER;
const PIN: f32 = comments::SIZE;
/// From a layer's corner to its pin, which leaves the resize handle free.
const PIN_OFFSET: [f32; 2] = [8., -30.];
/// Between pins at the same place.
const STACKED: f32 = 26.;
/// How often an edit is rebuilt when someone else changes the same request first.
const ATTEMPTS: usize = 4;

#[derive(Default)]
pub struct State {
    variations: variations::State,
    directions: directions::State,
    placing: bool,
}

pub const ACTIONS: &[Action] = &[
    Action {
        id: "comment",
        title: "Comment",
        group: Group::Tools,
        keys: "C",
        words: "pin feedback note canvas chat",
        ready: ready::document,
        run: comments::toggle,
    },
    Action {
        id: "ask-agent",
        title: "Ask in Chat…",
        group: Group::Agents,
        keys: "Ctrl+Shift+A",
        words: "ask an agent mention layer delegate task",
        ready: ready::selection,
        run: ask,
    },
    Action {
        id: "see-changes",
        title: "See changes",
        group: Group::Agents,
        keys: "",
        words: "pending proposal preview draft",
        ready: |s| {
            ready::document(s)?;
            if crate::chat::previews::count(s) == 0 {
                return Err("No proposals on this page");
            }
            Ok(())
        },
        run: crate::chat::previews::review_next,
    },
    Action {
        id: ink_agent::operations::Operation::Review.id(),
        title: "Review",
        group: Group::Agents,
        keys: "",
        words: "requests assignments variations replies lint design checks selection page",
        ready: ready::document,
        run: chrome::show_requests,
    },
    variations::EXPLORE,
    directions::SHOW,
];

fn ask(s: &mut Ink, tx: &mut Tx) {
    if s.finish_drafts() {
        dismiss_pin(s);
        crate::chat::ask(s, tx);
    }
}

pub fn dismiss_pin(s: &mut Ink) {
    s.ext.requests.placing = false;
    s.ext.requests.directions.close();
    s.pins.dismiss();
}

pub fn key(s: &mut Ink, e: &KeyEvent, tx: &mut Tx) -> bool {
    let covered = s.at_home
        || s.open.is_some()
        || s.confirm.is_some()
        || settings::is_open(s)
        || shapes::icons_open(s);
    if !covered && changes::active(s).is_some() && e.key == Key::Tab && tx.focused().is_none() {
        tx.focus_next_in("changes", !e.mods.shift);
        return true;
    }
    if e.key != Key::Escape || covered || tx.text_focused() || !matches!(s.gesture, Gesture::Idle) {
        return false;
    }
    if directions::is_open(s) {
        directions::close(s, tx);
    } else if commenting(s) || is_open(s) {
        comments::cancel(s, tx);
    } else if changes::active(s).is_some() {
        changes::close(s, tx);
    } else {
        return false;
    }
    true
}

pub fn is_open(s: &Ink) -> bool {
    s.pins
        .card
        .as_deref()
        .is_some_and(|id| visible(s).any(|comment| comment.id == id))
        || directions::is_open(s)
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

/// Resolves or reopens a comment that `may` still allows.
fn set_resolved(
    s: &mut Ink,
    label: &str,
    id: &str,
    resolved: bool,
    may: fn(&Comment) -> bool,
) -> bool {
    commit(s, label, |comments| {
        let comment = comments.iter_mut().find(|c| c.id == id && may(c))?;
        comment.resolved = resolved;
        comment.updated_at = now();
        Some(())
    })
}

fn resolve(s: &mut Ink, id: &str) {
    let resolved = set_resolved(s, "Resolve request", id, true, |_| true);
    if resolved && s.pins.card.as_deref() == Some(id) {
        dismiss_pin(s);
    }
}

pub(crate) fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |time| time.as_millis() as u64)
}

// Reading

fn visible(s: &Ink) -> impl Iterator<Item = &Comment> {
    let document = s.full();
    let draft = s.pins.draft();
    let pinned = directions::pinned(s);
    document
        .comments
        .iter()
        .filter(move |c| {
            (c.request_to.is_some() && !c.resolved
                || local(c)
                    && !pinned.contains(c.id.as_str())
                    && (!c.resolved || s.pins.card.as_ref() == Some(&c.id)))
                && !draft.is_some_and(|d| d.id == c.id)
        })
        .chain(draft)
        .filter(move |c| c.page(document) == s.page_id.as_str())
}

fn agents(s: &Ink) -> impl Iterator<Item = &Presence> {
    canvas::others(s).filter(|other| other.accepts_requests)
}

/// The agent that took a request. Nobody holds it once that agent disconnects.
fn holder<'a>(s: &'a Ink, comment: &Comment) -> Option<&'a Presence> {
    agents(s).find(|agent| {
        agent.request.as_ref() == Some(&comment.id)
            && (comment.variation.is_none() || s.owner.variation_prefix(&agent.session).is_some())
    })
}

/// Where a request stands, with a colour for it.
fn status(s: &Ink, comment: &Comment) -> (Color, String) {
    let waiting = kit().c.text_faint;
    if let Some(agent) = holder(s, comment) {
        let color = kit().c.text_base;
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
    let words = if comment.variation.is_some() && to.is_empty() {
        t("Waiting for pickup by any editor").into()
    } else if comment.variation.is_some() && variations::can_pick_up(s, to, &comment.id) {
        tf("Waiting for pickup by {0}", &[name])
    } else if comment.variation.is_some() {
        tf("{0} is unavailable. Choose another editor.", &[name])
    } else if to.is_empty() {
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

fn anchor(s: &Ink, comment: &Comment) -> Option<Point> {
    let Some(node) = &comment.node_id else {
        return Some(comment.position);
    };
    s.shown().node(node)?;
    Some(s.shown().world(node).apply(comment.position))
}

/// Requests with the places of their pins. Those that lost their layer wait in the corner.
fn placed(s: &Ink) -> Vec<(&Comment, [f32; 2])> {
    let [left, top, ..] = s.insets();
    let mut out: Vec<(&Comment, [f32; 2])> = vec![];
    for comment in visible(s) {
        let at = anchor(s, comment).map(|p| {
            let [x, y] = s.view.to_screen(p);
            if local(comment) {
                [x, y - comments::SIZE]
            } else {
                [x + PIN_OFFSET[0], y + PIN_OFFSET[1]]
            }
        });
        let step = if at.is_some_and(|[_, y]| y > s.view.size[1] / 2.) {
            -STACKED
        } else {
            STACKED
        };
        let [x, mut y] = at.unwrap_or([left, top]);
        while y >= -PIN
            && y < s.view.size[1]
            && out
                .iter()
                .any(|(_, [a, b])| (a - x).abs() < STACKED && (b - y).abs() < STACKED)
        {
            y += step;
        }
        out.push((comment, [x, y]));
    }
    out
}

// Drawing

/// Keep the composer usable when the gap between floating panels is narrower than a card.
pub fn card_layer(s: &Ink) -> Option<El> {
    (!s.at_home && is_open(s)).then(|| {
        rune::el()
            .absolute(0., 0.)
            .w_full()
            .h_full()
            .overlay_target("pin-cards")
    })
}

/// The pins on the page in view, and the card of the one that is open.
pub fn overlay(s: &Ink) -> Vec<El> {
    let placed = placed(s);
    let [width, height] = s.view.size;
    let taken: Vec<_> = placed
        .iter()
        .map(|(comment, [x, y])| {
            if local(comment) {
                [*x, *y, comments::SIZE, comments::SIZE]
            } else if holder(s, comment).is_some() || !comment.replies.is_empty() {
                // About as wide as a pin with a short name on it.
                [*x, *y, 3. * PIN, PIN]
            } else {
                [*x, *y, PIN, PIN]
            }
        })
        .collect();
    let (mut out, direction) = directions::overlay(s, &taken);
    out.extend(
        placed
            .iter()
            .filter(|(_, [x, y])| *x > -200. && *y > -PIN && *x < width && *y < height)
            .map(|(comment, at)| {
                if local(comment) {
                    comments::pin(s, comment, *at)
                } else {
                    pin(s, comment, *at)
                }
            }),
    );
    if let Some(card) = direction {
        out.push(portal(card));
    } else if let Some(id) = &s.pins.card
        && let Some((comment, at)) = placed.iter().find(|(comment, _)| comment.id == *id)
    {
        let content = if local(comment) {
            comments::card(s, comment, *at)
        } else {
            card(s, *at, "Request", review(s, comment))
        };
        out.push(portal(content));
    }
    out
}

fn portal(card: El) -> El {
    rune::el()
        .key("pin-owner")
        .absolute(0., 0.)
        .portal("pin-cards", card)
}

fn pin(s: &Ink, comment: &Comment, [x, y]: [f32; 2]) -> El {
    let k = &*kit();
    let (caption, session) = match (holder(s, comment), comment.replies.last()) {
        (Some(agent), _) => (Some(agent.name.clone()), Some(&agent.session)),
        (None, Some(reply)) => (
            Some(comment.replies.len().to_string()),
            Some(&reply.session),
        ),
        (None, None) => (None, None),
    };
    let (fill, color) = (k.c.layer_01, k.c.text_base);
    let pair = session.and_then(|id| s.colors.assigned(id));
    let (left, right) = if caption.is_some() {
        (5., 8.)
    } else {
        (4., 4.)
    };
    let open = s.pins.card.as_ref() == Some(&comment.id);
    let (width, edge) = (if open { 2. } else { 1. }, crate::theme::opposite(fill));
    let (_, mut status) = status(s, comment);
    if let Some(id) = session.filter(|_| holder(s, comment).is_none()) {
        let name = comment
            .replies
            .last()
            .map_or_else(|| chrome::name(s, id), |r| r.author.as_str());
        status = format!("{name}, {status}");
    }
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
        .fill(fill)
        .border(width, edge)
        .cursor(rune::Cursor::Default)
        .role("button")
        .label(tf("Request: {0}", &[&status]))
        .help(status)
        .expanded(open)
        .on_press(move |s: &mut Ink| {
            dismiss_pin(s);
            s.pins.card = (!open).then(|| id.clone());
        })
        .child(pair.map_or_else(
            || icon(&icons::AGENT, 16.).color(color),
            |pair| crate::theme::stripe(pair).size(9., 9.),
        ))
        .children(caption.map(|caption| {
            text(caption)
                .font(k.ty.small_medium)
                .color(color)
                .truncate()
        }))
}

/// On short windows the field and its controls fit beside the pin.
fn card(s: &Ink, [x, y]: [f32; 2], title: &str, (content, button): (El, El)) -> El {
    let [left, top, right, bottom] = s.insets();
    let [width, height] = s.view.size;
    let wide = CARD_WIDTH;
    let y = y.clamp(top, (height - bottom).max(top));
    let above = y - 6. - top;
    let below = height - bottom - y - comments::SIZE - 6.;
    let beside = above.max(below) < COMPOSER_HEIGHT;
    let x = if beside {
        if x + comments::SIZE + 6. + wide <= width {
            x + comments::SIZE + 6.
        } else {
            (x - wide - 6.).max(0.)
        }
    } else if width - left - right >= wide {
        x.clamp(left, width - right - wide)
    } else {
        (x - wide / 2.).clamp(0., (width - wide).max(0.))
    };
    let (from, to, room) = if beside {
        let from = (y - CARD_HEADER)
            .min(height - bottom - COMPOSER_HEIGHT)
            .max(top);
        (Some(from), None, height - bottom - from)
    } else if below >= above {
        (Some(y + comments::SIZE + 6.), None, below)
    } else {
        (None, Some(height - y + 6.), above)
    };
    let dismiss = mini("request-close".into(), &icons::CLOSE, "Close", |s, tx| {
        dismiss_pin(s);
        tx.blur();
    });
    let tallest = (room - CARD_HEADER).clamp(96., 380.) + CARD_HEADER;
    panel(title, vec![dismiss], content, button, wide, tallest).pin(Some(x), from, None, to)
}

/// A card whose content scrolls between its title and its buttons.
fn panel(title: &str, trailing: Vec<El>, content: El, buttons: El, width: f32, tallest: f32) -> El {
    let body = kit().scroll_bar(
        col()
            .key("request-body")
            .w_full()
            .max_h(tallest - CARD_HEADER - CARD_FOOTER)
            .scroll(ScrollSpec::default())
            .child(content),
    );
    surface(
        col()
            .key("request-card")
            .w(width)
            .cursor(rune::Cursor::Default)
            .child(header(title, trailing))
            .child(body)
            .child(
                row()
                    .h(CARD_FOOTER)
                    .shrink_by(0.)
                    .px(12.)
                    .pt(8.)
                    .pb(12.)
                    .child(buttons),
            ),
    )
    .on_pointer_move_local(|s: &mut Ink, _, _| s.hover = canvas::Hover::default())
    .on_secondary_press(|_: &mut Ink, _, _| {})
    .on_wheel(|_: &mut Ink, _, tx| {
        tx.forward_wheel_to("request-body");
        false
    })
}

fn layer_name(s: &Ink, node: &str) -> El {
    let k = &*kit();
    let name = match s.shown().node(node) {
        Some(node) => tf("On {0}", &[&node.name]),
        None => t("The layer was deleted").into(),
    };
    text(name).font(k.ty.small).color(k.c.text_muted).truncate()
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
    let variation = comment.variation.is_some();
    let missing = variation
        && comment
            .node_id
            .as_ref()
            .is_none_or(|id| !s.full().nodes.contains_key(id));
    let working = variation && holder(s, comment).is_some();
    let reassigns = (comment.pending_request() && !working && !missing).then(|| {
        let id = comment.id.clone();
        let to = comment.request_to.as_deref().unwrap_or_default();
        recipients(s, to, variation, move |s, to, grant| {
            if variation {
                variations::reassign_waiting(s, &id, to, grant);
            } else {
                reassign(s, &id, to);
            }
        })
    });
    let id = comment.id.clone();
    let body = col()
        .w_full()
        .px(12.)
        .pt(12.)
        .gap(8.)
        .children(comment.node_id.as_deref().map(|node| layer_name(s, node)))
        .child(
            row()
                .w_full()
                .gap(8.)
                .items_start()
                .child(
                    holder(s, comment)
                        .map_or_else(
                            || dot(color, 7.),
                            |agent| crate::theme::stripe(s.colors.pair(&agent.session)),
                        )
                        .mt(4.),
                )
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
    let waiting = variation && comment.pending_request() && !working && !missing;
    let resolve = Button::new(t(if working {
        "Stop request"
    } else if waiting {
        "Stop waiting and keep copy"
    } else {
        "Resolve"
    }))
    .on_press(move |s: &mut Ink| {
        if working {
            variations::stop(s, &id);
        } else if waiting {
            variations::keep_waiting(s, &id);
        } else {
            resolve(s, &id);
        }
    })
    .build(k)
    .key("request-resolve");
    (body, resolve)
}

/// Who a request goes to: anyone, or one agent by name.
fn recipients(
    s: &Ink,
    current: &str,
    variation: bool,
    pick: impl Fn(&mut Ink, &str, bool) + Clone + 'static,
) -> El {
    let mut options = vec![(
        "",
        t(if variation { "Any editor" } else { "Any agent" }).to_owned(),
        false,
    )];
    if variation {
        options.extend(variations::recipients(s, current));
    } else {
        options.extend(agents(s).map(|agent| (agent.session.as_str(), agent.name.clone(), false)));
    }
    // Someone who left is still named, or the request would look unaddressed.
    if !options.iter().any(|(session, _, _)| *session == current) {
        let name = tf("{0} (unavailable)", &[chrome::name(s, current)]);
        options.push((current, name, false));
    }
    let group = crate::widgets::radio_group("request-to", t("Send to"));
    options
        .into_iter()
        .fold(group, |group, (session, name, grant)| {
            let (to, pick) = (session.to_owned(), pick.clone());
            group.item(
                crate::widgets::radio_item(
                    format!("request-to/{session}"),
                    name,
                    session == current,
                )
                .on_select(move |s: &mut Ink| pick(s, &to, grant)),
            )
        })
        .build()
}
