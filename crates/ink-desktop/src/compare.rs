//! Compare sizes on private theme and width combinations from one revision.

pub(crate) mod handoff;
pub(crate) mod proof;
pub(crate) mod screenshot;
mod vision;

use std::{
    collections::{BTreeMap, BTreeSet},
    sync::Arc,
};

use anyhow::Context;
use ink_model::{Document, Kind, Rect, Theme};
use ink_review::responsive::{self, Cell};
use rune::{El, Pixels, SurfaceFit, Tx, col, el, row, text};
use rune_kit::{Checkbox, Dialog, Spinner};

use crate::{
    link,
    settings::{self, Action, Group, Panel, ready, t, tf, tn},
    state::Ink,
    theme::{
        ink, kit,
        space::{EDGE, GROUP, HAIR, LABEL, SMALL, TIGHT},
    },
};

const WIDTHS: [f32; 3] = [390., 768., 1440.];
const DIALOG: f32 = 1200.;
const STACK_AT: f32 = 720.;
const LISTED: usize = 12;
const LONGEST: f32 = 4096.;

pub const ACTIONS: &[Action] = &[
    Action {
        id: ink_agent::operations::Operation::OpenReady.id(),
        title: "Ready to build",
        group: Group::Selection,
        keys: "",
        words: "handoff mark unmark developer export folder summary verify proof",
        ready: |s| {
            frame_selected(s)?;
            if !s.single().is_some_and(|id| s.full().nodes.contains_key(id)) {
                return Err("Select a frame outside an instance");
            }
            Ok(())
        },
        run: |s, tx| settings::open(s, Panel::Ready, tx),
    },
    Action {
        id: ink_agent::operations::Operation::CompareSizes.id(),
        title: "Compare sizes",
        group: Group::Selection,
        keys: "",
        words: "responsive themes modes preview width breakpoint mobile phone tablet desktop 390 768 1440 color vision blindness protanopia deuteranopia tritanopia OKLab",
        ready: frame_selected,
        run: |s, tx| settings::open(s, Panel::Compare, tx),
    },
    Action {
        id: ink_agent::operations::Operation::AttachProof.id(),
        title: "Compare with build",
        group: Group::Selection,
        keys: "",
        words: "design implementation pixel differences overlay report",
        ready: frame_selected,
        run: |s, tx| settings::open(s, Panel::CompareBuild, tx),
    },
    Action {
        id: ink_agent::operations::Operation::CompareScreenshot.id(),
        title: "Compare with screenshot",
        group: Group::Selection,
        keys: "",
        words: "pixel differences heatmap phone app device running time motion match",
        ready: frame_selected,
        run: |s, tx| settings::open(s, Panel::CompareScreenshot, tx),
    },
];

#[derive(Default)]
pub struct State {
    run: u64,
    view: Option<View>,
    proof: Option<proof::View>,
    handoff: Option<handoff::View>,
    fields: [rune::TextEdit; 4],
    saved_proof: Option<String>,
    shot: screenshot::State,
}

struct View {
    tab: u64,
    frame: String,
    widths: [bool; WIDTHS.len()],
    choices: BTreeMap<String, BTreeSet<String>>,
    source: Option<Arc<Document>>,
    busy: bool,
    vision: vision::Controls,
    shown: Option<Result<Vec<Cell<vision::Image>>, String>>,
}

impl View {
    fn current(&self, document: &Arc<Document>) -> bool {
        self.source
            .as_ref()
            .is_some_and(|source| Arc::ptr_eq(source, document))
            && self.vision.matches_canvas()
    }

    fn invalidate(&mut self) {
        self.shown = None;
        self.source = None;
    }

    fn widths(&self) -> Vec<f32> {
        WIDTHS
            .into_iter()
            .zip(self.widths)
            .filter_map(|(width, selected)| selected.then_some(width))
            .collect()
    }

    fn refresh_axes(&mut self, doc: &Document) {
        let base = doc.design.base_theme();
        self.choices.retain(|axis, _| base.contains_key(axis));
        for (axis, values) in &doc.design.themes {
            let selected = self.choices.entry(axis.clone()).or_default();
            selected.retain(|value| values.contains(value));
            if selected.is_empty() {
                selected.insert(base[axis].clone());
            }
        }
    }

    fn themes(&self, doc: &Document, widths: usize) -> anyhow::Result<Vec<Theme>> {
        let mut themes = vec![Theme::new()];
        for (axis, values) in &doc.design.themes {
            let selected = &self.choices[axis];
            anyhow::ensure!(
                themes.len() * selected.len() * widths <= responsive::MAX_COMBINATIONS,
                "Choose at most {} combinations of widths and themes.",
                responsive::MAX_COMBINATIONS
            );
            let mut next = Vec::new();
            for theme in themes {
                for value in values.iter().filter(|v| selected.contains(*v)) {
                    let mut combination = theme.clone();
                    combination.insert(axis.clone(), value.clone());
                    next.push(combination);
                }
            }
            themes = next;
        }
        Ok(themes)
    }
}

/// Also used by the variations review, which supplies the authored size.
pub(crate) struct Preview {
    pub width: f32,
    pub height: f32,
    pub pixels: Pixels,
}

fn is_frame(s: &Ink, id: &str) -> bool {
    let node = s.committed().node(id);
    node.is_some_and(|node| node.kind == Kind::Frame)
}

fn frame_selected(s: &Ink) -> Result<(), &'static str> {
    ready::single(s)?;
    if !s.single().is_some_and(|id| is_frame(s, id)) {
        return Err("Select a frame first");
    }
    Ok(())
}

/// Starts over for the selected frame. `poll` asks for the previews.
pub fn opened(s: &mut Ink) {
    let frame = s.single().unwrap_or_default().to_owned();
    let tab = s.tab_id;
    let state = &mut s.ext.compare;
    state.run += 1;
    state.view = Some(View {
        tab,
        frame,
        widths: [true; WIDTHS.len()],
        choices: BTreeMap::new(),
        source: None,
        busy: false,
        vision: Default::default(),
        shown: None,
    });
}

/// Draws the previews again when the document changes, and drops them once the dialog is closed.
pub fn poll(s: &mut Ink, tx: &mut Tx) -> bool {
    if settings::showing(s) == Some(Panel::Ready) {
        s.ext.compare.proof = None;
        screenshot::close(s);
        return handoff::poll(s);
    }
    s.ext.compare.handoff = None;
    if settings::showing(s) == Some(Panel::CompareScreenshot) {
        return screenshot::poll(s);
    }
    screenshot::close(s);
    if settings::showing(s) == Some(Panel::CompareBuild) {
        return proof::poll(s);
    }
    s.ext.compare.proof = None;
    if settings::showing(s) != Some(Panel::Compare) {
        s.ext.compare.view = None;
        return false;
    }
    let Some(view) = &s.ext.compare.view else {
        return false;
    };
    if view.tab != s.tab_id {
        settings::close(s);
        return true;
    }
    if !is_frame(s, &view.frame) {
        settings::close(s);
        s.say(t("The frame you were comparing is gone"), "");
        return true;
    }
    let document = s.committed().document.clone();
    let run = s.ext.compare.run;
    let view = s.ext.compare.view.as_mut().unwrap();
    if view.busy || view.current(&document) {
        return false;
    }
    view.refresh_axes(&document);
    let frame = view.frame.clone();
    let widths = view.widths();
    let themes = view.themes(&document, widths.len());
    let scale = Grid::new(DIALOG, &widths).scale * tx.scale();
    let preview = view.vision.preview();
    view.busy = true;
    view.shown = None;
    view.source = Some(document.clone());
    s.link.run(
        move || {
            link::guard(|| {
                let cells = responsive::compare(
                    &document,
                    &frame,
                    &widths,
                    &themes?,
                    |area| scale.min(LONGEST / area.width.max(area.height)),
                    |copy, scene, area, scale| preview.render(copy, scene, area, scale),
                )
                .map_err(anyhow::Error::msg)?;
                let paints = ink_review::lint::tokens::paints(&document, &[frame]);
                Ok((cells, paints))
            })
        },
        move |s, result, _| {
            if s.ext.compare.run != run {
                return;
            }
            let document = s.committed().document.clone();
            if let Some(view) = &mut s.ext.compare.view {
                view.busy = false;
                if view.current(&document) {
                    view.shown = Some(
                        result
                            .map(|(cells, paints)| {
                                view.vision.refresh(paints);
                                cells
                            })
                            .map_err(|error| error.to_string()),
                    );
                }
            }
        },
    );
    true
}

pub(crate) fn authored(
    document: &Document,
    frame: &str,
    width: f32,
    height: f32,
) -> anyhow::Result<Preview> {
    let mut copy = responsive::isolate(document, frame, height).map_err(anyhow::Error::msg)?;
    copy.nodes.get_mut(frame).unwrap().width = width;
    let scene = ink_scene::resolve_isolated(&copy, document);
    let area = scene
        .get(frame)
        .context("This frame couldn’t be laid out")?
        .bounds;
    let scale = (1000. / width.max(height))
        .min(2.)
        .min(LONGEST / area.width.max(area.height));
    let rgba = ink_scene::raster(&copy, &scene, area, scale).map_err(anyhow::Error::msg)?;
    Ok(Preview {
        width,
        height: area.height,
        pixels: pixels(area, scale, rgba),
    })
}

fn pixels(area: Rect, scale: f32, rgba: Vec<u8>) -> Pixels {
    let side = |length: f32| (f64::from(length) * f64::from(scale)).round() as u32;
    Pixels::from_rgba(side(area.width), side(area.height), rgba)
}

struct Grid {
    columns: usize,
    scale: f32,
    inner: f32,
}

impl Grid {
    fn new(dialog: f32, widths: &[f32]) -> Self {
        let inner = (dialog - 2. * EDGE - 2.).max(1.);
        let columns = if dialog < STACK_AT { 1 } else { widths.len() };
        let room = inner - EDGE * (3 * columns - 1) as f32;
        let total = if columns == 1 {
            widths.iter().copied().fold(0., f32::max)
        } else {
            widths.iter().sum()
        };
        Self {
            columns,
            scale: (room / total).clamp(0.01, 1.),
            inner,
        }
    }
}

fn choice(
    key: String,
    label: String,
    checked: bool,
    only: bool,
    toggle: impl Fn(&mut View) + 'static,
) -> El {
    row().w(96.).min_h(SMALL).items_center().child(
        Checkbox::new(checked)
            .label(label)
            .wrap_anywhere()
            .aria_disabled(checked && only)
            .on_toggle(move |s: &mut Ink| {
                if let Some(view) = &mut s.ext.compare.view
                    && !(checked && only)
                {
                    toggle(view);
                    view.invalidate();
                }
            })
            .build(&kit())
            .key(key),
    )
}

fn controls(view: &View, doc: &Document) -> El {
    let k = &*kit();
    let line = |name: &str, values: Vec<El>| {
        row()
            .w_full()
            .items_start()
            .child(
                row().w(88.).min_h(SMALL).items_center().child(
                    text(name.to_owned())
                        .font(k.ty.ui_medium)
                        .color(k.c.text_base)
                        .wrap(),
                ),
            )
            .child(row().grow(1.).min_w(0.).flex_wrap().children(values))
    };
    let only = view.widths().len() == 1;
    let widths = WIDTHS
        .iter()
        .enumerate()
        .map(|(i, width)| {
            choice(
                format!("compare/width/{width}"),
                tf("{0} px", &[&width.to_string()]),
                view.widths[i],
                only,
                move |v| v.widths[i] = !v.widths[i],
            )
        })
        .collect();
    col()
        .w_full()
        .gap(TIGHT)
        .child(line(t("Widths"), widths))
        .children(
            doc.design
                .themes
                .iter()
                .enumerate()
                .map(|(i, (axis, values))| {
                    let selected = view.choices.get(axis);
                    let options = values
                        .iter()
                        .enumerate()
                        .map(|(j, value)| {
                            let active = selected.is_some_and(|s| s.contains(value));
                            let only = selected.is_some_and(|s| s.len() == 1);
                            let (axis, value) = (axis.clone(), value.clone());
                            choice(
                                format!("compare/theme/{i}/{j}"),
                                value.clone(),
                                active,
                                only,
                                move |v| {
                                    let selected = v.choices.entry(axis.clone()).or_default();
                                    if !selected.remove(&value) {
                                        selected.insert(value.clone());
                                    }
                                },
                            )
                        })
                        .collect();
                    line(axis, options)
                }),
        )
}

pub fn build(s: &Ink, layer: &mut Vec<El>) {
    let k = &*kit();
    let Some(view) = &s.ext.compare.view else {
        return;
    };
    let shown = s.committed();
    let width = (s.view.size[0] - EDGE * 2.).min(DIALOG);
    let border = k.metrics.dialog.map_or(0., |metrics| metrics.border_width);
    let vertical_margin = crate::chrome::TITLEBAR + EDGE;
    let spacious = width < STACK_AT && s.view.size[1] >= 750. + 2. * vertical_margin;
    let current = view.current(&shown.document);
    let mut menus = Vec::new();
    let body = match view.shown.as_ref().filter(|_| current) {
        None => col()
            .w_full()
            .h(200.)
            .center()
            .child(Spinner::new().build(k)),
        Some(Err(error)) => text(t(error))
            .font(k.ty.ui)
            .color(k.c.danger.fg)
            .wrap()
            .role("alert"),
        Some(Ok(cells)) => {
            let grid = Grid::new(width, &view.widths());
            let row_gap = EDGE + border + if spacious { GROUP } else { 0. };
            col()
                .key("compare/previews")
                .w_full()
                .gap(row_gap)
                .pb(if spacious { EDGE - HAIR } else { 0. })
                .children(cells.chunks(grid.columns).enumerate().map(|(i, cells)| {
                    row()
                        .key(format!("compare/row/{i}"))
                        .gap(EDGE)
                        .items_start()
                        .children(cells.iter().enumerate().map(|(j, cell)| {
                            picture(cell, &grid, i * grid.columns + j, &shown.expanded)
                        }))
                }))
        }
    };
    let name = shown
        .node(&view.frame)
        .map_or("", |node| node.name.as_str());
    let now = shown.local(&view.frame).map_or(0., |local| local.width);
    Dialog::new("compare", t("Compare sizes"))
        .description(tf(
            "{0} · {1} px · Revision {2}",
            &[
                name,
                &now.round().to_string(),
                &shown.document.revision.to_string(),
            ],
        ))
        .open(true)
        .width(width)
        .fit()
        .body_padded(true)
        .body_scrollable(true)
        .child(
            col()
                .w_full()
                .padding(border)
                .gap(EDGE)
                .child(controls(view, &shown.document))
                .child(vision::controls(
                    s,
                    view,
                    width - EDGE * 2. - 2.,
                    &mut menus,
                ))
                .child(body),
        )
        .on_close(settings::close)
        .build(k, layer);
    // Rune appends the centered panel layer after the scrim. Its uniform margin would
    // also narrow the preview grid if we used it to clear the window controls.
    if let Some(panel_layer) = layer.last_mut() {
        panel_layer.set_py(vertical_margin);
    }
    layer.extend(menus);
}

fn picture(cell: &Cell<vision::Image>, grid: &Grid, index: usize, document: &Document) -> El {
    let k = &*kit();
    let label = responsive::label(cell.width, &cell.theme);
    let width = if grid.columns == 1 {
        grid.inner
    } else {
        cell.width * grid.scale + 2. * EDGE
    };
    let heading = text(label.clone())
        .font(k.ty.ui_medium)
        .color(k.c.text_base)
        .wrap();
    let panel = col()
        .key(format!("compare/cell/{index}"))
        .w(width)
        .gap(LABEL);
    let note = |words: String| {
        text(words)
            .font(k.ty.small_medium.lh(16.))
            .color(k.c.text_muted)
            .wrap()
    };
    let view = match &cell.result {
        Err(reason) => {
            return panel.child(heading).child(
                text(tf("Skipped. {0}", &[t(reason)]))
                    .font(k.ty.small_medium.lh(16.))
                    .color(k.c.warning.fg)
                    .wrap(),
            );
        }
        Ok(view) => view,
    };
    let image = col()
        .w((view.bounds.width * grid.scale + 2. * EDGE).min(width))
        .padding(EDGE)
        .radius(k.radius.md)
        .fill(ink().canvas)
        .child(
            el().size(
                view.bounds.width * grid.scale,
                view.bounds.height * grid.scale,
            )
            .pixels_fit(&view.image.pixels, SurfaceFit::Stretch)
            .role("img")
            .label(label),
        );
    let findings = &view.report.findings;
    let mut notes = col()
        .w_full()
        .gap(TIGHT)
        .child(heading)
        .children(view.image.pair.as_ref().map(vision::distance));
    for pin in view.overrides.iter().take(LISTED) {
        let values = pin
            .theme
            .iter()
            .map(|(axis, value)| format!("{axis} {value}"))
            .collect::<Vec<_>>()
            .join(" · ");
        notes = notes.child(note(tf("{0} keeps {1}", &[&pin.name, &values])));
    }
    if view.overrides.len() > LISTED {
        notes = notes.child(note(tn(
            view.overrides.len() - LISTED,
            "{0} more override",
            "{0} more overrides",
        )));
    }
    if findings.is_empty() {
        notes = notes.child(note(t("No findings").to_owned()));
    }
    for finding in findings.iter().take(LISTED) {
        let message = if finding.rule == "layout.overflow"
            && let Some(parent) = finding.property.strip_prefix("bounds.")
            && let (Some(node), Some(frame)) =
                (document.nodes.get(&finding.id), document.nodes.get(parent))
        {
            tf(
                "{0} sticks out of {1} by {2} px",
                &[
                    &node.name,
                    &frame.name,
                    &finding.magnitude.ceil().to_string(),
                ],
            )
        } else {
            finding.message.clone()
        };
        notes = notes.child(
            text(message)
                .font(k.ty.small_medium.lh(16.))
                .color(k.c.warning.fg)
                .wrap(),
        );
    }
    if findings.len() > LISTED {
        notes = notes.child(note(tn(
            findings.len() - LISTED,
            "{0} more finding",
            "{0} more findings",
        )));
    }
    panel.child(image).child(notes)
}
