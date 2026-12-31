use super::{Actor, Turn, caption, note, shader_frames};
use crate::widgets::Button;
use crate::{
    chat::{
        change::{Change, Decision},
        previews,
    },
    requests::changes,
    settings::t,
    state::Ink,
    theme::kit,
};
use rune::{El, SurfaceFit, Tx, col, el, row, text};
use rune_kit::ButtonVariant;

pub(super) fn card(s: &Ink, actor: Actor<'_>, change: &Change) -> El {
    let k = &*kit();
    let proposal = &change.proposal;
    let id = proposal.id.clone();
    let mut tile = col()
        .w_full()
        .gap(8.)
        .px(10.)
        .py(10.)
        .fill(k.c.layer_01)
        .key(format!("proposal/{id}"))
        .child(
            text(&proposal.label)
                .font(k.ty.ui_medium)
                .truncate()
                .help_when_truncated(&proposal.label),
        );
    let entry = match change.decision {
        Decision::Applied(rev) => s.history.iter().find(|e| e.revision == rev),
        _ => None,
    };
    let restored = entry.is_some_and(|e| e.undone);
    let shown = if restored || matches!(change.decision, Decision::Declined) {
        &change.original
    } else {
        &change.proposed
    };
    if !matches!(change.decision, Decision::Failed(_))
        && !(proposal.new_frames && matches!(change.decision, Decision::Declined))
    {
        tile = tile.child(
            el().key("picture")
                .w_full()
                .h(96.)
                .pixels_fit(shown.pixels(), SurfaceFit::Fit)
                .role("img")
                .label(&proposal.label),
        );
    }
    match &change.decision {
        Decision::Pending => {
            tile = tile.child(
                row()
                    .key("review-actions")
                    .w_full()
                    .gap(4.)
                    .items_center()
                    .child(previews::locate(change))
                    .child(
                        Button::new(t("See changes"))
                            .variant(ButtonVariant::Neutral)
                            .on_press(move |s: &mut Ink, tx: &mut Tx| previews::review(s, &id, tx))
                            .build(k)
                            .grow(1.)
                            .key(format!("chat/review/{}", proposal.id)),
                    ),
            );
            if proposal.valid() {
                tile = tile.children(shader_frames::view(change));
            } else {
                tile = tile.child(note(if proposal.revision == s.revision() {
                    t("Access expired. Ask for a new preview.")
                } else {
                    t("Open Changes to check this preview against the latest design.")
                }));
            }
        }
        Decision::Applied(_) if restored => tile = tile.child(caption(t("Restored"))),
        Decision::Applied(revision) => {
            let rev = *revision;
            let label = match change.selection {
                Some((count, total)) if total != count => {
                    format!("Applied {count} of {total} layers")
                }
                Some(_) => t("Applied all changes").into(),
                None => t("Applied").into(),
            };
            tile = tile.child(caption(label));
            if entry.is_some() {
                tile = tile.child(
                    Button::new(t("Restore"))
                        .variant(ButtonVariant::Neutral)
                        .on_press(move |s: &mut Ink| {
                            s.undo(Some(rev));
                        })
                        .build(k)
                        .key(format!("chat/restore/{rev}")),
                );
            }
        }
        Decision::Declined => {
            tile = tile
                .child(caption(t("Declined")).key("declined"))
                .child(note(if proposal.new_frames {
                    t("No frames were added.").to_owned()
                } else if s
                    .notice
                    .as_ref()
                    .and_then(|n| n.declined.as_ref())
                    .is_some_and(|d| d.version() == proposal.version)
                {
                    t("The design is unchanged.").to_owned()
                } else {
                    format!("Ask {} for a new proposal.", actor.name)
                }))
        }
        Decision::Failed(error) => {
            tile = tile.child(caption(t("Couldn’t apply"))).child(note(error))
        }
    }
    tile
}

pub(super) fn live(s: &Ink, turn: &Turn) -> Option<El> {
    let k = &*kit();
    let mut list = col().key(format!("chat/live/{}", turn.id)).w_full().gap(8.);
    let mut seen = std::collections::BTreeSet::new();
    for revision in &turn.live_edits {
        let Some(entry) = s
            .history
            .iter()
            .find(|e| e.revision == *revision && !e.undone)
        else {
            continue;
        };
        let task = entry.task.as_ref().filter(|task| {
            s.history
                .iter()
                .filter(|e| e.task.as_ref() == Some(*task) && !e.undone)
                .count()
                == task.count
        });
        if let Some(task) = task
            && !seen.insert(task.id.clone())
        {
            continue;
        }
        let whole = task.is_some();
        let entry = entry.clone();
        list = list.child(
            col()
                .w_full()
                .gap(8.)
                .px(10.)
                .py(10.)
                .fill(k.c.layer_01)
                .child(text(&entry.label).font(k.ty.ui_medium).wrap_anywhere())
                .child(caption(t("Already applied")))
                .child(
                    Button::new(t("See changes"))
                        .variant(ButtonVariant::Neutral)
                        .on_press(move |s: &mut Ink, tx: &mut Tx| {
                            changes::applied(s, tx, &entry, whole)
                        })
                        .build(k)
                        .key(format!("chat/live/review/{revision}")),
                ),
        );
    }
    (!turn.live_edits.is_empty()).then_some(list)
}
