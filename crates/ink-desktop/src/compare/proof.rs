//! A saved comparison of an Ink frame with the same view in a build.

use std::{fs, io::Read, path::Path};

use crate::widgets::Button;
use anyhow::{Context, Result, ensure};
use ink_owner::{Owner, ready::Status as ReadyStatus};
pub(super) use ink_review::handoff::report::Difference;
use ink_review::handoff::report::{MAX_SCREENSHOT_BYTES, Report, Status};
use ink_scene::screenshot::Comparison;
use rune::{
    El, FileDialogOptions, ImageLimits, Pixels, ScrollSpec, SurfaceFit, Tx, col, el, image, row,
    text,
};
use rune_kit::{ButtonVariant, Dialog, SegmentedControl, Spinner};
use serde::Deserialize;

use crate::{
    icons, link,
    settings::{self, Panel, t, tf, tn},
    state::Ink,
    theme::{ink, kit},
    widgets::mini,
};

#[derive(Deserialize)]
struct Legacy {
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

struct Review {
    report: Legacy,
    design: Pixels,
    app: Pixels,
    diff: Pixels,
    proof: Option<Proof>,
    numbers: Option<String>,
}

struct Proof {
    id: String,
    active: bool,
    state: ReadyStatus,
    checked: u64,
    checking: bool,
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

struct Request {
    owner: Owner,
    document: String,
    page: String,
    frame: String,
    revision: u64,
}

impl Request {
    fn check(&self, document: &str, page: &str, frame: &str) -> Result<()> {
        ensure!(
            document == self.document && page == self.page && frame == self.frame,
            "Choose the report for the selected frame in this document"
        );
        Ok(())
    }

    fn load(&self, path: &Path) -> Result<Review> {
        ensure!(
            path.file_name().is_some_and(|name| name == "report.json"),
            "Choose report.json in a build comparison folder"
        );
        let bytes = read(path, 1 << 20).context("Couldn’t open report.json (up to 1 MB)")?;
        let header: serde_json::Value =
            serde_json::from_slice(&bytes).context("This isn’t a build comparison report")?;
        let report = if header.get("version").is_some() || header.get("handoff_id").is_some() {
            let report: Report = serde_json::from_slice(&bytes)
                .context("This isn’t a valid build comparison report")?;
            self.check(&report.document, &report.page, &report.frame)?;
            report.validate().map_err(anyhow::Error::msg)?;
            Some(report)
        } else {
            None
        };
        let folder = path.parent().context("Missing comparison folder")?;
        let design =
            picture(folder, "design.png").context("Couldn’t open design.png beside the report")?;
        let app = picture(folder, "app.png").context("Couldn’t open app.png beside the report")?;
        let diff =
            picture(folder, "diff.png").context("Couldn’t open diff.png beside the report")?;
        ensure!(
            design.size() == app.size() && app.size() == diff.size(),
            "The three comparison images must have the same dimensions"
        );
        if let Some(report) = report {
            ensure!(
                design.size() == (report.width, report.height),
                "The comparison images don’t match the report size"
            );
            if let Some(id) = &report.handoff_id {
                drop((design, app, diff));
                let screenshot = read(&folder.join("screenshot.bin"), MAX_SCREENSHOT_BYTES)
                    .context(
                        "Open the folder with the original screenshot.bin beside the report",
                    )?;
                let made = self.owner.record_proof(&report, &screenshot)?;
                return self.frozen(id, made);
            }
            return Ok(Review::versioned(report, design, app, diff, None));
        }
        let legacy: Legacy =
            serde_json::from_slice(&bytes).context("This isn’t a build comparison report")?;
        self.check(&legacy.document, &legacy.page, &legacy.frame)?;
        ensure!(
            !legacy.theme.trim().is_empty()
                && legacy.theme.len() <= 100
                && legacy.differences.len() <= 512
                && legacy
                    .differences
                    .iter()
                    .all(|d| d.label.len() <= 512 && d.detail.len() <= 4096),
            "The comparison contains an invalid theme or too many differences"
        );
        Ok(Review {
            report: legacy,
            design,
            app,
            diff,
            proof: None,
            numbers: None,
        })
    }

    fn frozen(&self, id: &str, made: Comparison) -> Result<Review> {
        let record = self
            .owner
            .ready_history(&self.page, &self.frame)?
            .into_iter()
            .find(|r| r.target.handoff_id == id)
            .context("This handoff is no longer available")?;
        self.check(
            &record.target.document,
            &record.target.page,
            &record.target.frame,
        )?;
        let report = Report::frozen(&record.target, &made);
        let proof = Proof {
            id: id.to_owned(),
            active: record.active,
            state: record.status,
            checked: self.revision,
            checking: false,
        };
        let pixels = |bytes| Pixels::from_rgba(made.width, made.height, bytes);
        Ok(Review::versioned(
            report,
            pixels(made.design),
            pixels(made.app),
            pixels(made.heat),
            Some(proof),
        ))
    }
}

impl Review {
    fn versioned(
        report: Report,
        design: Pixels,
        app: Pixels,
        diff: Pixels,
        proof: Option<Proof>,
    ) -> Self {
        let mut theme = report
            .theme
            .iter()
            .map(|(k, v)| format!("{k} = {v}"))
            .collect::<Vec<_>>()
            .join(", ");
        if theme.is_empty() {
            theme = t("Default").to_owned();
        }
        if let Some(ms) = report.at_ms {
            theme.push_str(&format!(", {ms} ms"));
        }
        let m = report.metrics;
        let mut numbers = tf(
            "{0} raw differences, {1} ignored, tolerance {2}",
            &[
                &super::screenshot::grouped(m.inexact_pixels),
                &super::screenshot::grouped(m.ignored_pixels),
                &report.tolerance.to_string(),
            ],
        );
        for p in &report.ignore {
            numbers.push_str(&tf(
                "\nIgnored {0} × {1} px at {2}, {3}",
                &[
                    &p.width.to_string(),
                    &p.height.to_string(),
                    &p.x.to_string(),
                    &p.y.to_string(),
                ],
            ));
        }
        Self {
            report: Legacy {
                document: report.document,
                page: report.page,
                frame: report.frame,
                revision: report.revision,
                theme,
                status: report.status,
                raw: report.raw as usize,
                differences: report.differences,
            },
            proof,
            design,
            app,
            diff,
            numbers: Some(numbers),
        }
    }
}

fn current(s: &Ink, run: u64) -> bool {
    s.ext.compare.run == run
        && settings::showing(s) == Some(Panel::CompareBuild)
        && s.ext
            .compare
            .proof
            .as_ref()
            .is_some_and(|view| view.tab == s.tab_id && s.single() == Some(view.frame.as_str()))
}

fn review(s: &mut Ink, run: u64, work: impl FnOnce() -> Result<Review> + Send + 'static) {
    s.link.run(
        move || link::guard(work),
        move |s, result, _| {
            if current(s, run)
                && let Some(view) = &mut s.ext.compare.proof
            {
                view.result = Some(result.map_err(|error| error.to_string()));
            }
        },
    );
}

pub(crate) fn opened(s: &mut Ink, tx: &mut Tx) {
    let saved = s.ext.compare.saved_proof.take();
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
    let request = Request {
        owner: s.owner.clone(),
        document: s.full().id.clone(),
        page: s.page_id.clone(),
        frame,
        revision: s.revision(),
    };
    if let Some(id) = saved {
        return review(s, run, move || {
            let made = request
                .owner
                .ready_proof(&id)?
                .context("No proof has been saved for this handoff")?;
            request.frozen(&id, made)
        });
    }
    let options = FileDialogOptions {
        title: t("Open build comparison report").into(),
        filters: vec![(t("Comparison report").into(), vec!["json".into()])],
        ..Default::default()
    };
    tx.open_files(options, move |s: &mut Ink, result, _| {
        if !current(s, run) {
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
        review(s, run, move || request.load(&path));
    });
}

pub(super) fn poll(s: &mut Ink) -> bool {
    let run = s.ext.compare.run;
    if !current(s, run) || !s.single().is_some_and(|id| super::is_frame(s, id)) {
        settings::close(s);
        return true;
    }
    let revision = s.revision();
    let Some(view) = &mut s.ext.compare.proof else {
        return false;
    };
    let Some(Ok(Review {
        proof: Some(proof), ..
    })) = &mut view.result
    else {
        return false;
    };
    if !proof.active || proof.checked == revision || proof.checking {
        return false;
    }
    proof.checking = true;
    let id = proof.id.clone();
    let frame = view.frame.clone();
    let page = s.page_id.clone();
    let owner = s.owner.clone();
    s.link.run(
        move || {
            link::guard(|| {
                owner
                    .ready_history(&page, &frame)?
                    .into_iter()
                    .find(|r| r.target.handoff_id == id)
                    .context("This handoff is no longer available")
            })
        },
        move |s, result, _| {
            if !current(s, run) {
                return;
            }
            let Some(view) = &mut s.ext.compare.proof else {
                return;
            };
            match result {
                Ok(record) => {
                    if let Some(Ok(Review {
                        proof: Some(proof), ..
                    })) = &mut view.result
                    {
                        proof.active = record.active;
                        proof.state = record.status;
                        proof.checked = revision;
                        proof.checking = false;
                    }
                }
                Err(error) => view.result = Some(Err(error.to_string())),
            }
        },
    );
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
        "{0}, {1}, revision {2}",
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
        .child(differences(s, review));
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

fn differences(s: &Ink, review: &Review) -> El {
    let report = &review.report;
    let k = &*kit();
    let mut revision = report.revision;
    let mut stale = revision != s.revision();
    let mut body = col().w_full().gap(4.);
    if let Some(proof) = &review.proof {
        let heading = if !proof.active {
            stale = true;
            t("Earlier handoff")
        } else if proof.checked != s.revision() {
            return body.child(Spinner::new().build(k));
        } else if proof.state == ReadyStatus::DesignChanged {
            stale = true;
            t("Design changed")
        } else {
            revision = proof.checked;
            stale = false;
            if report.status == Status::Pass {
                t("Verified")
            } else {
                t("Differences found")
            }
        };
        body = body.child(
            text(heading)
                .font(k.ty.ui_medium)
                .color(k.c.text_base)
                .wrap(),
        );
        if stale {
            body = body.child(
                text(t("This proof applies only to the earlier handoff."))
                    .font(k.ty.ui)
                    .color(k.c.warning.fg)
                    .wrap(),
            );
        }
    }
    if let Some(numbers) = &review.numbers {
        body = body.child(text(numbers).font(k.ty.ui).color(k.c.text_muted).wrap());
    }
    if review.proof.is_some() {
        if report.differences.is_empty() {
            return body;
        }
        return body.child(layer_list(
            s,
            &report.frame,
            (!stale).then_some(revision),
            &report.differences,
        ));
    }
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
    layer_list(s, frame, Some(revision), differences)
}

fn layer_list(s: &Ink, frame: &str, revision: Option<u64>, differences: &[Difference]) -> El {
    let k = &*kit();
    let stale = revision != Some(s.revision());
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
                        if Some(s.revision()) == revision && s.reveal_layer(&id) {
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
