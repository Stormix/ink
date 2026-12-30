use super::{Actor, Thread, Turn, caption, heading, note, primary};
use crate::{
    chat::change::{Change, Decision},
    icons,
    settings::{t, tf, tn},
    state::Ink,
    theme::kit,
};
use ink_agent::{Addition, AdditionKind};
use ink_review::lint::{Report, Status};
use rune::{El, ScrollSpec, SurfaceFit, Tx, col, el, row, text};
use rune_kit::{Button, ButtonVariant};

fn can_restore(s: &Ink, change: &Change) -> bool {
    matches!(&change.decision, Decision::Applied(rev)
        if !s.history.iter().any(|e| e.revision == *rev && e.undone))
}

pub(super) fn card(s: &Ink, actor: Actor<'_>, change: &Change) -> El {
    let k = &*kit();
    let proposal = &change.proposal;
    let tile = row().w_full().items_center().gap(8.).child(
        el().size(56., 56.)
            .shrink_by(0.)
            .pixels_fit(change.proposed.pixels(), SurfaceFit::Fit)
            .role("img")
            .label(t("Proposed")),
    );
    let mut detail = col().grow(1.).min_w(0.).gap(4.).child(
        text(&proposal.label)
            .font(k.ty.ui_medium)
            .truncate()
            .help_when_truncated(&proposal.label),
    );
    let state = match &change.decision {
        Decision::Pending if proposal.valid() => t("Preview"),
        Decision::Pending => t("Expired"),
        Decision::Applied(_) if can_restore(s, change) => t("Applied"),
        Decision::Applied(_) => t("Restored"),
        Decision::Declined => t("Declined"),
        Decision::Failed(_) => t("Couldn’t apply"),
    };
    detail = detail.child(
        row().items_center().gap(6.).child(actor.mark()).child(
            caption(format!("{state}, {}", actor.name))
                .min_w(0.)
                .shrink()
                .truncate(),
        ),
    );
    let tile = tile.child(detail);
    let card =
        match &change.decision {
            Decision::Pending if proposal.valid() => {
                let id = proposal.id.clone();
                let actions = row()
                    .w_full()
                    .items_center()
                    .gap(6.)
                    .child(el().grow(1.))
                    .child(crate::chat::previews::locate(change))
                    .child(
                        primary(t("Review"))
                            .on_press(move |s: &mut Ink, tx: &mut Tx| {
                                crate::chat::previews::review(s, &id, tx);
                            })
                            .build(k)
                            .key(format!("chat/review/{}", proposal.id)),
                    );
                col().w_full().gap(4.).child(tile).child(actions)
            }
            Decision::Pending => col().w_full().gap(6.).child(tile).child(note(
                if proposal.revision != s.revision() {
                    t("The design changed. Ask for a new preview.")
                } else {
                    t("Access expired. Ask for a new preview.")
                },
            )),
            Decision::Applied(rev) if can_restore(s, change) => {
                let revision = *rev;
                tile.child(crate::chat::previews::locate(change))
                    .child(crate::widgets::mini(
                        format!("chat/restore/{revision}"),
                        &icons::UNDO,
                        "Restore",
                        move |s, _| {
                            s.undo(Some(revision));
                        },
                    ))
            }
            Decision::Failed(error) => col()
                .w_full()
                .gap(6.)
                .child(tile)
                .child(note(error).color(k.c.text_base)),
            _ => tile,
        };
    card.key(format!("proposal/{}", proposal.id))
}

/// The edit under review, and the agent it is from.
fn reviewed<'a>(s: &'a Ink, thread: &'a Thread) -> Option<(&'a Turn, &'a Change)> {
    let id = thread
        .expanded
        .iter()
        .find_map(|key| key.strip_prefix("review/"))?;
    s.chat
        .threads
        .iter()
        .filter(|c| c.id == thread.id || c.parent == Some(thread.id))
        .flat_map(|owner| &owner.turns)
        .find_map(|turn| {
            turn.changes
                .iter()
                .find(|c| c.proposal.id == id)
                .map(|c| (turn, c))
        })
}

pub(in crate::chat) fn is_reviewing(s: &Ink, thread: &Thread) -> bool {
    reviewed(s, thread).is_some()
}

/// The edit under review, in `height`.
pub(in crate::chat) fn active(s: &Ink, thread: &Thread, height: f32) -> Option<El> {
    let (turn, change) = reviewed(s, thread)?;
    let actor = turn.actor(s);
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
                .children((!can_restore(s, change)).then(|| crate::chat::previews::locate(change))),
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
                .gap(8.)
                .child(actor.mark())
                .child(heading(actor.name).shrink().min_w(0.)),
        );
    let mut pair = row().w_full().gap(8.);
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
    if let Some(frames) = super::shader_frames::view(change) {
        view = view.child(frames);
    }
    if !proposal.adds.is_empty() {
        view = view.child(additions(&proposal.adds));
    }
    if !matches!(change.decision, Decision::Pending) || !proposal.valid() {
        return Some(panel.child(k.scroll_bar(view.child(card(s, actor, change)))));
    }
    view = view.child(checks(thread, id, &proposal.lint));
    view = view.child(note(tf(
        "Affected layers: {0}",
        &[&proposal.names.join(", ")],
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

fn checks(thread: &Thread, id: &str, report: &Report) -> El {
    let k = &*kit();
    let mut list = col()
        .w_full()
        .gap(8.)
        .key("chat/review/checks")
        .child(text(t("Design checks")).font(crate::theme::ink().title));
    if report.findings.is_empty() {
        list = list.child(note(t("No findings")));
    }
    for (status, title) in [
        (Status::Worsened, "Worsened"),
        (Status::New, "New"),
        (Status::Existing, "Existing"),
        (Status::Resolved, "Resolved"),
    ] {
        let rows = report.findings.iter().filter(|f| f.status == status);
        let count = rows.clone().count();
        if count == 0 {
            continue;
        }
        let collapsed = matches!(status, Status::Existing | Status::Resolved);
        if collapsed {
            let key = format!("lint/{id}/{title}");
            let show = thread.expanded.contains(&key);
            list = list.child(
                Button::new(format!("{} ({count})", t(title)))
                    .variant(ButtonVariant::Ghost)
                    .skin_with({
                        let color = k.c.text_accent;
                        move |skin| skin.ink(color)
                    })
                    .on_press(move |s: &mut Ink| {
                        let expanded = &mut s.chat.active().expanded;
                        if !expanded.remove(&key) {
                            expanded.insert(key.clone());
                        }
                    })
                    .build(k)
                    .key(format!("chat/checks/{id}/{title}"))
                    .expanded(show),
            );
            if !show {
                continue;
            }
        }
        let mut repeated = std::collections::BTreeMap::new();
        for finding in rows {
            if finding.rule.starts_with("token_") || finding.rule == "spacing_off_scale" {
                *repeated.entry(&finding.message).or_insert(0usize) += 1;
            } else {
                list = list.child(
                    heading(format!("{} — {}", t(title), finding.message))
                        .help(format!("{}, {}", finding.id, finding.property)),
                );
            }
        }
        for (cause, n) in repeated {
            list = list.child(note(format!("{} — {cause} ({n})", t(title))));
        }
    }
    let skipped = report
        .coverage
        .iter()
        .filter_map(|c| c.skipped.as_deref())
        .collect::<std::collections::BTreeSet<_>>();
    if !skipped.is_empty() {
        list = list.child(
            note(t("Skipped checks")).help(skipped.into_iter().collect::<Vec<_>>().join("\n")),
        );
    }
    list
}

/// What the edit adds for the whole design, which its picture does not show.
fn additions(adds: &[Addition]) -> El {
    let k = &*kit();
    let mut list = col().w_full().key("chat/review/adds");
    let images = adds
        .iter()
        .filter(|add| add.kind == AdditionKind::Image)
        .count();
    let line = |mark: Option<El>, name: &str, kind: &str| {
        let mark = row().size(12., 16.).shrink_by(0.).center().children(mark);
        row()
            .w_full()
            .h(22.)
            .items_center()
            .gap(8.)
            .child(mark)
            .child(
                text(name)
                    .font(k.ty.ui)
                    .grow(1.)
                    .min_w(0.)
                    .truncate()
                    .help_when_truncated(name),
            )
            .child(caption(kind))
    };
    let glyph = |icon| Some(icons::icon(icon, 12.).color(k.c.icon_muted));
    for add in adds {
        let (mark, kind) = match &add.kind {
            AdditionKind::Image => continue,
            AdditionKind::Color(color) => (
                color.as_deref().and_then(rune::color::hex).map(|color| {
                    el().size(11., 11.)
                        .radius(k.radius.xs)
                        .fill(color)
                        .border(1., k.c.border_strong)
                }),
                "Colour",
            ),
            AdditionKind::Number => (None, "Number"),
            AdditionKind::Text => (None, "Text"),
            AdditionKind::Switch => (None, "On or off"),
            AdditionKind::TextStyle => (glyph(&icons::TEXT), "Text style"),
            AdditionKind::EffectStyle => (None, "Effect style"),
            AdditionKind::Recipe => (None, "Recipe"),
            AdditionKind::MotionStyle => (None, "Motion style"),
            AdditionKind::Theme => (None, "Theme"),
            AdditionKind::Component => (glyph(&icons::COMPONENT), "Component"),
            AdditionKind::Font => (glyph(&icons::FONTS), "Font"),
        };
        list = list.child(line(mark, &add.name, t(kind)));
    }
    if images > 0 {
        let name = tn(images, "{0} image", "{0} images");
        list = list.child(line(glyph(&icons::IMAGE), &name, ""));
    }
    col()
        .w_full()
        .gap(4.)
        .child(caption(t("Also adds to this design")))
        .child(list)
}
