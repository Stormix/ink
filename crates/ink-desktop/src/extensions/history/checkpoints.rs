use ink_owner::explain;
use rune::{El, ScrollSpec, TextEdit, Tx, col, el, row, text};
use rune_kit::{Button, ButtonVariant, ControlSize, TextInput};

use crate::{
    link::guard,
    settings::{t, tf},
    state::Ink,
    tabs_home::checkpoints,
    theme::{ink, kit, space},
    widgets::panel_heading,
};

#[derive(Default)]
pub(super) struct Form {
    pub(super) open: bool,
    name: TextEdit,
    note: TextEdit,
    saving: Option<uuid::Uuid>,
}

pub(super) fn toggle(open: bool) -> El {
    Button::new(t(if open { "Edits" } else { "Checkpoints" }))
        .variant(ButtonVariant::Ghost)
        .on_press(move |s: &mut Ink, tx: &mut Tx| {
            s.ext.history.checkpoints.open = !open;
            if open {
                tx.blur();
            } else {
                checkpoints::refresh(s);
                tx.focus_when_shown("checkpoint-name", false);
                tx.scroll_to_instant("checkpoint-scroll", 0., 0.);
            }
        })
        .build(&kit())
        .key(if open {
            "history-edits"
        } else {
            "history-checkpoints"
        })
}

fn save(s: &mut Ink, tx: &mut Tx) {
    let form = &mut s.ext.history.checkpoints;
    if form.saving.is_some() || form.name.text.trim().is_empty() || s.library.is_err() {
        return;
    }
    let frozen = match s.owner.freeze_checkpoint() {
        Ok(frozen) => frozen,
        Err(error) => return s.fail(t("The checkpoint couldn’t be saved"), explain(&error)),
    };
    let tab = s.tab_id;
    let name = form.name.text.clone();
    let note = form.note.text.clone();
    let request = uuid::Uuid::new_v4();
    form.saving = Some(request);
    tx.blur();
    s.link.run(
        move || guard(|| frozen.save(&name, &note)),
        move |s, result, _| {
            let form = &mut s.ext.history.checkpoints;
            if form.saving == Some(request) {
                form.saving = None;
                if result.is_ok() {
                    form.name.clear();
                    form.note.clear();
                }
            }
            match result {
                Ok(entry) => {
                    checkpoints::refresh(s);
                    if tab == s.tab_id {
                        s.say(
                            t("Checkpoint saved"),
                            tf("{0} · r{1}", &[&entry.name, &entry.revision.to_string()]),
                        );
                    }
                }
                Err(error) => s.fail(t("The checkpoint couldn’t be saved"), explain(&error)),
            }
        },
    );
}

pub(super) fn panel(s: &Ink) -> El {
    let k = &*kit();
    let form = &s.ext.history.checkpoints;
    let input = |value: &TextEdit, label: &'static str| {
        TextInput::new(value)
            .label(t(label))
            .placeholder(t(label))
            .text_style(k.ty.ui)
            .width(None)
            .height(space::LARGE)
            .read_only(form.saving.is_some())
    };
    let name = input(&form.name, "Checkpoint name")
        .on_edit(|s: &mut Ink| &mut s.ext.history.checkpoints.name)
        .on_submit(save)
        .build(k)
        .key("checkpoint-name")
        .fill(ink().field)
        .border(0., k.c.border_strong);
    let note = input(&form.note, "Note (optional)")
        .on_edit(|s: &mut Ink| &mut s.ext.history.checkpoints.note)
        .on_submit(save)
        .build(k)
        .key("checkpoint-note")
        .fill(ink().field)
        .border(0., k.c.border_strong);
    let submit = Button::new(t(if form.saving.is_some() {
        "Saving…"
    } else {
        "Save checkpoint"
    }))
    .control_size(ControlSize::Large)
    .disabled(form.saving.is_some() || form.name.text.trim().is_empty() || s.library.is_err())
    .on_press(save)
    .build(k)
    .key(ink_agent::operations::Operation::SaveCheckpoint.id())
    .w(174.)
    .shrink();
    let revision = format!("r{}", s.revision());
    let revision = text(revision.clone())
        .font(k.ty.small)
        .color(k.c.text_muted)
        .truncate()
        .help_when_truncated(revision);
    let body = col()
        .w_full()
        .px(space::EDGE)
        .pb(space::EDGE)
        .gap(space::ROW)
        .child(name)
        .child(note)
        .child(
            row()
                .w_full()
                .items_center()
                .gap(space::ROW)
                .child(submit)
                .child(el().grow(1.))
                .child(revision.min_w(0.).shrink()),
        )
        .child(checkpoints::usage(s).mt(space::ROW))
        .child(checkpoints::list(s, false).mt(space::ROW));
    col()
        .key("history-checkpoint-panel")
        .w_full()
        .h(s.right_panel_height())
        .child(panel_heading("Checkpoints", vec![toggle(true)]))
        .child(
            k.scroll_bar(
                col()
                    .key("checkpoint-scroll")
                    .w_full()
                    .min_h(0.)
                    .grow(1.)
                    .scroll(ScrollSpec::default())
                    .child(body),
            ),
        )
}
