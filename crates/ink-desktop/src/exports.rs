//! Copying and exporting the selection as an image, SVG or HTML, and a prototype as a page. See
//! `docs/export.md`. `exports/motion.rs` exports what moves, `exports/effect.rs` shaders as code and
//! `exports/code.rs` HTML that is laid out like the design.
//!
//! Everything works on the saved state of the design, off the UI thread. Files are always new ones.

mod batch;
mod code;
mod effect;
mod footer;
mod image;
mod motion;
mod pour;

use crate::wet::Pours;
use std::{
    cell::RefCell,
    path::{Path, PathBuf},
    sync::Arc,
    time::Duration,
};

use crate::widgets::Button;
use image::{Key, Look, Previews};
use ink_scene::{CodeStyle, ImageFormat, PictureError, film::Cancel};
use rune::{
    ClipboardContent, ClipboardImage, ClipboardOffer, El, FileDialogOptions, Tx, col, text,
};
use rune_kit::{ButtonVariant, ControlSize, Menu, MenuItem, Placement};

pub use effect::rows as effect_rows;
use footer::Output;
pub use footer::footer;
pub(crate) use image::batch::clean;
pub use image::{ImagePreview, ImageStep};

use crate::{
    icons,
    settings::{Action, Group, MAC, ready, t, tf, tn},
    state::{Ink, Open},
    theme::{kit, menu_kit},
};

/// The most one clipboard format can hold. The clipboard drops anything larger without an error.
const CLIPBOARD_LIMIT: usize = 32 * 1024 * 1024;
/// The most pixels Rune puts on the clipboard.
const CLIPBOARD_PIXELS: u64 = 64 * 1024 * 1024;
const SCALES: [f32; 5] = [0.5, 1., 2., 3., 4.];
/// Warnings listed in the inspector before the rest are counted.
const LISTED: usize = 4;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Format {
    #[default]
    Png,
    Jpeg,
    WebP,
    Svg,
    Pdf,
}

impl Format {
    const ALL: [Self; 5] = [Self::Png, Self::Jpeg, Self::WebP, Self::Svg, Self::Pdf];

    fn name(self) -> &'static str {
        match self {
            Self::Png => "PNG",
            Self::Jpeg => "JPEG",
            Self::WebP => "WebP",
            Self::Svg => "SVG",
            Self::Pdf => "PDF",
        }
    }

    /// File endings, preferred first.
    fn endings(self) -> &'static [&'static str] {
        match self {
            Self::Png => &["png"],
            Self::Jpeg => &["jpg", "jpeg"],
            Self::WebP => &["webp"],
            Self::Svg => &["svg"],
            Self::Pdf => &["pdf"],
        }
    }

    fn image(self) -> Option<ImageFormat> {
        match self {
            Self::Png => Some(ImageFormat::Png),
            Self::Jpeg => Some(ImageFormat::Jpeg),
            Self::WebP => Some(ImageFormat::WebP),
            Self::Svg | Self::Pdf => None,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Copy {
    Png,
    Svg,
    Html,
}

impl Copy {
    fn name(self) -> &'static str {
        match self {
            Self::Png => "PNG",
            Self::Svg => "SVG",
            Self::Html => "HTML",
        }
    }
}

/// What shows through clear areas of images and SVG.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Background {
    #[default]
    Clear,
    White,
    Black,
}

impl Background {
    const ALL: [Self; 3] = [Self::Clear, Self::White, Self::Black];

    fn name(self) -> &'static str {
        match self {
            Self::Clear => "None",
            Self::White => "White",
            Self::Black => "Black",
        }
    }

    fn color(self) -> Option<[u8; 3]> {
        match self {
            Self::Clear => None,
            Self::White => Some([255; 3]),
            Self::Black => Some([0; 3]),
        }
    }
}

struct Running {
    key: Key,
    name: String,
    cancel: Cancel,
    step: Option<ImageStep>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ImageStatus {
    Running {
        step: Option<ImageStep>,
        stopping: bool,
    },
    Saved {
        bytes: usize,
    },
    Cancelled,
    Failed {
        title: String,
        detail: String,
        taken: bool,
    },
}

pub struct State {
    pub format: Format,
    output: Output,
    /// Pixels per unit for images, copied ones included.
    pub scale: f32,
    background: Background,
    /// The newest copy. An older one that finishes later is dropped.
    copies: u64,
    report: Option<Report>,
    previews: RefCell<Previews>,
    preview_pixels: Option<rune::Pixels>,
    running: Option<Running>,
    last: Option<(Key, ImageStatus)>,
    until: Option<f64>,
    motion: motion::State,
    effect: effect::State,
    batch: batch::State,
    pour: pour::State,
}

impl Default for State {
    fn default() -> Self {
        Self {
            format: Format::default(),
            output: Output::Image,
            scale: 2.,
            background: Background::default(),
            copies: 0,
            report: None,
            previews: RefCell::default(),
            preview_pixels: None,
            running: None,
            last: None,
            until: None,
            motion: motion::State::default(),
            effect: effect::State::default(),
            batch: batch::State::default(),
            pour: pour::State::default(),
        }
    }
}

impl State {
    fn look(&self) -> Look {
        Look {
            scale: self.scale,
            background: self.background.color(),
        }
    }
}

/// What the last copy or export could not keep, shown while its layers stay selected.
struct Report {
    tab: u64,
    ids: Vec<String>,
    warnings: Vec<String>,
}

/// A selection as it was when the user asked for it.
struct Job {
    tab: u64,
    document: std::sync::Arc<ink_model::Document>,
    scene: std::sync::Arc<ink_scene::Scene>,
    ids: Vec<String>,
}

impl Job {
    fn new(s: &mut Ink) -> Option<Self> {
        if !s.finish_drafts() {
            return None;
        }
        if s.selection.is_empty() {
            s.say(t("Select something to export"), "");
            return None;
        }
        Some(Self {
            tab: s.tab_id,
            document: s.committed().document.clone(),
            scene: s.committed().scene.clone(),
            ids: s.selection.clone(),
        })
    }

    fn ids(&self) -> Vec<&str> {
        self.ids.iter().map(String::as_str).collect()
    }

    fn picture(&self, format: ImageFormat, look: Look) -> Result<ink_scene::Picture, String> {
        ink_scene::picture_on(
            &self.scene,
            &self.ids(),
            format,
            look.scale,
            look.background,
        )
    }

    /// What to do about an image the clipboard has no room for.
    fn advice(&self, scale: f32) -> String {
        let fits = |scale: &&f32| {
            ink_scene::picture_size(&self.scene, &self.ids(), ImageFormat::Png, **scale)
                .is_ok_and(|size| pixels(size) <= CLIPBOARD_PIXELS)
        };
        let smaller = SCALES.iter().rev().filter(|option| **option < scale);
        match smaller.clone().find(fits) {
            Some(scale) => tf(
                "Choose {0}× or export a file instead",
                &[&scale.to_string()],
            ),
            None => t("Export a file instead").into(),
        }
    }

    fn report(&self, warnings: Vec<String>) -> Report {
        Report {
            tab: self.tab,
            ids: self.ids.clone(),
            warnings,
        }
    }
}

enum Payload {
    Image(ClipboardImage),
    Formats(ClipboardOffer),
}

// Actions

pub fn copy(s: &mut Ink, kind: Copy, _: &mut Tx) {
    let Some(job) = Job::new(s) else { return };
    s.ext.exports.copies += 1;
    let (copy, look) = (s.ext.exports.copies, s.ext.exports.look());
    s.link.run(
        move || {
            let (payload, warnings) = payload(&job, kind, look)?;
            Ok((payload, job.report(warnings)))
        },
        move |s, result: Result<(Payload, Report), String>, tx| {
            if s.ext.exports.copies != copy {
                return;
            }
            let (payload, report) = match result {
                Ok(done) => done,
                Err(error) => return s.fail(t("The selection couldn’t be copied"), error),
            };
            let done =
                move |s: &mut Ink, result: Result<(), rune::CopyError>, _: &mut Tx| match result {
                    Ok(()) => finish(s, tf("Copied as {0}", &[kind.name()]), "", report),
                    Err(rune::CopyError::Superseded) => {}
                    Err(error) => {
                        s.fail(t("The selection couldn’t be copied"), error.to_string());
                    }
                };
            match payload {
                Payload::Image(image) => {
                    tx.copy_rich_then(ClipboardContent::default().with_image(image), done);
                }
                Payload::Formats(offer) => tx.copy_formats_then(offer, done),
            }
        },
    );
}

fn pixels((width, height): (u32, u32)) -> u64 {
    u64::from(width) * u64::from(height)
}

fn payload(job: &Job, kind: Copy, look: Look) -> Result<(Payload, Vec<String>), String> {
    let fits = |size: usize| {
        if size <= CLIPBOARD_LIMIT {
            Ok(())
        } else {
            Err(tf(
                "It is larger than the {0} MB the clipboard can take. Export a file instead",
                &[&(CLIPBOARD_LIMIT / 1024 / 1024).to_string()],
            ))
        }
    };
    Ok(match kind {
        Copy::Png => {
            let png = ImageFormat::Png;
            // Checked first, because drawing this many pixels takes a while.
            let count = pixels(ink_scene::picture_size(
                &job.scene,
                &job.ids(),
                png,
                look.scale,
            )?);
            if count > CLIPBOARD_PIXELS {
                let problem = tf(
                    "The image has {0} million pixels, and the clipboard can take {1} million",
                    &[
                        &count.div_ceil(1_000_000).to_string(),
                        &(CLIPBOARD_PIXELS / 1_000_000).to_string(),
                    ],
                );
                return Err(format!("{problem}. {}", job.advice(look.scale)));
            }
            let picture = job.picture(png, look)?;
            if picture.bytes.len() > CLIPBOARD_LIMIT {
                let problem = tf(
                    "The image is {0} MB, and the clipboard can take {1} MB",
                    &[
                        &picture.bytes.len().div_ceil(1024 * 1024).to_string(),
                        &(CLIPBOARD_LIMIT / 1024 / 1024).to_string(),
                    ],
                );
                return Err(format!("{problem}. {}", job.advice(look.scale)));
            }
            let image = ClipboardImage::from_png(picture.bytes)
                .ok_or_else(|| t("Choose a smaller scale or export a file instead").to_owned())?;
            (Payload::Image(image), picture.warnings)
        }
        Copy::Svg => {
            let svg = look.svg(&job.document, &job.scene, &job.ids())?;
            fits(svg.markup.len())?;
            let offer = ClipboardOffer::new()
                .mime("image/svg+xml", svg.markup.clone())
                .text(svg.markup);
            (Payload::Formats(offer), svg.warnings)
        }
        Copy::Html => {
            let html = ink_scene::html(&job.document, &job.scene, &job.ids())?;
            fits(html.markup.len())?;
            let offer = ClipboardOffer::new()
                .html(html.markup.clone())
                .text(html.markup);
            (Payload::Formats(offer), html.warnings)
        }
    })
}

fn image_key(s: &Ink) -> Key {
    Key {
        tab: s.tab_id,
        page: s.page_id.clone(),
        revision: s.revision(),
        scene: image::SceneId(Arc::downgrade(&s.committed().scene)),
        ids: s.selection.clone(),
        format: s.ext.exports.format.image(),
        look: s.ext.exports.look(),
    }
}

fn preview_key(s: &Ink) -> Option<Key> {
    if s.at_home
        || (s.ext.exports.batch.open && !pour::visible(s))
        || s.selection.is_empty()
        || s.ext.exports.running.is_some()
        || motion::running(s)
        || crate::motion::is_running(s)
        || !matches!(s.gesture, crate::canvas::Gesture::Idle)
        || s.grab.is_some()
        || s.is_previewing()
        || s.writing.is_some()
        || !s.drafts.is_empty()
    {
        return None;
    }
    let mut key = image_key(s);
    if s.ext.exports.output != Output::Image && !pour::visible(s) {
        key.format = None;
        if s.ext.exports.output != Output::Motion {
            key.look.background = None;
        }
    }
    Some(key)
}

/// Request from the visible export foot. Until a matching result arrives, show pixels only.
pub fn image_preview(s: &Ink) -> Option<Result<Arc<ImagePreview>, String>> {
    let mut previews = s.ext.exports.previews.borrow_mut();
    let Some(key) = preview_key(s) else {
        previews.pause();
        if let Some(run) = &s.ext.exports.running {
            return previews.read(&run.key);
        }
        return None;
    };
    let Some(cancel) = previews.request(&key) else {
        return previews.read(&key);
    };
    let of = key.clone();
    let delay = Duration::from_millis(if crate::theme::ink().wet.is_some() {
        450
    } else {
        250
    });
    s.link.run(
        move || {
            crate::link::guard(|| {
                std::thread::sleep(delay);
                of.preview(&cancel)
            })
        },
        move |s, result, _| {
            let current = preview_key(s);
            let state = &mut s.ext.exports;
            let previews = state.previews.get_mut();
            previews.finish(
                key,
                current.as_ref(),
                result.map_err(|error| error.to_string()),
            );
            state.preview_pixels = current.and_then(|key| {
                let preview = previews.read(&key)?.ok()?;
                let p = &preview.picture;
                Some(rune::Pixels::from_shared(p.width, p.height, p.rgba.clone()))
            });
        },
    );
    None
}

/// A running export stays stoppable after a selection change. Its outcome belongs to its source.
pub fn image_status(s: &Ink) -> Option<ImageStatus> {
    if let Some(run) = &s.ext.exports.running {
        return Some(ImageStatus::Running {
            step: run.step,
            stopping: run.cancel.is_cancelled(),
        });
    }
    let (key, status) = s.ext.exports.last.as_ref()?;
    (s.ext.exports.output == Output::Image && *key == image_key(s)).then(|| status.clone())
}

pub fn running(s: &Ink) -> bool {
    s.ext.exports.running.is_some() || s.ext.exports.batch.running() || motion::running(s)
}

pub fn poll(s: &mut Ink, now: f64, tx: &mut Tx) -> bool {
    batch::release(s);
    pour::poll(s, now, tx);
    let state = &mut s.ext.exports;
    if !matches!(
        state.last,
        Some((_, ImageStatus::Saved { .. } | ImageStatus::Cancelled))
    ) {
        return false;
    }
    let saved_for = if crate::theme::ink().wet.is_some() {
        1.7
    } else {
        2.
    };
    let until = *state.until.get_or_insert(now + saved_for);
    if now < until {
        tx.wake_at(until);
        return false;
    }
    state.last = None;
    true
}

pub fn cancel_image(s: &mut Ink) {
    if let Some(run) = &s.ext.exports.running {
        run.cancel.cancel();
    }
}

fn busy(s: &mut Ink) -> bool {
    if !running(s) {
        return false;
    }
    s.say(t("Wait for the current export to finish"), "");
    true
}

pub fn export(s: &mut Ink, tx: &mut Tx) {
    let output = s.ext.exports.output;
    if output == Output::Image {
        export_image(s, tx);
    } else {
        output.action().perform(s, tx);
    }
}

fn export_image(s: &mut Ink, tx: &mut Tx) {
    if busy(s) {
        return;
    }
    let Some(job) = Job::new(s) else { return };
    let key = image_key(s);
    let (format, look) = (s.ext.exports.format, s.ext.exports.look());
    let ending = format.endings()[0];
    let options = FileDialogOptions {
        title: t("Export").into(),
        file_name: Some(format!(
            "{}.{ending}",
            file_name(s, &job, format, look.scale)
        )),
        filters: vec![(
            format.name().into(),
            format.endings().iter().map(|kind| (*kind).into()).collect(),
        )],
        ..FileDialogOptions::default()
    };
    tx.save_file(options, move |s: &mut Ink, answer, _| {
        let path = match answer {
            Ok(Some(path)) => with_ending(path, format.endings()),
            Ok(None) => return,
            Err(error) => {
                return s.fail(t("The file dialog couldn’t open"), error.to_string());
            }
        };
        if busy(s) {
            return;
        }
        let cancel = Cancel::default();
        s.ext.exports.previews.borrow().pause();
        s.ext.exports.output = Output::Image;
        s.ext.exports.last = None;
        s.ext.exports.running = Some(Running {
            key: key.clone(),
            name: path
                .file_name()
                .unwrap_or_default()
                .to_string_lossy()
                .into_owned(),
            cancel: cancel.clone(),
            step: None,
        });
        let link = s.link.clone();
        let progress = move |step| {
            link.post(Box::new(move |s, _| {
                if let Some(run) = &mut s.ext.exports.running {
                    run.step = Some(step);
                }
            }));
        };
        s.link.run(
            move || {
                crate::link::guard(|| {
                    let (bytes, warnings) = if format == Format::Pdf {
                        let pdf = ink_scene::deck::pdf(
                            &job.document,
                            &job.scene,
                            &job.ids,
                            look.scale.max(2.),
                        )
                        .map_err(anyhow::Error::msg)?;
                        image::write_new(&path, &pdf.bytes, &cancel, progress)?;
                        (pdf.bytes.len(), pdf.warnings)
                    } else {
                        key.save(&job.document, &job.scene, &path, &cancel, progress)?
                    };
                    Ok((bytes, job.report(warnings)))
                })
            },
            |s, result, _| {
                let Some(run) = s.ext.exports.running.take() else {
                    return;
                };
                let status = match result {
                    Ok((bytes, report)) => {
                        finish(s, t("Exported").into(), &run.name, report);
                        ImageStatus::Saved { bytes }
                    }
                    Err(error) if error.downcast_ref() == Some(&PictureError::Cancelled) => {
                        s.say(t("Export cancelled"), "");
                        ImageStatus::Cancelled
                    }
                    Err(error) => {
                        let taken = already_exists(&error);
                        let title = if taken {
                            tf("{0} already exists.", &[&run.name])
                        } else {
                            t("The selection couldn’t be exported").to_owned()
                        };
                        let detail = file_error(error);
                        s.fail(&title, &detail);
                        ImageStatus::Failed {
                            title,
                            detail,
                            taken,
                        }
                    }
                };
                s.ext.exports.until = None;
                s.ext.exports.last = Some((run.key, status));
            },
        );
    });
}

/// Links can lead to other pages, so keep the full snapshot used to validate the start.
pub(crate) fn export_clickable(
    s: &mut Ink,
    tx: &mut Tx,
    snapshot: ink_owner::Snapshot,
    start: String,
) {
    let (document, scene) = (snapshot.document, snapshot.scene);
    let tab = s.tab_id;
    let ids = if s.selection.is_empty() {
        vec![start.clone()]
    } else {
        s.selection.clone()
    };
    let name = document.nodes.get(&start).map_or("", |node| &node.name);
    let options = FileDialogOptions {
        title: tf("Export clickable HTML from {0}", &[name]),
        file_name: Some(format!("{}.html", clean(name))),
        filters: vec![(t("Web page").into(), vec!["html".into(), "htm".into()])],
        ..FileDialogOptions::default()
    };
    tx.save_file(options, move |s: &mut Ink, answer, _| {
        let path = match answer {
            Ok(Some(path)) => with_ending(path, &["html", "htm"]),
            Ok(None) => return,
            Err(error) => {
                return s.fail(t("The file dialog couldn’t open"), error.to_string());
            }
        };
        s.link.run(
            move || {
                let page = ink_scene::clickable(&document, &scene, &start)?;
                write_new(&path, page.html.as_bytes())?;
                let name = path.file_name().unwrap_or_default().to_string_lossy();
                let warnings = page.warnings;
                Ok((name.into_owned(), Report { tab, ids, warnings }))
            },
            |s, result: Result<(String, Report), String>, _| match result {
                Ok((name, report)) => finish(s, t("Exported").into(), &name, report),
                Err(error) => s.fail(t("The prototype couldn’t be exported"), error),
            },
        );
    });
}

/// Adds the first of these file endings unless the path has one of them. A dot in a name is not a
/// file ending.
pub fn with_ending(mut path: PathBuf, endings: &[&str]) -> PathBuf {
    let given = path
        .extension()
        .map(|kind| kind.to_string_lossy().to_lowercase());
    if !given.is_some_and(|kind| endings.contains(&kind.as_str())) {
        let mut name = path.file_name().unwrap_or_default().to_owned();
        name.push(format!(".{}", endings[0]));
        path.set_file_name(name);
    }
    path
}

/// Writes a file that must not exist yet, and leaves nothing behind when that fails.
pub fn write_new(path: &Path, bytes: &[u8]) -> Result<(), String> {
    image::write_new(path, bytes, &Cancel::default(), |_| {}).map_err(file_error)
}

fn already_exists(error: &anyhow::Error) -> bool {
    error
        .downcast_ref::<std::io::Error>()
        .is_some_and(|e| e.kind() == std::io::ErrorKind::AlreadyExists)
}

fn file_error(error: anyhow::Error) -> String {
    if already_exists(&error) {
        t("Choose a new file name to keep the existing file").to_owned()
    } else {
        error.to_string()
    }
}

fn file_name(s: &Ink, job: &Job, format: Format, scale: f32) -> String {
    let name = match job.ids.as_slice() {
        [id] => s.committed().node(id).map(|node| node.name.clone()),
        _ => None,
    };
    file_stem(name.as_deref().unwrap_or(&job.document.name), format, scale)
}

fn file_stem(name: &str, format: Format, scale: f32) -> String {
    let clean = clean(name);
    if format.image().is_some() && scale != 1. {
        format!("{clean}@{scale}x")
    } else {
        clean
    }
}

/// The first change in a few words, with a count of the others. Empty without any.
pub fn changes(warnings: &[String]) -> String {
    match warnings {
        [] => String::new(),
        [one] => one.clone(),
        [one, rest @ ..] => {
            let more = tn(rest.len(), "and {0} more change", "and {0} more changes");
            format!("{one}, {more}")
        }
    }
}

fn finish(s: &mut Ink, title: String, detail: &str, report: Report) {
    let parts = [detail.to_owned(), changes(&report.warnings)];
    s.say(
        title,
        parts
            .into_iter()
            .filter(|part| !part.is_empty())
            .collect::<Vec<_>>()
            .join(", "),
    );
    // Another tab may be open by now, and its own warnings stay.
    if report.tab == s.tab_id {
        s.ext.exports.report = Some(report).filter(|report| !report.warnings.is_empty());
    }
}

// Interface

/// Commands for the palette, the shortcuts and the menu on selected layers.
pub const ACTIONS: &[Action] = &[
    Action {
        id: "copy-png",
        title: "Copy as PNG",
        group: Group::Edit,
        keys: "Ctrl+Shift+C",
        words: "clipboard image picture bitmap",
        ready: ready::selection,
        run: |s, tx| copy(s, Copy::Png, tx),
    },
    Action {
        id: "copy-svg",
        title: "Copy as SVG",
        group: Group::Edit,
        keys: "",
        words: "clipboard vector markup code",
        ready: ready::selection,
        run: |s, tx| copy(s, Copy::Svg, tx),
    },
    Action {
        id: "copy-html",
        title: "Copy as HTML",
        group: Group::Edit,
        keys: if MAC { "Ctrl+Alt+C" } else { "" },
        words: "clipboard css web markup code",
        ready: ready::selection,
        run: |s, tx| copy(s, Copy::Html, tx),
    },
    Action {
        id: "copy-code-css",
        title: "Copy as HTML and CSS",
        group: Group::Edit,
        keys: "",
        words: "clipboard code web flex grid layout stylesheet component handoff developer",
        ready: ready::selection,
        run: |s, tx| code::copy(s, CodeStyle::Css, tx),
    },
    Action {
        id: "copy-code-tailwind",
        title: "Copy as Tailwind",
        group: Group::Edit,
        keys: "",
        words: "clipboard code web html css flex grid layout classes handoff developer",
        ready: ready::selection,
        run: |s, tx| code::copy(s, CodeStyle::Tailwind, tx),
    },
    Action {
        id: "export",
        title: "Export…",
        group: Group::File,
        keys: "Ctrl+Shift+E",
        words: "save image picture png jpeg jpg webp svg pdf scale",
        ready: ready::selection,
        run: export,
    },
    Action {
        id: "export-batch",
        title: "Batch export",
        group: Group::File,
        keys: "",
        words: "layers assets settings scales suffix folder png jpeg jpg webp svg pdf",
        ready: ready::selection,
        run: |s, _| batch::open(s),
    },
    Action {
        id: "export-motion",
        title: "Export motion…",
        group: Group::File,
        keys: "",
        words: "animation video movie save mp4 webm gif lottie json",
        ready: motion::can_export,
        run: motion::export,
    },
    Action {
        id: "export-effect",
        title: "Export effect code…",
        group: Group::File,
        keys: "",
        words: "shader source web webgl react native skia swiftui metal ios android agsl",
        ready: effect::can_export,
        run: |s, tx| effect::export(s, None, tx),
    },
    Action {
        id: "export-code-css",
        title: "Export as HTML and CSS…",
        group: Group::File,
        keys: "",
        words: "save code web page flex grid layout stylesheet component handoff developer",
        ready: ready::selection,
        run: |s, tx| code::export(s, CodeStyle::Css, tx),
    },
    Action {
        id: "export-code-tailwind",
        title: "Export as Tailwind…",
        group: Group::File,
        keys: "",
        words: "save code web page html css flex grid layout classes handoff developer",
        ready: ready::selection,
        run: |s, tx| code::export(s, CodeStyle::Tailwind, tx),
    },
    Action {
        id: "export-clickable",
        title: "Export clickable HTML…",
        group: Group::Prototype,
        keys: "",
        words: "prototype browser share click web page",
        ready: crate::prototype::can_play,
        run: |s, tx| crate::prototype::Intent::Export.begin(s, tx),
    },
];

pub fn menu(s: &Ink, layer: &mut Vec<El>, trigger: El) -> El {
    use pour::KEY;
    if crate::theme::ink().wet.is_some() {
        return pour::menu(s, layer, trigger);
    }
    let open = s.open == Some(Open::Select(KEY));
    let clickable = Action::find("export-clickable").unwrap();
    let code = ["export-code-css", "export-code-tailwind"].map(|id| Action::find(id).unwrap());
    let format = s.ext.exports.format.name();
    let image_title = tf("{0} image…", &[format]);
    let image = if s.ext.exports.output == Output::Image {
        Action::find("export").unwrap().menu_item(&image_title)
    } else {
        MenuItem::new(image_title).on_select_tx(|s: &mut Ink, tx| {
            s.open = None;
            s.settle_nudge();
            export_image(s, tx);
        })
    };
    let start = open.then(|| crate::prototype::selected_name(s)).flatten();
    Menu::new(KEY)
        .label(t("Export"))
        .trigger(trigger)
        .placement(Placement::BottomEnd)
        .min_width(240.)
        .max_width(320.)
        .open(open)
        .on_toggle(move |s: &mut Ink| s.open = (!open).then_some(Open::Select(KEY)))
        .on_close(|s: &mut Ink| s.open = None)
        .group_label(t("Selection"))
        .item(
            image
                .icon(&icons::IMAGE)
                .a11y_label(tf("Export selection as {0}…", &[format])),
        )
        .item(
            Action::find("export-batch")
                .unwrap()
                .menu_item(t("Batch export"))
                .icon(&icons::LAYERS),
        )
        .item(code[0].menu_item("HTML and CSS…").icon(&icons::CODE))
        .item(code[1].menu_item("Tailwind CSS…").icon(&icons::TAILWIND))
        .separator()
        .item(
            clickable
                .menu_item("Clickable HTML…")
                .icon(&icons::CLICK)
                .description(
                    start
                        .map(|name| tf("Starts on {0}", &[name]))
                        .unwrap_or_else(|| t("Choose a starting screen").into()),
                ),
        )
        .pour(&menu_kit(), layer)
}

fn scope(label: &str, value: &str) -> El {
    let k = kit();
    rune::row()
        .w_full()
        .items_center()
        .gap(8.)
        .child(
            text(t(label))
                .font(k.ty.small)
                .color(k.c.text_muted)
                .shrink_by(0.),
        )
        .child(
            text(value)
                .font(k.ty.small_medium)
                .color(k.c.text_base)
                .min_w(0.)
                .truncate()
                .help(value),
        )
}

pub(crate) fn prototype_actions(s: &Ink, key: &'static str, play: Option<El>) -> El {
    let action = Action::find("export-clickable").unwrap();
    let start = crate::prototype::selected_name(s).unwrap_or_else(|| t("Choose a screen"));
    let clickable = button(action.title, action)
        .variant(ButtonVariant::Neutral)
        .control_size(ControlSize::Large)
        .build(&kit())
        .key(key);
    let buttons = match play {
        Some(play) if crate::settings::inspector_width() >= 280. => rune::row()
            .gap(6.)
            .child(play)
            .child(clickable.grow(1.).min_w(0.)),
        Some(play) => col().gap(6.).child(play.w_full()).child(clickable.w_full()),
        None => clickable.w_full(),
    };
    col()
        .pt(8.)
        .border_sides([1., 0., 0., 0.], kit().c.border_base)
        .gap(6.)
        .child(scope("Start screen", start))
        .child(buttons)
}

fn panel(options: El, buttons: El) -> El {
    use crate::theme::space::{EDGE, FIELD, ROW};
    col()
        .key("export-footer")
        .w_full()
        .shrink_by(0.)
        .fill(kit().c.layer_01)
        .px(EDGE)
        .py(FIELD)
        .gap(ROW)
        .child(options)
        .child(buttons)
}

fn note(message: &str) -> El {
    let k = &*kit();
    text(message).font(k.ty.small).color(k.c.text_muted).wrap()
}

fn button(label: &str, action: &'static Action) -> Button {
    let label = t(label).to_owned();
    Button::new(&label)
        .label_with(move |font, color| {
            text(&label)
                .font(font)
                .color(color)
                .min_w(0.)
                .truncate()
                .help_when_truncated(label)
        })
        .on_press(move |s: &mut Ink, tx: &mut Tx| action.perform(s, tx))
}
