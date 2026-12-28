//! Compare sizes: one frame laid out at common screen widths, side by side.
//!
//! Each size is a throwaway copy of the frame, so the document, its history and the selection
//! stay as they are.

pub(crate) mod proof;
pub(crate) mod screenshot;

use std::{collections::BTreeMap, sync::Arc};

use anyhow::{Context, anyhow};
use ink_model::{Document, Kind, Sizing};
use ink_script::layout::{self, Issue, Problem};
use rune::{El, Pixels, ScrollSpec, SurfaceFit, Tx, col, el, row, text};
use rune_kit::{Dialog, Spinner};

use crate::{
    link,
    settings::{self, Action, Group, Panel, ready, t, tf, tn},
    state::Ink,
    theme::{ink, kit},
};

const WIDTHS: [f32; 3] = [390., 768., 1440.];
const TOTAL: f32 = WIDTHS[0] + WIDTHS[1] + WIDTHS[2];

const DIALOG: f32 = 1200.;
/// What the dialog leaves free at each side of a small window.
const MARGIN: f32 = 16.;
const PAD: f32 = 16.;
const GAP: f32 = 16.;
/// Room for the dialog's own border, so that the previews are never squeezed.
const EDGES: f32 = 4.;
/// Height kept for the title, the warnings and the space around the dialog.
const AROUND: f32 = 330.;
const WARNINGS: f32 = 170.;
const LISTED: usize = 12;
/// Longest side of a preview in pixels. A taller one is drawn softer.
const LONGEST: f32 = 4096.;

pub const ACTIONS: &[Action] = &[
    Action {
        id: "compare-sizes",
        title: "Compare sizes",
        group: Group::Selection,
        keys: "",
        words: "responsive preview width breakpoint mobile phone tablet desktop 390 768 1440",
        ready: frame_selected,
        run: |s, tx| settings::open(s, Panel::Compare, tx),
    },
    Action {
        id: "compare-with-build",
        title: "Compare with build",
        group: Group::Selection,
        keys: "",
        words: "design implementation pixel differences overlay report",
        ready: frame_selected,
        run: |s, tx| settings::open(s, Panel::CompareBuild, tx),
    },
    Action {
        id: "compare-with-screenshot",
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
    /// Tells a late result apart from one for the comparison that is open.
    run: u64,
    view: Option<View>,
    proof: Option<proof::View>,
    shot: screenshot::State,
}

struct View {
    tab: u64,
    frame: String,
    /// The document the newest previews were asked for.
    source: Option<Arc<Document>>,
    busy: bool,
    shown: Option<Result<Vec<Preview>, String>>,
}

pub(crate) struct Preview {
    pub width: f32,
    pub height: f32,
    pub pixels: Pixels,
    warnings: Vec<Warning>,
}

struct Warning {
    problem: Problem,
    name: String,
    /// Name of the frame that cuts the layer off or that it sticks out of.
    by: String,
    past: f32,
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
        source: None,
        busy: false,
        shown: None,
    });
}

/// Draws the previews again when the document changes, and drops them once the dialog is closed.
pub fn poll(s: &mut Ink, tx: &mut Tx) -> bool {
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
    let document = s.committed().expanded.clone();
    let current = |source: &Arc<Document>| Arc::ptr_eq(source, &document);
    if view.busy || view.source.as_ref().is_some_and(current) {
        return false;
    }
    let frame = view.frame.clone();
    let height = s.committed().local(&frame).map_or(0., |local| local.height);
    let scale = scale(DIALOG) * tx.scale();
    let run = s.ext.compare.run;
    if let Some(view) = &mut s.ext.compare.view {
        view.busy = true;
        view.source = Some(document.clone());
    }
    s.link.run(
        move || {
            link::guard(|| {
                let mut copy = isolate(&document, &frame, height);
                WIDTHS
                    .into_iter()
                    .map(|width| draw(&mut copy, &frame, width, scale))
                    .collect::<anyhow::Result<Vec<_>>>()
            })
        },
        move |s, result, _| {
            if s.ext.compare.run != run {
                return;
            }
            if let Some(view) = &mut s.ext.compare.view {
                view.busy = false;
                view.shown = Some(result.map_err(|error| error.to_string()));
            }
        },
    );
    true
}

/// The frame alone in a document of its own, upright at the origin. `document` is expanded, so
/// instances, variables and themes from around the frame are already in its layers.
fn isolate(document: &Document, frame: &str, height: f32) -> Document {
    let mut nodes = BTreeMap::new();
    let mut stack = vec![frame];
    while let Some(id) = stack.pop() {
        let Some(node) = document.nodes.get(id) else {
            continue;
        };
        stack.extend(node.children.iter().map(String::as_str));
        let mut node = node.clone();
        // Bindings would look for variables that this copy doesn't have.
        node.design = Default::default();
        nodes.insert(id.to_owned(), node);
    }
    if let Some(root) = nodes.get_mut(frame) {
        (root.x, root.y, root.rotation) = (0., 0., 0.);
        (root.flip_x, root.flip_y) = (false, false);
        root.visible = true;
        root.width_mode = Sizing::Fixed;
        // There is no parent left to fill.
        if root.height_mode == Sizing::Fill {
            root.height_mode = Sizing::Fixed;
            root.height = height;
        }
    }
    Document {
        roots: vec![frame.to_owned()],
        nodes,
        assets: document.assets.clone(),
        fonts: document.fonts.clone(),
        design: ink_model::DesignSystem {
            light: document.design.light,
            ..Default::default()
        },
        ..Document::default()
    }
}

pub(crate) fn authored(
    document: &Document,
    frame: &str,
    width: f32,
    height: f32,
) -> anyhow::Result<Preview> {
    let mut copy = isolate(document, frame, height);
    draw(&mut copy, frame, width, (1000. / width.max(height)).min(2.))
}

fn draw(copy: &mut Document, frame: &str, width: f32, scale: f32) -> anyhow::Result<Preview> {
    const FAILED: &str = "This frame couldn’t be laid out";
    copy.nodes.get_mut(frame).context(FAILED)?.width = width;
    let scene = ink_scene::resolve(copy);
    let area = scene.get(frame).context(FAILED)?.bounds;
    let scale = scale.min(LONGEST / area.width.max(area.height));
    let rgba = ink_scene::raster(copy, &scene, area, scale).map_err(|error| anyhow!(error))?;
    let side = |length: f32| (f64::from(length) * f64::from(scale)).round() as u32;
    let name = |id: String| scene.get(&id).map(|item| item.node.name.clone());
    let warning = |issue: Issue| Warning {
        problem: issue.kind,
        name: issue.name,
        by: issue.by.and_then(name).unwrap_or_default(),
        past: issue
            .past
            .unwrap_or_default()
            .into_iter()
            .fold(0., f32::max),
    };
    Ok(Preview {
        width,
        height: area.height,
        pixels: Pixels::from_rgba(side(area.width), side(area.height), rgba),
        warnings: layout::check(&scene, |item| item.parent.is_none())
            .into_iter()
            .map(warning)
            .collect(),
    })
}

/// Points for each pixel of the design, the same for every size, in a dialog this wide.
fn scale(dialog: f32) -> f32 {
    (dialog - PAD * 4. - GAP * 2. - EDGES) / TOTAL
}

/// Width of a size's notes: that of its preview, or equal shares where the smallest is too narrow.
fn column(preview: &Preview, dialog: f32) -> f32 {
    let width = if dialog < 1100. {
        TOTAL / WIDTHS.len() as f32
    } else {
        preview.width
    };
    width * scale(dialog)
}

pub fn build(s: &Ink, layer: &mut Vec<El>) {
    let k = &*kit();
    let Some(view) = &s.ext.compare.view else {
        return;
    };
    let [window, height] = s.view.size;
    let width = (window - MARGIN * 2.).min(DIALOG);
    let body =
        match &view.shown {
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
            Some(Ok(previews)) => {
                col()
                    .w_full()
                    .gap(12.)
                    .child(
                        k.scroll_bar(
                            col()
                                .key("compare/previews")
                                .w_full()
                                .max_h((height - AROUND).max(140.))
                                .radius(k.radius.md)
                                .fill(ink().canvas)
                                .items_center()
                                .scroll(ScrollSpec::default())
                                .child(
                                    row().padding(PAD).gap(GAP).items_start().children(
                                        previews.iter().map(|p| picture(p, scale(width))),
                                    ),
                                ),
                        ),
                    )
                    .child(
                        k.scroll_bar(
                            col()
                                .key("compare/warnings")
                                .w_full()
                                .max_h(WARNINGS)
                                .items_center()
                                .scroll(ScrollSpec::default())
                                .child(row().px(PAD).gap(GAP).items_start().children(
                                    previews.iter().map(|p| warnings(p).w(column(p, width))),
                                )),
                        ),
                    )
            }
        };
    let shown = s.committed();
    let name = shown
        .node(&view.frame)
        .map_or("", |node| node.name.as_str());
    let now = shown.local(&view.frame).map_or(0., |local| local.width);
    Dialog::new("compare", t("Compare sizes"))
        .description(tf(
            "{0} is {1} px wide now. These previews are temporary, so your design stays as it is.",
            &[name, &now.round().to_string()],
        ))
        .open(true)
        .width(width)
        .fit()
        .body_padded(false)
        .child(col().w_full().px(PAD).pb(PAD).child(body))
        .on_close(settings::close)
        .build(k, layer);
}

fn size(preview: &Preview) -> String {
    tf("{0} px", &[&preview.width.to_string()])
}

fn picture(preview: &Preview, scale: f32) -> El {
    let k = &*kit();
    let label = size(preview);
    col()
        .key(format!("compare/{}", preview.width))
        .gap(6.)
        .child(
            text(label.clone())
                .font(k.ty.small_medium)
                .color(ink().frame_label),
        )
        .child(
            el().size(preview.width * scale, preview.height * scale)
                .pixels_fit(&preview.pixels, SurfaceFit::Stretch)
                .role("img")
                .label(label),
        )
}

fn warnings(preview: &Preview) -> El {
    let k = &*kit();
    let count = preview.warnings.len();
    let (summary, color) = if count == 0 {
        (t("No layout warnings").to_owned(), k.c.text_muted)
    } else {
        let summary = tn(count, "{0} layout warning", "{0} layout warnings");
        (summary, k.c.warning.fg)
    };
    let note = |words: String| text(words).font(k.ty.small).color(k.c.text_muted).wrap();
    let rest = count.saturating_sub(LISTED);
    col()
        .gap(4.)
        .child(
            text(size(preview))
                .font(k.ty.ui_medium)
                .color(k.c.text_base),
        )
        .child(text(summary).font(k.ty.small_medium).color(color).wrap())
        .children(
            preview
                .warnings
                .iter()
                .take(LISTED)
                .map(|warning| note(describe(warning))),
        )
        .children(
            (rest > 0).then(|| note(tn(rest, "and {0} more warning", "and {0} more warnings"))),
        )
}

fn describe(warning: &Warning) -> String {
    let Warning {
        problem,
        name,
        by,
        past,
    } = warning;
    let past = past.ceil().to_string();
    match problem {
        Problem::Hidden => tf("{0} is out of view in {1}", &[name, by]),
        Problem::Clipped => tf("{0} is cut off by {1}", &[name, by]),
        Problem::Overflow => tf("{0} sticks out of {1} by {2} px", &[name, by, &past]),
        Problem::TextOverflow => tf("The text in {0} needs {1} px more", &[name, &past]),
    }
}
