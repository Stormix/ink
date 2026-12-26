//! Plays the animations of the page on the canvas. Only the artwork moves: what people select,
//! click and edit stays at rest.

use std::sync::Arc;

use ink_scene::Scene;
use rune::{El, Tx, WakeKey, row, text};

use crate::{
    chrome::panel_top,
    icons, prototype,
    settings::{Action, Group, ready, t},
    slides,
    state::Ink,
    theme::kit,
    widgets::{mini, mini_action, surface},
};

/// The fewest seconds between two pictures.
const TICK: f64 = 1. / 60.;
const NEXT: WakeKey = WakeKey::new(0x6d6f_7469_6f6e);

#[derive(Default)]
pub struct State {
    clock: Option<Clock>,
    /// Counts the pictures, to tell them apart. Zero is the page at rest.
    count: u32,
}

struct Clock {
    tab: u64,
    page: String,
    /// Milliseconds since it began, without the time it was paused.
    elapsed: f64,
    running: bool,
    /// When `elapsed` was last brought up to date.
    seen: Option<f64>,
    /// The picture that was made last.
    frame: Option<Frame>,
}

struct Frame {
    scene: Arc<Scene>,
    /// The revision of the artwork and the moment it shows.
    of: (u64, f64),
    number: u64,
    made: f64,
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

fn toggle(s: &mut Ink) {
    let scene = s.shown().scene.clone();
    let (tab, page) = (s.tab_id, s.page_id.clone());
    let clock = s.ext.motion.clock.get_or_insert(Clock {
        tab,
        page,
        elapsed: 0.,
        running: false,
        seen: None,
        frame: None,
    });
    clock.running = !clock.running;
    clock.seen = None;
    if clock.running && !scene.is_moving(clock.elapsed) {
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
    let Some(clock) = s.ext.motion.clock.as_mut().filter(|clock| clock.running) else {
        return false;
    };
    let seen = clock.seen.replace(now).filter(|_| !is_away);
    clock.elapsed += (now - seen.unwrap_or(now)) * 1000.;
    clock.running = scene.is_moving(clock.elapsed);
    !clock.running
}

/// What the canvas draws, and a number that is different for every other picture.
pub fn picture(s: &mut Ink, now: f64, tx: &mut Tx) -> (Arc<Scene>, u64) {
    let rest = s.shown().scene.clone();
    let revision = s.generation();
    let busy = s.renderer.is_busy();
    let is_unseen = !tx.window_visible() || slides::presenting(s);
    let state = &mut s.ext.motion;
    let Some(clock) = &mut state.clock else {
        return (rest, number(revision, 0));
    };
    let of = (revision, clock.elapsed);
    // One picture is finished before the next begins. When drawing can't keep up, some are left
    // out and the time stays right.
    let keep = |frame: &&Frame| {
        let is_early = busy || is_unseen || now - frame.made < TICK / 2.;
        frame.of == of || (clock.running && is_early)
    };
    let kept = clock.frame.as_ref().filter(keep);
    if clock.running && !is_unseen {
        let last = kept.map_or(now, |frame| frame.made);
        tx.wake_at_key(NEXT, (last + TICK).max(now + TICK / 2.));
    }
    if let Some(frame) = kept {
        return (frame.scene.clone(), frame.number);
    }
    state.count += 1;
    let frame = Frame {
        scene: Arc::new(rest.at(clock.elapsed)),
        of,
        number: number(revision, state.count),
        made: now,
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
    if s.at_home || prototype::posing::current(s).is_some() || !s.shown().scene.has_motion() {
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
    let play = play.help_keys(action.caps());
    let bar = surface(row().key("motion"))
        .h(38.)
        .pl(8.)
        .pr(if started { 8. } else { 14. })
        .gap(6.)
        .items_center()
        .role("toolbar")
        .label(t("Motion"))
        .child(play)
        .child(text(t("Motion")).font(k.ty.ui_medium).color(k.c.text_base))
        .children(
            started
                .then(|| mini_action(&icons::STOP, "stop-motion"))
                .flatten(),
        );
    let [left, _, right, _] = s.insets();
    Some(
        row()
            .key("motion-place")
            .pin(Some(left), Some(panel_top()), Some(right), None)
            .justify_center()
            .child(bar),
    )
}
