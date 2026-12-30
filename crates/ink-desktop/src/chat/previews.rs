use super::{
    change::{Change, Decision},
    timeline::{Actor, primary},
};
use crate::{
    icons,
    settings::{navigate, t},
    state::Ink,
    theme::{ink, kit, opposite},
    widgets::mini,
};
use ink_agent::LivePreview;
use ink_model::Rect;
use rune::{El, Image, ImageCache, SurfaceFit, Tx, el, row, text};
use rune_kit::{Button, ButtonVariant};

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
            matches!(change.decision, Decision::Pending)
                && change.proposal.page_id == s.page_id
                && change.proposal.valid()
        })
}

/// How many edits wait for a decision on this page.
pub(super) fn count(s: &Ink) -> usize {
    pending(s).count()
}

/// Opens the first waiting edit in its conversation.
pub(super) fn review_next(s: &mut Ink, tx: &mut Tx) {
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

/// Opens an edit beside its conversation and takes the canvas to it. The chat card would cover
/// much of the canvas, so it folds and shows the edit once it opens again.
pub(super) fn review(s: &mut Ink, id: &str, tx: &mut Tx) {
    // One at a time, or an older one would show instead.
    let expanded = &mut s.chat.active().expanded;
    expanded.retain(|key| !key.starts_with("review/"));
    expanded.insert(format!("review/{id}"));
    s.chat.history = false;
    if !s.layers_visible() {
        super::open_card(s, false);
    }
    let mut changes = s.chat.threads.iter().flat_map(|thread| &thread.turns);
    let change = changes.find_map(|turn| turn.changes.iter().find(|c| c.proposal.id == id));
    if let Some(proposal) = change.map(|change| &change.proposal) {
        let (page, area) = (proposal.page_id.clone(), proposal.area);
        go_to(s, &page, area, tx);
    }
}

/// Fits an edit in what the panels leave of the canvas, with room for its title and buttons.
fn go_to(s: &mut Ink, page: &str, area: Rect, tx: &mut Tx) {
    if s.show_page(page) {
        let mut insets = s.insets();
        insets[1] += 48.;
        insets[3] += 48.;
        let camera = s.view.fit(area, insets, 2.);
        navigate::travel(s, camera, tx);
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
    let drafts = pending(s).map(|(_, change)| change.proposal.area);
    drafts.chain(writing(s).map(|(_, live)| live.preview.area))
}

pub(super) fn locate(change: &Change) -> El {
    let proposal = &change.proposal;
    let page = proposal.page_id.clone();
    let area = proposal.area;
    mini(
        format!("chat/locate/{}", proposal.id),
        &icons::FIT,
        "Show on canvas",
        move |s, tx| go_to(s, &page, area, tx),
    )
}

pub(super) fn decide(s: &mut Ink, id: &str, apply: bool) {
    if apply && !s.finish_drafts() {
        return;
    }
    let key = format!("review/{id}");
    for thread in &mut s.chat.threads {
        thread.expanded.remove(&key);
    }
    if let Some(change) = s
        .chat
        .threads
        .iter_mut()
        .flat_map(|thread| &mut thread.turns)
        .flat_map(|turn| &mut turn.changes)
        .find(|c| c.proposal.id == id)
    {
        change.decide(apply);
        if let Decision::Failed(message) = &change.decision {
            let detail = message.clone();
            s.fail(t("Couldn’t apply"), detail);
        }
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
    for (turn, change) in pending(s) {
        let p = &change.proposal;
        let actor = turn.actor(s);
        let kind = if p.new_frames {
            t("Draft")
        } else {
            t("Edit original")
        };
        let title = format!("{kind}: {}, {}", p.label, actor.name);
        let key = format!("preview/{}", p.id);
        let Some([x, y, w, h]) = picture(
            s,
            &mut elements,
            key,
            p.area,
            &change.proposed,
            actor,
            &title,
        ) else {
            continue;
        };
        if w < 54. {
            continue;
        }
        let compact = w < 160.;
        let mut actions = row()
            .key(format!("preview/actions/{}", p.id))
            .absolute(x + (w - if compact { 54. } else { 156. }) / 2., y + h + 8.)
            .items_center()
            .gap(4.)
            .px(4.)
            .py(4.)
            .radius(k.radius.lg)
            .fill(k.c.bg_base)
            .border(1., k.c.border_base);
        for apply in [false, true] {
            let id = p.id.clone();
            let action = if apply { "accept" } else { "reject" };
            let key = format!("preview/{action}/{id}");
            let label = if apply { "Accept" } else { "Reject" };
            let button = if compact {
                let glyph = if apply { &icons::CHECK } else { &icons::CLOSE };
                mini(key, glyph, label, move |s, _| decide(s, &id, apply))
            } else {
                let button = if apply {
                    primary(t(label))
                } else {
                    Button::new(t(label)).variant(ButtonVariant::Ghost)
                };
                button
                    .on_press(move |s: &mut Ink| decide(s, &id, apply))
                    .build(k)
                    .key(key)
                    .size(72., 28.)
            };
            actions = actions.child(button);
        }
        elements.push(actions);
    }
    elements
}
