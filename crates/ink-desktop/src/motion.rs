//! Plays the animations of the page on the canvas. Only the artwork moves: what people select,
//! click and edit stays at rest, unless automatic keys are on.

pub mod autokey;
mod keys;
mod moment;
mod reduced;
pub mod timeline;

use std::sync::Arc;

use ink_model::{Command, Patch};
use ink_scene::Scene;
use rune::{El, Tx, WakeKey, row, text};

use crate::{
    icons, prototype,
    settings::{Action, Group, ready, t},
    slides,
    state::{Ink, is_virtual},
    theme::kit,
    video,
    widgets::{bar, mini, mini_action},
};

/// The fewest seconds between two pictures.
const TICK: f64 = 1. / 60.;
const NEXT: WakeKey = WakeKey::new(0x6d6f_7469_6f6e);
/// How many seconds a paused picture waits for the frames of its videos.
const PATIENCE: f64 = 5.;

#[derive(Default)]
pub struct State {
    clock: Option<Clock>,
    /// Counts the pictures, to tell them apart. Zero is the page at rest.
    count: u32,
    reduced: reduced::State,
    pub timeline: timeline::State,
}

struct Clock {
    tab: u64,
    page: String,
    /// Milliseconds since it began, without the time it was paused.
    elapsed: f64,
    running: bool,
    /// End of a one-shot preview, even if the underlying animation loops.
    preview_end: Option<f64>,
    /// When `elapsed` was last brought up to date.
    seen: Option<f64>,
    /// The picture that was made last.
    frame: Option<Frame>,
    videos: video::Reel,
}

struct Frame {
    scene: Arc<Scene>,
    /// The revision of the artwork, the moment it shows and whether motion was reduced.
    of: (u64, f64, bool),
    number: u64,
    made: f64,
    /// When this moment was first drawn, and whether its videos were still behind.
    asked: f64,
    late: bool,
}

pub const ACTIONS: &[Action] = &[
    Action {
        id: "play-motion",
        title: "Play or pause motion",
        group: Group::Canvas,
        keys: "Alt+P",
        words: "animation animate loop start resume preview",
        ready: can_play,
        run: |s, _| toggle(s),
    },
    Action {
        id: "stop-motion",
        title: "Stop motion",
        group: Group::Canvas,
        keys: "",
        words: "animation rest reset end",
        ready: can_stop,
        run: |s, _| stop(s),
    },
    timeline::SHOW,
    timeline::AUTO_KEY,
    reduced::PREVIEW,
    timeline::CHECK,
];

fn can_play(s: &Ink) -> ready::Ready {
    ready::document(s)?;
    if prototype::posing::current(s).is_some() {
        return Err("Finish editing the state first");
    }
    if !s.shown().scene.has_motion() {
        return Err("Nothing on this page moves yet");
    }
    Ok(())
}

fn can_stop(s: &Ink) -> ready::Ready {
    ready::document(s)?;
    if s.ext.motion.clock.is_none() {
        return Err("Motion isn’t playing");
    }
    Ok(())
}

fn clock(s: &mut Ink) -> &mut Clock {
    let (tab, page) = (s.tab_id, s.page_id.clone());
    s.ext.motion.clock.get_or_insert(Clock {
        tab,
        page,
        elapsed: 0.,
        running: false,
        preview_end: None,
        seen: None,
        frame: None,
        videos: video::Reel::default(),
    })
}

/// Milliseconds since everything began. Zero at rest.
pub(crate) fn elapsed(s: &Ink) -> f64 {
    let clock = s.ext.motion.clock.as_ref();
    clock.map_or(0., |clock| clock.elapsed)
}

/// Shows one moment and stays there.
fn seek(s: &mut Ink, ms: f64) {
    let clock = clock(s);
    clock.elapsed = ms.max(0.);
    clock.preview_end = None;
    clock.running = false;
    clock.seen = None;
}

fn pause(s: &mut Ink) {
    if let Some(clock) = &mut s.ext.motion.clock {
        clock.preview_end = None;
        clock.running = false;
        clock.seen = None;
    }
}

/// Commands that set fields a layer has for itself, also when it is an instance.
fn own(s: &Ink, id: &str, fields: Patch) -> Vec<Command> {
    if is_virtual(id) {
        return s.set(id, fields);
    }
    vec![Command::Update {
        id: id.into(),
        patch: fields,
    }]
}

fn toggle(s: &mut Ink) {
    let scene = s.shown().scene.clone();
    let scene = reduced::playing(s, scene);
    if !scene.has_motion() {
        return s.say(
            t("Reduced motion keeps this page still"),
            t("Its motion styles don’t move for people who ask for less motion"),
        );
    }
    let at_end = timeline::at_end(s);
    let clock = clock(s);
    clock.preview_end = None;
    clock.running = !clock.running;
    clock.seen = None;
    if clock.running && (at_end || !scene.is_moving(clock.elapsed)) {
        clock.elapsed = 0.;
    }
}

fn stop(s: &mut Ink) {
    let clock = s.ext.motion.clock.take();
    if let Some(frame) = clock.and_then(|clock| clock.frame) {
        s.renderer.discard(frame.scene);
    }
}

/// Whether the canvas is about to change by itself.
pub fn is_running(s: &Ink) -> bool {
    s.ext
        .motion
        .clock
        .as_ref()
        .is_some_and(|clock| clock.running)
}

/// Moves the clock on. True when the controls have to change.
pub fn poll(s: &mut Ink, now: f64) -> bool {
    let Some(clock) = &s.ext.motion.clock else {
        return false;
    };
    let scene = s.shown().scene.clone();
    let is_elsewhere = clock.tab != s.tab_id || clock.page != s.page_id;
    if is_elsewhere || !scene.has_motion() || prototype::posing::current(s).is_some() {
        stop(s);
        return true;
    }
    let is_away = s.at_home;
    let scene = reduced::playing(s, scene);
    let Some(clock) = s.ext.motion.clock.as_mut().filter(|clock| clock.running) else {
        return false;
    };
    let seen = clock.seen.replace(now).filter(|_| !is_away);
    clock.elapsed += (now - seen.unwrap_or(now)) * 1000.;
    if let Some(end) = clock.preview_end
        && clock.elapsed >= end
    {
        clock.elapsed = end;
        clock.preview_end = None;
        clock.running = false;
        return true;
    }
    clock.running = scene.is_moving(clock.elapsed);
    !clock.running
}

/// What the canvas draws, and a number that is different for every other picture.
pub fn picture(s: &mut Ink, now: f64, tx: &mut Tx) -> (Arc<Scene>, u64) {
    let shown = s.shown();
    let still = shown.scene.clone();
    let posed = shown.pose.as_ref();
    let rest = posed.map_or(&still, |pose| &pose.scene).clone();
    let is_reduced = reduced::is_on(s);
    let rest = match s.ext.motion.clock {
        Some(_) => reduced::playing(s, rest),
        None => rest,
    };
    let document = s.shown().document.clone();
    let revision = s.generation();
    let busy = s.renderer.is_busy();
    let is_unseen = !tx.window_visible() || slides::presenting(s);
    let state = &mut s.ext.motion;
    let Some(clock) = &mut state.clock else {
        return (still, number(revision, 0));
    };
    let of = (revision, clock.elapsed, is_reduced);
    // One picture is finished before the next begins. When drawing can't keep up, some are left
    // out and the time stays right.
    // A drag draws quickly until it ends.
    let settles = !clock.running && !rest.is_hurried();
    let is_rough = |frame: &Frame| settles && frame.scene.is_hurried();
    let keep = |frame: &&Frame| {
        let is_early = busy || is_unseen || now - frame.made < TICK / 2.;
        (frame.of == of && !frame.late && !is_rough(frame))
            || ((clock.running || frame.of == of) && is_early)
    };
    let kept = clock.frame.as_ref().filter(keep);
    let is_late = kept.is_some_and(|frame| frame.late || is_rough(frame));
    if (clock.running || is_late) && !is_unseen {
        let last = kept.map_or(now, |frame| frame.made);
        tx.wake_at_key(NEXT, (last + TICK).max(now + TICK / 2.));
    }
    if let Some(frame) = kept {
        return (frame.scene.clone(), frame.number);
    }
    state.count += 1;
    let mut scene = rest.at_pointer(clock.elapsed, s.ext.canvas_tools.cursor());
    clock.videos.show(&mut scene, &document, clock.elapsed);
    if clock.running && !scene.shows_models_like(&rest) {
        // Drawing a 3D model well takes longer than a frame.
        scene.hurry();
    }
    let before = clock.frame.as_ref().filter(|frame| frame.of == of);
    let asked = before.map_or(now, |frame| frame.asked);
    let late = now - asked < PATIENCE && clock.videos.is_late(clock.elapsed);
    if late && !is_unseen {
        tx.wake_at_key(NEXT, now + TICK);
    }
    let frame = Frame {
        scene: Arc::new(scene),
        of,
        number: number(revision, state.count),
        made: now,
        asked,
        late,
    };
    let out = (frame.scene.clone(), frame.number);
    if let Some(old) = clock.frame.replace(frame) {
        s.renderer.discard(old.scene);
    }
    out
}

fn number(revision: u64, count: u32) -> u64 {
    revision << 32 | u64::from(count)
}

/// The number of the picture that should show now.
pub fn current(s: &Ink) -> u64 {
    let clock = s.ext.motion.clock.as_ref();
    let frame = clock.and_then(|clock| clock.frame.as_ref());
    frame.map_or(number(s.generation(), 0), |frame| frame.number)
}

/// Play, pause and stop, on pages where something moves.
pub fn controls(s: &Ink) -> Option<El> {
    let is_quiet = timeline::is_shown(s) || !s.shown().scene.has_motion();
    if s.at_home
        || prototype::posing::current(s).is_some()
        || crate::browser::panel::is_expanded(s)
        || is_quiet
    {
        return None;
    }
    let k = &*kit();
    let running = is_running(s);
    let (glyph, label) = if running {
        (&icons::PAUSE, "Pause motion")
    } else {
        (&prototype::PLAY, "Play motion")
    };
    let started = s.ext.motion.clock.is_some();
    let action = Action::find("play-motion")?;
    let play = mini("motion/play".into(), glyph, label, move |s, tx| {
        action.perform(s, tx)
    });
    let play = play.help_keys(action.caps()).wheel_passes_below();
    let bar = bar("motion")
        .h(32.)
        .px(4.)
        .wheel_passes_below()
        .role("toolbar")
        .label(t("Motion"))
        .child(play)
        .child(text(t("Motion")).font(k.ty.ui_medium).color(k.c.text_base))
        .children(
            started
                .then(|| mini_action(&icons::STOP, "stop-motion"))
                .flatten()
                .map(El::wheel_passes_below),
        )
        .children(mini_action(&icons::TIMELINE, "timeline").map(El::wheel_passes_below));
    let [left, _, right, _] = s.insets();
    Some(
        row()
            .key("motion-place")
            .pin(Some(left), Some(64.), Some(right), None)
            .justify_center()
            .child(bar),
    )
}
