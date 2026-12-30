//! The direction of a design, pinned beside the name of each frame that keeps to it.

use std::collections::{HashMap, HashSet};

use ink_model::Brief;
use rune::el;

use super::*;
use crate::{
    canvas::{LABEL_HEIGHT, NAMED},
    state::Offer,
    theme::space::{FIELD, LABEL, TIGHT},
    widgets::avatar,
};

/// Between a frame's name and its pin.
const GAP: f32 = 4.;
/// A narrower frame on screen shows a mark in place of the pin, and none if it only follows.
const NARROW: f32 = 64.;
const MARK: f32 = 8.;
const WIDE: f32 = 304.;
const TALLEST: f32 = 560.;
/// From the frame to the card, past the comments at the frame's corner.
const ASIDE: f32 = 32.;
const LISTED: usize = 6;
const TIP: usize = 90;

#[derive(Default)]
pub struct State {
    hidden: bool,
    /// The frame whose direction is open.
    open: Option<String>,
    /// The frame whose pin is under the pointer.
    hover: Option<String>,
    /// How wide each frame's name came out, to put the pin after it.
    names: HashMap<String, f32>,
}

/// A frame's direction, and whether the frame states it or follows another one.
#[derive(Clone, Copy)]
struct Kept<'a> {
    comment: &'a Comment,
    frame: &'a str,
    stated: bool,
}

pub const SHOW: Action = Action {
    id: "show-directions",
    title: "Show directions",
    group: Group::Canvas,
    keys: "",
    words: "hide direction pins idea audience outline brief design",
    ready: |s| {
        ready::document(s)?;
        s.full()
            .directions()
            .next()
            .map(|_| ())
            .ok_or("No design here has a direction")
    },
    run: |s, _| {
        if hidden(s) {
            show(s);
        } else {
            hide(s);
        }
    },
};

pub fn hidden(s: &Ink) -> bool {
    s.ext.requests.directions.hidden
}

pub fn show(s: &mut Ink) {
    s.ext.requests.directions.hidden = false;
}

fn hide(s: &mut Ink) {
    dismiss_pin(s);
    s.ext.requests.directions.hidden = true;
    s.say(t("Direction pins hidden"), "");
    s.offer(Offer::Directions);
}

impl State {
    pub(super) fn close(&mut self) {
        self.open = None;
        self.hover = None;
    }
}

// Reading

/// Comments that are the direction of the frame they are on, which shows its pin instead of theirs.
pub(super) fn pinned(s: &Ink) -> HashSet<&str> {
    let kept = kept(s).into_iter();
    kept.filter(|k| k.stated)
        .map(|k| k.comment.id.as_str())
        .collect()
}

/// The direction of each frame on this page. The one a frame states counts before one it follows,
/// and the newest before older ones.
fn kept(s: &Ink) -> Vec<Kept<'_>> {
    let mut found: HashMap<&str, Kept> = HashMap::new();
    for comment in s.full().directions() {
        let own = comment.node_id.as_deref().map(|frame| (frame, true));
        let others = comment.followed_by.iter().map(|id| (id.as_str(), false));
        for (frame, stated) in own.into_iter().chain(others) {
            let next = (stated, comment.created_at);
            if found
                .get(frame)
                .is_none_or(|k| (k.stated, k.comment.created_at) <= next)
            {
                found.insert(
                    frame,
                    Kept {
                        comment,
                        frame,
                        stated,
                    },
                );
            }
        }
    }
    let shown = s.shown();
    let roots = shown.document.roots.iter();
    roots
        .filter_map(|id| found.remove(id.as_str()))
        .filter(|k| {
            let node = shown.node(k.frame);
            node.is_some_and(|node| node.visible && crate::edit::is_open_frame(node))
        })
        .collect()
}

pub(super) fn is_open(s: &Ink) -> bool {
    let open = s.ext.requests.directions.open.as_ref();
    !hidden(s) && open.is_some_and(|frame| kept(s).iter().any(|k| k.frame == frame))
}

/// The other frames that follow a direction and still exist.
fn followers<'a>(s: &'a Ink, comment: &'a Comment) -> impl Iterator<Item = &'a String> {
    let nodes = &s.full().nodes;
    let ids = comment.followed_by.iter();
    ids.filter(|id| nodes.contains_key(*id))
}

/// How wide a pin or its mark is beside the name of a frame of this width. The open one always
/// shows, so that its card has something to belong to.
fn size(s: &Ink, kept: &Kept, width: f32) -> Option<f32> {
    let open = s.ext.requests.directions.open.as_deref() == Some(kept.frame);
    if width >= NARROW {
        Some(PIN)
    } else {
        (kept.stated || open).then_some(MARK)
    }
}

fn frame_name(s: &Ink, id: &str) -> String {
    let nodes = &s.full().nodes;
    nodes.get(id).map(|n| n.name.clone()).unwrap_or_default()
}

/// How much of each frame's name row its pin takes.
pub fn room(s: &Ink) -> HashMap<String, f32> {
    if hidden(s) {
        return HashMap::new();
    }
    kept(s)
        .into_iter()
        .filter_map(|k| {
            let width = s.view.rect(s.shown().item(k.frame)?.bounds)[2];
            Some((k.frame.to_owned(), size(s, &k, width)? + GAP))
        })
        .collect()
}

/// Keeps how wide a frame's name was drawn. False when that is what it was.
pub fn named(s: &mut Ink, frame: &str, width: f32) -> bool {
    let names = &mut s.ext.requests.directions.names;
    if names.get(frame).is_some_and(|w| (w - width).abs() < 0.5) {
        return false;
    }
    names.insert(frame.to_owned(), width);
    true
}

// Editing

fn retire(s: &mut Ink, id: &str) {
    let label = "Retire direction";
    let comment = s.full().directions().find(|c| c.id == id);
    let count = 1 + comment.map_or(0, |c| followers(s, c).count());
    if !set_resolved(s, label, id, true, |c| !c.resolved) {
        return;
    }
    dismiss_pin(s);
    s.say(
        settings::tn(
            count,
            "Direction retired on {0} frame",
            "Direction retired on {0} frames",
        ),
        "",
    );
    let mut latest = s.changes.iter().rev();
    let made = latest.find(|c| c.author == HUMAN && c.label == label);
    if let Some(revision) = made.map(|change| change.revision) {
        s.offer(Offer::Undo(revision));
    }
}

/// Shows a frame with its direction open.
pub(super) fn visit(s: &mut Ink, frame: &str, tx: &mut Tx) {
    let page = s.full().page_of(frame).map(str::to_owned);
    if !page.is_some_and(|page| s.show_page(&page)) {
        return;
    }
    dismiss_pin(s);
    show(s);
    let Some(bounds) = s.shown().item(frame).map(|item| item.bounds) else {
        return;
    };
    let [left, top, right, bottom] = s.insets();
    let [width, height] = s.view.size;
    let [x, y, w, _] = s.view.rect(bounds);
    let above = top + LABEL_HEIGHT;
    if x < left || x + w.min(PIN) > width - right || y < above || y > height - bottom - PIN {
        let zoom = s.view.camera.zoom;
        s.set_camera(ink_model::Camera {
            x: bounds.x + bounds.width / 2. - (left - right) / (2. * zoom),
            y: bounds.y + (height / 2. - above - PIN) / zoom,
            zoom,
        });
    }
    s.ext.requests.directions.open = Some(frame.to_owned());
    if tx.by_keys() {
        tx.focus(key_of(frame), true);
    } else {
        tx.blur();
    }
}

/// Closes the card and leaves the keyboard on its pin.
pub(super) fn close(s: &mut Ink, tx: &mut Tx) {
    let frame = s.ext.requests.directions.open.take();
    dismiss_pin(s);
    match frame {
        Some(frame) => tx.focus(key_of(&frame), true),
        None => tx.blur(),
    }
}

fn key_of(frame: &str) -> String {
    format!("direction/pin/{frame}")
}

// Drawing

/// The pins beside frame names, clear of `others`, and the card of the open one.
pub(super) fn overlay(s: &Ink, others: &[[f32; 4]]) -> (Vec<El>, Option<El>) {
    if hidden(s) {
        return (vec![], None);
    }
    let kept = kept(s);
    let state = &s.ext.requests.directions;
    let at = |frame: &Option<String>| {
        let frame = frame.as_deref()?;
        kept.iter().find(|k| k.frame == frame)
    };
    let open = at(&state.open);
    let lit = [open, at(&state.hover)].map(|k| k.map(|k| k.comment.id.as_str()));
    let pins = kept
        .iter()
        .filter_map(|k| pin(s, *k, lit.contains(&Some(&k.comment.id)), others))
        .collect();
    (pins, open.and_then(|k| card(s, *k, &kept)))
}

/// `lit` is for every frame of the direction that is open or under the pointer.
fn pin(s: &Ink, kept: Kept, lit: bool, others: &[[f32; 4]]) -> Option<El> {
    let state = &s.ext.requests.directions;
    let [x, y, w, _] = s.view.rect(s.shown().item(kept.frame)?.bounds);
    let [width, height] = s.view.size;
    let y = y - PIN - 2.;
    let size = size(s, &kept, w)?;
    let narrow = size == MARK;
    let open = state.open.as_deref() == Some(kept.frame);
    let over = state.hover.as_deref() == Some(kept.frame);
    if y < -PIN || y > height || x > width {
        return None;
    }
    let mut left = if w < NAMED {
        x
    } else {
        let most = (w - size - GAP).max(0.);
        let name = state.names.get(kept.frame).copied();
        x + name.unwrap_or(most).min(most) + GAP
    };
    // Comments stay on their exact spot, so this pin makes way.
    let mut moved = true;
    while moved {
        moved = false;
        for [ox, oy, ow, oh] in others {
            if left < ox + ow && left + size > *ox && y < oy + oh && y + PIN > *oy {
                left = ox + ow + GAP;
                moved = true;
            }
        }
    }
    if left > width || left + PIN < 0. {
        return None;
    }
    // The mark keeps its place when it grows into the pin.
    let left = if narrow {
        left - (PIN - MARK) / 2.
    } else {
        left
    };

    let k = &*kit();
    let ink = ink();
    let pair = (!local(kept.comment)).then(|| s.colors.pair(&kept.comment.session));
    let color = k.c.text_base;
    let text = kept.comment.text.strip_prefix(Comment::DIRECTION);
    let idea = short(text.unwrap_or_default());
    let words = if kept.stated {
        tf("Direction: {0}", &[&idea])
    } else {
        let head = kept.comment.node_id.as_deref().unwrap_or_default();
        tf("Follows {0}: {1}", &[&frame_name(s, head), &idea])
    };
    let words = if pair.is_some() {
        format!("{}, {words}", kept.comment.author)
    } else {
        words
    };
    let mut button = k
        .interactive(row())
        .key(key_of(kept.frame))
        .absolute(left, y)
        .size(PIN, PIN)
        .center()
        .radius(k.radius.sm)
        .cursor(rune::Cursor::Default)
        .role("button")
        .focusable(true)
        .press_on_return()
        .keyboard_focus_only()
        .label(words.clone())
        .help(words)
        .expanded(open)
        .on_press({
            let frame = kept.frame.to_owned();
            move |s: &mut Ink, tx: &mut Tx| {
                if open {
                    close(s, tx);
                } else if s.finish_drafts() {
                    dismiss_pin(s);
                    s.ext.requests.directions.open = Some(frame.clone());
                }
            }
        })
        .on_hover_change({
            let frame = kept.frame.to_owned();
            move |s: &mut Ink, over, _: &mut Tx| {
                let hover = &mut s.ext.requests.directions.hover;
                if over {
                    *hover = Some(frame.clone());
                } else {
                    hover.take_if(|hovered| *hovered == frame);
                }
            }
        });
    if narrow && !open && !over {
        let mark = pair.map_or_else(|| el().fill(color), crate::theme::stripe);
        return Some(
            button.child(
                mark.size(MARK, MARK)
                    .border(1., crate::theme::opposite(color)),
            ),
        );
    }

    let sign = if kept.stated {
        color
    } else if lit {
        k.c.text_base
    } else {
        ink.frame_label
    };
    if open {
        button = button.fill(k.c.bg_base).border(2., ink.selection);
    } else if over && kept.stated {
        button = button.fill(k.c.layer_01).border(1., k.c.text_muted);
    } else if kept.stated || lit {
        button = button.fill(k.c.bg_base).border(1., k.c.border_strong);
    }
    Some(
        button
            .child(icon(&icons::DIRECTION, 16.).color(sign))
            .children(pair.map(|p| crate::theme::stripe(p).size(16., 3.).absolute(4., 1.))),
    )
}

/// An idea on one line, for a tooltip.
fn short(idea: &str) -> String {
    let line = idea.lines().next().unwrap_or_default().trim();
    if line.chars().count() <= TIP {
        return line.to_owned();
    }
    let cut: String = line.chars().take(TIP).collect();
    format!("{}…", cut.trim_end())
}

fn card(s: &Ink, kept: Kept, all: &[Kept]) -> Option<El> {
    let [left, top, right, bottom] = s.insets();
    let [width, height] = s.view.size;
    let [x, y, w, _] = s.view.rect(s.shown().item(kept.frame)?.bounds);
    let start = y - LABEL_HEIGHT - 12.;
    let (x, from) = if x + w + ASIDE + WIDE <= width - right {
        ((x + w + ASIDE).max(left), start)
    } else if x - WIDE - 8. >= left {
        (x - WIDE - 8., start)
    } else {
        // Under the name, which keeps the pin in view.
        (x.clamp(left, (width - right - WIDE).max(left)), y + 6.)
    };
    let least = (height - bottom - COMPOSER_HEIGHT).max(top);
    let from = from.clamp(top, least);
    let tallest = (height - bottom - from).clamp(180., TALLEST);
    let x = x.min((width - WIDE).max(0.));
    let trailing = vec![
        mini(
            "direction/hide".into(),
            &icons::EYE_OFF,
            "Hide direction pins",
            |s, tx| {
                hide(s);
                tx.blur();
            },
        ),
        mini("request-close".into(), &icons::CLOSE, "Close", close),
    ];
    // A frame can get a newer direction while others still follow its old one, whose own card is
    // gone then.
    let id = &kept.comment.id;
    let retires = kept.stated
        || kept.comment.page(s.full()) == s.page_id
            && !all.iter().any(|k| k.stated && k.comment.id == *id);
    Some(
        panel(
            "Direction",
            trailing,
            body(s, kept),
            actions(kept, retires),
            WIDE,
            tallest,
        )
        .key(format!("direction/card/{id}"))
        .pin(Some(x), Some(from), None, None),
    )
}

fn body(s: &Ink, kept: Kept) -> El {
    let k = &*kit();
    let c = kept.comment;
    let parts = Brief::read(&c.text);
    let words = |words: &str| {
        text(words.to_owned())
            .font(k.ty.ui)
            .color(k.c.text_base)
            .wrap_anywhere()
            .selectable(true)
    };
    let part = |title: &str| {
        col().w_full().gap(2.).child(
            text(t(title).to_owned())
                .font(k.ty.small_medium)
                .color(k.c.text_muted)
                .truncate(),
        )
    };
    let head = c.node_id.as_deref().unwrap_or_default();
    let you = local(c);
    let mut by = row().w_full().gap(LABEL).items_center();
    if !you {
        by = by.child(avatar(s, &c.session, &c.author));
    }
    by = by.child(
        text(if you {
            t("You").to_owned()
        } else {
            c.author.clone()
        })
        .font(k.ty.small_medium)
        .color(k.c.text_base)
        .truncate(),
    );
    let mut out = col().w_full().px(FIELD).pt(FIELD).pb(TIGHT).gap(FIELD);
    if kept.stated {
        by = by.child(layer_name(s, head));
    } else {
        let title = tf("{0} follows", &[&frame_name(s, kept.frame)]);
        out = out.child(part(&title).child(link(s, head)));
    }
    out = out.child(by).child(
        text(parts.idea.clone())
            .font(k.ty.body_medium)
            .color(k.c.text_base)
            .wrap_anywhere()
            .selectable(true),
    );
    if !parts.audience.is_empty() {
        out = out.child(part("For").child(words(&parts.audience)));
    }
    if !parts.outline.is_empty() {
        let steps = parts.outline.iter().enumerate().map(|(index, step)| {
            row()
                .w_full()
                .items_start()
                .child(
                    text((index + 1).to_string())
                        .font(k.ty.ui)
                        .color(k.c.text_muted)
                        .w(if parts.outline.len() > 9 { 22. } else { 16. })
                        .shrink_by(0.),
                )
                .child(words(step).grow(1.).min_w(0.))
        });
        out = out.child(part("Outline").children(steps));
    }
    if !parts.system.is_empty() {
        out = out.child(part("System").child(words(&parts.system)));
    }
    for reply in &c.replies {
        out = out.child(part(&reply.author).child(words(&reply.text)));
    }
    if kept.stated {
        let followers: Vec<_> = followers(s, c).collect();
        if !followers.is_empty() {
            let more = followers.len().saturating_sub(LISTED);
            out = out.child(
                part("Followed by")
                    .children(followers.iter().take(LISTED).map(|id| link(s, id)))
                    .children((more > 0).then(|| {
                        text(tf("and {0} more", &[&more.to_string()]))
                            .font(k.ty.small)
                            .color(k.c.text_muted)
                    })),
            );
        }
        out = out.child(
            text(t("Agents keep to this on new frames until you retire it."))
                .font(k.ty.small)
                .color(k.c.text_muted)
                .wrap(),
        );
    }
    out
}

/// A frame of the same design, which opens there.
fn link(s: &Ink, frame: &str) -> El {
    let k = &*kit();
    let name = frame_name(s, frame);
    let to = frame.to_owned();
    k.interactive(row())
        .key(format!("direction/go/{frame}"))
        .w_full()
        .h(26.)
        .gap(LABEL)
        .pr(TIGHT)
        .items_center()
        .radius(k.radius.sm)
        .role("button")
        .focusable(true)
        .press_on_return()
        .keyboard_focus_only()
        .label(tf("Go to {0}", &[&name]))
        .on_press(move |s: &mut Ink, tx: &mut Tx| visit(s, &to, tx))
        .child(icon(&icons::FRAME, 16.).color(k.c.icon_muted))
        .child(
            text(name)
                .font(k.ty.ui)
                .color(k.c.text_base)
                .truncate()
                .grow(1.),
        )
        .child(icon(&icons::PAGE_FORWARD, 12.).color(k.c.icon_muted))
}

fn actions(kept: Kept, retires: bool) -> El {
    let k = &*kit();
    let c = kept.comment;
    let mut out = row().w_full().gap(6.).items_center().justify_end();
    if retires {
        let id = c.id.clone();
        out = out.child(
            Button::new(t("Retire"))
                .variant(ButtonVariant::GhostMuted)
                .on_press(move |s: &mut Ink| retire(s, &id))
                .build(k)
                .key("direction/retire")
                .help(t("Agents stop following it, and its pins go")),
        );
        if local(c) {
            let original = c.clone();
            out = out.child(
                Button::new(t("Edit"))
                    .variant(ButtonVariant::GhostMuted)
                    .on_press(move |s: &mut Ink, tx: &mut Tx| {
                        s.ext.requests.directions.close();
                        comments::edit(s, original.clone(), false, tx);
                    })
                    .build(k)
                    .key("direction/edit"),
            );
        }
    }
    let id = c.id.clone();
    out.child(
        Button::new(t("Add to chat"))
            .on_press(move |s: &mut Ink, tx: &mut Tx| crate::chat::share_comment(s, &id, tx))
            .build(k)
            .key("direction/share")
            .help(t("Review this direction in chat before sending")),
    )
}
