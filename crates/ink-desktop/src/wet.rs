//! Ink that fills a box while the pointer is on it, and dries when it leaves. Boxes themselves
//! stand still. Only the look with ink has it; every other look keeps its hover.

use std::{cell::RefCell, collections::HashMap, sync::OnceLock};

mod flow;
pub use flow::segments;

use rune::{
    BoolHandler, Color, Cursor, Drag, El, ElementShader, Image, Key, Live, Phase, ShaderSpec,
    SurfaceFit, Tx, el,
};

use crate::{
    settings,
    state::Ink,
    theme::{self, kit},
};

/// Where the ink comes from.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum From {
    Foot,
    Left,
    Vessel,
    Switch,
}

/// How quickly it comes, and how quickly it dries. Stiffness and damping for a mass of 1.
const RISE: [f32; 2] = [420., 34.];
const DRY: [f32; 2] = [60., 15.];
/// The tallest wave, in points.
const WAVE: f32 = 5.;

struct Pool {
    /// The strength and drag of its spring while it comes.
    rise: [f32; 2],
    level: f32,
    speed: f32,
    goal: f32,
    wave: f32,
    phase: f32,
    origin: f32,
    /// Front, wave, phase and side, as the shader reads them.
    live: Live<[f32; 4]>,
    side: f32,
    /// Where ink that runs around a picture began, instead of a wave.
    start: Option<f32>,
}

#[derive(Default)]
struct Pools {
    by_key: HashMap<String, Pool>,
    at: Option<f64>,
    mounted: bool,
}

thread_local! {
    static POOLS: RefCell<Pools> = RefCell::default();
}

/// Tells apart controls that share a name, such as the same button on every card. The first one built
/// is 0, and so on, so a control keeps its number while the view keeps its order.
#[derive(Default)]
struct Names {
    seen: HashMap<String, u32>,
    within: &'static str,
}

thread_local! {
    static NAMES: RefCell<Names> = RefCell::default();
}

/// Call first in the view.
pub fn frame() {
    flow::frame();
    NAMES.with_borrow_mut(|names| names.seen.clear());
    SURFACE.with_borrow_mut(|sea| {
        sea.voice = 0.;
        sea.waits = false;
        if sea.input.take().is_none() {
            sea.near = false;
        }
    });
    POURS.with_borrow_mut(|pours| {
        pours.retain(|_, pour| std::mem::take(&mut pour.used) || pour.phase == PourPhase::Draining);
    });
}

/// Builds a part of the view that can also be built again by itself.
pub fn within<T>(part: &'static str, build: impl FnOnce() -> T) -> T {
    let before = NAMES.with_borrow_mut(|names| {
        let start = format!("{part}|");
        names.seen.retain(|name, _| !name.starts_with(&start));
        std::mem::replace(&mut names.within, part)
    });
    let built = build();
    NAMES.with_borrow_mut(|names| names.within = before);
    built
}

/// A name for a control that keeps apart those that share a key.
pub fn numbered(key: &str) -> String {
    name(key)
}

fn name(key: &str) -> String {
    NAMES.with_borrow_mut(|names| {
        let name = format!("{}|{key}", names.within);
        let count = names.seen.entry(name.clone()).or_default();
        *count += 1;
        format!("{name}#{count}")
    })
}

fn spec() -> ShaderSpec {
    static SPEC: OnceLock<ShaderSpec> = OnceLock::new();
    SPEC.get_or_init(|| ShaderSpec::new(include_str!("wet/box.wgsl")))
        .clone()
}

/// Fills `box` with ink under the pointer. `base` is the box, `words` what stands on it. `key` names
/// the control and stays the same from frame to frame.
pub fn wet(key: impl Into<String>, from: From, base: Color, words: Color, control: El) -> El {
    if theme::ink().wet.is_none() {
        return control;
    }
    fill_control(name(&key.into()), from, base, words, control)
}

/// Virtual rows are built independently of the view, so use their stable ID directly.
pub fn row(key: impl Into<String>, base: Color, words: Color, control: El) -> El {
    fill_control(key.into(), From::Left, base, words, control)
}

fn fill_control(key: String, from: From, base: Color, words: Color, control: El) -> El {
    let Some(ink) = theme::ink().wet else {
        return control;
    };
    let control = painted(&key, ink, base, words, control);
    // The control may already do something when the pointer comes and goes.
    control.chain_on_hover_change_handler(BoolHandler::any(move |on, tx| {
        touch(&key, on, from, tx);
    }))
}

pub fn scrub(key: &str, active: bool, tx: &mut Tx) {
    touch(&format!("scrub/{key}"), active, From::Left, tx);
}

pub fn field(key: &str, base: Color, control: El) -> El {
    let Some(ink) = theme::ink().wet else {
        return control;
    };
    painted(
        &format!("scrub/{key}"),
        ink,
        base,
        kit().c.text_base,
        control,
    )
}

fn painted(key: &str, ink: theme::Wet, base: Color, words: Color, control: El) -> El {
    let live = POOLS.with_borrow(|pools| pools.by_key.get(key).map(|pool| pool.live.clone()));
    let Some(live) = live else {
        return control;
    };
    control.shader(
        ElementShader::new(spec())
            .live_vec4(&live)
            .uniform_color(base)
            .uniform_color(words)
            .uniform_color(ink.deep)
            .uniform_color(ink.blue)
            .uniform_color(ink.edge),
    )
}

/// `wet` for a control on a bar or panel with the kit's own colours.
pub fn quiet(key: impl Into<String>, from: From, base: Color, control: El) -> El {
    wet(key, from, base, kit().c.text_base, control)
}

fn touch(key: &str, on: bool, from: From, tx: &mut Tx) {
    let still = settings::reduced_motion();
    POOLS.with_borrow_mut(|pools| {
        if on && !pools.by_key.contains_key(key) {
            pools.mounted = true;
            let side = from as u8 as f32;
            pools.by_key.insert(
                key.to_owned(),
                Pool {
                    rise: RISE,
                    level: 0.,
                    speed: 0.,
                    goal: 0.,
                    wave: 0.,
                    phase: 0.,
                    origin: 0.,
                    live: Live::new([0., 0., 0., side]),
                    side,
                    start: None,
                },
            );
        }
        let Some(pool) = pools.by_key.get_mut(key) else {
            return;
        };
        let goal = f32::from(u8::from(on));
        if from == From::Vessel && goal != pool.goal {
            pool.origin = pool.level;
            pool.phase = 0.;
        }
        pool.goal = goal;
        if still {
            pool.level = pool.goal;
            pool.speed = 0.;
        }
        pool.show();
        pools.at.get_or_insert(tx.clock());
    });
    tx.wake_at(tx.clock());
}

impl Pool {
    fn show(&self) {
        let second = self.start.unwrap_or(self.wave);
        self.live
            .snap([self.level.clamp(0., 1.02), second, self.phase, self.side]);
    }

    /// Moves on by `dt` seconds. False when it stands still.
    fn step(&mut self, dt: f32) -> bool {
        if settings::reduced_motion() {
            (self.level, self.speed, self.wave) = (self.goal, 0., 0.);
            self.show();
            return false;
        }
        if self.side == From::Vessel as u8 as f32 {
            self.phase += dt;
            self.level = self.origin + (self.goal - self.origin) * vessel_ease(self.phase / 0.22);
            self.wave = if self.goal > 0. {
                vessel_ease(self.phase / 0.6)
            } else {
                0.
            };
            self.show();
            return self.phase < if self.goal > 0. { 0.6 } else { 0.22 };
        }
        let [pull, drag] = if self.goal > 0. { self.rise } else { DRY };
        let parts = (dt / 0.004).ceil().max(1.);
        for _ in 0..parts as usize {
            self.speed += ((self.goal - self.level) * pull - self.speed * drag) * dt / parts;
            self.level += self.speed * dt / parts;
        }
        self.phase += dt;
        self.wave = (self.speed.abs() * 1.4).min(WAVE);
        let moving = (self.goal - self.level).abs() > 0.004 || self.speed.abs() > 0.02;
        if !moving {
            (self.level, self.speed, self.wave) = (self.goal, 0., 0.);
        }
        self.show();
        moving
    }
}

// cubic-bezier(.23, 1, .32, 1)
fn vessel_ease(time: f32) -> f32 {
    if time >= 1. {
        return 1.;
    }
    let mut t = time;
    for _ in 0..4 {
        let x = t * (0.69 + t * (-0.42 + t * 0.73));
        t -= (x - time) / (0.69 + t * (-0.84 + t * 2.19));
    }
    1. - (1. - t.clamp(0., 1.)).powi(3)
}

/// Update live shader inputs first. Only changes to the element tree need a new view.
pub fn poll(now: f64, tx: &mut Tx) -> bool {
    poll_sea(now, tx);
    poll_splits(now, tx);
    poll_pours(now, tx);
    poll_pools(now, tx) | poll_levels(now, tx) | flow::poll(now, tx)
}

fn poll_pools(now: f64, tx: &mut Tx) -> bool {
    POOLS.with_borrow_mut(|pools| {
        let Some(at) = pools.at else {
            return false;
        };
        let dt = (now - at).clamp(0., 0.05) as f32;
        let mut moving = false;
        for pool in pools.by_key.values_mut() {
            moving |= pool.step(dt);
        }
        let before = pools.by_key.len();
        pools
            .by_key
            .retain(|_, pool| pool.goal > 0. || pool.level > 0.);
        pools.at = moving.then_some(now);
        if moving {
            tx.wake_at(now);
        }
        std::mem::take(&mut pools.mounted) || before != pools.by_key.len()
    })
}

/// How far the light over the message box reaches above it.
pub const SEA: f32 = 180.;
/// How much of the light is left while nobody is near.
const REST: f32 = 0.34;
/// How long the surface keeps moving after a letter, in seconds.
const STIR: f64 = 2.;

struct Sea {
    phase: f32,
    works: f32,
    light: f32,
    ripple: f32,
    origin: f32,
    agent: Option<[Color; 2]>,
    working: bool,
    return_at: Option<f64>,
    voice: f32,
    sound: Live<[f32; 4]>,
    near: bool,
    input: Option<(bool, bool, usize)>,
    /// The agent waits for an answer. Its colors stay while the surface comes to rest.
    waits: bool,
    letters: usize,
    stirred: f64,
    at: Option<f64>,
    live: Live<[f32; 4]>,
}

impl Default for Sea {
    fn default() -> Self {
        Self {
            phase: 0.,
            works: 0.,
            light: REST,
            ripple: 0.,
            origin: 40.,
            agent: None,
            working: false,
            return_at: None,
            voice: 0.,
            sound: Live::new([0.; 4]),
            near: false,
            input: None,
            waits: false,
            letters: 0,
            stirred: f64::NEG_INFINITY,
            at: None,
            live: Live::new([0., 0., REST, 0.]),
        }
    }
}

impl Sea {
    fn splash(&mut self, strength: f32, origin: f32) {
        if strength >= self.ripple {
            self.ripple = strength;
            self.origin = origin;
        }
    }
}

thread_local! {
    static SURFACE: RefCell<Sea> = RefCell::default();
}

/// The ink behind the message box, for its background. `agent` is who would answer.
pub fn sea(agent: &str, working: bool, focused: bool, byte_len: usize) -> Option<El> {
    sea_in(theme::ink().wet?.agent(agent), working, focused, byte_len)
}

pub fn sea_clock() -> Live<[f32; 4]> {
    SURFACE.with_borrow(|sea| sea.live.clone())
}

pub fn voice(volume: f32) {
    SURFACE.with_borrow_mut(|sea| {
        sea.voice = volume.clamp(0., 1.);
    });
}

pub fn waits(waits: bool) {
    SURFACE.with_borrow_mut(|sea| sea.waits = waits);
}

pub fn sea_in([from, to]: [Color; 2], working: bool, focused: bool, byte_len: usize) -> Option<El> {
    static SPEC: OnceLock<ShaderSpec> = OnceLock::new();
    let ink = theme::ink().wet?;
    let spec = SPEC
        .get_or_init(|| ShaderSpec::new(include_str!("wet/sea.wgsl")))
        .clone();
    let (live, sound) = SURFACE.with_borrow_mut(|sea| {
        sea.input = Some((working, focused, byte_len));
        if sea
            .agent
            .replace([from, to])
            .is_some_and(|prior| prior != [from, to])
        {
            sea.splash(0.7, 330.);
        }
        if settings::reduced_motion() {
            sea.works = if working { 1. } else { 0. };
            sea.light = if working || focused || sea.near {
                1.
            } else {
                REST
            };
            sea.live.snap([0., sea.works, sea.light, 0.]);
        }
        (sea.live.clone(), sea.sound.clone())
    });
    Some(
        el().key("chat/ink")
            .pin(Some(0.), Some(-SEA), Some(0.), Some(0.))
            .inert()
            .shader(
                ElementShader::new(spec)
                    .live_vec4(&live)
                    .uniform_color(ink.blue)
                    .uniform_color(ink.line)
                    .uniform_color(from)
                    .uniform_color(to)
                    .uniform_vec4([
                        SEA,
                        if settings::reduced_motion() { 0. } else { 1. },
                        0.,
                        0.,
                    ])
                    .live_vec4(&sound),
            ),
    )
}

/// Tells the surface that the pointer came or went.
pub fn near(on: bool, tx: &mut Tx) {
    SURFACE.with_borrow_mut(|sea| sea.near = on);
    tx.wake_at(tx.clock());
}

/// Moves the surface on. It stands still, and draws nothing, while no agent works and nobody is near.
fn poll_sea(now: f64, tx: &mut Tx) {
    let still = settings::reduced_motion();
    SURFACE.with_borrow_mut(|sea| {
        let Some((works, focused, letters)) = sea.input else {
            sea.at = None;
            sea.near = false;
            sea.working = false;
            sea.return_at = None;
            sea.agent = None;
            return;
        };
        if works != sea.working {
            sea.working = works;
            if works {
                sea.splash(1., 250.);
            } else if !still {
                sea.return_at = Some(now + 0.4);
            }
        }
        if let Some(at) = sea.return_at {
            if now >= at {
                sea.return_at = None;
                sea.splash(1.2, 100.);
            } else {
                tx.wake_at(at);
            }
        }
        if letters != sea.letters {
            sea.letters = letters;
            if !still {
                sea.splash(0.34, (40. + 9. * letters as f32).min(330.));
            }
            sea.stirred = if still { f64::NEG_INFINITY } else { now };
        }
        let dt = sea.at.map_or(0., |at| (now - at).clamp(0., 0.05)) as f32;
        let [goal, light] = [
            f32::from(u8::from(works)),
            if works || focused || sea.near || sea.voice > 0. {
                1.
            } else {
                REST
            },
        ];
        let toward = |from: f32, to: f32, rate: f32| {
            let next = to + (from - to) * (-dt * rate).exp();
            if still || (next - to).abs() < 0.004 {
                to
            } else {
                next
            }
        };
        sea.works = toward(sea.works, goal, 3.2);
        sea.light = toward(sea.light, light, 7.);
        sea.ripple = toward(sea.ripple, 0., 2.1);
        let flows = !still
            && (works && !sea.waits
                || sea.near
                || sea.voice > 0.
                || sea.ripple > 0.
                || now - sea.stirred < STIR);
        if flows {
            sea.phase += dt;
        }
        sea.sound.snap([sea.voice, sea.origin, 0., 0.]);
        sea.live.snap([sea.phase, sea.works, sea.light, sea.ripple]);
        let settles = sea.works != goal || sea.light != light || sea.ripple > 0.;
        sea.at = (flows || settles).then_some(now);
        if settles {
            tx.wake_at(now);
        } else if flows {
            // It drifts slowly, so half the frames are enough.
            tx.wake_at(now + 1. / 30.);
        }
    });
}

/// How the line between two versions moves under a hand, and once it is let go.
const HELD: [f32; 2] = [1500., 70.];
const LOOSE: [f32; 2] = [260., 32.];
const HANDLE: f32 = 31.;

struct Split {
    front: f32,
    speed: f32,
    goal: f32,
    phase: f32,
    held: bool,
    width: f32,
    live: Live<[f32; 4]>,
    handle: Live<[f32; 2]>,
    knob: Live<f32>,
    /// Whether this frame's view still shows it.
    used: bool,
}

#[derive(Default)]
struct Splits {
    by_id: HashMap<String, Split>,
    at: Option<f64>,
}

thread_local! {
    static SPLITS: RefCell<Splits> = RefCell::default();
}

impl Split {
    fn show(&mut self) {
        let still = settings::reduced_motion();
        if still {
            (self.front, self.speed) = (self.goal, 0.);
        }
        // The faster it goes, the higher the wave, up to a point.
        let edge = (self.front.min(1. - self.front) * self.width / 6.).clamp(0., 1.);
        let wave = ((self.speed.abs() * self.width * 0.022).min(30.) + 2.4) * edge;
        self.live
            .snap([self.front, if still { 0. } else { wave }, self.phase, 0.]);
        self.handle.snap([self.front * self.width, 0.]);
        self.knob.snap(edge);
    }

    /// False when it stands still.
    fn step(&mut self, dt: f32) -> bool {
        let [pull, drag] = if self.held { HELD } else { LOOSE };
        let parts = (dt / 0.004).ceil().max(1.);
        for _ in 0..parts as usize {
            self.speed += ((self.goal - self.front) * pull - self.speed * drag) * dt / parts;
            self.front += self.speed * dt / parts;
        }
        self.phase += dt;
        let moving = (self.goal - self.front).abs() > 0.0005 || self.speed.abs() > 0.004;
        if !moving {
            (self.front, self.speed) = (self.goal, 0.);
        }
        self.show();
        moving
    }
}

/// The version an agent proposes over your own, with a line to pull between them. It comes in from
/// the right. `area` is where your version is on screen, and `agent` whose ink the line is.
pub fn split(
    id: &str,
    [x, y, w, h]: [f32; 4],
    theirs: &Image,
    agent: &str,
    swap: Option<(&Image, &Live<[f32; 4]>)>,
) -> Option<Vec<El>> {
    static SPEC: OnceLock<ShaderSpec> = OnceLock::new();
    let ink = theme::ink().wet?;
    let k = &*kit();
    let [from, to] = ink.agent(agent);
    let (live, handle, opacity, share) = SPLITS.with_borrow_mut(|splits| {
        let still = settings::reduced_motion();
        let split = splits.by_id.entry(id.to_owned()).or_insert_with(|| Split {
            front: if still { 0.5 } else { 1. },
            speed: 0.,
            goal: 0.5,
            phase: 0.,
            held: false,
            width: w,
            live: Live::new([0.; 4]),
            handle: Live::new([0.; 2]),
            knob: Live::new(1.),
            used: true,
        });
        split.used = true;
        split.width = w;
        split.show();
        (
            split.live.clone(),
            split.handle.clone(),
            split.knob.clone(),
            split.goal,
        )
    });
    let spec = SPEC
        .get_or_init(|| ShaderSpec::new(include_str!("wet/split.wgsl")))
        .clone();
    let picture = |key: String, image: &Image, swap: Option<&Live<[f32; 4]>>| {
        let shader = ElementShader::new(spec.clone())
            .live_vec4(&live)
            .uniform_color(from)
            .uniform_color(to)
            .uniform_color(theme::ink().canvas);
        el().key(key)
            .absolute(x, y)
            .size(w, h)
            .pixel_snap(false)
            .inert()
            .pixels_fit(image.pixels(), SurfaceFit::Fit)
            .shader(
                match swap {
                    Some(front) => shader.live_vec4(front),
                    None => shader.uniform_vec4([0.; 4]),
                }
                .uniform_color(ink.blue),
            )
    };
    let mut layers = vec![picture(format!("split/{id}"), theirs, None)];
    if let Some((before, front)) = swap {
        layers.push(picture(format!("split/previous/{id}"), before, Some(front)));
    }
    let arrow = |glyph| crate::icons::icon(glyph, 12.).color(k.c.submit_fg);
    let knob = rune::row()
        .size(HANDLE, HANDLE)
        .absolute(0., ((h - HANDLE) / 2.).max(0.))
        .live_opacity(&opacity)
        .center()
        .fill(k.c.bg_accent)
        .child(arrow(&crate::icons::CHEVRON_LEFT))
        .child(arrow(&crate::icons::CHEVRON_RIGHT));
    let (pulled, stepped) = (id.to_owned(), id.to_owned());
    let named = format!("split/handle/{id}");
    let handle = el()
        .key(format!("split/handle/{id}"))
        .absolute(x - HANDLE / 2., y)
        .size(HANDLE, h)
        .live_offset(&handle)
        .cursor(Cursor::ResizeEw)
        .role("slider")
        .label(settings::t("Compare your version with the proposed one"))
        .a11y_value(format!("{:.0}%", share * 100.))
        .focusable(true)
        .focus_ring(1.5, 2., k.c.border_focus)
        .on_drag(move |_: &mut Ink, d: &mut Drag, tx: &mut Tx| {
            if d.phase == Phase::Down {
                tx.focus(named.as_str(), false);
            }
            pull(&pulled, tx, |split| match d.phase {
                Phase::Down => {
                    d.data_xy = [split.goal, 0.];
                    split.held = true;
                }
                Phase::Up if d.cancelled() => {
                    split.held = false;
                    split.speed = 0.;
                    split.goal = d.data_xy[0];
                }
                phase => {
                    split.goal = (d.data_xy[0] + d.dx / split.width.max(1.)).clamp(0., 1.);
                    split.held = phase != Phase::Up;
                    if !split.held {
                        split.speed *= 0.6;
                    }
                }
            });
            if d.phase == Phase::Move {
                tx.live_only();
            }
        })
        .on_key(move |_: &mut Ink, e, tx| {
            let by = match e.key {
                Key::Left => -0.05,
                Key::Right => 0.05,
                Key::Home => -1.,
                Key::End => 1.,
                _ => return false,
            };
            pull(&stepped, tx, |split| {
                // The keyboard is not animated.
                split.goal = (split.goal + by).clamp(0., 1.);
                (split.front, split.speed) = (split.goal, 0.);
            });
            true
        })
        .child(knob);
    layers.push(handle);
    Some(layers)
}

fn pull(id: &str, tx: &mut Tx, change: impl FnOnce(&mut Split)) {
    SPLITS.with_borrow_mut(|splits| {
        if let Some(split) = splits.by_id.get_mut(id) {
            change(split);
            split.show();
            splits.at.get_or_insert(tx.clock());
        }
    });
    tx.wake_at(tx.clock());
}

pub fn split_goal(id: &str) -> f32 {
    SPLITS.with_borrow(|splits| splits.by_id.get(id).map_or(0.5, |split| split.goal))
}

/// Call before the canvas asks for its splits, so that the ones it no longer has are forgotten.
pub fn forget_splits() {
    SPLITS.with_borrow_mut(|splits| {
        splits
            .by_id
            .retain(|_, split| std::mem::take(&mut split.used));
    });
}

fn poll_splits(now: f64, tx: &mut Tx) {
    SPLITS.with_borrow_mut(|splits| {
        let dt = splits.at.map_or(0., |at| (now - at).clamp(0., 0.05)) as f32;
        let mut moving = false;
        for split in splits.by_id.values_mut() {
            if split.front != split.goal || split.speed != 0. {
                moving |= split.step(dt);
            }
        }
        splits.at = moving.then_some(now);
        if moving {
            tx.wake_at(now);
        }
    });
}

/// What opens this soon after a key was opened by it.
const KEYED: std::time::Duration = std::time::Duration::from_millis(80);

#[derive(Clone, Copy, PartialEq)]
enum PourPhase {
    Measuring,
    Filling,
    Open,
    Draining,
}

struct Pour {
    side: Spout,
    phase: PourPhase,
    front: Spring,
    rear: Spring,
    length: f32,
    last: f64,
    age: f32,
    used: bool,
    opacity: Live<f32>,
    softness: Live<f32>,
    // Two pairs of edge distances per vec4. The last pair bounds the gradient.
    vertices: [Live<[f32; 4]>; 12],
}

impl Pour {
    fn new(side: Spout) -> Self {
        Self {
            side,
            phase: PourPhase::Measuring,
            front: Spring::new(0., [260., 28.]),
            rear: Spring::new(0., [85., 16.]),
            length: 0.,
            last: 0.,
            age: 0.,
            used: true,
            opacity: Live::new(0.),
            softness: Live::new(7.),
            vertices: std::array::from_fn(|_| Live::new([0.; 4])),
        }
    }

    fn layout(&mut self, [_, _, w, h]: [f32; 4], tx: &mut Tx) {
        if self.phase == PourPhase::Draining {
            return;
        }
        self.length = match self.side {
            Spout::Top | Spout::Foot => h,
            Spout::Left | Spout::Right => w,
        };
        let goal = self.length + 26.;
        if self.phase == PourPhase::Measuring {
            self.last = tx.clock();
            self.phase = PourPhase::Filling;
        }
        self.front.pull = if goal > 300. {
            [210., 25.]
        } else {
            [260., 28.]
        };
        self.front.goal = goal;
        self.rear.goal = goal;
        if self.phase == PourPhase::Open {
            self.settle();
        } else {
            tx.wake_at(tx.clock());
        }
    }

    fn settle(&mut self) {
        self.phase = PourPhase::Open;
        self.age = self.age.max(0.27);
        for edge in [&mut self.front, &mut self.rear] {
            edge.at = edge.goal;
            edge.speed = 0.;
        }
        self.opacity.snap(1.);
        self.softness.snap(0.);
        self.paint();
    }

    fn drain(&mut self, tx: &mut Tx) -> bool {
        if self.phase == PourPhase::Draining {
            return true;
        }
        self.phase = PourPhase::Draining;
        self.last = tx.clock();
        self.front.at = self.front.at.min(self.length + 26.);
        if self.front.at < 2. || by_keyboard() || settings::reduced_motion() {
            self.clear();
            return false;
        }
        self.rear.at = self.front.at;
        self.front.pull = [520., 50.];
        self.rear.pull = [900., 62.];
        self.front.goal = -8.;
        self.rear.goal = -8.;
        tx.wake_at(tx.clock());
        true
    }

    fn clear(&self) {
        for vertex in &self.vertices {
            vertex.snap([0.; 4]);
        }
    }

    fn advance(&mut self, now: f64) -> bool {
        if settings::reduced_motion() && self.phase != PourPhase::Draining {
            self.settle();
            return false;
        }
        let dt = (now - self.last).clamp(0.001, 0.034) as f32;
        self.last = now;
        self.age += dt;
        let mut moving = false;
        for edge in [&mut self.front, &mut self.rear] {
            let [pull, drag] = edge.pull;
            for _ in 0..3 {
                edge.speed += ((edge.goal - edge.at) * pull - edge.speed * drag) * dt / 3.;
                edge.at += edge.speed * dt / 3.;
            }
            moving |= (edge.goal - edge.at).abs() > 0.05 || edge.speed.abs() > 0.5;
        }
        if self.phase == PourPhase::Draining {
            if self.front.at < 2. || settings::reduced_motion() {
                self.clear();
                return false;
            }
        } else if !moving || self.front.at.min(self.rear.at) >= self.length + 14. {
            self.settle();
            return false;
        }
        let ease =
            |duration: f32| rune::Easing::EASE.eval(((self.age - 0.05) / duration).clamp(0., 1.));
        self.opacity.snap(ease(0.16));
        self.softness.snap(7. * (1. - ease(0.22)));
        self.paint();
        true
    }

    fn paint(&self) {
        let mut points = [[0.; 4]; 12];
        let front = (self.front.speed.abs() * 0.012).min(13.);
        let rear = (self.rear.speed.abs() * 0.02).min(15.);
        let (mut low, mut high) = (self.length, 0_f32);
        for i in 0..=22 {
            let u = i as f32 / 22.;
            let wave = |distance: f32, amp: f32, phase: f32| {
                let offset = 0.6 * (u * 7. + self.age * 15. + phase).sin()
                    + 0.4 * (u * 13. - self.age * 21. + phase).sin()
                    + 0.9 * (u * std::f32::consts::PI).sin();
                let rounded = ((distance + offset * amp) * 10.).round() / 10.;
                rounded.clamp(0., self.length)
            };
            let a = wave(self.front.at, front, 0.);
            let b = wave(self.rear.at.min(self.front.at), rear, 2.);
            points[i / 2][i % 2 * 2] = a;
            points[i / 2][i % 2 * 2 + 1] = b;
            low = low.min(a).min(b);
            high = high.max(a).max(b);
        }
        points[11][2] = low;
        points[11][3] = high;
        for (live, point) in self.vertices.iter().zip(points) {
            live.snap(point);
        }
    }
}

thread_local! {
    static POURS: RefCell<HashMap<String, Pour>> = RefCell::default();
    static LAST_KEY: std::cell::Cell<Option<std::time::Instant>> = const { std::cell::Cell::new(None) };
}

/// Notes that a key went down. What the keyboard opens is there at once.
pub fn keyed() {
    LAST_KEY.set(Some(std::time::Instant::now()));
}

fn by_keyboard() -> bool {
    LAST_KEY.get().is_some_and(|at| at.elapsed() < KEYED)
}

/// Where a menu starts to fill: at the control it belongs to.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Spout {
    Top,
    Foot,
    Left,
    Right,
}

/// Lets what `build` puts on `layer` pour open the first time it is there.
fn poured<T>(
    id: &str,
    spout: Spout,
    layer: &mut Vec<El>,
    build: impl FnOnce(&mut Vec<El>) -> T,
) -> T {
    let before = layer.len();
    let built = build(layer);
    let Some(ink) = theme::ink().wet else {
        return built;
    };
    for part in &mut layer[before..] {
        let surface = part.key_ref().unwrap_or(id);
        // Rune mounts point anchors, modal scrims, and each open submenu as siblings.
        if part.children.is_empty() || surface.ends_with("-anchor-host") {
            continue;
        }
        let side = match rune::memo::anchor_placement(surface).map(|p| p.0) {
            Some(rune::Side::Top) => Spout::Foot,
            Some(rune::Side::Bottom) => Spout::Top,
            Some(rune::Side::Left) => Spout::Right,
            Some(rune::Side::Right) => Spout::Left,
            None if surface.ends_with("-sub-menu") => Spout::Left,
            None => spout,
        };
        let key = format!("{id}/{surface}");
        if matches!(part.role_name(), "menu" | "listbox") {
            menu_rows(&key, part);
        }
        if settings::reduced_motion() {
            *part = std::mem::replace(part, el())
                .transition(rune::Transition::none())
                .on_unmount_any(move |_| forget_rows(&key));
            continue;
        }
        POURS.with_borrow_mut(|pours| {
            let pour = pours.entry(key.clone()).or_insert_with(|| Pour::new(side));
            if pour.phase == PourPhase::Draining {
                *pour = Pour::new(side);
            }
            if pour.phase == PourPhase::Measuring && by_keyboard() {
                pour.settle();
            }
            pour.used = true;
            static SPEC: OnceLock<ShaderSpec> = OnceLock::new();
            let spec = SPEC.get_or_init(|| ShaderSpec::new(include_str!("wet/pour.wgsl")));
            let mut shader = ElementShader::new(spec);
            for vertex in &pour.vertices {
                shader = shader.live_vec4(vertex);
            }
            shader = shader
                .uniform_color(ink.deep)
                .uniform_color(ink.blue)
                .uniform_color(ink.edge)
                .uniform_f32(pour.side as u8 as f32);
            for body in &mut part.children {
                *body = std::mem::replace(body, el())
                    .live_opacity(&pour.opacity)
                    .live_blur(&pour.softness);
            }
            let layout = key.clone();
            *part = std::mem::replace(part, el())
                // Rune stops input on unmount. Keep its outgoing layer for the moving clip.
                .transition(rune::Transition::identity().fade_last(0.01))
                .exit_delay(0.23)
                .shader(shader)
                .chain_on_layout_tx(move |_: &mut Ink, rect, tx| {
                    POURS.with_borrow_mut(|pours| {
                        if let Some(pour) = pours.get_mut(&layout) {
                            pour.layout(rect, tx);
                        }
                    });
                    tx.live_only();
                })
                .on_unmount_any(move |tx| {
                    forget_rows(&key);
                    POURS.with_borrow_mut(|pours| {
                        if let Some(pour) = pours.get_mut(&key)
                            && !pour.drain(tx)
                        {
                            pours.remove(&key);
                        }
                    });
                    tx.live_only();
                });
        });
    }
    built
}

/// A closed menu does not report that its row lost focus.
fn forget_rows(menu: &str) {
    let rows = format!("{menu}/");
    POOLS.with_borrow_mut(|pools| pools.by_key.retain(|key, _| !key.starts_with(&rows)));
}

fn menu_rows(menu: &str, part: &mut El) {
    for child in &mut part.children {
        if matches!(
            child.role_name(),
            "menuitem" | "menuitemradio" | "menuitemcheckbox" | "option"
        ) {
            let Some(ink) = theme::ink().wet else {
                return;
            };
            let key = child
                .key_ref()
                .filter(|_| !child.cold.a11y.disabled)
                .map(|id| format!("{menu}/{id}"));
            let lit = key
                .as_deref()
                .is_some_and(|key| POOLS.with_borrow(|pools| pools.by_key.contains_key(key)));
            menu_row(ink, lit, child);
            let base = kit().c.layer_01;
            let Some(key) = key else {
                *child = std::mem::replace(child, el())
                    .hover(base)
                    .focus_highlight(ink.chosen);
                continue;
            };
            let item = std::mem::replace(child, el())
                .hover(base)
                .focus_highlight(base);
            let focused = key.clone();
            // A menu opened with the pointer focuses its first row, which stays dry until a key moves.
            *child = row(key, base, ink.menu_label(), item).chain_on_focus_change_handler(
                BoolHandler::any(move |on, tx| {
                    if !on || by_keyboard() {
                        touch(&focused, on, From::Left, tx);
                    }
                }),
            );
        } else {
            menu_rows(menu, child);
        }
    }
}

fn menu_row(ink: theme::Wet, lit: bool, row: &mut El) {
    let paint = |part: &mut El, color| *part = std::mem::replace(part, el()).color(color);
    for part in &mut row.children {
        match part.key_ref() {
            Some("shortcut") => paint(part, if lit { ink.pale } else { ink.menu_key() }),
            Some("content") => {
                *part = std::mem::replace(part, el()).gap(10.);
                for icon in &mut part.children {
                    if icon.key_ref() == Some("icon") {
                        *icon = std::mem::replace(icon, el())
                            .size(16., 16.)
                            .color(ink.menu_icon());
                    }
                }
                if let Some(label) = part.children.last_mut() {
                    if label.key_ref() != Some("text") {
                        paint(label, ink.menu_label());
                    } else if let Some(label) = label.children.first_mut() {
                        paint(label, ink.menu_label());
                    }
                }
            }
            _ => {}
        }
    }
}

fn poll_pours(now: f64, tx: &mut Tx) {
    POURS.with_borrow_mut(|pours| {
        let mut moving = false;
        pours.retain(|_, pour| {
            if matches!(pour.phase, PourPhase::Measuring | PourPhase::Open) {
                return true;
            }
            let active = pour.advance(now);
            moving |= active;
            active || pour.phase != PourPhase::Draining
        });
        if moving {
            tx.wake_at(now);
        }
    });
}

/// Menus and popovers that pour open. `pour` stands in for `build`.
pub trait Pours: Sized {
    fn built(self, k: &rune_kit::Kit, layer: &mut Vec<El>) -> El;

    #[track_caller]
    fn pour(self, k: &rune_kit::Kit, layer: &mut Vec<El>) -> El {
        let at = std::panic::Location::caller();
        self.pour_from(Spout::Top, at, k, layer)
    }

    #[track_caller]
    fn pour_up(self, k: &rune_kit::Kit, layer: &mut Vec<El>) -> El {
        let at = std::panic::Location::caller();
        self.pour_from(Spout::Foot, at, k, layer)
    }

    #[track_caller]
    fn pour_right(self, k: &rune_kit::Kit, layer: &mut Vec<El>) -> El {
        let at = std::panic::Location::caller();
        self.pour_from(Spout::Left, at, k, layer)
    }

    #[track_caller]
    fn pour_left(self, k: &rune_kit::Kit, layer: &mut Vec<El>) -> El {
        let at = std::panic::Location::caller();
        self.pour_from(Spout::Right, at, k, layer)
    }

    fn pour_from(
        self,
        spout: Spout,
        at: &std::panic::Location<'_>,
        k: &rune_kit::Kit,
        layer: &mut Vec<El>,
    ) -> El {
        let id = format!("{}:{}", at.file(), at.line());
        poured(&id, spout, layer, |layer| self.built(k, layer))
    }
}

impl Pours for rune_kit::Menu {
    fn built(self, k: &rune_kit::Kit, layer: &mut Vec<El>) -> El {
        self.build(k, layer)
    }
}

impl Pours for rune_kit::Select {
    fn built(self, k: &rune_kit::Kit, layer: &mut Vec<El>) -> El {
        self.build(k, layer)
    }
}

impl Pours for rune_kit::Popover {
    fn built(self, k: &rune_kit::Kit, layer: &mut Vec<El>) -> El {
        self.build(k, layer)
    }
}

/// A menu at a point of the window, which has no control to go back to.
#[track_caller]
pub fn pour_overlay(menu: rune_kit::Menu, k: &rune_kit::Kit, layer: &mut Vec<El>) {
    let at = std::panic::Location::caller();
    let id = format!("{}:{}", at.file(), at.line());
    poured(&id, Spout::Top, layer, |layer| menu.build_overlay(k, layer));
}

#[track_caller]
pub fn pour_popover(popup: rune_kit::Popover, from: Spout, k: &rune_kit::Kit, layer: &mut Vec<El>) {
    let at = std::panic::Location::caller();
    let id = format!("{}:{}", at.file(), at.line());
    poured(&id, from, layer, |layer| popup.build_overlay(k, layer));
}

/// A spring that something is pulled along with.
#[derive(Clone, Copy, Debug)]
pub struct Spring {
    pub at: f32,
    pub speed: f32,
    pub goal: f32,
    /// Strength and drag, for a mass of 1.
    pub pull: [f32; 2],
}

impl Spring {
    pub fn new(at: f32, pull: [f32; 2]) -> Self {
        Self {
            at,
            speed: 0.,
            goal: at,
            pull,
        }
    }

    /// Moves on by `dt` seconds. False when it stands within `near` of its goal.
    pub fn step(&mut self, dt: f32, near: f32) -> bool {
        if self.at == self.goal && self.speed == 0. {
            return false;
        }
        let [pull, drag] = self.pull;
        let parts = (dt / 0.004).ceil().max(1.);
        for _ in 0..parts as usize {
            self.speed += ((self.goal - self.at) * pull - self.speed * drag) * dt / parts;
            self.at += self.speed * dt / parts;
        }
        let far = (self.goal - self.at).abs() > near || self.speed.abs() > near * 20.;
        if !far || settings::reduced_motion() {
            (self.at, self.speed) = (self.goal, 0.);
        }
        true
    }
}

/// Ink in a box up to `front` points, from its foot or from its left side.
pub fn tank(from: From, live: &Live<[f32; 4]>, front: f32, wave: f32, phase: f32) -> El {
    let colors = theme::ink()
        .wet
        .map_or([Color::WHITE; 3], |ink| [ink.deep, ink.blue, ink.edge]);
    fill(from, live, [front, wave, phase], colors, 0.)
}

/// Each timeline track shows a different slice of the same moving front.
pub fn track(live: &Live<[f32; 4]>, start: f32) -> El {
    let [front, wave, phase, _] = live.get();
    let Some(ink) = theme::ink().wet else {
        return el();
    };
    fill(
        From::Left,
        live,
        [front, wave, phase],
        [ink.deep, ink.blue, ink.edge],
        start,
    )
}

/// `tank` from the foot, in colours of its own.
pub fn pool(live: &Live<[f32; 4]>, front: f32, wave: f32, phase: f32, colors: [Color; 3]) -> El {
    fill(From::Foot, live, [front, wave, phase], colors, 0.)
}

fn fill(
    from: From,
    live: &Live<[f32; 4]>,
    [front, wave, phase]: [f32; 3],
    [deep, blue, edge]: [Color; 3],
    start: f32,
) -> El {
    static SPEC: OnceLock<ShaderSpec> = OnceLock::new();
    let whole = el().pin(Some(0.), Some(0.), Some(0.), Some(0.)).inert();
    let Some(ink) = theme::ink().wet else {
        return whole;
    };
    let wave = if settings::reduced_motion() { 0. } else { wave };
    live.snap([front, wave, phase, from as u8 as f32]);
    let spec = SPEC
        .get_or_init(|| ShaderSpec::new(include_str!("wet/tank.wgsl")))
        .clone();
    whole.shader(
        ElementShader::new(spec)
            .live_vec4(live)
            .uniform_color(deep)
            .uniform_color(blue)
            .uniform_color(edge)
            .uniform_color(ink.line)
            .uniform_f32(start),
    )
}

/// How quickly ink runs around a picture.
const RUN: [f32; 2] = [70., 15.];

/// Runs ink around `picture` while the pointer is on `control`, from where it came in.
/// `build` gets the ink to lay over the picture.
pub fn edged(key: impl Into<String>, build: impl FnOnce(Option<El>) -> El) -> El {
    if theme::ink().wet.is_none() {
        return build(None);
    }
    edged_row(name(&key.into()), build)
}

pub fn edged_row(key: impl Into<String>, build: impl FnOnce(Option<El>) -> El) -> El {
    static SPEC: OnceLock<ShaderSpec> = OnceLock::new();
    let Some(ink) = theme::ink().wet else {
        return build(None);
    };
    let key = key.into();
    let live = POOLS.with_borrow(|pools| pools.by_key.get(&key).map(|pool| pool.live.clone()));
    let line = live.map(|live| {
        let spec = SPEC
            .get_or_init(|| ShaderSpec::new(include_str!("wet/edge.wgsl")))
            .clone();
        el().pin(Some(0.), Some(0.), Some(0.), Some(0.))
            .inert()
            .shader(
                ElementShader::new(spec)
                    .live_vec4(&live)
                    .uniform_color(ink.deep)
                    .uniform_color(ink.blue)
                    .uniform_color(ink.edge),
            )
    });
    let (leaving, moving) = (key.clone(), key);
    build(line)
        .chain_on_hover_change_handler(BoolHandler::any(move |on, tx| {
            // It comes with the first move, which says where from.
            if !on {
                touch(&leaving, false, From::Foot, tx);
            }
        }))
        .on_pointer_move_any(move |event, tx| {
            let there = POOLS
                .with_borrow(|pools| pools.by_key.get(&moving).is_some_and(|pool| pool.goal > 0.));
            if there {
                return;
            }
            let start = around([event.x, event.y], [event.w, event.h]);
            touch(&moving, true, From::Foot, tx);
            POOLS.with_borrow_mut(|pools| {
                if let Some(pool) = pools.by_key.get_mut(&moving) {
                    pool.rise = RUN;
                    pool.start = Some(start);
                    pool.show();
                }
            });
        })
}

/// The nearest place on the edge of a box, from 0 at the top left corner once around to 1.
fn around([x, y]: [f32; 2], [w, h]: [f32; 2]) -> f32 {
    let near = [y, w - x, h - y, x];
    let side = (0..4)
        .min_by(|a, b| near[*a].total_cmp(&near[*b]))
        .unwrap_or(0);
    let along = [x, w + y, 2. * w + h - x, 2. * (w + h) - y][side];
    (along / (2. * (w + h)).max(1.)).clamp(0., 1.)
}

/// How a tick box, a bar or a switch fills.
const TICK: [f32; 2] = [240., 17.];

struct Level {
    spring: Spring,
    phase: f32,
    live: Live<[f32; 4]>,
}

#[derive(Default)]
struct Levels {
    by_key: HashMap<String, Level>,
    at: Option<f64>,
}

thread_local! {
    static LEVELS: RefCell<Levels> = RefCell::default();
}

impl Level {
    fn show(&self) {
        let still = settings::reduced_motion();
        let wave = if still {
            0.
        } else {
            (self.spring.speed.abs() * 0.022).min(4.)
        };
        self.live.snap([self.spring.at, wave, self.phase, 0.]);
    }
}

/// Moves what `key` names towards `goal` points. It is there at once the first time.
fn toward<T>(key: String, goal: f32, spring: [f32; 2], read: impl FnOnce(&Level) -> T) -> T {
    LEVELS.with_borrow_mut(|levels| {
        if levels.by_key.len() > 400 {
            levels.by_key.clear();
        }
        let level = levels.by_key.entry(key).or_insert_with(|| Level {
            spring: Spring::new(goal, spring),
            phase: 0.,
            live: Live::new([0.; 4]),
        });
        level.spring.goal = goal;
        if settings::reduced_motion() {
            level.spring.at = goal;
            level.spring.speed = 0.;
        }
        level.show();
        read(level)
    })
}

/// Ink that stands `goal` points high in a box.
pub fn height(key: String, goal: f32, colors: [Color; 3]) -> El {
    toward(key, goal, TICK, |level| {
        let [front, wave, phase, _] = level.live.get();
        pool(&level.live, front, wave, phase, colors)
    })
}

pub(crate) fn permission_front(key: String, goal: f32) -> [f32; 4] {
    level_front(key, goal, [62., 11.])
}

pub(crate) fn level_front(key: String, goal: f32, spring: [f32; 2]) -> [f32; 4] {
    toward(key, goal, spring, |level| {
        [level.spring.at, level.spring.speed, level.phase, 0.]
    })
}

pub(crate) fn kick_level(key: &str, speed: f32) {
    if !settings::reduced_motion() {
        LEVELS.with_borrow_mut(|levels| {
            if let Some(level) = levels.by_key.get_mut(key) {
                level.spring.speed = speed;
            }
        });
    }
}

/// Ink that fills a small box `reach` points high while `on`.
pub fn level(key: String, on: bool, reach: f32) -> Option<El> {
    let ink = theme::ink().wet?;
    let goal = if on { reach + 1. } else { -1. };
    Some(height(key, goal, [ink.deep, ink.blue, ink.edge]))
}

/// How far a thumb is on its way of `reach` points, and the ink it draws behind it while it moves.
pub fn slide(key: String, on: bool, reach: f32) -> (f32, Option<El>) {
    toward(key, if on { reach } else { 0. }, TICK, |level| {
        let progress = level.spring.at / reach;
        let ink = (progress >= 0.02 && level.spring.speed.abs() > 0.).then(|| {
            let wave = (1.1 * level.spring.speed.abs() / reach).min(6.);
            tank(
                From::Switch,
                &level.live,
                50. * progress - 3.,
                wave,
                level.phase,
            )
        });
        (level.spring.at, ink)
    })
}

/// True while something moves that the view has to be built for.
fn poll_levels(now: f64, tx: &mut Tx) -> bool {
    LEVELS.with_borrow_mut(|levels| {
        let dt = levels.at.map_or(1. / 120., |at| (now - at).clamp(0., 0.05)) as f32;
        let mut moving = false;
        for level in levels.by_key.values_mut() {
            if level.spring.step(dt, 0.05) {
                level.phase += dt;
                level.show();
                moving = true;
            }
        }
        levels.at = moving.then_some(now);
        if moving {
            tx.wake_at(now);
        }
        moving
    })
}
