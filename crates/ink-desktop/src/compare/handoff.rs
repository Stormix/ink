//! Ready marks and proof history for the selected frame.
use crate::{
    link,
    settings::{self, Action, Group, Panel, ready, t, tf},
    state::Ink,
    theme::{ink, kit},
    widgets::CONTROL,
};
use anyhow::{Context, Result};
use ink_owner::{
    Owner,
    ready::{Record, Status},
};
use ink_review::handoff::Content;
use ink_scene::screenshot::{Patch, Settings};
use rune::{El, FileDialogOptions, ScrollSpec, TextEdit, Tx, col, row, text, text_input};
use rune_kit::{Button, ControlSize, Dialog, Spinner};

pub const ACTIONS: &[Action] = &[
    Action {
        id: ink_agent::operations::Operation::PreviousReady.id(),
        title: "Previous ready frame",
        group: Group::Pages,
        keys: "",
        words: "handoff step backward previous ready to build",
        ready: ready::document,
        run: |s, _| step(s, false),
    },
    Action {
        id: ink_agent::operations::Operation::NextReady.id(),
        title: "Next ready frame",
        group: Group::Pages,
        keys: "",
        words: "handoff step forward next ready to build",
        ready: ready::document,
        run: |s, _| step(s, true),
    },
];

fn step(s: &mut Ink, forward: bool) {
    let owner = s.owner.clone();
    let page = s.page_id.clone();
    let selection = s.selection.clone();
    let tab = s.tab_id;
    let revision = s.revision();
    s.ext.compare.run += 1;
    let run = s.ext.compare.run;
    s.link.run(
        move || link::guard(|| Ok((owner.ready_frames(&page)?, page))),
        move |s, result, _| {
            if s.ext.compare.run != run
                || tab != s.tab_id
                || revision != s.revision()
                || selection != s.selection
            {
                return;
            }
            let (records, page) = match result {
                Ok(value) => value,
                Err(error) => return s.fail(t("Couldn’t open the ready list"), error.to_string()),
            };
            if s.page_id != page {
                return;
            }
            let frames: Vec<_> = records
                .iter()
                .map(|r| r.target.frame.as_str())
                .filter(|id| super::is_frame(s, id))
                .collect();
            if frames.is_empty() {
                return s.say(
                    t("No ready frames on this page"),
                    t("Select a frame and choose Ready to build."),
                );
            }
            let index = frames.iter().position(|id| Some(*id) == s.single());
            let next = if forward {
                index.map_or(0, |i| (i + 1) % frames.len())
            } else {
                index
                    .unwrap_or(0)
                    .checked_sub(1)
                    .unwrap_or(frames.len() - 1)
            };
            s.reveal_layer(frames[next]);
        },
    );
}

pub(super) struct View {
    tab: u64,
    page: String,
    frame: String,
    revision: u64,
    data: Option<Data>,
    busy: bool,
    editing: bool,
    error: Option<String>,
}

struct Data {
    ready: Vec<Record>,
    history: Vec<Record>,
    summary: String,
}

impl Data {
    fn active(&self) -> Option<&Record> {
        self.history.iter().find(|r| r.active)
    }
}

impl View {
    fn valid(&self, s: &Ink) -> bool {
        self.tab == s.tab_id
            && self.page == s.page_id
            && s.single() == Some(self.frame.as_str())
            && super::is_frame(s, &self.frame)
            && settings::showing(s) == Some(Panel::Ready)
    }
}

pub(crate) fn opened(s: &mut Ink) {
    let Some(frame) = s.single().map(str::to_owned) else {
        return settings::close(s);
    };
    s.ext.compare.handoff = Some(View {
        tab: s.tab_id,
        page: s.page_id.clone(),
        frame,
        revision: s.revision(),
        data: None,
        busy: false,
        editing: false,
        error: None,
    });
    refresh(s, |_| Ok(()));
}

pub(super) fn poll(s: &mut Ink) -> bool {
    let Some(view) = &s.ext.compare.handoff else {
        return false;
    };
    if !view.valid(s) {
        settings::close(s);
        return true;
    }
    if view.revision != s.revision() && !view.busy {
        opened(s);
        return true;
    }
    false
}

fn refresh(s: &mut Ink, change: impl FnOnce(&Owner) -> Result<()> + Send + 'static) {
    let Some(view) = &mut s.ext.compare.handoff else {
        return;
    };
    if view.busy {
        return;
    }
    view.busy = true;
    view.error = None;
    let page = view.page.clone();
    let frame = view.frame.clone();
    let owner = s.owner.clone();
    s.ext.compare.run += 1;
    let run = s.ext.compare.run;
    s.link.run(
        move || {
            link::guard(|| {
                change(&owner)?;
                let ready = owner.ready_frames(&page)?;
                let history = owner.ready_history(&page, &frame)?;
                let snapshot = owner.snapshot();
                let summary = Content::collect(&snapshot.document, &snapshot.scene, &frame)
                    .map_err(anyhow::Error::msg)?
                    .summary();
                Ok(Data {
                    ready,
                    history,
                    summary,
                })
            })
        },
        move |s, result, _| {
            if s.ext.compare.run != run
                || !s.ext.compare.handoff.as_ref().is_some_and(|v| v.valid(s))
            {
                return;
            }
            let Some(view) = &mut s.ext.compare.handoff else {
                return;
            };
            view.busy = false;
            match result {
                Ok(data) => {
                    let settings = data
                        .active()
                        .map(|r| r.target.settings.clone())
                        .unwrap_or_default();
                    let ignore = settings
                        .ignore
                        .iter()
                        .map(|p| format!("{}, {}, {}, {}", p.x, p.y, p.width, p.height))
                        .collect::<Vec<_>>()
                        .join("; ");
                    s.ext.compare.fields = [
                        TextEdit::new(settings.scale.unwrap_or(1.).to_string()),
                        TextEdit::new(settings.at_ms.unwrap_or(0.).to_string()),
                        TextEdit::new(settings.tolerance.to_string()),
                        TextEdit::new(ignore),
                    ];
                    view.editing = data.active().is_none();
                    view.data = Some(data);
                }
                Err(error) => view.error = Some(error.to_string()),
            }
        },
    );
}

fn settings_from(fields: &[TextEdit; 4]) -> Result<Settings> {
    let [scale, time, tolerance, ignore] = fields;
    let mut patches = Vec::new();
    if !ignore.text.trim().is_empty() {
        for area in ignore.text.split(';') {
            let values = area
                .split(',')
                .map(|n| n.trim().parse::<u32>())
                .collect::<Result<Vec<_>, _>>()
                .context("Enter four whole numbers for each ignored area.")?;
            let [x, y, width, height] = values[..] else {
                anyhow::bail!("Enter x, y, width and height. Separate areas with a semicolon.")
            };
            anyhow::ensure!(
                width > 0 && height > 0 && patches.len() < 32,
                "Use up to 32 areas with a positive width and height."
            );
            patches.push(Patch {
                x,
                y,
                width,
                height,
            });
        }
    }
    let scale = scale
        .text
        .trim()
        .parse::<f32>()
        .ok()
        .filter(|n| (0.05..=8.).contains(n))
        .context("Enter a scale from 0.05 to 8.")?;
    let time = time
        .text
        .trim()
        .parse::<f64>()
        .ok()
        .filter(|n| (0. ..=3_600_000.).contains(n))
        .context("Enter a time from 0 to 3,600,000 ms.")?;
    Ok(Settings {
        scale: Some(scale),
        at_ms: Some(time),
        ignore: patches,
        tolerance: tolerance
            .text
            .trim()
            .parse()
            .context("Enter a tolerance from 0 to 255.")?,
        ..Default::default()
    })
}

fn mark(s: &mut Ink) {
    let Some(view) = &mut s.ext.compare.handoff else {
        return;
    };
    let settings = match settings_from(&s.ext.compare.fields) {
        Ok(value) => value,
        Err(error) => {
            view.error = Some(error.to_string());
            return;
        }
    };
    let (page, frame, revision) = (view.page.clone(), view.frame.clone(), view.revision);
    refresh(s, move |owner| {
        owner
            .mark_ready(&page, &frame, revision, settings)
            .map(drop)
    });
}

fn export(s: &mut Ink, tx: &mut Tx, id: String) {
    let run = s.ext.compare.run;
    tx.open_folder(
        FileDialogOptions {
            title: t("Choose where to create the handoff folder").into(),
            ..Default::default()
        },
        move |s: &mut Ink, result, _| {
            if run != s.ext.compare.run
                || !s.ext.compare.handoff.as_ref().is_some_and(|v| v.valid(s))
            {
                return;
            }
            let path = match result {
                Ok(Some(folder)) => folder.join(format!("handoff-{id}")),
                Ok(None) => return,
                Err(error) => return s.fail(t("Couldn’t open the folder"), error.to_string()),
            };
            let owner = s.owner.clone();
            s.link.run(
                move || {
                    link::guard(|| {
                        owner.export_handoff(&id, &path)?;
                        Ok(path)
                    })
                },
                move |s, result, _| {
                    if run != s.ext.compare.run {
                        return;
                    }
                    match result {
                        Ok(path) => s.say(t("Handoff exported"), path.display().to_string()),
                        Err(error) => s.fail(t("Couldn’t export the handoff"), error.to_string()),
                    }
                },
            );
        },
    );
}

fn status(status: Status) -> &'static str {
    t(match status {
        Status::Ready => "Ready",
        Status::Verified => "Verified",
        Status::DifferencesFound => "Differences found",
        Status::DesignChanged => "Design changed",
    })
}

fn button(label: &str) -> Button {
    Button::new(t(label)).control_size(ControlSize::Large)
}

fn field(s: &Ink, index: usize, label: &str, hint: &str) -> El {
    let k = &*kit();
    let input = text_input(&s.ext.compare.fields[index], k.ty.ui)
        .key(format!("ready/field/{index}"))
        .single_line()
        .grow(1.)
        .min_w(0.)
        .h_full()
        .px(10.)
        .py(((CONTROL - k.ty.ui.line_px()) * 0.5).max(0.))
        .color(k.c.text_base)
        .placeholder(t(hint), k.c.text_faint)
        .caret(k.c.text_base, ink().selection.alpha(0.4))
        .no_focus_ring()
        .select_all_on_focus(true)
        .label(t(label))
        .on_edit(move |s: &mut Ink| &mut s.ext.compare.fields[index]);
    col()
        .gap(4.)
        .grow(1.)
        .min_w(0.)
        .child(text(t(label)).font(k.ty.small_medium).color(k.c.text_muted))
        .child(
            row()
                .h(CONTROL)
                .w_full()
                .fill(ink().field)
                .radius(k.radius.sm)
                .border(1., k.c.border_strong)
                .focus_within_ring(1., 0., k.c.border_focus)
                .child(input),
        )
}

fn options(s: &Ink) -> El {
    col()
        .gap(12.)
        .w_full()
        .child(
            row()
                .w_full()
                .gap(8.)
                .child(field(s, 0, "Scale", "1").w(0.))
                .child(field(s, 1, "Time (ms)", "0").w(0.))
                .child(field(s, 2, "Tolerance", "0").w(0.)),
        )
        .child(field(s, 3, "Ignore areas (x, y, width, height)", "0, 0, 24, 16").w_full())
        .child(
            button("Mark ready")
                .on_press(mark)
                .build(&kit())
                .w_full()
                .key("ready/mark"),
        )
}

fn line(width: f32, buttons: Vec<El>) -> El {
    let stacked = width < 440.;
    let layout = if stacked { col() } else { row() };
    layout
        .gap(8.)
        .w_full()
        .children(buttons.into_iter().map(|b| {
            if stacked {
                b.w_full()
            } else {
                b.w(0.).grow(1.)
            }
        }))
}

fn view_proof(id: String, disabled: bool, label: &str) -> El {
    button(label)
        .disabled(disabled)
        .on_press(move |s: &mut Ink, tx: &mut Tx| {
            s.ext.compare.saved_proof = Some(id.clone());
            settings::open(s, Panel::CompareBuild, tx);
        })
        .build(&kit())
}

fn body(s: &Ink, view: &View, data: &Data, width: f32) -> El {
    let k = &*kit();
    let heading = |label: &str| text(t(label)).font(k.ty.ui_medium).color(k.c.text_base);
    let mut body = col().key("ready/content").w_full().gap(12.);
    let active = data.active().filter(|_| !view.editing);
    let summary = if let Some(record) = active {
        let target = &record.target;
        let id = target.handoff_id.clone();
        let size = &target.reference;
        let settings = &target.settings;
        let description = tf(
            "{0} × {1} px  ·  {2}×  ·  {3} ms  ·  tolerance {4}",
            &[
                &size.width.to_string(),
                &size.height.to_string(),
                &size.scale.to_string(),
                &settings.at_ms.unwrap_or(0.).to_string(),
                &settings.tolerance.to_string(),
            ],
        );
        body = body
            .child(
                col()
                    .key("ready/status")
                    .w_full()
                    .gap(3.)
                    .child(heading(status(record.status)))
                    .child(text(description).font(k.ty.ui).color(k.c.text_muted).wrap()),
            )
            .child(
                line(
                    width,
                    vec![
                        button("Unmark")
                            .on_press(move |s: &mut Ink| {
                                let id = id.clone();
                                refresh(s, move |owner| owner.unmark_ready(&id));
                            })
                            .build(k)
                            .key("ready/unmark"),
                        button("Mark again")
                            .on_press(|s: &mut Ink| {
                                if let Some(view) = &mut s.ext.compare.handoff {
                                    view.editing = true;
                                }
                            })
                            .build(k)
                            .key("ready/again"),
                        button("Open report…")
                            .on_press(|s: &mut Ink, tx: &mut Tx| {
                                settings::open(s, Panel::CompareBuild, tx)
                            })
                            .build(k)
                            .key("ready/open"),
                    ],
                )
                .key("ready/record-actions"),
            );
        target.summary()
    } else {
        body = body.child(options(s).key("ready/options"));
        data.summary.clone()
    };
    let preview = col()
        .key("ready/summary")
        .h(80.)
        .w_full()
        .padding(12.)
        .radius(k.radius.sm)
        .fill(k.c.bg_deep)
        .scroll(ScrollSpec::default())
        .child(text(&summary).font(k.ty.ui).color(k.c.text_base).wrap());
    body = body.child(
        col()
            .key("ready/preview")
            .w_full()
            .gap(6.)
            .child(heading("Selection summary"))
            .child(k.scroll_bar(preview)),
    );
    let copy = button("Copy summary")
        .on_press(move |_: &mut Ink, tx: &mut Tx| {
            tx.copy_then(summary.clone(), |s: &mut Ink, result, _| match result {
                Ok(()) => s.say(t("Summary copied"), ""),
                Err(rune::CopyError::Superseded) => {}
                Err(error) => s.fail(t("Couldn’t copy the summary"), error.to_string()),
            });
        })
        .build(k)
        .key("ready/copy");
    let mut actions = vec![copy];
    if let Some(record) = active {
        let id = record.target.handoff_id.clone();
        actions.push(
            button("Export folder…")
                .on_press(move |s: &mut Ink, tx: &mut Tx| export(s, tx, id.clone()))
                .build(k)
                .key("ready/export"),
        );
        actions.push(
            view_proof(
                record.target.handoff_id.clone(),
                record.proofs == 0,
                "View proof",
            )
            .key("ready/proof"),
        );
    }
    body = body.child(line(width, actions).key("ready/summary-actions"));
    let mut frames = col().gap(8.).w_full().child(heading("Ready on this page"));
    let mut any = false;
    for record in &data.ready {
        let id = record.target.frame.clone();
        let Some(node) = s.committed().node(&id) else {
            continue;
        };
        let label = tf("{0}   ·   {1}", &[&node.name, status(record.status)]);
        frames = frames.child(
            button(&label)
                .on_press(move |s: &mut Ink| {
                    if s.reveal_layer(&id) {
                        settings::close(s);
                    }
                })
                .build(k)
                .w_full()
                .key(format!("ready/frame/{}", record.target.handoff_id)),
        );
        any = true;
    }
    if any {
        body = body.child(frames.key("ready/frames"));
    }
    if data.history.iter().any(|r| !r.active) {
        let mut history = col().gap(8.).w_full().child(heading("Earlier handoffs"));
        for record in data.history.iter().rev().filter(|r| !r.active) {
            let id = &record.target.handoff_id;
            let label = tf(
                if record.proofs == 0 {
                    "Revision {0}   ·   No proof"
                } else {
                    "Revision {0}   ·   View proof"
                },
                &[&record.target.revision.to_string()],
            );
            history = history.child(
                view_proof(id.clone(), record.proofs == 0, &label)
                    .w_full()
                    .key(format!("ready/history/{id}")),
            );
        }
        body = body.child(history.key("ready/history"));
    }
    body
}

pub(crate) fn build(s: &Ink, layer: &mut Vec<El>) {
    let Some(view) = &s.ext.compare.handoff else {
        return;
    };
    let k = &*kit();
    let width = 570_f32.min(s.view.size[0] - 32.);
    let name = s
        .committed()
        .node(&view.frame)
        .map_or("", |n| n.name.as_str());
    let revision = view
        .data
        .as_ref()
        .and_then(Data::active)
        .filter(|_| !view.editing)
        .map_or(view.revision, |record| record.target.revision);
    let mut panel = col().w_full().px(16.).pb(16.).gap(12.);
    if let Some(error) = &view.error {
        panel = panel.child(
            text(error)
                .key("ready/error")
                .font(k.ty.ui)
                .color(k.c.danger.fg)
                .wrap()
                .role("alert"),
        );
    }
    if view.busy {
        panel = panel.child(
            col()
                .key("ready/loading")
                .h(80.)
                .w_full()
                .center()
                .child(Spinner::new().build(k)),
        );
    } else if let Some(data) = &view.data {
        panel = panel.child(body(s, view, data, width));
    } else {
        panel = panel.child(
            button("Try again")
                .on_press(opened)
                .build(k)
                .key("ready/retry"),
        );
    }
    Dialog::new("ready-to-build", t("Ready to build"))
        .open(true)
        .fit()
        .width(width)
        .description(tf("{0}  ·  revision {1}", &[name, &revision.to_string()]))
        .on_close(settings::close)
        .body_padded(false)
        .body_scrollable(true)
        .child(panel)
        .build(k, layer);
}
