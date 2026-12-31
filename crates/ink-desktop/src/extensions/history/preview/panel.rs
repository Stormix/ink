use std::{borrow::Cow, sync::Arc};

use crate::widgets::Button;
use rune::{El, GrowthSpec, ScrollSpec, Tx, col, el, row, text};
use rune_kit::{ButtonVariant, Dialog};

use super::{Preview, Step, time};
use crate::{
    extensions::history::{day_heading, event_row},
    settings::{t, tf, tn},
    state::Ink,
    theme::{ink, kit},
    widgets::{keyboard_button, soft_button},
};

pub(super) const WIDTH: f32 = 272.;

pub(super) fn view(s: &Ink, p: &Preview) -> El {
    let k = &*kit();
    let compact = p.view.size[1] < 640.;
    let footer = if compact { 192. } else { 236. };
    let title = row()
        .w_full()
        .h(40.)
        .items_center()
        .pl(16.)
        .pr(s.window_controls.get()[1] + 4.)
        .child(
            text(t("History"))
                .font(ink().panel_title)
                .min_w(0.)
                .truncate(),
        );
    let mut dock = col()
        .key("history-panel")
        .pin(None, Some(0.), Some(0.), Some(0.))
        .w(WIDTH)
        .fill(k.c.bg_base)
        .hit()
        .border_sides([0., 0., 0., 1.], k.c.border_muted)
        .child(title);
    let list = col()
        .key("preview-events")
        .w_full()
        .px(8.)
        .grow(1.)
        .min_h(0.)
        .scroll(ScrollSpec::default())
        .role("list")
        .label(t("History"));
    let rows = col().w_full().growth(GrowthSpec::default()).virtual_rows(
        p.events.len(),
        58.,
        |s: &Ink, i| Cow::Owned(format!("edit/{}", event(s, i).revision)),
        |s: &Ink, i| {
            let mark = event(s, i);
            let p = s.ext.preview.as_ref().unwrap();
            let entry = s
                .history
                .binary_search_by_key(&mark.revision, |e| e.revision)
                .ok()
                .map(|j| &s.history[j]);
            let selected = Arc::ptr_eq(mark, p.event());
            let line = event_row(mark, entry, selected).role("listitem");
            if selected || p.busy() {
                return line;
            }
            let mark = mark.clone();
            keyboard_button(
                line.key(format!("preview-row/{}", mark.revision))
                    .role("button"),
            )
            .on_press(move |s: &mut Ink, tx: &mut Tx| {
                if mark.revision == s.owner.revision() {
                    super::review(s, tx);
                } else {
                    super::open(s, tx, mark.clone());
                }
            })
        },
    );
    dock = dock.child(
        k.scroll_bar(
            list.child(day_heading(&time::day(p.version.time())))
                .child(rows),
        ),
    );
    dock.child(options(p, footer, compact))
}

fn event(s: &Ink, i: usize) -> &Arc<ink_owner::activity::Event> {
    let p = s.ext.preview.as_ref().unwrap();
    &p.events[p.events.len() - 1 - i]
}

fn options(p: &Preview, height: f32, compact: bool) -> El {
    let k = &*kit();
    let loading = p.step == Step::Reading;
    let (title, detail): (String, String) = match p.step {
        Step::Reading => (t("Opening preview…").to_owned(), t("Your design stays open.").into()),
        Step::Draft => (t("Opening a draft…").into(), t("The original design stays open in its own tab.").into()),
        Step::Restore => (tf("Bringing back r{0}…", &[&p.version.revision().to_string()]), t("Keep this design open until Ink finishes.").into()),
        Step::FailedDraft => (t("Couldn’t open a draft").into(), t("Check that you have space and permission to save a draft, then try again.").into()),
        _ if p.stale() => {
            let reason = p.events.last().filter(|e| Some((e.revision, e.lineage)) == p.observed)
                .map_or_else(|| t("Review the current design before restoring.").into(), |e| {
                    tf("{0} edited the design at {1}. Review the latest edit before restoring.", &[&e.author,&time::clock(e.time_ms)])
                });
            (t(if p.step == Step::FailedRestore { "Restore stopped" } else { "The live design changed" }).into(), reason)
        }
        Step::FailedRestore => (tf("Couldn’t bring back r{0}", &[&p.version.revision().to_string()]), t("Ink couldn’t restore this version in one undoable step. You can still open a draft.").into()),
        _ if p.failed_image => (t("Couldn’t draw the preview").into(), t("Open a new draft to inspect this version.").into()),
        _ => (p.label(), tf("A new draft leaves {0} as it is. Bringing this version back changes the live design in one undoable step.", &[&p.frozen.as_ref().unwrap().snapshot().document.name])),
    };
    let mut out = col()
        .w_full()
        .h(height)
        .shrink_by(0.)
        .px(16.)
        .pb(if compact { 14. } else { 22. })
        .gap(8.)
        .child(el().h(1.).w_full().fill(k.c.border_base))
        .child(
            text(title.clone())
                .mt(6.)
                .font(k.ty.ui_medium)
                .truncate()
                .help_when_truncated(title),
        )
        .child(
            col()
                .grow(1.)
                .min_h(0.)
                .w_full()
                .scroll(ScrollSpec::default())
                .child(
                    text(detail)
                        .font(if compact { k.ty.ui } else { ink().reading })
                        .color(k.c.text_weak)
                        .wrap(),
                ),
        );
    if loading || p.busy() {
        return out.child(
            el().w_full()
                .h(2.)
                .mb(48.)
                .fill(k.c.border_base)
                .child(el().w(84.).h(2.).ml(64.).fill(k.c.text_base)),
        );
    }
    let draft = Button::new(t("Open as a new draft")).on_press(super::draft);
    if p.stale() {
        out = out
            .child(
                Button::new(t("Review latest edit"))
                    .variant(ButtonVariant::Contrast)
                    .on_press(super::review)
                    .build(k)
                    .key("preview-review")
                    .press_on_return()
                    .w_full()
                    .h(32.),
            )
            .child(
                draft
                    .build(k)
                    .key("preview-draft")
                    .press_on_return()
                    .w_full()
                    .h(32.),
            );
    } else {
        out = out
            .child(
                draft
                    .variant(ButtonVariant::Contrast)
                    .build(k)
                    .key("preview-draft")
                    .press_on_return()
                    .w_full()
                    .h(32.),
            )
            .child(
                Button::new(t("Bring this back"))
                    .disabled(p.failed_image)
                    .on_press(super::confirm)
                    .build(k)
                    .key("preview-restore")
                    .press_on_return()
                    .w_full()
                    .h(32.),
            );
    }
    out
}

pub(super) fn confirmation(p: &Preview, layers: &mut Vec<El>) {
    let k = &*kit();
    let count = p
        .frozen
        .as_ref()
        .unwrap()
        .head()
        .saturating_sub(p.version.revision());
    let footer = row()
        .gap(8.)
        .child(
            soft_button(t("Cancel"))
                .on_press(super::cancel)
                .build(k)
                .key("preview-cancel")
                .size(90., 32.)
                .press_on_return(),
        )
        .child(
            Button::new(t("Bring this back"))
                .variant(ButtonVariant::Contrast)
                .on_press(super::restore)
                .build(k)
                .key("preview-accept")
                .size(152., 32.)
                .press_on_return(),
        );
    Dialog::new("preview-confirm", tf("Bring back {0}?", &[&p.label()]))
        .description(tn(count as usize,
            "This replaces the live design, including one later edit. You can undo the restore in one step.",
            "This replaces the live design, including {0} later edits. You can undo the restore in one step."))
        .open(true).width(416.).fit().on_close_tx(super::cancel).footer(footer).build(k,layers);
}
