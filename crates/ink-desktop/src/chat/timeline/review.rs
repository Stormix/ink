use super::{Thread, avatar, caption, heading, note, primary};
use crate::{
    chat::change::{Change, Decision},
    icons,
    settings::t,
    state::Ink,
    theme::kit,
};
use rune::{El, ScrollSpec, SurfaceFit, col, el, row, text};
use rune_kit::{Button, ButtonVariant};

pub(super) fn card(s: &Ink, change: &Change) -> El {
    let k = &*kit();
    let proposal = &change.proposal;
    let mut tile = row()
        .key(format!("proposal/{}", proposal.id))
        .w_full()
        .items_center()
        .gap(10.)
        .px(10.)
        .py(9.)
        .radius(k.radius.lg)
        .border(1., k.c.border_base)
        .child(
            el().size(43., 43.)
                .radius(k.radius.md)
                .pixels_fit(change.proposed.pixels(), SurfaceFit::Fit)
                .role("img")
                .label(t("Proposed")),
        );
    let mut detail = col().grow(1.).min_w(0.).gap(3.).child(
        text(&proposal.label)
            .font(k.ty.ui_medium)
            .truncate()
            .help_when_truncated(&proposal.label),
    );
    let state = match &change.decision {
        Decision::Pending if proposal.valid() => t("Preview"),
        Decision::Pending => t("Expired"),
        Decision::Applied(rev) if s.history.iter().any(|e| e.revision == *rev && e.undone) => {
            t("Restored")
        }
        Decision::Applied(_) => t("Applied"),
        Decision::Declined => t("Declined"),
        Decision::Failed(_) => t("Couldn’t apply"),
    };
    detail = detail.child(caption(format!("{state} · {}", proposal.author)).truncate());
    tile = tile.child(detail);
    match &change.decision {
        Decision::Pending if proposal.valid() => {
            let id = proposal.id.clone();
            tile.child(crate::chat::previews::locate(change)).child(
                primary(t("Review"))
                    .on_press(move |s: &mut Ink| {
                        s.chat.active().expanded.insert(format!("review/{id}"));
                    })
                    .build(k)
                    .key(format!("chat/review/{}", proposal.id)),
            )
        }
        Decision::Pending => col()
            .w_full()
            .gap(6.)
            .child(tile)
            .child(note(t("Access expired. Ask for a new preview."))),
        Decision::Applied(rev) if !s.history.iter().any(|e| e.revision == *rev && e.undone) => {
            let revision = *rev;
            tile.child(
                Button::new(t("Restore"))
                    .variant(ButtonVariant::GhostMuted)
                    .on_press(move |s: &mut Ink| s.undo(Some(revision)))
                    .build(k)
                    .key(format!("chat/restore/{revision}")),
            )
        }
        Decision::Failed(error) => col()
            .w_full()
            .gap(6.)
            .child(tile)
            .child(note(error).color(k.c.danger.fg)),
        _ => tile,
    }
}

/// The edit under review, and the agent it is from.
fn reviewed<'a>(s: &'a Ink, thread: &'a Thread) -> Option<(&'a Thread, &'a Change)> {
    let id = thread
        .expanded
        .iter()
        .find_map(|key| key.strip_prefix("review/"))?;
    s.chat
        .threads
        .iter()
        .filter(|c| c.id == thread.id || c.parent == Some(thread.id))
        .find_map(|owner| {
            owner
                .turns
                .iter()
                .flat_map(|t| &t.changes)
                .find(|c| c.proposal.id == id)
                .map(|c| (owner, c))
        })
}

pub(in crate::chat) fn is_reviewing(s: &Ink, thread: &Thread) -> bool {
    reviewed(s, thread).is_some()
}

/// The edit under review, in `height`.
pub(in crate::chat) fn active(s: &Ink, thread: &Thread, height: f32) -> Option<El> {
    let (owner, change) = reviewed(s, thread)?;
    let id = &change.proposal.id;
    // What is left for the pictures between the names and the buttons.
    let picture = (height - 164.).clamp(72., 158.);
    let k = &*kit();
    let proposal = &change.proposal;
    let key = format!("review/{id}");
    let panel = col()
        .w_full()
        .grow(1.)
        .min_h(0.)
        .px(12.)
        .py(8.)
        .gap(6.)
        .child(
            row()
                .w_full()
                .items_center()
                .gap(6.)
                .child(
                    Button::new(t("Back to chat"))
                        .variant(ButtonVariant::GhostMuted)
                        .icon(&icons::PAGE_BACK)
                        .on_press(move |s: &mut Ink| {
                            s.chat.active().expanded.remove(&key);
                        })
                        .build(k)
                        .key(format!("chat/review-back/{id}"))
                        .px(4.),
                )
                .child(el().grow(1.))
                .child(crate::chat::previews::locate(change)),
        );
    let mut view = col()
        .w_full()
        .key("chat/review")
        .scroll(ScrollSpec::default())
        .grow(1.)
        .min_h(0.)
        .gap(8.)
        .px(4.)
        .child(heading(&proposal.label))
        .child(
            row()
                .w_full()
                .items_center()
                .gap(7.)
                .child(avatar(&proposal.author, super::agent_index(s, owner)))
                .child(heading(&proposal.author).shrink().min_w(0.)),
        );
    let mut pair = row().w_full().gap(10.);
    for (title, image) in [
        ("Original", &change.original),
        ("Proposed", &change.proposed),
    ] {
        if proposal.new_frames && title == "Original" {
            continue;
        }
        pair = pair.child(
            col()
                .w(0.)
                .grow(1.)
                .gap(6.)
                .child(
                    el().w_full()
                        .h(picture)
                        .radius(k.radius.md)
                        .fill(k.c.layer_02)
                        .pixels_fit(image.pixels(), SurfaceFit::Fit)
                        .role("img")
                        .label(t(title)),
                )
                .child(caption(t(title)).color(if title == "Proposed" {
                    k.c.text_accent
                } else {
                    k.c.text_muted
                })),
        );
    }
    view = view.child(pair);
    if !matches!(change.decision, Decision::Pending) || !proposal.valid() {
        return Some(panel.child(k.scroll_bar(view.child(card(s, change)))));
    }
    view = view.child(note(format!(
        "{} · {}",
        t("Affected layers"),
        proposal.names.join(", ")
    )));
    let mut actions = row().w_full().items_center().gap(8.);
    for apply in [false, true] {
        let id = proposal.id.clone();
        let (button, action) = if apply {
            (primary(t("Accept")), "apply")
        } else {
            (
                Button::new(t("Reject")).variant(ButtonVariant::Neutral),
                "decline",
            )
        };
        actions = actions.child(
            button
                .on_press(move |s: &mut Ink| crate::chat::previews::decide(s, &id, apply))
                .build(k)
                .w(0.)
                .grow(if apply { 1.65 } else { 1. })
                .h(32.)
                .key(format!("chat/{action}/{}", proposal.id)),
        );
    }
    Some(panel.child(k.scroll_bar(view)).child(actions))
}
