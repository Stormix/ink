//! A cutout stays local to the inspector until the designer applies the preview.

mod worker;

use std::sync::{Arc, atomic::Ordering::Relaxed};

use ink_engine::cutout::Snapshot;
use ink_model::{Command, Document, Source};
use ink_scene::cutout::{mask_png, prepare};
use rune::El;

use super::{
    field::first_stack,
    paints::{button, note},
    stack::Stack,
};
use crate::{
    settings::{t, tf},
    state::Ink,
    widgets::{self, pair},
};

const FAILED: &str = "Ink couldn’t remove the background";
const CHANGED: &str = "The design changed. Preview the image again.";

pub(super) struct Job {
    tab: u64,
    page: String,
    selected: String,
    target: Snapshot,
    stage: Stage,
}

enum Stage {
    Download,
    Working(worker::Cancel),
    Preview {
        shown: Arc<Document>,
        commands: Vec<Command>,
        mask: Mask,
    },
}

struct Mask {
    size: (u32, u32),
    alpha: Vec<u8>,
    edge: i8,
}

impl Job {
    fn current(&self, s: &Ink) -> bool {
        self.tab == s.tab_id
            && self.page == s.page_id
            && s.single() == Some(self.selected.as_str())
            && self.target.revision == s.revision()
            && s.owner.revision() == s.revision()
    }

    fn displayed(&self, s: &Ink) -> bool {
        matches!(&self.stage, Stage::Preview { shown, .. } if Arc::ptr_eq(shown, &s.shown().document))
    }
}

pub(super) fn poll(s: &mut Ink) -> bool {
    let Some(job) = &s.ext.appearance.cutout else {
        return false;
    };
    if job.current(s) && (!matches!(job.stage, Stage::Preview { .. }) || job.displayed(s)) {
        return false;
    }
    if job.tab == s.tab_id && job.page == s.page_id && job.target.revision != s.revision() {
        s.fail("Preview cancelled", CHANGED);
    }
    cancel(s)
}

pub(super) fn cancel(s: &mut Ink) -> bool {
    let Some(job) = s.ext.appearance.cutout.take() else {
        return false;
    };
    if job.displayed(s) && !s.is_previewing() {
        s.cancel_preview();
    }
    true
}

fn request(s: &mut Ink) {
    if !s.finish_drafts() {
        return;
    }
    let Some(selected) = s.single().map(str::to_owned) else {
        return;
    };
    let target = match Snapshot::new(s.full(), &selected) {
        Ok(target) => target,
        Err(error) => return s.fail(FAILED, error),
    };
    let job = Job {
        tab: s.tab_id,
        page: s.page_id.clone(),
        selected,
        target,
        stage: Stage::Download,
    };
    s.ext.appearance.cutout = Some(job);
    if worker::model().is_ok_and(|path| path.is_file()) {
        run(s, false, None);
    }
}

fn run(s: &mut Ink, download: bool, refine: Option<Mask>) {
    let Some(mut job) = s.ext.appearance.cutout.take() else {
        return;
    };
    if job.displayed(s) && !s.is_previewing() {
        s.cancel_preview();
    }
    if !job.current(s) || job.target.validate(s.full()).is_err() {
        return s.fail(FAILED, CHANGED);
    }
    let Some(source) = s.full().assets.get(&job.target.asset).cloned() else {
        return s.fail(FAILED, CHANGED);
    };
    let control = worker::Cancel::default();
    let stopped = control.0.clone();
    let ticket = stopped.clone();
    job.stage = Stage::Working(control);
    s.ext.appearance.cutout = Some(job);
    s.link.run(
        move || -> Result<_, String> {
            let mask = if let Some(mask) = refine {
                mask
            } else {
                let input = prepare(&source)?;
                if download {
                    worker::install(&stopped)?;
                }
                let alpha = worker::infer(&worker::model()?, input.rgb, &stopped)?;
                Mask {
                    size: input.size,
                    alpha,
                    edge: 0,
                }
            };
            if stopped.load(Relaxed) {
                return Err(String::new());
            }
            let png = mask_png(mask.size, &mask.alpha, mask.edge)
                .ok_or("Ink couldn’t save the mask. Try a smaller image.")?;
            Ok((mask, png))
        },
        move |s, result, _| {
            if !matches!(
                s.ext.appearance.cutout.as_ref().map(|job| &job.stage),
                Some(Stage::Working(active)) if Arc::ptr_eq(&active.0, &ticket)
            ) {
                return;
            }
            let Some(mut job) = s.ext.appearance.cutout.take() else {
                return;
            };
            if !job.current(s) {
                return s.fail(FAILED, CHANGED);
            }
            let (mask, png) = match result {
                Ok(result) => result,
                Err(error) => return s.fail(FAILED, error),
            };
            let commands = match job.target.apply(s.full(), png) {
                Ok(commands) => commands,
                Err(error) => return s.fail(FAILED, error),
            };
            let Some(shown) = s.preview_still(commands.clone()) else {
                return s.fail(
                    FAILED,
                    "Finish the current edit and preview the image again.",
                );
            };
            job.stage = Stage::Preview {
                shown,
                commands,
                mask,
            };
            s.ext.appearance.cutout = Some(job);
        },
    );
}

fn refine(s: &mut Ink, step: i8) {
    let Some(job) = &s.ext.appearance.cutout else {
        return;
    };
    let Stage::Preview { mask, .. } = &job.stage else {
        return;
    };
    let edge = (mask.edge + step).clamp(-3, 3);
    if edge != mask.edge {
        let adjusted = Mask {
            size: mask.size,
            alpha: mask.alpha.clone(),
            edge,
        };
        run(s, false, Some(adjusted));
    }
}

fn apply(s: &mut Ink) {
    let Some(job) = s.ext.appearance.cutout.take() else {
        return;
    };
    if !job.displayed(s) || s.is_previewing() {
        return s.fail(FAILED, CHANGED);
    }
    s.cancel_preview();
    if !job.current(s) || job.target.validate(s.full()).is_err() {
        return s.fail(FAILED, CHANGED);
    }
    let Stage::Preview { commands, .. } = job.stage else {
        return;
    };
    let label = if job.target.visible.is_some() {
        "Refine mask"
    } else {
        "Remove background"
    };
    if s.commit_exact(job.target.revision, label, commands) {
        s.select(vec![job.target.image]);
    }
}

fn edit(s: &mut Ink, visible: Option<bool>) {
    if !s.finish_drafts() {
        return;
    }
    let Some(id) = s.single() else { return };
    let doc = s.full();
    let target = match Snapshot::new(doc, id) {
        Ok(target) => target,
        Err(error) => return s.fail("Ink couldn’t change the mask", error),
    };
    let (label, result) = match visible {
        Some(show) => (
            if show { "Show mask" } else { "Hide mask" },
            target.set_visible(doc, show),
        ),
        None => ("Discard mask", target.discard(doc)),
    };
    match result {
        Ok(commands) => {
            if s.commit_exact(target.revision, label, commands) {
                s.select(vec![target.image]);
            }
        }
        Err(error) => s.fail("Ink couldn’t change the mask", error),
    }
}

pub(super) fn section(s: &Ink) -> Option<El> {
    let id = s.single()?;
    let body = if let Some(job) = &s.ext.appearance.cutout {
        match &job.stage {
            Stage::Download => vec![
                note(t(
                    "Download U²-Net (4.6 MB) to remove backgrounds offline. Images stay on this device.",
                )),
                button(
                    ink_agent::operations::Operation::DownloadCutoutModel.id(),
                    "Download and preview",
                    |s, _| run(s, true, None),
                ),
                button("cutout-cancel", "Cancel", |s, _| {
                    cancel(s);
                }),
            ],
            Stage::Working(_) => vec![button("cutout-cancel", "Cancel preview", |s, _| {
                cancel(s);
            })],
            Stage::Preview { mask, .. } => {
                let status = match mask.edge {
                    0 => t("Preview on canvas · Original edge").to_owned(),
                    edge if edge < 0 => {
                        tf("Preview on canvas · Trim {0}/3", &[&(-edge).to_string()])
                    }
                    edge => tf("Preview on canvas · Expand {0}/3", &[&edge.to_string()]),
                };
                vec![
                    note(&status),
                    pair(
                        button("cutout-trim", "Trim", |s, _| refine(s, -1))
                            .disabled(mask.edge == -3),
                        button("cutout-expand", "Expand", |s, _| refine(s, 1))
                            .disabled(mask.edge == 3),
                    ),
                    pair(
                        button("cutout-cancel", "Cancel", |s, _| {
                            cancel(s);
                        }),
                        button(
                            ink_agent::operations::Operation::ApplyCutout.id(),
                            "Apply mask",
                            |s, _| apply(s),
                        ),
                    ),
                ]
            }
        }
    } else {
        let mut body = Vec::new();
        match Snapshot::new(s.full(), id) {
            Ok(target) => {
                if let Some(visible) = target.visible {
                    let label = if visible { "Hide mask" } else { "Show mask" };
                    body.push(pair(
                        button(
                            ink_agent::operations::Operation::ToggleCutout.id(),
                            label,
                            move |s, _| edit(s, Some(!visible)),
                        ),
                        button(
                            ink_agent::operations::Operation::DiscardCutout.id(),
                            "Discard mask",
                            |s, _| edit(s, None),
                        ),
                    ));
                }
                let label = if target.visible.is_some() {
                    "Refine edges…"
                } else {
                    "Remove background…"
                };
                body.push(button(
                    ink_agent::operations::Operation::PreviewCutout.id(),
                    label,
                    |s, _| request(s),
                ));
            }
            Err(error) => {
                if !first_stack(s, Stack::Fill)
                    .iter()
                    .any(|paint| matches!(paint.source, Source::Image { .. }))
                {
                    return None;
                }
                body.push(note(&error));
            }
        }
        if let Ok(path) = worker::model()
            && path.is_file()
        {
            body.push(
                button(
                    ink_agent::operations::Operation::RemoveCutoutModel.id(),
                    "Remove model",
                    move |s, _| {
                        if let Err(error) = std::fs::remove_file(&path) {
                            s.fail("Ink couldn’t remove the model", error.to_string());
                        }
                    },
                )
                .help(t(
                    "Delete the 4.6 MB download. Saved masks stay in the design.",
                )),
            );
        }
        body
    };
    Some(widgets::section("Background", vec![], body))
}
