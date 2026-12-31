use super::{
    change::{Change, Decision},
    timeline::Actor,
};
use crate::widgets::Button;
use crate::{
    icons,
    requests::changes,
    settings::{navigate, t},
    state::Ink,
    theme::{ink, kit, opposite},
    widgets::mini,
};
use ink_agent::{LivePreview, Proposal};
use ink_model::Rect;
use rune::{El, Image, ImageCache, SurfaceFit, Tx, el, row, text};
use rune_kit::ButtonVariant;

/// A picture of what a program does so far, while the agent is still writing it.
pub(super) struct Live {
    preview: LivePreview,
    image: Image,
}

/// Takes the newest pictures. Returns whether any is different.
pub(super) fn follow(shown: &mut Vec<Live>, newest: Vec<LivePreview>, images: &ImageCache) -> bool {
    let same = shown.len() == newest.len()
        && shown
            .iter()
            .zip(&newest)
            .all(|(old, new)| old.preview.version == new.version);
    if !same {
        *shown = newest
            .into_iter()
            .map(|preview| Live {
                image: images.load(preview.png.clone()),
                preview,
            })
            .collect();
    }
    !same
}

fn pending(s: &Ink) -> impl Iterator<Item = (&super::Turn, &Change)> {
    s.chat
        .threads
        .iter()
        .flat_map(|thread| &thread.turns)
        .flat_map(|turn| turn.changes.iter().map(move |change| (turn, change)))
        .filter(|(_, change)| {
            matches!(change.decision, Decision::Pending) && change.proposal.page_id == s.page_id
        })
}

/// How many edits wait for a decision on this page.
pub(crate) fn count(s: &Ink) -> usize {
    pending(s).count()
}

/// Opens the first waiting edit in its conversation.
pub(crate) fn review_next(s: &mut Ink, tx: &mut Tx) {
    let Some(id) = pending(s)
        .next()
        .map(|(_, change)| change.proposal.id.clone())
    else {
        return;
    };
    let holds = |thread: &super::Thread| {
        let mut changes = thread.turns.iter().flat_map(|turn| &turn.changes);
        changes.any(|change| change.proposal.id == id)
    };
    if let Some(thread) = s.chat.threads.iter().find(|thread| holds(thread)) {
        s.chat.switch(thread.id);
        review(s, &id, tx);
    }
}

pub(crate) fn clock(time_ms: u64) -> String {
    let minutes = time_ms / 60_000;
    format!("{:02}:{:02} UTC", minutes / 60 % 24, minutes % 60)
}

pub(crate) fn pending_version(s: &Ink, proposal: &Proposal) -> bool {
    s.chat
        .threads
        .iter()
        .flat_map(|t| &t.turns)
        .flat_map(|t| &t.changes)
        .any(|c| {
            matches!(c.decision, Decision::Pending)
                && c.proposal.id == proposal.id
                && c.proposal.version == proposal.version
        })
}

pub(crate) fn position(s: &Ink, id: &str) -> Option<(usize, usize)> {
    let index = pending(s).position(|(_, c)| c.proposal.id == id)?;
    Some((index, count(s)))
}

pub(crate) fn step(s: &mut Ink, tx: &mut Tx, forward: bool) {
    let Some(review) = changes::active(s) else {
        return;
    };
    let Some((index, n)) = position(s, review.key()) else {
        return;
    };
    let next = if forward {
        (index + 1) % n
    } else {
        (index + n - 1) % n
    };
    let id = pending(s).nth(next).map(|(_, c)| c.proposal.id.clone());
    if let Some(id) = id {
        self::review(s, &id, tx);
    }
}

/// Only follow the reply while the designer is still where they asked for it.
pub(crate) fn reveal_reply(s: &mut Ink, tx: &mut Tx) -> bool {
    let Some((turn_id, camera, tab)) = s.chat.preview_from else {
        return false;
    };
    let Some(thread) = s.chat.threads.first() else {
        s.chat.preview_from = None;
        return false;
    };
    if thread.turns.last().is_none_or(|t| t.id != turn_id)
        || s.at_home
        || s.chat.history
        || s.left_tab != tab
        || s.view.camera != camera
        || s.following.is_some()
        || !matches!(s.gesture, crate::canvas::Gesture::Idle)
        || s.editing.is_some()
        || s.writing.is_some()
        || s.renaming.is_some()
        || s.pen.is_some()
        || crate::path::is_dragging(s)
        || s.is_previewing()
        || crate::requests::review_open(s)
    {
        s.chat.preview_from = None;
        return false;
    }
    if thread.sending() {
        return false;
    }
    s.chat.preview_from = None;
    let composing = tx.focus_within(super::COMPOSER);
    if !matches!(thread.run, super::Run::Ready(_))
        || (!composing && !super::conversation_shown(s))
        || (tx.text_focused() && !composing)
        || !s.drafts.is_empty()
        || s.open.is_some()
        || crate::chrome::has_dialog(s)
        || crate::extensions::drawer_open(s)
        || super::browser::is_open(s)
        || crate::tabs::is_leaving(s)
    {
        return false;
    }
    let Some(change) = thread.turns.last().and_then(|turn| {
        turn.changes.iter().find(|c| {
            matches!(c.decision, Decision::Pending)
                && c.proposal.page_id == s.page_id
                && c.proposal.valid()
        })
    }) else {
        return false;
    };
    let id = change.proposal.id.clone();
    review(s, &id, tx);
    if composing {
        tx.focus(super::COMPOSER, false);
    }
    true
}

pub(super) fn review(s: &mut Ink, id: &str, tx: &mut Tx) {
    s.chat.preview_from = None;
    let Some((turn, change)) = s
        .chat
        .threads
        .iter()
        .flat_map(|thread| &thread.turns)
        .find_map(|turn| {
            turn.changes
                .iter()
                .find(|c| c.proposal.id == id)
                .map(|c| (turn, c))
        })
    else {
        return;
    };
    let proposal = change.proposal.clone();
    let author = turn.actor(s).name.to_owned();
    let slot = turn.slot.or_else(|| {
        turn.session
            .as_deref()
            .and_then(|id| s.owner.session_slot(id))
    });
    let time = turn.reply_at.map(clock);
    changes::draft(s, tx, proposal, author, slot, time);
}

/// Fits an edit in what the panels leave of the canvas, with room for its title and buttons.
pub(crate) fn go_to(s: &mut Ink, page: &str, area: Rect, tx: &mut Tx) {
    if s.show_page(page) {
        let mut insets = s.insets();
        insets[0] += 12.;
        insets[1] += 48.;
        insets[2] += 12.;
        insets[3] += 48.;
        let camera = s.view.fit(area, insets, 2.);
        navigate::travel(s, camera, tx);
    }
}

fn on_canvas(s: &Ink, proposal: &Proposal) -> Rect {
    if proposal.new_frames {
        proposal.area
    } else {
        s.bounds(&proposal.targets).unwrap_or(proposal.area)
    }
}

/// The pictures of programs that are being written on this page.
fn writing(s: &Ink) -> impl Iterator<Item = (&super::Thread, &Live)> {
    s.chat
        .threads
        .iter()
        .flat_map(|thread| thread.live.iter().map(move |live| (thread, live)))
        .filter(|(_, live)| live.preview.page_id == s.page_id)
}

pub fn bounds(s: &Ink) -> impl Iterator<Item = Rect> + '_ {
    let drafts = pending(s).map(move |(_, change)| on_canvas(s, &change.proposal));
    drafts.chain(writing(s).map(|(_, live)| live.preview.area))
}

pub(super) fn locate(change: &Change) -> El {
    let proposal = &change.proposal;
    let page = proposal.page_id.clone();
    let area = proposal.area;
    let targets = proposal.targets.clone();
    mini(
        format!("chat/locate/{}", proposal.id),
        &icons::FIT,
        "Show on canvas",
        move |s, tx| {
            if s.show_page(&page) {
                let area = s.bounds(&targets).unwrap_or(area);
                go_to(s, &page, area, tx);
            }
        },
    )
}

fn pending_mut<'a>(s: &'a mut Ink, id: &str) -> Option<&'a mut Change> {
    s.chat
        .threads
        .iter_mut()
        .flat_map(|t| &mut t.turns)
        .flat_map(|t| &mut t.changes)
        .find(|c| c.proposal.id == id && matches!(c.decision, Decision::Pending))
}

pub(crate) fn accepted(
    s: &mut Ink,
    id: &str,
    revision: u64,
    count: usize,
    total: usize,
    picture: Image,
) {
    if let Some(change) = pending_mut(s, id) {
        change.proposed = picture;
        change.decision = Decision::Applied(revision);
        change.selection = Some((count, total));
    }
    for turn in s.chat.threads.iter_mut().flat_map(|t| &mut t.turns) {
        turn.reconcile(id);
    }
}

pub(crate) fn decline(s: &mut Ink, id: &str) {
    if let Some(change) = pending_mut(s, id) {
        match change.proposal.decline_with_undo() {
            Ok(declined) => {
                change.decision = Decision::Declined;
                s.say(t("Your design stays as it is"), "");
                if let Some(notice) = &mut s.notice {
                    notice.declined = Some(declined);
                }
            }
            Err(error) => change.decision = Decision::Failed(error.to_string()),
        }
    }
    for turn in s.chat.threads.iter_mut().flat_map(|t| &mut t.turns) {
        turn.reconcile(id);
    }
}

pub(crate) fn undo_decline(s: &mut Ink, version: uuid::Uuid, tx: &mut Tx) {
    let Some(notice) = s.notice.as_mut() else {
        return;
    };
    if notice
        .declined
        .as_ref()
        .is_none_or(|d| d.version() != version)
    {
        return;
    }
    let Some(declined) = notice.declined.take() else {
        return;
    };
    s.notice = None;
    let Some((turn, index)) = s
        .chat
        .threads
        .iter_mut()
        .flat_map(|thread| &mut thread.turns)
        .find_map(|turn| {
            let index = turn.changes.iter().position(|c| {
                c.proposal.version == version && matches!(c.decision, Decision::Declined)
            })?;
            Some((turn, index))
        })
    else {
        s.fail(
            t("Can’t restore the proposal"),
            t("The conversation is no longer available."),
        );
        return;
    };
    match declined.restore() {
        Ok(proposal) => {
            let id = proposal.id.clone();
            turn.recovery.stage(&proposal);
            let change = &mut turn.changes[index];
            change.proposal = proposal;
            change.decision = Decision::Pending;
            review(s, &id, tx);
        }
        Err(error) => s.fail(t("Can’t restore the proposal"), error.to_string()),
    }
}

/// A picture over the canvas with a border and its title above it. Returns where it is, unless
/// it is out of sight.
fn picture(
    s: &Ink,
    elements: &mut Vec<El>,
    key: String,
    area: Rect,
    image: &Image,
    actor: Actor<'_>,
    title: &str,
) -> Option<[f32; 4]> {
    let k = &*kit();
    let [width, height] = s.view.size;
    let [x, y, w, h] = s.view.rect(area);
    if x > width || x + w < 0. || y > height + 40. || y + h < -44. {
        return None;
    }
    elements.push(
        el().key(key)
            .absolute(x, y)
            .size(w, h)
            .pixel_snap(false)
            .pixels_fit(image.pixels(), SurfaceFit::Fit)
            .role("img")
            .label(title),
    );
    let outline = ink().selection;
    elements.push(
        el().absolute(x - 1., y - 1.)
            .size(w + 2., h + 2.)
            .border(1., outline)
            .outline(1., 0., opposite(outline)),
    );
    if w >= 54. {
        elements.push(
            row()
                .absolute(x, y - 23.)
                .max_w(w)
                .items_center()
                .gap(6.)
                .px(6.)
                .h(20.)
                .fill(k.c.layer_01)
                .child(actor.mark())
                .child(
                    text(title)
                        .min_w(0.)
                        .shrink()
                        .font(k.ty.small_medium)
                        .color(k.c.text_base)
                        .truncate()
                        .help_when_truncated(title),
                ),
        );
    }
    Some([x, y, w, h])
}

pub fn build(s: &Ink) -> Vec<El> {
    let k = &*kit();
    let mut elements = Vec::new();
    elements.extend(changes::sweep(s));
    for (thread, Live { preview: p, image }) in writing(s) {
        let actor = thread.actor(s);
        let title = if p.label.is_empty() {
            format!("{}: {}", t("Drawing"), actor.name)
        } else {
            format!("{}: {}, {}", t("Drawing"), p.label, actor.name)
        };
        let key = format!("preview/live/{}", p.call);
        picture(s, &mut elements, key, p.area, image, actor, &title);
    }
    if changes::active(s).is_some() {
        elements.extend(changes::overlay(s));
        return elements;
    }
    for (turn, change) in pending(s) {
        let p = &change.proposal;
        let [x, y, w, h] = s.view.rect(on_canvas(s, p));
        if p.new_frames && p.valid() {
            picture(
                s,
                &mut elements,
                format!("preview/{}", p.id),
                p.area,
                &change.proposed,
                turn.actor(s),
                &p.label,
            );
        }
        if w < 54. {
            continue;
        }
        let id = p.id.clone();
        let width = w.min(128.);
        elements.push(
            Button::new(t("See changes"))
                .variant(ButtonVariant::Neutral)
                .on_press(move |s: &mut Ink, tx: &mut Tx| review(s, &id, tx))
                .build(k)
                .key(format!("preview/actions/{}", p.id))
                .absolute(x + (w - width) / 2., y + h + 8.)
                .size(width, 28.),
        );
    }
    elements
}

impl super::Turn {
    pub(super) fn reconcile(&mut self, id: &str) {
        if let Some(change) = self.changes.iter().find(|c| c.proposal.id == id) {
            if matches!(change.decision, Decision::Pending) {
                return;
            }
            self.recovery.forget(id);
            if let Decision::Applied(rev) = change.decision {
                self.recovery.confirm(rev);
            }
        }
    }
}
