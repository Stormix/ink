//! Tests of a prototype: recording what someone does in the player, repeating it after edits and
//! watching one that no longer works.

use std::{
    collections::{BTreeMap, BTreeSet},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
};

use crate::widgets::Button;
use ink_model::{
    Batch, CLICK, Command, DRAG, Document, Doing, Ending, HOVER, Kind, Node, PRESS, Point,
    Recorded, Scalar,
};
use ink_scene::play::{self, Miss, Problem, Session, Verdict, View, words};
use rune::{El, Tx, col, el, row, text};
use rune_kit::{ButtonVariant, ControlSize};
use serde_json::{Map, Value, json};

use super::{
    PLAY,
    inspect::{button, text_box},
    player::{self, Player},
};
use crate::{
    icons,
    inspector::note,
    link::guard,
    settings::{t, tf, tn},
    state::{HUMAN, Ink, Notice, patch},
    theme::{ink, kit},
    widgets::{dot, mini},
};

/// Seconds without an edit before the tests run.
const SETTLED: f64 = 0.6;
/// Seconds between the steps of a test someone watches.
const PACE: f64 = 0.7;
/// Seconds between the pointer reaching a layer and clicking it.
const AIM: f64 = 0.3;
/// The longest that waiting takes while someone watches, in milliseconds.
const PATIENCE: f32 = 1_500.;
/// Seconds that the player says how a watched test went.
const VERDICT: f64 = 60.;
/// Waits are whole multiples of this many milliseconds.
const GRAIN: f32 = 100.;
/// The longest that one step can wait.
const LONGEST_WAIT: f32 = 60_000.;
/// Recording ends here by itself, a little under what a test can hold.
const MOST: usize = 450;
/// Layers to hover one after the other to get to one that is clicked.
const MOST_HOVERS: usize = 8;
/// Characters in a name.
const NAME: usize = 80;

// Recording

/// What someone has done since they started recording.
pub struct Tape {
    start: String,
    taken: Vec<Taken>,
    gap: Gap,
    held: Option<Held>,
    /// The latest typing began in a field that held a number.
    from_number: bool,
}

/// Time between two steps.
#[derive(Default)]
struct Gap {
    ms: f32,
    /// A delay ended in it, or in a later one that it is part of.
    counts: bool,
    /// A delay ended in it.
    ended: bool,
}

struct Taken {
    before: Gap,
    /// The screen it happened on.
    screen: String,
    step: Recorded,
}

/// The layer under the pointer when it was pressed.
struct Held {
    layer: String,
    clicks: bool,
    /// What the pointer has to be over before, from the outside in.
    way: Vec<String>,
}

fn did(doing: Doing) -> Recorded {
    Recorded {
        doing,
        to: None,
        text: None,
        key: None,
        ms: None,
        by: None,
    }
}

fn did_to(doing: Doing, layer: &str) -> Recorded {
    Recorded {
        to: Some(layer.into()),
        ..did(doing)
    }
}

fn did_key(key: &str) -> Recorded {
    Recorded {
        key: Some(key.into()),
        ..did(Doing::Key)
    }
}

impl Gap {
    /// The steps that let it pass. `owed` is what those before left out. Only a gap that a delay
    /// ended in is rounded up, or a delay would end before more and more of the steps around it.
    fn waits(&self, owed: &mut f32) -> Vec<Recorded> {
        let ms = if self.counts { self.ms + *owed } else { 0. };
        let parts = ms / GRAIN;
        let parts = if self.ended {
            parts.ceil()
        } else {
            parts.floor()
        };
        let mut left = parts * GRAIN;
        *owed = (ms - left).max(0.);
        let mut waits = vec![];
        while left > 0. {
            let ms = left.min(LONGEST_WAIT);
            waits.push(Recorded {
                ms: Some(ms),
                ..did(Doing::Wait)
            });
            left -= ms;
        }
        waits
    }
}

impl Tape {
    fn new(start: &str) -> Self {
        Self {
            start: start.into(),
            taken: vec![],
            gap: Gap::default(),
            held: None,
            from_number: false,
        }
    }

    fn take(&mut self, screen: &str, step: Recorded) {
        self.taken.push(Taken {
            before: std::mem::take(&mut self.gap),
            screen: screen.into(),
            step,
        });
    }

    /// Typing goes on in the step that began it, unless each letter does something (`reacts`) or
    /// the field no longer holds a number, because the text alone would then have another result.
    fn fill(&mut self, screen: &str, layer: &str, text: &str, from_number: bool, reacts: bool) {
        let on = |last: &&mut Taken| {
            last.step.doing == Doing::Fill
                && last.step.to.as_deref() == Some(layer)
                && last.screen == screen
        };
        if let Some(last) = self.taken.last_mut().filter(on)
            && !self.gap.counts
            && !reacts
            && self.from_number == from_number
        {
            last.step.text = Some(text.into());
            return;
        }
        let step = Recorded {
            text: Some(text.into()),
            ..did_to(Doing::Fill, layer)
        };
        self.from_number = from_number;
        self.take(screen, step);
    }

    /// Time went by on a screen, and a delay may have ended.
    fn pass(&mut self, screen: &str, ms: f32, ended: bool) {
        self.gap.ms += ms;
        if ended {
            self.gap.ended = true;
            self.gap.counts = true;
            // It can have begun before earlier steps on the same screen.
            let mut taken = self.taken.iter_mut().rev();
            while let Some(taken) = taken.next().filter(|taken| taken.screen == screen) {
                taken.before.counts = true;
            }
        }
    }

    /// The most steps it can turn into. Any time can still count once a delay ends.
    fn most(&self) -> usize {
        let waits = |gap: &Gap| (gap.ms / LONGEST_WAIT).ceil() as usize;
        let steps = self.taken.iter().map(|taken| waits(&taken.before) + 1);
        steps.sum::<usize>() + waits(&self.gap)
    }

    fn steps(self) -> Vec<Recorded> {
        let mut steps = vec![];
        let mut owed = 0.;
        for taken in self.taken {
            steps.extend(taken.before.waits(&mut owed));
            steps.push(taken.step);
        }
        steps.extend(self.gap.waits(&mut owed));
        steps
    }
}

/// Whether the player records.
pub fn is_on(player: &Player) -> bool {
    player.tape.is_some()
}

/// Starts over from the start screen and records from there on.
pub fn record(s: &mut Ink, tx: &mut Tx) {
    let now = tx.clock();
    let Some(player) = &mut s.ext.prototype.player else {
        return;
    };
    let start = player.session.start().to_owned();
    let document = &player.document;
    if !document.nodes.contains_key(&start) || !document.roots.contains(&start) {
        let message = "A test has to start on a frame that is directly on the canvas";
        player.say(t(message), now);
        return;
    }
    player.session.restart();
    player.forget();
    player.as_drawn();
    player.pointer = None;
    player.tape = Some(Tape::new(&start));
}

/// Starts over, and so does what is being recorded.
pub fn restart(player: &mut Player) {
    let tape = player
        .tape
        .is_some()
        .then(|| Tape::new(player.session.start()));
    if player.watch.is_some() {
        player.pointer = None;
    }
    player.session.restart();
    player.forget();
    player.tape = tape;
}

fn stop(s: &mut Ink, tx: &mut Tx) {
    let now = tx.clock();
    let Some(player) = &mut s.ext.prototype.player else {
        return;
    };
    let Some(tape) = player.tape.take() else {
        return;
    };
    let start = tape.start.clone();
    let steps = tape.steps();
    if steps.is_empty() {
        player.say(t("Nothing was recorded, so there is no test to save"), now);
        return;
    }
    player.settle(now);
    let ends = ending(player);
    let mut name = String::new();
    let saved = edit(s, &start, "Record test", |tests| {
        let mut names = (1..).map(|count: usize| tf("Test {0}", &[&count.to_string()]));
        name = names
            .find(|name| !tests.contains_key(name))
            .unwrap_or_default();
        tests.insert(name.clone(), json!({ "steps": steps, "ends": ends }));
    });
    if !saved {
        let message = if s.full().nodes.contains_key(&start) {
            "The test couldn’t be saved"
        } else {
            "The test couldn’t be saved because the screen it starts on was deleted"
        };
        if let Some(player) = &mut s.ext.prototype.player {
            player.say(t(message), now);
        }
        return;
    }
    // It worked just now, so it is news if it doesn't repeat.
    let known = s.ext.prototype.tests.tabs.entry(s.tab_id).or_default();
    known.passed.insert((start, name.clone()));
    if let Some(player) = &mut s.ext.prototype.player {
        player.say(tf("Saved as {0}", &[&name]), now);
    }
}

/// Ends a recording that nobody stopped, because the player closes or opens something else.
pub fn discard(s: &mut Ink) {
    let player = s.ext.prototype.player.as_mut();
    let tape = player.and_then(|player| player.tape.take());
    if tape.is_some_and(|tape| !tape.steps().is_empty()) {
        s.say(
            t("The recording was not saved"),
            t("Choose Stop in the player to save one as a test"),
        );
    }
}

/// The screen it is on and the values that can be seen from there.
fn ending(player: &Player) -> Ending {
    let screen = player.session.screen();
    let mut values = BTreeMap::new();
    if let Some(view) = &player.view {
        for (owner, own) in player.session.values(&player.document, view) {
            for (name, value) in own {
                let seen = view.value(&player.document, screen, &name);
                if seen.is_some_and(|((from, _), _)| from == owner) {
                    values.insert(name, value);
                }
            }
        }
    }
    Ending {
        to: screen.into(),
        values,
    }
}

/// Frames on top that stay until something closes them.
fn open_frames(session: &Session) -> usize {
    let sheets = session.shot().sheets;
    sheets.iter().filter(|sheet| !sheet.held).count()
}

/// What the pointer has to be over before a layer can be reached, from the outside in: what
/// opened the menu it is in, or the card that only shows it then. `session` and `view` are from
/// before the layer was pressed.
fn way_to(player: &Player, mut session: Session, view: &View, layer: &str) -> Vec<String> {
    let shot = view.shot();
    session.lift();
    let rest = session.shot();
    if rest == *shot {
        return vec![];
    }
    let Ok(rest) = View::new(&player.document, &player.scene, rest) else {
        return vec![];
    };
    let opener = |id: &str| {
        let mut sheets = shot.sheets.iter();
        let sheet = sheets.find(|sheet| sheet.held && sheet.overlay.to == id)?;
        sheet.opener.clone()
    };
    let turns = |id: &str| {
        let look = shot.looks.get(id);
        look.is_some_and(|look| look.held.is_some())
            || shot.states.iter().any(|(on, _)| on == id)
            || shot.active.contains(&(id.to_owned(), HOVER.to_owned()))
    };
    let mut way = vec![];
    let mut to = layer.to_owned();
    while way.len() < MOST_HOVERS && rest.place_on(&to, &[]).is_err() {
        let around = |id: &str| view.item(view.item(id)?.parent.as_deref()?);
        let mut around = std::iter::successors(view.item(&to), |item| around(&item.node.id));
        let next = around.find_map(|item| {
            let id = &item.node.id;
            opener(id).or_else(|| (*id != to && turns(id)).then(|| id.clone()))
        });
        let Some(next) = next else {
            break;
        };
        way.push(next.clone());
        to = next;
    }
    way.reverse();
    way
}

// What the player does goes through these, whoever does it.

pub fn press(player: &mut Player, at: [f32; 2], now: f64) {
    player.settle(now);
    let screen = player.session.screen().to_owned();
    let target = player.view.clone().zip(player.point(at));
    let target = target.and_then(|(view, point)| view.met(point, &[CLICK]));
    let before = player.tape.as_ref().map(|_| player.session.clone());
    let before = before.zip(player.view.clone());
    let mut closed = 0;
    player.act(at, now, |session, stage, point| {
        let open = open_frames(session);
        let step = session.press(stage, point);
        closed = open.saturating_sub(open_frames(session));
        step
    });
    let pressed = player.session.is_pressed();
    let held = before.filter(|_| pressed).and_then(|(session, view)| {
        let clicks = target.is_some();
        let layer = target.or_else(|| player.outcome.layer.clone())?;
        let way = way_to(player, session, &view, &layer);
        Some(Held { layer, clicks, way })
    });
    let Some(tape) = &mut player.tape else {
        return;
    };
    tape.held = held;
    if pressed {
        return;
    }
    // It can stop at a frame that was open below, so the test says how many it closed.
    for _ in 0..closed {
        tape.take(&screen, did(Doing::Outside));
    }
}

/// Returns a web address to open.
pub fn release(player: &mut Player, at: [f32; 2], now: f64) -> Option<String> {
    let screen = player.session.screen().to_owned();
    let address = player.act(at, now, Session::release);
    let Some(tape) = &mut player.tape else {
        return address;
    };
    if let Some(dragged) = player.outcome.dragged.clone() {
        for layer in tape.held.take().into_iter().flat_map(|held| held.way) {
            tape.take(&screen, did_to(Doing::Hover, &layer));
        }
        let step = Recorded {
            by: Some(dragged.by),
            ..did_to(Doing::Drag, &dragged.layer)
        };
        tape.take(&screen, step);
        return address;
    }
    let held = tape.held.take().filter(|held| {
        let own = Some(held.layer.as_str());
        let layer = player.outcome.layer.as_deref();
        player.outcome.problem.is_none() && (layer == own || player.session.focus() == own)
    });
    let Some(held) = held else {
        return address;
    };
    for layer in &held.way {
        tape.take(&screen, did_to(Doing::Hover, layer));
    }
    if held.clicks {
        tape.take(&screen, did_to(Doing::Click, &held.layer));
    } else {
        tape.take(&screen, did_to(Doing::Press, &held.layer));
        tape.take(&screen, did(Doing::Release));
    }
    address
}

pub fn fill(player: &mut Player, layer: &str, text: &str, now: f64) {
    let screen = player.session.screen().to_owned();
    let held = player.view.as_ref().and_then(|view| {
        let input = view.node(layer)?.design.input()?;
        Some(view.value(&player.document, layer, &input.value)?.1)
    });
    let from_number = matches!(held, Some(Scalar::Number(_)));
    player.act([0.; 2], now, |session, stage, _| {
        session.fill(stage, layer, text)
    });
    if let Some(tape) = &mut player.tape
        && player.outcome.problem.is_none()
    {
        let reacts = player.outcome.layer.is_some();
        tape.fill(&screen, layer, text, from_number, reacts);
    }
}

pub fn key(player: &mut Player, name: &str, now: f64) {
    let screen = player.session.screen().to_owned();
    player.act([0.; 2], now, |session, stage, _| session.key(stage, name));
    if let Some(tape) = &mut player.tape
        && player.outcome.problem.is_none()
        && player.outcome.layer.is_some()
    {
        tape.take(&screen, did_key(name));
    }
}

/// Closes what is on top, as Escape does. False when nothing is.
pub fn dismiss(player: &mut Player, now: f64) -> bool {
    let from = player.session.shot();
    let Some(step) = player.session.dismiss() else {
        return false;
    };
    if let Some(tape) = &mut player.tape {
        tape.take(&from.screen, did_key("Escape"));
    }
    player.follow(step, from, now);
    true
}

pub fn back(player: &mut Player, now: f64) -> Result<(), Problem> {
    let scene = player.scene.clone();
    player.hush();
    let from = player.session.shot();
    let step = player.session.back(&scene);
    let problem = step.problem.clone();
    if let Some(tape) = player.tape.as_mut().filter(|_| step.moved.is_some()) {
        tape.take(&from.screen, did(Doing::Back));
    }
    player.follow(step, from, now);
    problem.map_or(Ok(()), Err)
}

/// The milliseconds that delays may run for, when `ms` went by. A test only waits where it says so.
pub fn time(player: &mut Player, ms: f32) -> f32 {
    let still = player.running.is_none();
    let Some(watch) = &mut player.watch else {
        return ms;
    };
    if !still {
        return 0.;
    }
    let part = (ms * watch.speed).min(watch.wait);
    watch.wait -= part;
    part
}

/// Time went by on a screen, except for what is `left`.
pub fn passed(player: &mut Player, screen: &str, ms: f32, left: f32, ended: bool) {
    if let Some(tape) = &mut player.tape {
        tape.pass(screen, ms - left, ended);
    }
    if let Some(watch) = &mut player.watch {
        watch.wait += left;
    }
}

/// The dot, the word and the button that show while the player records.
pub fn badge() -> [El; 3] {
    let k = kit();
    [
        el().pl(6.).child(dot(k.c.danger.icon, 7.)),
        text(t("Recording"))
            .font(k.ty.ui_medium)
            .color(k.c.text_base)
            .px(4.)
            .grow(1.)
            .min_w(0.)
            .truncate(),
        Button::new(t("Stop"))
            .variant(ButtonVariant::Neutral)
            .control_size(ControlSize::Small)
            .on_press(|s: &mut Ink, tx: &mut Tx| {
                if s.finish_drafts() {
                    stop(s, tx);
                }
                player::keep_focus(tx);
            })
            .build(&k)
            .key("player-stop"),
    ]
}

// The tests of a frame

/// Changes the tests of a frame in one undo step. False when that failed.
fn edit(
    s: &mut Ink,
    start: &str,
    label: &str,
    change: impl FnOnce(&mut Map<String, Value>),
) -> bool {
    if !s.finish_drafts() {
        return false;
    }
    // An agent's edit since the last frame would make one on another page fail.
    if s.owner.revision() != s.revision() {
        s.reload();
    }
    let Some(node) = s.full().nodes.get(start) else {
        return false;
    };
    let mut tests = node.own_tests().and_then(Value::as_object).cloned();
    let tests = tests.get_or_insert_default();
    change(tests);
    let tests = if tests.is_empty() {
        Value::Null
    } else {
        json!(tests)
    };
    let page = node.page_id.clone();
    let fields = patch([("design", json!({ "prototype": { "tests": tests } }))]);
    let master = node.master.clone().filter(|_| node.kind == Kind::Instance);
    let command = match master {
        Some(target) => Command::Override {
            id: start.into(),
            target,
            patch: fields,
        },
        None => Command::Update {
            id: start.into(),
            patch: fields,
        },
    };
    if page == s.page_id {
        return s.apply(label, vec![command]);
    }
    let batch = Batch {
        author: HUMAN.into(),
        request_id: uuid::Uuid::new_v4().to_string(),
        base_revision: s.revision(),
        label: label.into(),
        commands: vec![command],
    };
    s.apply_current(&page, batch, None)
}

fn rename(s: &mut Ink, start: &str, from: &str, typed: &str) {
    let to: String = typed.trim().chars().take(NAME).collect();
    let to = to.trim_end().to_owned();
    if to.is_empty() || to == from {
        return;
    }
    let node = s.full().nodes.get(start);
    let mut tests = node.and_then(Node::own_tests).into_iter();
    if tests.any(|tests| tests.get(&to).is_some()) {
        s.say(tf("There already is a test named {0}", &[&to]), "");
        return;
    }
    let renamed = edit(s, start, "Rename test", |tests| {
        if let Some(test) = tests.remove(from) {
            tests.insert(to.clone(), test);
        }
    });
    let known = s.ext.prototype.tests.tabs.get_mut(&s.tab_id);
    if let Some(known) = known.filter(|_| renamed)
        && known.passed.remove(&(start.into(), from.into()))
    {
        known.passed.insert((start.into(), to));
    }
}

/// The first letter in upper case, for a sentence that lost its beginning.
fn capital(text: &str) -> String {
    let mut letters = text.chars();
    letters.next().map_or(String::new(), |first| {
        first.to_uppercase().chain(letters).collect()
    })
}

/// How a test went, for a line under its name.
fn state(known: Option<&Known>, start: &str, name: &str) -> (String, bool) {
    let verdict = known.and_then(|known| known.verdict(start, name));
    match verdict {
        None => (t("Not repeated yet").into(), false),
        Some((verdict, _)) if verdict.passed => (t("Passed").into(), false),
        Some((_, words)) => {
            let rest = words.strip_prefix(name).unwrap_or(words);
            (capital(rest.trim_start()), true)
        }
    }
}

pub(super) fn ready(s: &Ink) -> crate::settings::ready::Ready {
    player::ready(s)?;
    if s.ext.prototype.player.as_ref().is_some_and(is_on) {
        return Err("Stop the current recording first");
    }
    Ok(())
}

/// The tests that start on a frame, for the inspector.
pub fn controls(s: &Ink, id: &str) -> Vec<El> {
    let Some(node) = s.full().nodes.get(id) else {
        return vec![];
    };
    let tests = node.own_recordings();
    let action = crate::settings::Action::find("record-test").unwrap();
    let label = if tests.is_empty() {
        action.title
    } else {
        "Record another test"
    };
    let available = play::shows(&s.committed().scene, id);
    let mut controls = vec![
        button(
            "prototype-record",
            label,
            |b| b.disabled(!available || ready(s).is_err()),
            move |s, tx| action.perform(s, tx),
        )
        .w_full(),
    ];
    if !available {
        controls.push(note("Show this frame and give it a size to record a test."));
    } else if tests.is_empty() {
        controls.push(note(
            "Ink replays your steps after each edit and flags failures.",
        ));
        return controls;
    }
    let k = kit();
    let known = s.ext.prototype.tests.tabs.get(&s.tab_id);
    let row_of = |name: &String| {
        let key = |part: &str| format!("prototype-test-{name}-{part}");
        let own = || (id.to_owned(), name.clone());
        let (start, before) = own();
        let named = text_box(s, key("name"), "Name", name, move |s, typed| {
            rename(s, &start, &before, typed);
        });
        let (start, watched) = own();
        let play = mini(key("watch"), &PLAY, "Watch", move |s, tx| {
            watch(s, tx, &start, &watched);
        });
        let (start, gone) = own();
        let remove = mini(key("remove"), &icons::CLOSE, "Remove test", move |s, _| {
            edit(s, &start, "Remove test", |tests| {
                tests.remove(&gone);
            });
        });
        let (state, failed) = state(known, id, name);
        let color = if failed {
            k.c.danger.fg
        } else {
            k.c.text_muted
        };
        let head = row().w_full().gap(6.).items_center();
        col()
            .key(key("row"))
            .w_full()
            .gap(4.)
            .child(head.child(named).child(play).child(remove))
            .child(text(state).font(k.ty.small).color(color).wrap())
    };
    controls.extend(tests.keys().map(row_of));
    controls
}

// Repeating them after edits

/// A test, by the frame it starts from and its name.
type Test = (String, String);

/// What is known about the tests of every open design.
#[derive(Default)]
pub struct Tests {
    tabs: BTreeMap<u64, Known>,
    /// They are being repeated. One run at a time is enough, since only the newest edit matters.
    running: Option<Repeating>,
}

struct Repeating {
    tab: u64,
    revision: u64,
    /// Nobody needs the result any more.
    stale: Arc<AtomicBool>,
}

#[derive(Default)]
struct Known {
    /// The latest revision and when it came.
    revision: Option<u64>,
    since: f64,
    /// The revision the verdicts are about.
    judged: Option<u64>,
    /// Every verdict, in words as well.
    verdicts: Vec<(Verdict, String)>,
    /// Tests that worked the last time.
    passed: BTreeSet<Test>,
    /// Tests that stopped working and that nobody was told about.
    news: Vec<Test>,
}

impl Known {
    fn verdict(&self, start: &str, name: &str) -> Option<&(Verdict, String)> {
        let mut verdicts = self.verdicts.iter();
        verdicts.find(|(verdict, _)| verdict.start == start && verdict.name == name)
    }

    /// The step at which a test fails, if it is one of them, with why.
    fn failure(&self, start: &str, name: &str) -> Option<(Option<usize>, String)> {
        let verdict = self.verdict(start, name);
        let (verdict, words) = verdict.filter(|(verdict, _)| !verdict.passed)?;
        Some((verdict.step, words.clone()))
    }

    fn fails(&self, (start, name): &Test) -> bool {
        let verdict = self.verdict(start, name);
        verdict.is_some_and(|(verdict, _)| !verdict.passed)
    }

    fn judge(&mut self, revision: u64, verdicts: Vec<(Verdict, String)>) {
        self.judged = Some(revision);
        self.verdicts = verdicts;
        let mut passed = BTreeSet::new();
        for (verdict, _) in &self.verdicts {
            let test = (verdict.start.clone(), verdict.name.clone());
            if verdict.passed {
                passed.insert(test);
            } else if self.passed.contains(&test) {
                self.news.push(test);
            }
        }
        self.passed = passed;
        let news = std::mem::take(&mut self.news);
        self.news = news.into_iter().filter(|test| self.fails(test)).collect();
    }
}

fn has_tests(document: &Document) -> bool {
    let mut roots = document.roots.iter();
    roots.any(|id| {
        let node = document.nodes.get(id);
        node.is_some_and(|node| node.own_tests().is_some())
    })
}

/// Repeats the tests once the design has not changed for a moment.
fn repeat(s: &mut Ink, now: f64, tx: &mut Tx) {
    let (tab, revision) = (s.tab_id, s.owner.revision());
    let tests = &mut s.ext.prototype.tests;
    let known = tests.tabs.entry(tab).or_default();
    if known.revision != Some(revision) {
        known.revision = Some(revision);
        known.since = now;
    }
    if let Some(running) = &tests.running {
        if (running.tab, running.revision) != (tab, revision) {
            running.stale.store(true, Ordering::Relaxed);
        }
        return;
    }
    if known.judged == Some(revision) {
        return;
    }
    let due = known.since + SETTLED;
    if now < due {
        tx.wake_at(due);
        return;
    }
    let snapshot = s.owner.snapshot();
    if !has_tests(&snapshot.document) {
        known.judge(revision, vec![]);
        return;
    }
    let stale = Arc::new(AtomicBool::new(false));
    tests.running = Some(Repeating {
        tab,
        revision: snapshot.document.revision,
        stale: stale.clone(),
    });
    s.link.run(
        move || {
            let (document, scene) = (snapshot.document, snapshot.scene);
            let verdicts = guard(|| {
                let mut told = vec![];
                for (start, name, test) in play::recorded(&document) {
                    if stale.load(Ordering::Relaxed) {
                        return Ok(None);
                    }
                    let verdict = play::replay(&document, &scene, start, &name, &test);
                    let words = words(&verdict, &document);
                    told.push((verdict, words));
                }
                Ok(Some(told))
            });
            (document.revision, verdicts)
        },
        move |s, (revision, verdicts), _| {
            let tests = &mut s.ext.prototype.tests;
            tests.running = None;
            let known = tests.tabs.entry(tab).or_default();
            match verdicts {
                Ok(Some(verdicts)) if known.revision == Some(revision) => {
                    known.judge(revision, verdicts);
                }
                // Another edit came meanwhile, and the tests run again.
                Ok(_) => {}
                Err(_) => known.judged = Some(revision),
            }
        },
    );
}

/// A title and what is under it.
fn told(verdict: &Verdict, words: &str) -> (String, String) {
    let name = verdict.name.as_str();
    let (title, start) = match (verdict.step, &verdict.problem) {
        (Some(step), _) => {
            let title = tf("{0} failed at step {1}", &[name, &(step + 1).to_string()]);
            (title.clone(), format!("{title}: "))
        }
        (None, Some(_)) => {
            let title = tf("{0} can’t start", &[name]);
            (title.clone(), format!("{title}: "))
        }
        (None, None) => (tf("{0} failed at the end", &[name]), format!("{name} ")),
    };
    let Some(rest) = words.strip_prefix(&start) else {
        return (title, words.into());
    };
    let detail = if verdict.miss.is_some() {
        format!("It {rest}")
    } else {
        capital(rest)
    };
    (title, detail)
}

/// Says that tests stopped working, and takes that back once they work again. True when it did.
fn tell(s: &mut Ink) -> bool {
    let Some(known) = s.ext.prototype.tests.tabs.get_mut(&s.tab_id) else {
        return false;
    };
    let watched = s.notice.as_ref().and_then(|notice| notice.watch.as_ref());
    let mut changed = false;
    if watched.is_some_and(|test| !known.fails(test)) {
        s.notice = None;
        changed = true;
    }
    // Something that needs an answer stays until it has one.
    let is_free =
        |notice: &Notice| !notice.error && notice.retry.is_none() && notice.import.is_none();
    if known.news.is_empty() || !s.notice.as_ref().is_none_or(is_free) {
        return changed;
    }
    let news = std::mem::take(&mut known.news);
    let Some((verdict, words)) = news
        .first()
        .and_then(|(start, name)| known.verdict(start, name))
    else {
        return changed;
    };
    let (title, mut detail) = told(verdict, words);
    if news.len() > 1 {
        let more = tn(
            news.len() - 1,
            "{0} more test failed",
            "{0} more tests failed",
        );
        detail = format!("{detail}. {more}");
    }
    s.say(title, detail);
    if let Some(notice) = &mut s.notice {
        notice.watch = news.into_iter().next();
    }
    true
}

pub fn poll(s: &mut Ink, now: f64, tx: &mut Tx) -> bool {
    if s.at_home {
        return false;
    }
    let full = s.ext.prototype.player.as_ref().is_some_and(|player| {
        let tape = player.tape.as_ref();
        tape.is_some_and(|tape| tape.most() >= MOST)
    });
    if full {
        stop(s, tx);
    }
    let changed = go_on(s, now, tx);
    repeat(s, now, tx);
    changed | tell(s) | full
}

// Watching one

/// A test that is being played for someone.
pub struct Watch {
    start: String,
    name: String,
    steps: Vec<Recorded>,
    ends: Ending,
    /// The place of the next step.
    at: usize,
    /// The pointer is on the layer of the next step already.
    aimed: bool,
    /// The revision it plays, because an edit can move that layer away.
    revision: u64,
    /// When to go on.
    next: f64,
    /// Milliseconds of the prototype's time that still have to pass, and how fast they do.
    wait: f32,
    speed: f32,
    /// The step that fails, with why.
    fails: Option<(Option<usize>, String)>,
}

/// Opens the player and plays a test in it.
pub fn watch(s: &mut Ink, tx: &mut Tx, start: &str, name: &str) {
    if !s.finish_drafts() {
        return;
    }
    let node = s.full().nodes.get(start);
    let Some(test) = node.and_then(|node| node.own_recordings().remove(name)) else {
        s.say(t("This test was removed"), "");
        return;
    };
    s.notice.take_if(|notice| notice.watch.is_some());
    let revision = s.owner.revision();
    let known = s.ext.prototype.tests.tabs.get(&s.tab_id);
    let known = known.filter(|known| known.judged == Some(revision));
    let fails = known.and_then(|known| known.failure(start, name));
    let snapshot = s.owner.snapshot();
    player::open(s, start, tx, snapshot);
    let Some(player) = &mut s.ext.prototype.player else {
        return;
    };
    player.as_drawn();
    player.pointer = None;
    player.watch = Some(Watch {
        start: start.into(),
        name: name.into(),
        steps: test.steps,
        ends: test.ends,
        at: 0,
        aimed: false,
        revision,
        next: tx.clock() + PACE,
        wait: 0.,
        speed: 1.,
        fails,
    });
}

/// Someone takes over from a test they watched. False when there was none.
pub fn interrupt(s: &mut Ink) -> bool {
    let Some(player) = &mut s.ext.prototype.player else {
        return false;
    };
    let was_on = player.watch.take().is_some();
    if was_on {
        player.session.cancel();
        player.pointer = None;
    }
    was_on
}

/// What the header says while a test plays.
pub fn title(player: &Player) -> Option<String> {
    let watch = player.watch.as_ref()?;
    let count = watch.steps.len();
    let at = (watch.at + 1).min(count);
    let name = watch.name.as_str();
    Some(tf(
        "{0}, step {1} of {2}",
        &[name, &at.to_string(), &count.to_string()],
    ))
}

/// Where the test has its pointer.
pub fn pointer(player: &Player) -> Option<El> {
    let [x, y] = player.watch.as_ref().and(player.pointer)?;
    let ink = ink();
    Some(
        el().key("player-pointer")
            .absolute(x - 9., y - 9.)
            .size(18., 18.)
            .fill(ink.selection.alpha(0.3))
            .border(1.5, ink.selection)
            .outline(1., 0., crate::theme::opposite(ink.selection)),
    )
}

/// Does the next step of the test that plays, once it is time. True when it did.
fn go_on(s: &mut Ink, now: f64, tx: &mut Tx) -> bool {
    let Some(player) = &mut s.ext.prototype.player else {
        return false;
    };
    let Some(mut watch) = player.watch.take() else {
        return false;
    };
    if player.running.is_some() || player.session.is_moving() || watch.wait > 0. {
        watch.next = watch.next.max(now + AIM);
        player.watch = Some(watch);
        // A wait only goes on when the player is asked again.
        tx.wake_at(now + 0.05);
        return false;
    }
    if now < watch.next {
        tx.wake_at(watch.next);
        player.watch = Some(watch);
        return false;
    }
    let revision = player.document.revision;
    if watch.revision != revision {
        watch.revision = revision;
        watch.aimed = false;
    }
    // Someone can repair it meanwhile, or break it.
    let known = s.ext.prototype.tests.tabs.get(&s.tab_id);
    if let Some(known) = known.filter(|known| known.judged == Some(revision)) {
        watch.fails = known.failure(&watch.start, &watch.name);
    }
    player.hush();
    let message = match watch.go_on(player, now) {
        Ok(true) => {
            // The player already had its turn in this frame, and has to show what the step began.
            tx.wake_at(now);
            player.watch = Some(watch);
            return true;
        }
        Ok(false) => watch.ended(player),
        Err(problem) => watch.failed(player, Some(problem), None),
    };
    player.pointer = None;
    player.message = Some((message, now + VERDICT));
    tx.wake_at(now);
    true
}

impl Watch {
    /// Gets ready for the next step or does it. False after the last one.
    fn go_on(&mut self, player: &mut Player, now: f64) -> Result<bool, Problem> {
        let Some(step) = self.steps.get(self.at).cloned() else {
            return Ok(false);
        };
        if !self.aimed && aim(player, &step, now)? {
            self.aimed = true;
            self.next = now + AIM;
            return Ok(true);
        }
        if let Some(ms) = step.ms.filter(|_| step.doing == Doing::Wait) {
            self.wait = ms;
            self.speed = (ms / PATIENCE).max(1.);
        } else {
            perform(player, &step, now)?;
        }
        // The next screen meets no pointer until a step brings it there.
        if player.outcome.moved.is_some() {
            player.pointer = None;
        }
        // The player can have scrolled to a layer that is out of reach on the whole screen.
        if matches!(&self.fails, Some((Some(at), _)) if *at == self.at) {
            return Ok(false);
        }
        self.aimed = false;
        self.at += 1;
        self.next = now + PACE - if step.to.is_some() { AIM } else { 0. };
        Ok(true)
    }

    fn failed(&self, player: &Player, problem: Option<Problem>, miss: Option<Miss>) -> String {
        if let Some((at, words)) = &self.fails
            && at.is_none_or(|at| at == self.at)
        {
            return words.clone();
        }
        let verdict = Verdict {
            start: self.start.clone(),
            name: self.name.clone(),
            passed: false,
            step: problem.is_some().then_some(self.at),
            problem,
            miss,
        };
        words(&verdict, &player.document)
    }

    /// What to say after the last step.
    fn ended(&self, player: &Player) -> String {
        if self.fails.is_some() {
            return self.failed(player, None, None);
        }
        let ends = ending(player);
        if ends.to != self.ends.to {
            let miss = Miss::Screen {
                wanted: self.ends.to.clone(),
                got: ends.to,
            };
            return self.failed(player, None, Some(miss));
        }
        let read = |name: &str| {
            let view = player.view.as_ref()?;
            Some(view.value(&player.document, &ends.to, name)?.1)
        };
        let mut wanted = self.ends.values.iter();
        let miss = wanted.find_map(|(name, wanted)| {
            let got = read(name);
            (got.as_ref() != Some(wanted)).then(|| Miss::Value {
                value: name.clone(),
                wanted: wanted.clone(),
                got,
            })
        });
        match miss {
            Some(miss) => self.failed(player, None, Some(miss)),
            None => tf("{0} passed", &[&self.name]),
        }
    }
}

fn outcome(player: &Player) -> Result<(), Problem> {
    player.outcome.problem.clone().map_or(Ok(()), Err)
}

/// Brings the pointer to the layer of a step. False when the step needs no pointer.
fn aim(player: &mut Player, step: &Recorded, now: f64) -> Result<bool, Problem> {
    let triggers: &[&str] = match step.doing {
        Doing::Click => &[CLICK],
        Doing::Hover => &[HOVER],
        Doing::Press => &[PRESS, CLICK],
        Doing::Drag => &[DRAG],
        Doing::Fill => &[],
        _ => return Ok(false),
    };
    let layer = step.to.as_deref().ok_or(Problem::Elsewhere)?;
    let mut scrolled = false;
    for _ in 0..5 {
        player.settle(now);
        let view = player.view.clone().ok_or(Problem::Elsewhere)?;
        let point = match view.place_on(layer, triggers) {
            Ok(point) => point,
            // Like the test itself, which leaves scrolling out.
            Err(Problem::NeedsScroll { .. } | Problem::OutOfView | Problem::Covered { .. })
                if !scrolled =>
            {
                scrolled = true;
                player.act([0.; 2], now, |session, stage, _| {
                    session.reveal(stage, layer)
                });
                continue;
            }
            // What the last step hovers can be in the way.
            Err(_) if player.pointer.is_some() => {
                player.track(None, now);
                continue;
            }
            // Typing needs no way to the layer.
            Err(_) if step.doing == Doing::Fill => return Ok(false),
            Err(problem) => return Err(problem),
        };
        if step.doing == Doing::Fill {
            return Ok(true);
        }
        let wanted = view.met(point, triggers);
        let at = on_stage(player, point).ok_or(Problem::Elsewhere)?;
        player.track(Some(at), now);
        player.settle(now);
        let met = player
            .view
            .as_ref()
            .and_then(|view| view.met(point, triggers));
        if met == wanted || step.doing == Doing::Hover {
            return Ok(true);
        }
    }
    Err(Problem::Restless)
}

/// Where a point of the current screen is on the stage.
fn on_stage(player: &Player, point: Point) -> Option<[f32; 2]> {
    let slide = player.view.as_ref()?.slide();
    let size = [slide.width, slide.height];
    let ([x, y, ..], ratio) = (player.spot(size), player.ratio(size));
    Some([x + point.x * ratio, y + point.y * ratio])
}

/// Does a step the way the player does it for a person.
fn perform(player: &mut Player, step: &Recorded, now: f64) -> Result<(), Problem> {
    let at = || player.pointer.ok_or(Problem::NoInteraction);
    match step.doing {
        Doing::Click => {
            let at = at()?;
            press(player, at, now);
            if player.session.is_pressed() {
                release(player, at, now);
            }
            outcome(player)
        }
        Doing::Press => {
            let at = at()?;
            press(player, at, now);
            outcome(player)
        }
        Doing::Release => {
            let at = at()?;
            release(player, at, now);
            outcome(player)
        }
        Doing::Drag => {
            let at = at()?;
            let by = step.by.ok_or(Problem::NewerInk)?;
            press(player, at, now);
            player.act([0.; 2], now, |session, stage, _| session.drag(stage, by));
            outcome(player)?;
            let point = player.session.pointer().ok_or(Problem::NoInteraction)?;
            let to = on_stage(player, point).ok_or(Problem::Elsewhere)?;
            player.pointer = Some(to);
            release(player, to, now);
            outcome(player)
        }
        Doing::Leave => {
            player.track(None, now);
            Ok(())
        }
        Doing::Outside => {
            player.pointer = None;
            player.act([0.; 2], now, |session, stage, _| {
                session.press_outside(stage)
            });
            outcome(player)
        }
        Doing::Fill => {
            let layer = step.to.as_deref().ok_or(Problem::Elsewhere)?;
            fill(player, layer, step.text.as_deref().unwrap_or_default(), now);
            outcome(player)
        }
        Doing::Key => {
            let name = step.key.as_deref().ok_or(Problem::NoInteraction)?;
            key(player, name, now);
            let unused = player.outcome.problem == Some(Problem::NoInteraction);
            if unused && name == "Escape" && dismiss(player, now) {
                return Ok(());
            }
            outcome(player)
        }
        Doing::Back => back(player, now),
        Doing::Hover | Doing::Wait => Ok(()),
    }
}
