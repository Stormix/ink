//! Dictation into a chat draft. The window records for one draft at a time, also while the user
//! looks at another tab.

mod mic;
mod models;
mod polish;
mod view;

use std::{
    sync::{Arc, atomic::Ordering::Relaxed},
    thread,
    time::Duration,
};

use ink_voice::{
    Engine, Problem, Style,
    draft::Before,
    models::{Store, Transfer},
    words::Dictionary,
};
use rune::{Key, KeyEvent, LiveRegion, LiveShape, Mods, PhysicalKeyCode, Tx};

use crate::{
    canvas::Gesture,
    chat,
    settings::{self, Panel, Section, Shortcut, prefs, t},
    state::Ink,
    tabs,
    theme::kit,
};
use mic::Mic;
use polish::Polish;

pub use view::{button, card, indicator, notice, recorder};

/// Held this long, the shortcut stops the recording when it is let go.
const HOLD: f64 = 0.3;
const QUIET: f64 = 2.5;

#[derive(Default)]
pub struct State {
    engine: Option<Engine>,
    take: Option<Take>,
    setup: Setup,
    hold: Option<Hold>,
    meter: LiveShape,
    last: u64,
    /// The number on screen that counts up, in seconds or megabytes.
    shown: u64,
    /// The thread whose draft got its text without the AI cleanup that was asked for.
    unpolished: Option<u64>,
    /// Smart cleanup's model, when it comes after the speech model.
    fetching: Option<Arc<Transfer>>,
}

/// One recording and the draft it is for. The draft's thread keeps `id` too.
struct Take {
    id: u64,
    tab: u64,
    before: Before,
    stage: Stage,
    /// Sends the draft once the text is in it.
    send: bool,
}

enum Stage {
    Opening,
    Recording {
        mic: Mic,
        since: f64,
    },
    Transcribing,
    Polishing(Polish),
    /// Waits for the input method to finish a word in the draft.
    Placing {
        text: String,
        /// AI cleanup was asked for and failed.
        unpolished: bool,
    },
    Failed(Trouble),
    /// Nobody spoke. Goes away by itself.
    Quiet {
        until: f64,
    },
}

enum Trouble {
    Blocked,
    Missing,
    /// The microphone went away after this many seconds.
    Lost(u64),
    Start,
    Engine(Problem),
}

#[derive(Default)]
enum Setup {
    #[default]
    Hidden,
    Offer,
    Loading(Arc<Transfer>),
    Failed(String),
    Ready,
}

struct Hold {
    since: f64,
    /// Letting go now ends the recording.
    long: bool,
    key: Option<PhysicalKeyCode>,
}

impl Take {
    fn is_live(&self) -> bool {
        matches!(self.stage, Stage::Opening | Stage::Recording { .. })
    }

    fn is_busy(&self) -> bool {
        self.is_live()
            || matches!(
                self.stage,
                Stage::Transcribing | Stage::Polishing(_) | Stage::Placing { .. }
            )
    }

    /// Whether a failed recording can still become text.
    fn has_sound(&self) -> bool {
        matches!(
            self.stage,
            Stage::Failed(Trouble::Lost(_) | Trouble::Engine(Problem::Failed(_)))
        )
    }
}

fn store() -> Result<Store, String> {
    ink_owner::Library::default_root()
        .map(|root| Store::new(&root))
        .map_err(|error| format!("{error:#}"))
}

/// What the settings show of the speech model.
pub enum Status {
    Missing { total: u64 },
    Loading { done: u64, total: u64 },
    Failed(String),
    Here { bytes: u64 },
}

pub fn model(s: &Ink) -> Status {
    let store = match store() {
        Ok(store) => store,
        Err(error) => return Status::Failed(error),
    };
    let total = store.size();
    match &s.ext.voice.setup {
        Setup::Loading(transfer) => Status::Loading {
            done: transfer.done.load(Relaxed),
            total,
        },
        _ if store.is_ready() => Status::Here {
            bytes: store.kept(),
        },
        Setup::Failed(error) => Status::Failed(error.clone()),
        _ => Status::Missing { total },
    }
}

/// Whether smart cleanup has its model.
pub fn can_clean() -> bool {
    store().is_ok_and(|store| store.can_clean())
}

pub fn delete_model(s: &mut Ink) {
    turn_off(s);
    let delete = || {
        let store = store()?;
        // The worker that was just ended holds on to its files for a moment, and a download that
        // was just cancelled until the network answers.
        let mut tries = 0;
        loop {
            match store.delete() {
                Err(_) if tries < 150 => tries += 1,
                result => return result,
            }
            thread::sleep(Duration::from_millis(100));
        }
    };
    s.link.run(delete, |s, result: Result<(), String>, _| {
        if let Err(error) = result {
            s.fail(t("The speech model couldn’t be deleted"), error);
        }
    });
}

/// Ends everything that listens or keeps the model in memory.
pub fn turn_off(s: &mut Ink) {
    cancel(s);
    dismiss_setup(s);
    if let Some(transfer) = s.ext.voice.fetching.take() {
        transfer.cancelled.store(true, Relaxed);
    }
    s.ext.voice.engine = None;
}

pub fn toggle(s: &mut Ink, tx: &mut Tx) {
    if !prefs().voice {
        settings::open(s, Panel::Settings(Section::Voice), tx);
        return;
    }
    match &s.ext.voice.take {
        Some(take) if take.is_live() => finish(s, false, tx),
        Some(take) if take.is_busy() => {}
        // What was said is still there, and comes before anything new.
        Some(take) if take.has_sound() => retry(s, tx),
        _ => start(s, tx),
    }
}

fn start(s: &mut Ink, tx: &mut Tx) {
    if s.at_home || tabs::is_leaving(s) {
        return;
    }
    if !chat::composer_shown(s) || s.chat.current().is_none() {
        chat::compose(s, tx);
        if !chat::composer_shown(s) {
            chat::show(s);
        }
    }
    cancel(s);
    match store() {
        Ok(store) if store.is_ready() => {
            if s.ext.voice.engine.is_none() && !launch(s, &store) {
                return;
            }
        }
        Ok(_) => {
            if !matches!(s.ext.voice.setup, Setup::Loading(_)) {
                s.ext.voice.setup = Setup::Offer;
            }
            return;
        }
        Err(error) => {
            s.ext.voice.setup = Setup::Failed(error);
            return;
        }
    }
    let prefs = prefs();
    fetch_cleanup(s);
    let voice = &mut s.ext.voice;
    voice.setup = Setup::Hidden;
    voice.unpolished = None;
    voice.last += 1;
    voice.shown = 0;
    let id = voice.last;
    let Some(before) = s.chat.dictate(id) else {
        return;
    };
    let Some(engine) = &mut voice.engine else {
        return;
    };
    voice.take = Some(Take {
        id,
        tab: s.tab_id,
        before,
        stage: Stage::Opening,
        send: false,
    });
    let feed = engine.begin(Style {
        words: prefs.dictionary.clone(),
        tidy: prefs.cleanup,
    });
    let device = prefs.microphone.as_ref().map(|chosen| chosen.id.clone());
    let meter = mic::Meter::new(
        voice.meter.clone(),
        kit().c.text_accent,
        settings::reduced_motion(),
    );
    s.link.run(
        move || Mic::open(feed, meter, device),
        move |s, mic, tx| {
            let Some(take) = s.ext.voice.take.as_mut().filter(|take| take.id == id) else {
                return;
            };
            if !matches!(take.stage, Stage::Opening) {
                return;
            }
            match mic {
                Ok(mic) => {
                    take.stage = Stage::Recording {
                        mic,
                        since: tx.clock(),
                    };
                    tx.announce(t("Recording"), LiveRegion::Polite);
                }
                Err(trouble) => fail(s, trouble, tx),
            }
        },
    );
}

/// Gets smart cleanup's model when the speech model came without it.
fn fetch_cleanup(s: &mut Ink) {
    if !prefs().cleanup || s.ext.voice.fetching.is_some() {
        return;
    }
    if let Ok(store) = store()
        && !store.can_clean()
    {
        let transfer = Arc::new(Transfer::default());
        s.ext.voice.fetching = Some(transfer.clone());
        let ours = transfer.clone();
        // Without it only fillers are left out, so a problem can wait for the next recording.
        s.link.run(
            move || store.install(&models::Web, &transfer),
            move |s, _, _| {
                s.ext
                    .voice
                    .fetching
                    .take_if(|other| Arc::ptr_eq(other, &ours));
            },
        );
    }
}

fn launch(s: &mut Ink, store: &Store) -> bool {
    let link = s.link.clone();
    match Engine::new(store.files(), move || link.wake()) {
        Ok(engine) => {
            s.ext.voice.engine = Some(engine);
            true
        }
        Err(error) => {
            s.ext.voice.setup = Setup::Failed(error.to_string());
            false
        }
    }
}

/// Loads the model when a recording is likely to follow.
fn prepare(s: &mut Ink) {
    if s.ext.voice.engine.is_none()
        && let Ok(store) = store()
        && store.is_ready()
    {
        launch(s, &store);
    }
    if let Some(engine) = &s.ext.voice.engine {
        engine.prepare();
    }
}

fn finish(s: &mut Ink, send: bool, tx: &mut Tx) {
    if end(s, send) {
        tx.announce(t("Transcribing…"), LiveRegion::Polite);
    }
}

fn end(s: &mut Ink, send: bool) -> bool {
    let voice = &mut s.ext.voice;
    voice.hold = None;
    let (Some(take), Some(engine)) = (&mut voice.take, &voice.engine) else {
        return false;
    };
    take.send |= send;
    if !take.is_live() && !matches!(take.stage, Stage::Failed(Trouble::Lost(_))) {
        return false;
    }
    match std::mem::replace(&mut take.stage, Stage::Transcribing) {
        Stage::Recording { mic, .. } => mic.finish(),
        _ => engine.finish(),
    }
    true
}

fn retry(s: &mut Ink, tx: &mut Tx) {
    let voice = &mut s.ext.voice;
    match (&mut voice.take, &voice.engine) {
        (Some(take), Some(engine)) if matches!(take.stage, Stage::Failed(Trouble::Engine(_))) => {
            take.stage = Stage::Transcribing;
            // The recording may have been cut short by the problem.
            engine.finish();
            engine.retry();
        }
        (Some(take), _) if matches!(take.stage, Stage::Failed(Trouble::Lost(_))) => {
            finish(s, false, tx);
        }
        _ => start(s, tx),
    }
}

/// Discards the recording, or the message about it.
fn cancel(s: &mut Ink) {
    let voice = &mut s.ext.voice;
    voice.hold = None;
    let Some(take) = voice.take.take() else {
        return;
    };
    if let Some(engine) = &mut voice.engine {
        engine.cancel();
    }
    if let Some(chat) = tabs::chat_mut(s, take.tab) {
        chat.end_dictation(take.id);
    }
}

fn fail(s: &mut Ink, trouble: Trouble, tx: &mut Tx) {
    let voice = &mut s.ext.voice;
    voice.hold = None;
    let Some(take) = &mut voice.take else { return };
    // Only what the engine still has can be tried again.
    if let Some(engine) = &mut voice.engine
        && matches!(
            trouble,
            Trouble::Blocked | Trouble::Missing | Trouble::Start
        )
    {
        engine.cancel();
    }
    take.send = false;
    tx.announce(trouble.message(), LiveRegion::Assertive);
    take.stage = Stage::Failed(trouble);
}

impl Trouble {
    fn message(&self) -> &str {
        match self {
            Self::Blocked => t("Ink can’t use the microphone"),
            Self::Missing => t("No microphone found"),
            Self::Lost(_) => t("The microphone disconnected"),
            Self::Start => t("The microphone couldn’t start"),
            Self::Engine(Problem::Processor) => t("This processor can’t run voice input"),
            Self::Engine(Problem::Failed(_)) => t("Couldn’t transcribe that"),
        }
    }
}

/// Takes over **Send** while the draft on screen waits for dictation.
pub fn send(s: &mut Ink, tx: &mut Tx) -> bool {
    s.ext.voice.unpolished = None;
    if !is_awaited(s) {
        return false;
    }
    if !s.chat.is_replying() {
        finish(s, true, tx);
    }
    true
}

/// The recording for the draft on screen.
fn shown(s: &Ink) -> Option<&Take> {
    let take = s.ext.voice.take.as_ref()?;
    (take.tab == s.tab_id && s.chat.dictates(take.id)).then_some(take)
}

pub(crate) fn level(s: &Ink) -> f32 {
    if s.ext.voice.take.is_some()
        && chat::composer_shown(s)
        && let Some(Stage::Recording { mic, .. }) = shown(s).map(|take| &take.stage)
    {
        return mic.level();
    }
    0.
}

/// Whether the draft on screen still gets text.
pub fn is_awaited(s: &Ink) -> bool {
    shown(s).is_some_and(Take::is_busy)
}

pub fn download(s: &mut Ink) {
    let store = match store() {
        Ok(store) => store,
        Err(error) => {
            s.ext.voice.setup = Setup::Failed(error);
            return;
        }
    };
    let transfer = Arc::new(Transfer::default());
    s.ext.voice.setup = Setup::Loading(transfer.clone());
    s.ext.voice.shown = 0;
    let seen = transfer.clone();
    s.link.run(
        move || store.install(&models::Web, &transfer),
        move |s, result, tx| {
            if seen.cancelled.load(Relaxed) {
                return;
            }
            s.ext.voice.setup = match result {
                Ok(()) => {
                    tx.announce(t("Voice input is ready"), LiveRegion::Polite);
                    Setup::Ready
                }
                Err(error) => Setup::Failed(error),
            };
        },
    );
}

/// Whether the tall setup card is in the chat.
pub fn is_offering(s: &Ink) -> bool {
    matches!(s.ext.voice.setup, Setup::Offer | Setup::Failed(_))
}

pub fn dismiss_setup(s: &mut Ink) {
    if let Setup::Loading(transfer) = &s.ext.voice.setup {
        transfer.cancelled.store(true, Relaxed);
    }
    s.ext.voice.setup = Setup::Hidden;
}

pub fn poll(s: &mut Ink, now: f64, tx: &mut Tx) -> bool {
    let mut changed = false;
    if let Setup::Loading(transfer) = &s.ext.voice.setup {
        let done = transfer.done.load(Relaxed) / 1_000_000;
        let new = std::mem::replace(&mut s.ext.voice.shown, done) != done;
        changed |= new && (settings::is_open(s) || chat::composer_shown(s));
    }
    let Some(take) = &s.ext.voice.take else {
        return changed;
    };
    let (id, tab) = (take.id, take.tab);
    if !tabs::chat(s, tab).is_some_and(|chat| chat.dictating(id).is_some()) {
        cancel(s);
        return true;
    }
    // These cover everything that could stop the recording.
    let hidden = tab == s.tab_id && !s.at_home && !chat::composer_shown(s);
    let covered = hidden || crate::slides::presenting(s) || crate::prototype::is_full(s);
    if covered && s.ext.voice.take.as_ref().is_some_and(Take::is_live) {
        finish(s, false, tx);
    }
    if let Some(hold) = s.ext.voice.hold.as_mut().filter(|hold| !hold.long) {
        hold.long = now >= hold.since + HOLD;
        changed |= hold.long;
        tx.wake_at(hold.since + HOLD);
    }
    let link = s.link.clone();
    let voice = &mut s.ext.voice;
    let outcome = voice.engine.as_ref().and_then(Engine::take);
    let Some(take) = &mut voice.take else {
        return changed;
    };
    match &mut take.stage {
        Stage::Recording { mic, since } => {
            let seconds = (now - *since).max(0.) as u64;
            if mic.is_lost() {
                fail(s, Trouble::Lost(seconds), tx);
                return true;
            }
            changed |= std::mem::replace(&mut voice.shown, seconds) != seconds;
            tx.wake_at(*since + (seconds + 1) as f64);
        }
        Stage::Quiet { until } if now >= *until => {
            cancel(s);
            return true;
        }
        Stage::Quiet { until } => tx.wake_at(*until),
        Stage::Polishing(polish) => match polish.poll(now) {
            Some(tidied) => {
                let unpolished = tidied.is_none();
                let text = tidied.map(|text| Dictionary::new(&prefs().dictionary).correct(&text));
                take.stage = Stage::Placing {
                    text: text.unwrap_or_else(|| std::mem::take(&mut polish.spoken)),
                    unpolished,
                };
                changed = true;
            }
            None => tx.wake_at(polish.deadline()),
        },
        _ => {}
    }
    match outcome {
        Some(Ok(text)) => {
            if text.trim().is_empty() {
                let until = now + QUIET;
                take.stage = Stage::Quiet { until };
                tx.wake_at(until);
                tx.announce(t("No speech heard"), LiveRegion::Polite);
                return true;
            }
            let before = take.before.clone();
            let chat = prefs()
                .ai_cleanup
                .then(|| tabs::chat(s, tab)?.dictating(id));
            let polish = chat.flatten().map(|(provider, draft)| {
                // What the user has deleted since is not for the provider.
                let draft = Before {
                    selection: before.place(draft, 0..0, "").at,
                    text: draft.to_owned(),
                };
                Polish::start(provider.clone(), text.clone(), &draft, now, move || {
                    link.wake()
                })
            });
            let stage = match polish {
                Some(Ok(polish)) => {
                    tx.announce(t("Cleaning up…"), LiveRegion::Polite);
                    Stage::Polishing(polish)
                }
                failed => Stage::Placing {
                    text,
                    unpolished: failed.is_some(),
                },
            };
            if let Some(take) = &mut s.ext.voice.take {
                take.stage = stage;
            }
            changed = true;
        }
        Some(Err(problem)) => {
            fail(s, Trouble::Engine(problem), tx);
            return true;
        }
        None => {}
    }
    changed | place(s, tx)
}

fn place(s: &mut Ink, tx: &mut Tx) -> bool {
    let Some(take) = s.ext.voice.take.take() else {
        return false;
    };
    let Stage::Placing { text, unpolished } = &take.stage else {
        s.ext.voice.take = Some(take);
        return false;
    };
    let thread =
        tabs::chat_mut(s, take.tab).and_then(|chat| chat.place(take.id, &take.before, text));
    let Some(thread) = thread else {
        s.ext.voice.take = Some(take);
        return false;
    };
    // What the user asked to send is not what they would be sending.
    if *unpolished {
        s.ext.voice.unpolished = Some(thread);
        tx.announce(t("Added without AI cleanup"), LiveRegion::Polite);
    } else if take.send {
        tabs::with(s, take.tab, |s| chat::deliver(s, thread));
    } else {
        tx.announce(t("Added to your message"), LiveRegion::Polite);
    }
    true
}

/// Puts the text in the draft without waiting for the provider.
fn skip(s: &mut Ink) {
    if let Some(take) = &mut s.ext.voice.take
        && let Stage::Polishing(polish) = &mut take.stage
    {
        take.stage = Stage::Placing {
            text: std::mem::take(&mut polish.spoken),
            unpolished: false,
        };
    }
}

// Keys

pub fn key(s: &mut Ink, e: &KeyEvent, tx: &mut Tx) -> bool {
    if e.is_command('d') && e.mods.shift && !e.mods.alt && prefs().voice {
        if !tx.key_repeat() {
            let live = |s: &Ink| s.ext.voice.take.as_ref().is_some_and(Take::is_live);
            let before = live(s);
            toggle(s, tx);
            let shortcut = prefs().shortcut;
            if !before && live(s) && shortcut != Shortcut::Toggle {
                s.ext.voice.hold = Some(Hold {
                    since: tx.clock(),
                    long: shortcut == Shortcut::Hold,
                    key: tx.physical_key(),
                });
            }
        }
        return true;
    }
    // Something closer to the user's hand gets Escape first.
    let free = chat::composer_shown(s)
        && s.open.is_none()
        && s.editing.is_none()
        && matches!(s.gesture, Gesture::Idle)
        && !s.chat.has_menu()
        && crate::design::manager::is_closed(s)
        && (!tx.text_focused() || tx.focus_within(chat::COMPOSER));
    if e.key != Key::Escape || !free {
        return false;
    }
    if shown(s).is_some() {
        cancel(s);
        tx.announce(t("Recording discarded"), LiveRegion::Polite);
        return true;
    }
    let card = matches!(
        s.ext.voice.setup,
        Setup::Offer | Setup::Failed(_) | Setup::Ready
    );
    if card {
        s.ext.voice.setup = Setup::Hidden;
    }
    card
}

pub fn key_up(s: &mut Ink, e: &KeyEvent, tx: &mut Tx) -> bool {
    let Some(hold) = &s.ext.voice.hold else {
        return false;
    };
    // The letter arrives as text when a modifier is let go first.
    let letter = matches!(&e.key, Key::Text(text) if text.eq_ignore_ascii_case("d"));
    let same = hold.key.is_some() && hold.key == tx.physical_key();
    if !same && !letter && !e.is_command('d') {
        return false;
    }
    release(s, tx);
    true
}

/// macOS can leave out the letter's release while Command is held, and a window that loses the
/// keyboard reports no modifiers.
pub fn modifiers(s: &mut Ink, mods: Mods, tx: &mut Tx) {
    if s.ext.voice.hold.is_some() && !(mods.cmd && mods.shift) {
        release(s, tx);
    } else {
        tx.live_only();
    }
}

fn release(s: &mut Ink, tx: &mut Tx) {
    let Some(hold) = s.ext.voice.hold.take() else {
        return;
    };
    if tx.clock() - hold.since >= HOLD {
        finish(s, false, tx);
    } else if prefs().shortcut == Shortcut::Hold {
        cancel(s);
    }
}
