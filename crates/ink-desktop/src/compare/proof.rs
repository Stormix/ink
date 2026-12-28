//! A saved comparison of an Ink frame with the same view in a build.

use std::{fs, io::Read, path::Path};

use anyhow::{Context, Result, ensure};
use rune::{
    El, FileDialogOptions, ImageLimits, Pixels, ScrollSpec, SurfaceFit, Tx, col, el, image, row,
    text,
};
use rune_kit::{Button, ButtonVariant, Dialog, SegmentedControl, Spinner};
use serde::Deserialize;

use crate::{
    icons, link,
    settings::{self, Panel, t, tf, tn},
    state::Ink,
    theme::{ink, kit},
    widgets::mini,
};

#[derive(Deserialize)]
struct Report {
    document: String,
    page: String,
    frame: String,
    revision: u64,
    theme: String,
    status: Status,
    #[serde(default, alias = "differentPixels")]
    raw: usize,
    differences: Vec<Difference>,
}

#[derive(Deserialize)]
#[serde(rename_all = "lowercase")]
enum Status {
    Pass,
    Fail,
}

#[derive(Deserialize)]
pub(super) struct Difference {
    pub node: Option<String>,
    pub label: String,
    pub detail: String,
}

struct Review {
    report: Report,
    design: Pixels,
    app: Pixels,
    diff: Pixels,
}

pub(super) struct View {
    tab: u64,
    frame: String,
    overlay: bool,
    result: Option<Result<Review, String>>,
}

pub(super) fn read(path: &Path, limit: u64) -> Result<Vec<u8>> {
    let meta = fs::symlink_metadata(path)?;
    ensure!(
        meta.is_file() && meta.len() <= limit,
        "Expected a regular file within the size limit"
    );
    let mut bytes = vec![];
    fs::File::open(path)?
        .take(limit + 1)
        .read_to_end(&mut bytes)?;
    ensure!(bytes.len() as u64 <= limit, "File exceeds the size limit");
    Ok(bytes)
}

fn picture(folder: &Path, name: &str) -> Result<Pixels> {
    let bytes = read(&folder.join(name), 32 << 20)?;
    image::probe_raster(&bytes, ImageLimits::new().with_max_pixels(16_777_216))?;
    let rgba = image::png_rgba8(&bytes)?;
    Ok(Pixels::from_rgba(
        rgba.width(),
        rgba.height(),
        rgba.into_raw(),
    ))
}

fn load(path: &Path, document: &str, page: &str, frame: &str) -> Result<Review> {
    ensure!(
        path.file_name().is_some_and(|name| name == "report.json"),
        "Choose report.json in a build comparison folder"
    );
    let bytes = read(path, 1 << 20).context("Couldn’t open report.json (up to 1 MB)")?;
    let report: Report =
        serde_json::from_slice(&bytes).context("This isn’t a build comparison report")?;
    ensure!(
        report.document == document && report.page == page && report.frame == frame,
        "Choose the report for the selected frame in this document"
    );
    ensure!(
        !report.theme.trim().is_empty()
            && report.theme.len() <= 100
            && report.differences.len() <= 512
            && report
                .differences
                .iter()
                .all(|d| d.label.len() <= 512 && d.detail.len() <= 4096),
        "The comparison contains an invalid theme or too many differences"
    );
    // The report never supplies paths. Only these three files beside it make up a comparison.
    let folder = path.parent().context("Missing comparison folder")?;
    let design =
        picture(folder, "design.png").context("Couldn’t open design.png beside the report")?;
    let app = picture(folder, "app.png").context("Couldn’t open app.png beside the report")?;
    let diff = picture(folder, "diff.png").context("Couldn’t open diff.png beside the report")?;
    ensure!(
        design.size() == app.size() && app.size() == diff.size(),
        "The three comparison images must have the same dimensions"
    );
    Ok(Review {
        report,
        design,
        app,
        diff,
    })
}

pub(crate) fn opened(s: &mut Ink, tx: &mut Tx) {
    let Some(frame) = s.single().map(str::to_owned) else {
        return settings::close(s);
    };
    s.ext.compare.run += 1;
    let run = s.ext.compare.run;
    s.ext.compare.proof = Some(View {
        tab: s.tab_id,
        frame: frame.clone(),
        overlay: false,
        result: None,
    });
    let document = s.full().id.clone();
    let page = s.page_id.clone();
    let options = FileDialogOptions {
        title: t("Open build comparison report").into(),
        filters: vec![(t("Comparison report").into(), vec!["json".into()])],
        ..Default::default()
    };
    tx.open_files(options, move |s: &mut Ink, result, _| {
        if s.ext.compare.run != run || settings::showing(s) != Some(Panel::CompareBuild) {
            return;
        }
        let path = match result {
            Ok(paths) => paths.and_then(|paths| paths.into_iter().next()),
            Err(error) => {
                s.say(t("Couldn’t open the comparison"), error.to_string());
                None
            }
        };
        let Some(path) = path else {
            return settings::close(s);
        };
        s.link.run(
            move || link::guard(|| load(&path, &document, &page, &frame)),
            move |s, result, _| {
                if s.ext.compare.run == run
                    && let Some(view) = &mut s.ext.compare.proof
                {
                    view.result = Some(result.map_err(|error| error.to_string()));
                }
            },
        );
    });
}

pub(super) fn poll(s: &mut Ink) -> bool {
    if s.ext
        .compare
        .proof
        .as_ref()
        .is_some_and(|view| view.tab == s.tab_id && super::is_frame(s, &view.frame))
    {
        return false;
    }
    settings::close(s);
    true
}

pub(crate) fn build(s: &Ink, layer: &mut Vec<El>) {
    let Some(view) = &s.ext.compare.proof else {
        return;
    };
    let k = &*kit();
    let dialog = Dialog::new("compare-build", t("Compare with build"))
        .open(true)
        .fit()
        .body_padded(true)
        .on_close(settings::close);
    let Some(result) = &view.result else {
        dialog
            .child(
                col()
                    .w_full()
                    .h(80.)
                    .center()
                    .child(Spinner::new().build(k)),
            )
            .build(k, layer);
        return;
    };
    let review = match result {
        Ok(review) => review,
        Err(error) => {
            dialog
                .child(
                    col()
                        .w_full()
                        .gap(12.)
                        .child(
                            text(t(error))
                                .font(k.ty.ui)
                                .color(k.c.danger.fg)
                                .wrap()
                                .role("alert"),
                        )
                        .child(
                            Button::new(t("Choose another report"))
                                .on_press(opened)
                                .build(k),
                        ),
                )
                .build(k, layer);
            return;
        }
    };
    let report = &review.report;
    let name = s
        .committed()
        .node(&view.frame)
        .map_or("", |n| n.name.as_str());
    let source = tf(
        "{0}  ·  {1}  ·  revision {2}",
        &[name, &report.theme, &report.revision.to_string()],
    );
    let mode = SegmentedControl::new(
        &[t("Side by side"), t("Overlay")],
        Some(usize::from(view.overlay)),
    )
    .key("compare-build/mode")
    .width(Some(160.))
    .label(t("Comparison view"))
    .on_pick(|s: &mut Ink, index, _| {
        if let Some(view) = &mut s.ext.compare.proof {
            view.overlay = index == 1;
        }
    });
    let mode = if mode.labels_fit(k) { mode } else { mode.fit() };
    let actions = row()
        .items_start()
        .gap(6.)
        .mt(-3.)
        .mr(-1.)
        .child(mode.build(k).mt(1.))
        .child(mini("close".into(), &icons::CLOSE, "Close", |s, _| {
            settings::close(s)
        }));
    let [window, height] = s.view.size;
    let width = (review.design.size().0 as f32 * 2. + 80.)
        .clamp(720., 1200.)
        .min(window - 32.);
    let body = col()
        .w_full()
        .px(16.)
        .pb(16.)
        .gap(12.)
        .child(previews(
            [&review.design, &review.app, &review.diff],
            [t("Design"), t("Build"), t("Build with differences")],
            view.overlay,
            width,
            height,
        ))
        .child(differences(s, report));
    dialog
        .width(width)
        .description(source)
        .close_button(false)
        .header_action(actions)
        .body_padded(false)
        .body_scrollable(true)
        .child(body)
        .build(k, layer);
}

/// A design, what was made of it and their differences, which go over the second in the overlay.
pub(super) fn previews(
    [design, app, diff]: [&Pixels; 3],
    [design_name, app_name, overlay_name]: [&str; 3],
    overlay: bool,
    width: f32,
    height: f32,
) -> El {
    let k = &*kit();
    let (w, h) = design.size();
    let space = if overlay {
        width - 56.
    } else {
        (width - 72.) / 2.
    };
    let scale = (space.max(1.) / w as f32)
        .min(1.)
        .min((height - 300.).max(96.) / h as f32);
    let (w, h) = (w as f32 * scale, h as f32 * scale);
    let picture = |name: &str, pixels: &Pixels| {
        col()
            .gap(6.)
            .child(text(name).font(k.ty.small_medium).color(k.c.text_muted))
            .child(
                el().size(w, h)
                    .pixels_fit(pixels, SurfaceFit::Stretch)
                    .role("img")
                    .label(name)
                    .children(overlay.then(|| {
                        el().pin(Some(0.), Some(0.), Some(0.), Some(0.))
                            .pixels_fit(diff, SurfaceFit::Stretch)
                    })),
            )
    };
    let images = row()
        .key("compare-build/images")
        .w_full()
        .center()
        .gap(16.)
        .padding(12.)
        .radius(k.radius.md)
        .fill(ink().canvas);
    if overlay {
        images.child(picture(overlay_name, app))
    } else {
        images
            .child(picture(design_name, design))
            .child(picture(app_name, app))
    }
}

fn differences(s: &Ink, report: &Report) -> El {
    let k = &*kit();
    let stale = report.revision != s.revision();
    let count = report.differences.len();
    let heading = match (count, &report.status) {
        (0, Status::Pass) if report.raw > 0 => tn(
            report.raw,
            "Passed with {0} differing pixel",
            "Passed with {0} differing pixels",
        ),
        (0, Status::Pass) => t("No differences reported").to_owned(),
        (0, Status::Fail) => t("The comparison failed without identifying a layer").to_owned(),
        _ => tn(count, "{0} difference", "{0} differences"),
    };
    let mut body = col().w_full().gap(4.);
    if stale {
        body = body.child(
            text(t(
                "This design has changed. Run the comparison again to jump to a layer.",
            ))
            .font(k.ty.ui)
            .color(k.c.warning.fg)
            .wrap()
            .role("alert"),
        );
    }
    body = body.child(
        text(heading)
            .font(k.ty.ui_medium)
            .color(k.c.text_base)
            .wrap(),
    );
    if count == 0 {
        return body;
    }
    body.child(list(s, &report.frame, report.revision, &report.differences))
}

/// Differences with a way to each layer in `frame`, while the document is still at `revision`.
pub(super) fn list(s: &Ink, frame: &str, revision: u64, differences: &[Difference]) -> El {
    let k = &*kit();
    let stale = revision != s.revision();
    let mut list = col()
        .key("compare-build/differences")
        .w_full()
        .gap(8.)
        .max_h(150.)
        .scroll(ScrollSpec::default());
    for (index, difference) in differences.iter().enumerate() {
        let mut line = row().w_full().gap(16.).items_start().child(
            col()
                .grow(1.)
                .shrink()
                .min_w(0.)
                .pt(6.)
                .gap(2.)
                .child(
                    text(&difference.label)
                        .font(k.ty.ui_medium)
                        .color(k.c.text_base)
                        .wrap(),
                )
                .child(
                    text(&difference.detail)
                        .font(k.ty.ui)
                        .color(k.c.text_muted)
                        .wrap(),
                ),
        );
        if let Some(id) = &difference.node
            && s.committed().ancestry(id).any(|ancestor| ancestor == frame)
        {
            let id = id.clone();
            line = line.child(
                Button::new(t("Show layer"))
                    .variant(ButtonVariant::Neutral)
                    .skin_with(|skin| skin.shadows(Vec::new()))
                    .disabled(stale)
                    .on_press(move |s: &mut Ink| {
                        if s.revision() == revision && s.reveal_layer(&id) {
                            settings::close(s);
                        }
                    })
                    .build(k)
                    .key(format!("compare-build/jump/{index}"))
                    .size(108., 32.),
            );
        }
        list = list.child(line);
    }
    k.scroll_bar(list)
}
