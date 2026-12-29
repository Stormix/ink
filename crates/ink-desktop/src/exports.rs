//! Copying and exporting the selection as an image, SVG or HTML, and a prototype as a page. See
//! `docs/export.md`. `exports/motion.rs` exports what moves, `exports/effect.rs` shaders as code and
//! `exports/code.rs` HTML that is laid out like the design.
//!
//! Everything works on the saved state of the design, off the UI thread. Files are always new ones.

mod code;
mod effect;
mod image;
mod motion;

use std::{
    cell::RefCell,
    path::{Path, PathBuf},
    sync::Arc,
    time::Duration,
};

use image::{Key, Look, Previews};
use ink_scene::{CodeStyle, ImageFormat, PictureError, film::Cancel};
use rune::{
    ClipboardContent, ClipboardImage, ClipboardOffer, El, FileDialogOptions, Tx, col, text,
};
use rune_kit::{Button, ButtonVariant, ControlSize, Menu, Placement, SegmentedControl};

pub use effect::rows as effect_rows;
pub use image::{ImagePreview, ImageStep};

use crate::{
    icons,
    settings::{Action, Group, MAC, ready, t, tf, tn},
    state::{Ink, Open},
    theme::{kit, menu_kit},
    widgets::{CONTROL, folded_section},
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
}

impl Format {
    const ALL: [Self; 4] = [Self::Png, Self::Jpeg, Self::WebP, Self::Svg];

    fn name(self) -> &'static str {
        match self {
            Self::Png => "PNG",
            Self::Jpeg => "JPEG",
            Self::WebP => "WebP",
            Self::Svg => "SVG",
        }
    }

    /// File endings, preferred first.
    fn endings(self) -> &'static [&'static str] {
        match self {
            Self::Png => &["png"],
            Self::Jpeg => &["jpg", "jpeg"],
            Self::WebP => &["webp"],
            Self::Svg => &["svg"],
        }
    }

    fn image(self) -> Option<ImageFormat> {
        match self {
            Self::Png => Some(ImageFormat::Png),
            Self::Jpeg => Some(ImageFormat::Jpeg),
            Self::WebP => Some(ImageFormat::WebP),
            Self::Svg => None,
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
    cancel: Cancel,
    step: Option<ImageStep>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ImageStatus {
    Running {
        step: Option<ImageStep>,
        stopping: bool,
    },
    Saved {
        bytes: usize,
    },
    Cancelled,
    Failed,
}

pub struct State {
    pub format: Format,
    /// Pixels per unit for images, copied ones included.
    pub scale: f32,
    background: Background,
    /// The newest copy. An older one that finishes later is dropped.
    copies: u64,
    report: Option<Report>,
    previews: RefCell<Previews>,
    running: Option<Running>,
    last: Option<(Key, ImageStatus)>,
    motion: motion::State,
    effect: effect::State,
}

impl Default for State {
    fn default() -> Self {
        Self {
            format: Format::default(),
            scale: 2.,
            background: Background::default(),
            copies: 0,
            report: None,
            previews: RefCell::default(),
            running: None,
            last: None,
            motion: motion::State::default(),
            effect: effect::State::default(),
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
        || s.selection.is_empty()
        || s.ext.exports.format == Format::Svg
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
    Some(image_key(s))
}

/// Request from the visible export foot. Until a matching result arrives, show pixels only.
pub fn image_preview(s: &Ink) -> Option<Result<Arc<ImagePreview>, String>> {
    let mut previews = s.ext.exports.previews.borrow_mut();
    let Some(key) = preview_key(s) else {
        previews.pause();
        if s.ext.exports.running.is_some() {
            return previews.read(&image_key(s));
        }
        return None;
    };
    let Some(cancel) = previews.request(&key) else {
        return previews.read(&key);
    };
    let of = key.clone();
    s.link.run(
        move || {
            crate::link::guard(|| {
                std::thread::sleep(Duration::from_millis(250));
                of.preview(&cancel)
            })
        },
        move |s, result, _| {
            let current = preview_key(s);
            s.ext.exports.previews.borrow_mut().finish(
                key,
                current.as_ref(),
                result.map_err(|error| error.to_string()),
            );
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
    (*key == image_key(s)).then_some(*status)
}

pub fn cancel_image(s: &mut Ink) {
    if let Some(run) = &s.ext.exports.running {
        run.cancel.cancel();
    }
}

fn busy(s: &mut Ink) -> bool {
    if s.ext.exports.running.is_none() {
        return false;
    }
    s.say(t("Wait for the current export to finish"), "");
    true
}

/// Asks for a new file and writes the selection to it in the chosen format.
pub fn export(s: &mut Ink, tx: &mut Tx) {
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
        s.ext.exports.last = None;
        s.ext.exports.running = Some(Running {
            key: key.clone(),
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
                    let (bytes, warnings) =
                        key.save(&job.document, &job.scene, &path, &cancel, progress)?;
                    let name = path.file_name().unwrap_or_default().to_string_lossy();
                    Ok((name.into_owned(), bytes, job.report(warnings)))
                })
            },
            |s, result, _| {
                let Some(run) = s.ext.exports.running.take() else {
                    return;
                };
                let status = match result {
                    Ok((name, bytes, report)) => {
                        finish(s, t("Exported").into(), &name, report);
                        ImageStatus::Saved { bytes }
                    }
                    Err(error) if error.downcast_ref() == Some(&PictureError::Cancelled) => {
                        s.say(t("Export cancelled"), "");
                        ImageStatus::Cancelled
                    }
                    Err(error) => {
                        s.fail(t("The selection couldn’t be exported"), file_error(error));
                        ImageStatus::Failed
                    }
                };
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

fn file_error(error: anyhow::Error) -> String {
    if error
        .downcast_ref::<std::io::Error>()
        .is_some_and(|e| e.kind() == std::io::ErrorKind::AlreadyExists)
    {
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
    let clean = clean(&name.unwrap_or_else(|| job.document.name.clone()));
    if format.image().is_some() && scale != 1. {
        format!("{clean}@{scale}x")
    } else {
        clean
    }
}

/// A name without what file names can't have.
pub(crate) fn clean(name: &str) -> String {
    let clean: String = name
        .chars()
        .map(|c| {
            if r#"\/:*?"<>|"#.contains(c) || c.is_control() {
                '-'
            } else {
                c
            }
        })
        .take(120)
        .collect();
    let clean = clean.trim().trim_end_matches('.');
    if clean.is_empty() { "Layer" } else { clean }.into()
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
        words: "save image picture png jpeg jpg webp svg scale",
        ready: ready::selection,
        run: export,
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
    const KEY: &str = "export-menu";
    let open = s.open == Some(Open::Select(KEY));
    let image = Action::find("export").unwrap();
    let clickable = Action::find("export-clickable").unwrap();
    let code = ["export-code-css", "export-code-tailwind"].map(|id| Action::find(id).unwrap());
    let format = s.ext.exports.format.name();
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
                .menu_item(&tf("{0} image…", &[format]))
                .icon(&icons::IMAGE)
                .a11y_label(tf("Export selection as {0}…", &[format])),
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
        .build(&menu_kit(), layer)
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
    let clickable = button(key, action.title, ButtonVariant::Neutral, move |s, tx| {
        action.perform(s, tx)
    });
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

/// The Export block of the inspector, for one or more selected layers.
pub fn panel(s: &Ink) -> El {
    let k = &*kit();
    let State {
        format,
        scale,
        background,
        ..
    } = s.ext.exports;
    let formats = Format::ALL.map(Format::name);
    let selection = s
        .single()
        .and_then(|id| s.committed().node(id))
        .map(|node| node.name.clone())
        .unwrap_or_else(|| tn(s.selection.len(), "{0} layer", "{0} layers"));
    let mut body = vec![
        scope("Selection", &selection),
        SegmentedControl::new(&formats, Format::ALL.iter().position(|f| *f == format))
            .key("export-format")
            .label(t("Format"))
            .segment_size(52., CONTROL)
            .width(None)
            .on_pick(|s: &mut Ink, index, _| s.ext.exports.format = Format::ALL[index])
            .build(k),
        SegmentedControl::new(
            &SCALES.map(|scale| format!("{scale}×")),
            SCALES.iter().position(|option| *option == scale),
        )
        .key("export-scale")
        .label(t("Image scale"))
        .segment_size(52., CONTROL)
        .width(None)
        .on_pick(|s: &mut Ink, index, _| s.ext.exports.scale = SCALES[index])
        .build(k),
        SegmentedControl::new(
            &Background::ALL.map(|option| t(option.name())),
            Background::ALL
                .iter()
                .position(|option| *option == background),
        )
        .key("export-background")
        .label(t("Background"))
        .segment_size(52., CONTROL)
        .width(None)
        .on_pick(|s: &mut Ink, index, _| s.ext.exports.background = Background::ALL[index])
        .build(k),
        button(
            "export-selection",
            &tf("Export selection as {0}…", &[format.name()]),
            ButtonVariant::Contrast,
            export,
        )
        .w_full(),
        copies(),
        note(&size(s)),
    ];
    body.extend(motion::panel(s));
    body.push(prototype_actions(s, "export-clickable", None));
    let mut out = folded_section("inspector/export", "Export", body);
    let report = s
        .ext
        .exports
        .report
        .as_ref()
        .filter(|report| report.ids == s.selection && report.tab == s.tab_id);
    if let Some(Report { warnings, .. }) = report {
        let mut list = col()
            .key("export-warnings")
            .gap(4.)
            .child(
                text(t("Changed in the last copy or export"))
                    .font(k.ty.small_medium)
                    .color(k.c.text_base),
            )
            .children(warnings.iter().take(LISTED).map(|warning| note(warning)));
        if let Some(rest) = warnings.len().checked_sub(LISTED).filter(|rest| *rest > 0) {
            list = list.child(note(&tn(
                rest,
                "and {0} more change",
                "and {0} more changes",
            )));
        }
        // Outside the fold, because a shortcut can copy or export while the section is closed.
        out = out.child(list);
    }
    out
}

/// The clipboard buttons under their own heading, which keeps them apart from the file formats.
fn copies() -> El {
    let k = &*kit();
    col()
        .key("copy-as")
        .gap(4.)
        .role("group")
        .label(t("Copy selection as"))
        .child(
            text(t("Copy selection as"))
                .font(k.ty.small)
                .color(k.c.text_muted),
        )
        .child(
            rune::row()
                .gap(8.)
                .children([Copy::Png, Copy::Svg, Copy::Html].map(|kind| {
                    let key = match kind {
                        Copy::Png => "copy-png",
                        Copy::Svg => "copy-svg",
                        Copy::Html => "copy-html",
                    };
                    button(key, kind.name(), ButtonVariant::Neutral, move |s, tx| {
                        copy(s, kind, tx)
                    })
                    .label(tf("Copy selection as {0}", &[kind.name()]))
                    .help(tf("Copy selection as {0}", &[kind.name()]))
                    .grow(1.)
                    .min_w(0.)
                })),
        )
}

/// Size of the image the chosen scale makes, or why there cannot be one.
fn size(s: &Ink) -> String {
    let State { format, scale, .. } = s.ext.exports;
    let Some(image) = format.image() else {
        return t("SVG keeps its size. The scale applies to copied PNGs and to effects that become images").into();
    };
    let ids: Vec<_> = s.selection.iter().map(String::as_str).collect();
    match ink_scene::picture_size(&s.committed().scene, &ids, image, scale) {
        Ok((width, height)) => tf(
            "{0} × {1} pixels",
            &[&width.to_string(), &height.to_string()],
        ),
        Err(error) => error,
    }
}

fn note(message: &str) -> El {
    let k = &*kit();
    text(message).font(k.ty.small).color(k.c.text_muted).wrap()
}

fn button(
    key: &'static str,
    label: &str,
    variant: ButtonVariant,
    press: impl Fn(&mut Ink, &mut Tx) + 'static,
) -> El {
    Button::new(t(label))
        .variant(variant)
        .control_size(ControlSize::Large)
        .on_press(press)
        .build(&kit())
        .key(key)
}
