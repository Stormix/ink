//! Exporting layers that move, under Motion in the Export section. Its design is
//! `design/Motion export.ink`.

use std::{
    cell::RefCell,
    path::Path,
    sync::Mutex,
    time::{Duration, Instant},
};

use ink_scene::film::{
    Cancel, FilmError, FilmFormat, FilmLimits, FilmOptions, FilmPlan, ffmpeg, film, film_moves,
    film_plan,
};
use rune::{El, FileDialogOptions, Tx, col, text};
use rune_kit::{Button, ButtonVariant, ControlSize, Progress, SegmentedControl};

use super::{Job, Report, button, clean, finish, note, with_ending};
use crate::{
    link::guard,
    settings::{ready, t, tf},
    state::Ink,
    theme::kit,
    widgets::CONTROL,
};

const FPS: [u32; 3] = [24, 30, 60];
const GIF_FPS: [u32; 3] = [10, 25, 50];
/// Seconds, after the choice that follows the motion itself.
const LENGTHS: [u32; 4] = [3, 5, 10, 30];
/// How often the inspector hears about a running export.
const NEWS: Duration = Duration::from_millis(100);

const NEEDS_FFMPEG: &str = "MP4 and WebM need ffmpeg, which Ink couldn’t find on this computer. \
                            Install it, or choose GIF or Lottie.";
const LOTTIE: &str = "Shapes and movement stay editable. Shaders, blurs and videos become images.";

pub struct State {
    format: FilmFormat,
    /// Which of the three rates of a format.
    rate: usize,
    /// Zero follows the motion, and the others are in `LENGTHS`.
    length: usize,
    running: Option<Running>,
    /// Counts exports, so that news of an older one is dropped.
    count: u64,
    preview: RefCell<Option<Preview>>,
}

impl Default for State {
    fn default() -> Self {
        Self {
            format: FilmFormat::default(),
            rate: 1,
            length: 0,
            running: None,
            count: 0,
            preview: RefCell::default(),
        }
    }
}

struct Running {
    number: u64,
    cancel: Cancel,
    done: u32,
    total: u32,
}

/// What the chosen options come to, until the design, the selection or an option changes.
struct Preview {
    of: Key,
    moves: bool,
    plan: Result<FilmPlan, String>,
}

#[derive(Clone, PartialEq)]
struct Key {
    tab: u64,
    revision: u64,
    page: String,
    ids: Vec<String>,
    options: FilmOptions,
}

fn rates(format: FilmFormat) -> [u32; 3] {
    if format == FilmFormat::Gif {
        GIF_FPS
    } else {
        FPS
    }
}

fn options(s: &Ink) -> FilmOptions {
    let State {
        format,
        rate,
        length,
        ..
    } = s.ext.exports.motion;
    let seconds = length.checked_sub(1).and_then(|index| LENGTHS.get(index));
    FilmOptions {
        format,
        scale: s.ext.exports.scale,
        fps: rates(format)[rate],
        start_ms: 0.,
        duration_ms: seconds.map(|seconds| f64::from(*seconds) * 1000.),
        background: s.ext.exports.background.color(),
    }
}

/// Reads the preview for the selection, and works it out first if something changed.
fn preview<T>(s: &Ink, read: impl FnOnce(&Preview) -> T) -> T {
    let of = Key {
        tab: s.tab_id,
        revision: s.committed().document.revision,
        page: s.page_id.clone(),
        ids: s.selection.clone(),
        options: options(s),
    };
    let mut known = s.ext.exports.motion.preview.borrow_mut();
    if known.as_ref().is_none_or(|known| known.of != of) {
        let ids: Vec<_> = of.ids.iter().map(String::as_str).collect();
        let scene = &s.committed().scene;
        let moves = !ids.is_empty() && film_moves(scene, &ids);
        let plan = if moves {
            film_plan(scene, &ids, &of.options, &FilmLimits::default())
                .map_err(|error| error.to_string())
        } else {
            Err(t("Nothing in the selection moves").into())
        };
        *known = Some(Preview { of, moves, plan });
    }
    read(known.as_ref().expect("the preview was just made"))
}

pub(super) fn running(s: &Ink) -> bool {
    s.ext.exports.motion.running.is_some()
}

pub fn can_export(s: &Ink) -> ready::Ready {
    ready::selection(s)?;
    if running(s) {
        return Err("Wait for the export that is running, or cancel it");
    }
    if !preview(s, |preview| preview.moves) {
        return Err("Nothing in the selection moves");
    }
    Ok(())
}

/// Asks for a new file and draws the selection to it, beside other work.
pub fn export(s: &mut Ink, tx: &mut Tx) {
    if let Err(reason) = can_export(s) {
        return s.say(t(reason), "");
    }
    let Some(job) = Job::new(s) else { return };
    let options = options(s);
    let format = options.format;
    if format.needs_ffmpeg() && ffmpeg().is_none() {
        return s.fail(t("The motion couldn’t be exported"), t(NEEDS_FFMPEG));
    }
    let name = match job.ids.as_slice() {
        [id] => job.document.nodes.get(id).map(|node| node.name.clone()),
        _ => None,
    };
    let name = clean(&name.unwrap_or_else(|| job.document.name.clone()));
    let dialog = FileDialogOptions {
        title: t("Export motion").into(),
        file_name: Some(format!("{name}.{}", format.extension())),
        filters: vec![(format.name().into(), vec![format.extension().into()])],
        ..FileDialogOptions::default()
    };
    tx.save_file(dialog, move |s: &mut Ink, answer, _| {
        let path = match answer {
            Ok(Some(path)) => with_ending(path, &[format.extension()]),
            Ok(None) => return,
            Err(error) => {
                return s.fail(t("The file dialog couldn’t open"), error.to_string());
            }
        };
        // Another export may have started while the dialog was open.
        if let Err(reason) = can_start(s, &path) {
            return s.fail(t("The motion couldn’t be exported"), reason);
        }
        s.ext.exports.previews.borrow().pause();
        let state = &mut s.ext.exports.motion;
        state.count += 1;
        let (number, cancel) = (state.count, Cancel::default());
        state.running = Some(Running {
            number,
            cancel: cancel.clone(),
            done: 0,
            total: 0,
        });
        let link = s.link.clone();
        let told = Mutex::new(None::<Instant>);
        let progress = move |done: u32, total: u32| {
            let mut told = told.lock().unwrap_or_else(|error| error.into_inner());
            if done < total && told.is_some_and(|at| at.elapsed() < NEWS) {
                return;
            }
            *told = Some(Instant::now());
            link.post(Box::new(move |s, _| {
                let running = s.ext.exports.motion.running.as_mut();
                if let Some(running) = running.filter(|running| running.number == number) {
                    (running.done, running.total) = (done, total);
                }
            }));
        };
        s.link.run(
            move || {
                guard(move || {
                    let limits = FilmLimits::default();
                    let made = film(
                        &job.document,
                        &job.scene,
                        &job.ids(),
                        &options,
                        &limits,
                        &cancel,
                        &progress,
                    )?;
                    made.file.save(&path).map_err(|error| match error.kind() {
                        std::io::ErrorKind::AlreadyExists => anyhow::anyhow!(t(TAKEN)),
                        _ => error.into(),
                    })?;
                    let name = path.file_name().unwrap_or_default().to_string_lossy();
                    Ok((name.into_owned(), job.report(made.warnings)))
                })
            },
            move |s, result: anyhow::Result<(String, Report)>, _| {
                let state = &mut s.ext.exports.motion;
                state.running.take_if(|running| running.number == number);
                match result {
                    Ok((name, report)) => finish(s, t("Exported").into(), &name, report),
                    Err(error) if error.downcast_ref() == Some(&FilmError::Cancelled) => {
                        s.say(t("Export cancelled"), "");
                    }
                    Err(error) => {
                        s.fail(t("The motion couldn’t be exported"), format!("{error:#}"));
                    }
                }
            },
        );
    });
}

const TAKEN: &str = "Choose a new file name to keep the existing file";

/// Checked before drawing, which can take minutes.
fn can_start(s: &Ink, path: &Path) -> Result<(), &'static str> {
    if running(s) {
        return Err("Wait for the export that is running, or cancel it");
    }
    if path.exists() {
        return Err(TAKEN);
    }
    Ok(())
}

fn cancel(s: &mut Ink) {
    if let Some(running) = &s.ext.exports.motion.running {
        running.cancel.cancel();
    }
}

/// The Motion block, while something in the selection moves or an export runs.
pub fn panel(s: &Ink) -> Option<El> {
    let k = &*kit();
    let block = |body: Vec<El>| {
        col()
            .key("export-motion-block")
            .gap(8.)
            .role("group")
            .label(t("Motion"))
            .child(text(t("Motion")).font(k.ty.small).color(k.c.text_muted))
            .children(body)
    };
    if let Some(running) = &s.ext.exports.motion.running {
        return Some(block(progress(running)));
    }
    let (moves, plan) = preview(s, |preview| (preview.moves, preview.plan.clone()));
    if !moves {
        return None;
    }
    let State {
        format,
        rate,
        length,
        ..
    } = s.ext.exports.motion;
    let lacks_ffmpeg = format.needs_ffmpeg() && ffmpeg().is_none();
    let about = if lacks_ffmpeg {
        t(NEEDS_FFMPEG).to_owned()
    } else {
        match &plan {
            Err(error) => error.clone(),
            Ok(_) if format == FilmFormat::Lottie => t(LOTTIE).into(),
            Ok(plan) => size(plan),
        }
    };
    let formats = FilmFormat::ALL.map(FilmFormat::name);
    let rates = rates(format).map(|fps| tf("{0} fps", &[&fps.to_string()]));
    let lengths = LENGTHS.map(|seconds| tf("{0} s", &[&seconds.to_string()]));
    let lengths: Vec<_> = std::iter::once(t("Loop").to_owned())
        .chain(lengths)
        .collect();
    let go = Button::new(tf("Export motion as {0}…", &[format.name()]))
        .variant(if lacks_ffmpeg || plan.is_err() {
            ButtonVariant::Neutral
        } else {
            ButtonVariant::Contrast
        })
        .control_size(ControlSize::Regular)
        .disabled(lacks_ffmpeg || plan.is_err())
        .on_press(export)
        .build(k)
        .key("export-motion")
        .h(CONTROL)
        .w_full();
    Some(block(vec![
        SegmentedControl::new(
            &formats,
            FilmFormat::ALL.iter().position(|option| *option == format),
        )
        .key("export-motion-format")
        .label(t("Motion format"))
        .segment_size(52., CONTROL)
        .width(None)
        .on_pick(|s: &mut Ink, index, _| s.ext.exports.motion.format = FilmFormat::ALL[index])
        .build(k),
        SegmentedControl::new(&rates, Some(rate))
            .key("export-motion-rate")
            .label(t("Frames per second"))
            .segment_size(52., CONTROL)
            .width(None)
            .on_pick(|s: &mut Ink, index, _| s.ext.exports.motion.rate = index)
            .build(k),
        SegmentedControl::new(&lengths, Some(length))
            .key("export-motion-length")
            .label(t("Length"))
            .segment_size(36., CONTROL)
            .width(None)
            .on_pick(|s: &mut Ink, index, _| s.ext.exports.motion.length = index)
            .build(k),
        go,
        note(&about),
    ]))
}

fn progress(running: &Running) -> Vec<El> {
    let k = &*kit();
    let Running { done, total, .. } = *running;
    let words = if total == 0 {
        t("Getting ready").to_owned()
    } else if done >= total {
        t("Finishing the file").to_owned()
    } else {
        tf(
            "Drawing frame {0} of {1}",
            &[&(done + 1).to_string(), &total.to_string()],
        )
    };
    let part = (total > 0).then(|| done as f32 / total as f32);
    vec![
        Progress::new(part)
            .value_text(words.clone())
            .build(k)
            .key("export-motion-progress")
            .label(t("Exporting motion")),
        note(&words),
        button(
            "export-motion-cancel",
            "Cancel export",
            ButtonVariant::Neutral,
            |s, _| cancel(s),
        )
        .w_full(),
    ]
}

fn size(plan: &FilmPlan) -> String {
    let seconds = (plan.seconds() * 100.).round() / 100.;
    let words = if seconds == 1. {
        "{0} × {1} pixels, {2} second, {3} frames"
    } else {
        "{0} × {1} pixels, {2} seconds, {3} frames"
    };
    tf(
        words,
        &[
            &plan.width.to_string(),
            &plan.height.to_string(),
            &seconds.to_string(),
            &plan.frames.to_string(),
        ],
    )
}
