use super::Turn;
use crate::widgets::Button;
use crate::{requests::changes, settings::t, state::Ink, theme::kit};
use rune::{El, Tx, col, text};
use rune_kit::ButtonVariant;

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
