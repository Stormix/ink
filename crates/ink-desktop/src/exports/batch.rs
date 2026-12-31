//! Per-layer settings are document edits. The destination and file checks stay local.
mod rows;

use super::{
    Job, busy, finish,
    image::{
        Key,
        batch::{Issue, Plan},
    },
    image_key,
};
use crate::widgets::Button;
use crate::{
    design::small,
    icons,
    settings::{t, tf, tn},
    state::Ink,
    theme::{
        kit,
        space::{EDGE, FIELD, LABEL, LARGE, REGULAR, ROW, SMALL},
        weighted,
    },
};
use ink_scene::film::Cancel;
use rune::{El, FileDialogOptions, ScrollSpec, Tx, col, el, row, text};
use rune_kit::{ButtonVariant, ControlSize};
use std::{cell::RefCell, path::PathBuf, sync::Arc};

#[derive(Default)]
pub(super) struct State {
    pub open: bool,
    tab: u64,
    folder: Option<PathBuf>,
    preview: RefCell<Option<Preview>>,
    run: Option<Run>,
    suffix: rows::Suffix,
}

impl State {
    pub fn running(&self) -> bool {
        self.run.is_some()
    }
}

struct Preview {
    key: Key,
    cancel: Cancel,
    result: Option<Result<Arc<Plan>, String>>,
}

impl Drop for Preview {
    fn drop(&mut self) {
        self.cancel.cancel();
    }
}

struct Run {
    cancel: Cancel,
    saved: usize,
    total: usize,
}

pub(super) fn open(s: &mut Ink) {
    if busy(s) || !s.finish_drafts() {
        return;
    }
    crate::browser::panel::put_away(s);
    crate::chrome::show_design(s);
    s.inspector_open = true;
    s.ext.exports.previews.get_mut().pause();
    s.ext.exports.batch.open = true;
    s.ext.exports.batch.tab = s.tab_id;
}

pub(super) fn release(s: &mut Ink) {
    let state = &mut s.ext.exports.batch;
    if !state.open || state.running() {
        return;
    }
    if s.at_home || state.tab != s.tab_id {
        *state = State::default();
    } else if s.selection.is_empty() || !s.inspector_open {
        state.preview.get_mut().take();
    }
}

// The scene key also changes when an agent or another tab replaces the committed snapshot.
fn preview(s: &Ink) -> Option<Result<Arc<Plan>, String>> {
    let state = &s.ext.exports.batch;
    let key = image_key(s);
    let mut slot = state.preview.borrow_mut();
    if let Some(current) = &*slot
        && current.key == key
    {
        return current.result.clone();
    }
    let cancel = Cancel::default();
    *slot = Some(Preview {
        key: key.clone(),
        cancel: cancel.clone(),
        result: None,
    });
    let worker = cancel.clone();
    let folder = state.folder.clone();
    let document = s.committed().document.clone();
    s.link.run(
        move || crate::link::guard(|| Plan::new(&key, document, folder, &worker).map(Arc::new)),
        move |s, result, _| {
            if !cancel.is_cancelled()
                && let Some(slot) = s.ext.exports.batch.preview.get_mut()
            {
                slot.result = Some(result.map_err(|error| error.to_string()));
            }
        },
    );
    None
}

fn choose(s: &mut Ink, tx: &mut Tx) {
    if busy(s) || !s.finish_drafts() {
        return;
    }
    let tab = s.tab_id;
    tx.open_folder(
        FileDialogOptions {
            title: t("Choose an export folder").into(),
            ..Default::default()
        },
        move |s: &mut Ink, answer, _| {
            let state = &mut s.ext.exports.batch;
            if tab != s.tab_id || !state.open || state.running() {
                return;
            }
            match answer {
                Ok(Some(folder)) => {
                    state.folder = Some(folder);
                    state.preview.get_mut().take();
                }
                Ok(None) => {}
                Err(error) => s.fail(t("Couldn’t open the folder"), error.to_string()),
            }
        },
    );
}

fn export(s: &mut Ink) {
    if busy(s) {
        return;
    }
    let Some(job) = Job::new(s) else { return };
    let Some(Ok(plan)) = preview(s) else { return };
    if !plan.ready() {
        return;
    }
    let total = plan.outputs.len();
    let cancel = Cancel::default();
    s.ext.exports.batch.run = Some(Run {
        cancel: cancel.clone(),
        saved: 0,
        total,
    });
    let link = s.link.clone();
    s.link.run(
        move || {
            crate::link::guard(|| {
                let warnings = plan.save(&cancel, |saved| {
                    link.post(Box::new(move |s, _| {
                        if let Some(run) = &mut s.ext.exports.batch.run {
                            run.saved = saved;
                        }
                    }));
                })?;
                Ok(job.report(warnings))
            })
        },
        move |s, result, _| {
            let state = &mut s.ext.exports.batch;
            let Some(run) = state.run.take() else { return };
            state.preview.get_mut().take();
            let kept = tn(run.saved, "Kept {0} file", "Kept {0} files");
            match result {
                Ok(report) => finish(
                    s,
                    tn(total, "Exported {0} file", "Exported {0} files"),
                    "",
                    report,
                ),
                Err(_) if run.cancel.is_cancelled() => s.say(t("Export stopped"), kept),
                Err(error) => s.fail(t("Batch export stopped"), format!("{kept}. {error}")),
            }
        },
    );
}

fn header(s: &Ink) -> El {
    let k = kit();
    row()
        .h(42.)
        .pt(10.)
        .pb(ROW)
        .px(EDGE)
        .gap(4.)
        .items_center()
        .child(
            small(&icons::CHEVRON_LEFT, t("Back to combined export"))
                .key("batch-back")
                .size(SMALL, SMALL)
                .on_press(|s: &mut Ink| s.ext.exports.batch = State::default()),
        )
        .child(
            text(t("Batch export"))
                .key("batch-title")
                .font(weighted(k.ty.ui, 600.).lh(SMALL))
                .color(k.c.text_base)
                .w(155.)
                .min_w(0.)
                .truncate(),
        )
        .child(el().grow(1.))
        .child(
            row().size(SMALL, SMALL).center().shrink_by(0.).child(
                small(&icons::PLUS, t("Add export setting"))
                    .key("batch-add")
                    .disabled(!rows::can_add(s))
                    .on_press(rows::add),
            ),
        )
}

fn action(label: &str, disabled: bool, press: impl Fn(&mut Ink, &mut Tx) + 'static) -> El {
    Button::new(label)
        .control_size(ControlSize::Regular)
        .variant(ButtonVariant::Contrast)
        .skin_with(|skin| skin.sheen(None).shadows(Vec::new()))
        .disabled(disabled)
        .on_press(press)
        .build(&kit())
        .h(LARGE)
        .key("batch-action")
}

fn file(name: &str, size: &str) -> El {
    let k = kit();
    row()
        .h(20.)
        .items_center()
        .gap(LABEL)
        .child(
            text(name)
                .font(weighted(k.ty.ui, 450.))
                .color(k.c.text_base)
                .grow(1.)
                .min_w(0.)
                .truncate()
                .help_when_truncated(name),
        )
        .child(
            text(size)
                .font(k.ty.mono)
                .color(k.c.text_muted)
                .min_w(0.)
                .truncate()
                .help_when_truncated(size),
        )
}

fn problem(detail: &str) -> El {
    let k = kit();
    text(detail).font(k.ty.small).color(k.c.danger.fg).wrap()
}

fn files(plan: &Plan, body: &mut Vec<El>) -> f32 {
    let k = kit();
    let mut height = 30.;
    let count = tn(plan.outputs.len(), "{0} file", "{0} files");
    body.push(
        row()
            .h(30.)
            .pt(LABEL)
            .pb(4.)
            .items_center()
            .child(
                text(count)
                    .key("batch-count")
                    .font(weighted(k.ty.ui, 600.))
                    .color(k.c.text_base)
                    .grow(1.),
            )
            .children((plan.skipped != 0).then(|| {
                text(tn(plan.skipped, "{0} layer skipped", "{0} layers skipped"))
                    .font(k.ty.small)
                    .color(k.c.text_muted)
                    .help(t(
                        "Hidden layers and layers without export settings are skipped",
                    ))
            })),
    );
    if plan.outputs.is_empty() {
        body.push(super::note(t(
            "Add a setting to a visible layer to export it.",
        )));
        height += 40.;
    }
    for output in &plan.outputs {
        body.push(file(&output.name, &output.size));
        height += 20.;
        if let Some(issue) = &output.issue {
            let detail = match issue {
                Issue::Duplicate => t("Duplicate name. Change the suffix or layer name."),
                Issue::Taken => t("File exists. Change the name or folder."),
                Issue::Invalid(error) => error,
            };
            body.push(problem(detail));
            height += 40.;
        }
    }
    height
}

pub(super) fn footer(s: &Ink, layer: &mut Vec<El>, room: f32) -> (El, f32) {
    let state = &s.ext.exports.batch;
    let k = kit();
    let footer = col()
        .key("batch-export")
        .role("group")
        .label(t("Batch export"))
        .w_full()
        .shrink_by(0.)
        .fill(k.c.bg_base);
    if let Some(run) = &state.run {
        let detail = tf(
            "{0} of {1} files exported",
            &[&run.saved.to_string(), &run.total.to_string()],
        );
        let stopping = run.cancel.is_cancelled();
        let label = if stopping {
            t("Stopping export")
        } else {
            t("Stop exporting")
        };
        return (
            footer
                .h(90.)
                .px(EDGE)
                .py(FIELD)
                .gap(ROW)
                .child(super::note(&detail))
                .child(action(label, stopping, |s, _| {
                    if let Some(run) = &s.ext.exports.batch.run {
                        run.cancel.cancel();
                    }
                })),
            90.,
        );
    }
    let mut body = Vec::new();
    let mut height = rows::controls(s, layer, &mut body);
    let result = preview(s);
    let plan = match &result {
        Some(Ok(plan)) => {
            height += files(plan, &mut body);
            Some(plan)
        }
        other => {
            height += 40.;
            body.push(match other {
                Some(Err(error)) => problem(error),
                _ => super::note(t("Checking files…")),
            });
            None
        }
    };
    let button = if let Some(folder) = &state.folder {
        height += LARGE;
        let path = folder.to_string_lossy();
        body.push(
            row()
                .h(LARGE)
                .items_center()
                .gap(LABEL)
                .child(
                    text(path.as_ref())
                        .font(k.ty.small)
                        .color(k.c.text_muted)
                        .truncate()
                        .help(path.as_ref())
                        .min_w(0.)
                        .grow(1.),
                )
                .child(
                    small(&icons::OPEN, t("Change export folder"))
                        .key("batch-folder")
                        .on_press(choose),
                ),
        );
        let count = plan.map_or(0, |p| p.outputs.len());
        action(
            &tn(count, "Export {0} file", "Export {0} files"),
            !plan.is_some_and(|p| p.ready()),
            |s, _| export(s),
        )
    } else {
        action(
            t("Choose folder…"),
            plan.is_none_or(|p| p.outputs.is_empty()),
            choose,
        )
    };
    let fixed = 42. + LARGE + 2. * FIELD;
    let height = height.min((room - fixed - REGULAR).max(REGULAR));
    let inset = if crate::extensions::right_width(s) < 260. {
        ROW
    } else {
        EDGE
    };
    let scroll = col()
        .key("batch-files")
        .h(height)
        .px(inset)
        .scroll(ScrollSpec::default())
        .children(body.into_iter().map(|item| item.shrink_by(0.)));
    let total = fixed + height;
    (
        footer
            .h(total)
            .child(header(s))
            .child(k.scroll_bar(scroll))
            .child(col().px(EDGE).py(FIELD).child(button.w_full())),
        total,
    )
}
