//! First launch in Wet ink.

use std::sync::OnceLock;

use ink_provider::{Provider, program::catalog::configured};
use rune::{
    Color, Cx, Drag, El, ElementShader, Key, KeyEvent, Live, Phase, ShaderSpec, TextStyle, Tx, col,
    el, row, text,
};
use rune_kit::ButtonVariant;

use crate::{
    brand, chat, chrome,
    settings::{self, Panel, change, prefs, t, tf},
    state::Ink,
    tabs, tabs_home,
    theme::{self, ink, kit},
    wet::Spring,
    widgets::{Button, keyboard_button},
};

const PHONE: [f32; 2] = [390., 844.];
const LEAST: f32 = 40.;
const FULL: f64 = 0.62;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Step {
    Welcome,
    Agents,
    Draw,
}

struct Agent {
    provider: Provider,
    priority: Option<usize>,
    fill: Spring,
    live: Live<[f32; 4]>,
}

struct Draft {
    from: [f32; 2],
    to: [f32; 2],
    level: Spring,
    wave: f32,
    done: Option<f64>,
    live: Live<[f32; 4]>,
}

struct Drop {
    y: f32,
    radius: f32,
    speed: f32,
    falls: bool,
    wait: f32,
}

pub(super) struct First {
    step: Step,
    agents: Option<Vec<Agent>>,
    size: [f32; 2],
    pointer: [f32; 2],
    surface: Spring,
    bow: Spring,
    nib: Spring,
    tip: Spring,
    drop: Drop,
    splash: f32,
    splash_at: f32,
    phase: f32,
    words_age: f32,
    rise: Live<[f32; 2]>,
    fade: Live<f32>,
    pressed: bool,
    drawn: Option<Draft>,
    small: bool,
    leaving: Option<Leaving>,
    at: Option<f64>,
    sea: Live<[f32; 4]>,
    pen: Live<[f32; 4]>,
    fall: Live<[f32; 4]>,
    ripple: Live<[f32; 4]>,
}

struct Leaving {
    front: Spring,
    end: Spring,
    phase: f32,
    waves: Live<[f32; 4]>,
    time: Live<[f32; 4]>,
}

impl First {
    fn new() -> Self {
        let size = [1440., 900.];
        let mut first = Self {
            step: Step::Welcome,
            agents: None,
            size,
            pointer: [size[0] / 2., 0.],
            surface: Spring::new(size[1] + 60., [42., 11.]),
            bow: Spring::new(70., [50., 13.]),
            nib: Spring::new(-size[1] * 0.6, [46., 11.]),
            tip: Spring::new(size[0] / 2., [60., 12.]),
            drop: Drop::new(0.5),
            splash: 0.,
            splash_at: size[0] / 2.,
            phase: 0.,
            words_age: 0.,
            rise: Live::new([0., 26.]),
            fade: Live::new(0.),
            pressed: false,
            drawn: None,
            small: false,
            leaving: None,
            at: None,
            sea: Live::new([0.; 4]),
            pen: Live::new([0.; 4]),
            fall: Live::new([0.; 4]),
            ripple: Live::new([0.; 4]),
        };
        first.lay();
        if settings::reduced_motion() {
            first.rest();
        }
        first
    }

    pub fn is_leaving(&self) -> bool {
        self.leaving.is_some()
    }

    fn lay(&mut self) {
        let [_, height] = self.size;
        let [surface, bow] = match self.step {
            Step::Welcome => [height * 0.47, 70.],
            Step::Agents => [height * 0.26, 46.],
            Step::Draw => [height - 64. * self.unit(), 14.],
        };
        self.surface.goal = surface;
        self.bow.goal = bow;
        self.nib.goal = if self.step == Step::Welcome {
            0.
        } else {
            -height * 0.75
        };
    }

    fn rest(&mut self) {
        for spring in [
            &mut self.surface,
            &mut self.bow,
            &mut self.nib,
            &mut self.tip,
        ] {
            (spring.at, spring.speed) = (spring.goal, 0.);
        }
        (self.splash, self.drop.radius) = (0., 0.);
        self.words_age = 0.6;
        self.rise.snap([0., 0.]);
        self.fade.snap(1.);
    }

    fn reveal_words(&mut self, dt: f32) -> bool {
        self.words_age += dt;
        let ease = |duration: f32, bezier| {
            ink_model::Ease::Curve(ink_model::Curve { bezier })
                .ease(self.words_age / duration, duration * 1000.)
        };
        let rise = ease(0.6, [0.2, 1., 0.3, 1.]);
        self.rise.snap([0., (1. - rise) * 26.]);
        self.fade.snap(ease(0.35, [0.25, 0.1, 0.25, 1.]));
        self.words_age < 0.6
    }

    fn resize(&mut self, size: [f32; 2]) {
        if self.size == size {
            return;
        }
        let first = self.phase == 0.;
        self.size = size;
        self.tip.goal = size[0] / 2.;
        self.lay();
        if first {
            self.pointer = [size[0] / 2., 0.];
            self.tip.at = self.tip.goal;
            self.surface.at = size[1] + 60.;
            self.nib.at = -size[1] * 0.6;
        }
        if settings::reduced_motion() {
            self.rest();
        }
    }

    fn unit(&self) -> f32 {
        self.size[0] / 1000.
    }

    fn nib_height(&self) -> f32 {
        self.size[1] * 0.40
    }

    fn tip_at(&self) -> [f32; 2] {
        // It stays over the surface, also in a window that is low.
        let y = (self.surface.at - 46. * self.unit()).min(self.size[1] * 0.53);
        [self.tip.at, y + self.nib.at]
    }

    fn show(&self) {
        let [x, y] = self.tip_at();
        self.sea
            .snap([self.surface.at, self.bow.at, self.phase, self.splash]);
        let lean = (self.tip.speed * 0.02).clamp(-5., 5.).to_radians();
        self.pen.snap([x, y, self.nib_height(), lean]);
        let radius = self.drop.radius * self.unit();
        self.fall.snap([x, self.drop.y, radius, self.splash_at]);
        let stir = !settings::reduced_motion()
            && (self.pointer[1] - self.surface.at).abs() < 46. * self.unit();
        self.ripple.snap([
            self.pointer[0],
            f32::from(u8::from(stir)),
            (self.drop.speed * 0.0009).min(0.6),
            0.,
        ]);
    }

    fn drip(&mut self, dt: f32) -> bool {
        let unit = self.unit();
        let [x, tip] = self.tip_at();
        let drop = &mut self.drop;
        if !drop.falls {
            if self.step != Step::Welcome {
                return false;
            }
            drop.wait -= dt;
            if drop.wait < 0. {
                drop.radius += dt * 5.5;
            }
            drop.y = tip + drop.radius * 0.72 * unit;
            if drop.radius > 11. {
                (drop.falls, drop.speed) = (true, 10.);
            }
            return false;
        }
        drop.speed += 1500. * dt;
        drop.y += drop.speed * unit * dt;
        if drop.y <= self.surface.at + 6. * unit {
            return false;
        }
        self.splash = (self.splash + if self.pressed { 3.2 } else { 2.1 }).min(3.4);
        self.splash_at = x;
        self.drop = Drop::new(1.1);
        true
    }
}

impl Drop {
    fn new(wait: f32) -> Self {
        Self {
            y: 0.,
            radius: 0.,
            speed: 0.,
            falls: false,
            wait,
        }
    }
}

pub(super) fn begin(s: &mut Ink) {
    let setup = &mut s.ext.onboarding;
    setup.step = None;
    setup.reveal = None;
    setup.discover = false;
    setup.first = Some(Box::new(First::new()));
    s.link.run(chat::installed::discover, |s, found, tx| {
        let Some(first) = state(s).filter(|first| !first.is_leaving() && first.agents.is_none())
        else {
            return;
        };
        let saved = prefs();
        let known = |found: &Provider| saved.providers.iter().position(|p| configured(found, p));
        let any = found.iter().any(|p| known(p).is_some());
        first.agents = Some(
            found
                .into_iter()
                .enumerate()
                .map(|(at, provider)| {
                    let priority = if any {
                        known(&provider)
                    } else {
                        (at == 0).then_some(0)
                    };
                    let mut fill = Spring::new(0., [70., 11.]);
                    if first.step == Step::Agents && priority.is_some() {
                        fill.goal = 1.;
                    }
                    Agent {
                        priority,
                        provider,
                        fill,
                        live: Live::new([0.; 4]),
                    }
                })
                .collect(),
        );
        tx.wake_at(tx.clock());
    });
}

fn state(s: &mut Ink) -> Option<&mut First> {
    s.ext.onboarding.first.as_deref_mut()
}

pub(super) fn choose_agents(s: &mut Ink, tx: &mut Tx) {
    go(s, Step::Agents, tx);
}

fn go(s: &mut Ink, step: Step, tx: &mut Tx) {
    let Some(first) = state(s) else {
        return;
    };
    first.step = step;
    first.pressed = false;
    first.words_age = 0.;
    first.reveal_words(0.);
    first.lay();
    for agent in first.agents.iter_mut().flatten() {
        agent.fill.goal = f32::from(u8::from(agent.priority.is_some() && step == Step::Agents));
    }
    if settings::reduced_motion() {
        first.rest();
    }
    tx.blur();
    tx.wake_at(tx.clock());
}

fn next(s: &mut Ink, tx: &mut Tx) {
    let Some(first) = state(s) else {
        return;
    };
    match first.step {
        Step::Welcome if settings::reduced_motion() => go(s, Step::Agents, tx),
        Step::Welcome => {
            first.pressed = true;
            if !first.drop.falls {
                first.drop.radius = first.drop.radius.max(9.);
                (first.drop.falls, first.drop.speed) = (true, 40.);
            }
            tx.wake_at(tx.clock());
        }
        Step::Agents => {
            keep_agents(s);
            go(s, Step::Draw, tx);
        }
        Step::Draw if first.drawn.is_none() => make(s, PHONE, tx),
        Step::Draw => {}
    }
}

fn chosen(agents: &[Agent]) -> Vec<&Provider> {
    let mut ordered: Vec<_> = agents
        .iter()
        .filter_map(|agent| Some((agent.priority?, &agent.provider)))
        .collect();
    ordered.sort_by_key(|&(priority, _)| priority);
    ordered.into_iter().map(|(_, provider)| provider).collect()
}

fn keep_agents(s: &mut Ink) {
    let Some(agents) = state(s).and_then(|first| first.agents.as_deref()) else {
        return;
    };
    // Chat uses the first provider for a fresh conversation. Keep custom paths and model options.
    change(|prefs| {
        for provider in chosen(agents).into_iter().rev() {
            let saved = prefs.providers.iter().position(|p| configured(provider, p));
            let selected = match saved {
                Some(i) => prefs.providers.remove(i),
                None => provider.clone(),
            };
            prefs.providers.insert(0, selected);
        }
    });
}

/// Leaves with a wave. What `then` brings is behind it.
fn leave(s: &mut Ink, tx: &mut Tx, then: impl FnOnce(&mut Ink, &mut Tx)) {
    let Some(first) = state(s).filter(|first| !first.is_leaving()) else {
        return;
    };
    let still = settings::reduced_motion();
    let mut leaving = Leaving {
        front: Spring::new(-60., [95., 18.]),
        end: Spring::new(-60., [46., 13.]),
        phase: 0.,
        waves: Live::new([-60., -60., 0., 0.]),
        time: Live::new([0.; 4]),
    };
    let height = first.size[1] + 80.;
    (leaving.front.goal, leaving.end.goal) = (height, height);
    first.leaving = Some(leaving);
    if still {
        s.ext.onboarding.first = None;
    }
    tx.blur();
    then(s, tx);
    tx.wake_at(tx.clock());
}

fn make(s: &mut Ink, size: [f32; 2], tx: &mut Tx) {
    leave(s, tx, |s, _| tabs_home::create_sheet(s, size));
}

fn home(s: &mut Ink, tx: &mut Tx) {
    leave(s, tx, |s, _| tabs::go_home(s));
}

fn connect(s: &mut Ink, tx: &mut Tx) {
    leave(s, tx, |s, tx| {
        tabs::go_home(s);
        settings::open(s, Panel::Connect, tx);
    });
}

pub fn key(s: &mut Ink, e: &KeyEvent, tx: &mut Tx) -> bool {
    match e.key {
        Key::Enter => next(s, tx),
        Key::Escape => leave(s, tx, |_, _| {}),
        _ => {}
    }
    e.key != Key::Tab
}

/// Moves everything on by one frame. True when the view has to be built again.
pub fn poll(s: &mut Ink, now: f64, tx: &mut Tx) -> bool {
    let still = settings::reduced_motion();
    let Some(first) = state(s) else {
        return false;
    };
    let dt = first.at.map_or(1. / 120., |at| (now - at).clamp(0., 0.05)) as f32;
    first.at = Some(now);
    if let Some(leaving) = &mut first.leaving {
        leaving.phase += dt;
        leaving.front.step(dt, 0.5);
        leaving.end.step(dt, 0.5);
        let wave = |speed: f32| (speed.abs() * 0.02).min(40.);
        leaving.waves.snap([
            leaving.front.at,
            leaving.end.at.min(leaving.front.at),
            wave(leaving.front.speed),
            wave(leaving.end.speed),
        ]);
        leaving.time.snap([leaving.phase, 0., 0., 0.]);
        tx.wake_at(now);
        if leaving.end.at > first.size[1] + 40. {
            s.ext.onboarding.first = None;
            return true;
        }
        return false;
    }
    let mut again = false;
    let near = 0.05;
    let mut moving = first.surface.step(dt, near);
    moving |= first.bow.step(dt, near);
    moving |= first.nib.step(dt, near);
    let center = first.size[0] / 2.;
    if first.step == Step::Welcome && !still {
        first.tip.goal = center + (first.pointer[0] - center) * 0.05;
        moving |= first.tip.step(dt, near);
    }
    for agent in first.agents.iter_mut().flatten() {
        again |= agent.fill.step(dt, 0.003);
    }
    let landed = if still {
        first.rest();
        first.pressed
    } else {
        if first.words_age < 0.6 {
            moving |= first.reveal_words(dt);
        }
        moving |= first.step == Step::Welcome || first.splash > 0.01;
        if moving || again || first.drawn.is_some() {
            first.phase += dt;
        }
        first.splash *= (-dt * 1.5).exp();
        first.drip(dt) && first.pressed
    };
    first.show();
    let mut ready = None;
    if let Some(drawn) = &mut first.drawn {
        drawn.wave = if still {
            0.
        } else {
            drawn.wave * (-dt * 5.).exp()
        };
        again |= drawn.level.step(dt, 0.003) || drawn.wave > 0.2;
        let due = drawn.done.map(|at| at + if still { 0. } else { FULL });
        ready = due.filter(|due| now >= *due).map(|_| drawn.size());
        moving |= due.is_some();
    }
    if !still && (moving || again) {
        tx.wake_at(now);
    }
    if landed {
        go(s, Step::Agents, tx);
        again = true;
    }
    if let Some(size) = ready {
        make(s, size, tx);
        again = true;
    }
    again
}

impl Draft {
    fn size(&self) -> [f32; 2] {
        [0, 1].map(|i| (self.to[i] - self.from[i]).abs().round())
    }
}

fn draw(s: &mut Ink, drag: &mut Drag, tx: &mut Tx) {
    let Some(first) = state(s) else {
        return;
    };
    if first
        .drawn
        .as_ref()
        .is_some_and(|drawn| drawn.done.is_some())
    {
        return;
    }
    let at = [
        drag.x.clamp(0., first.size[0]),
        drag.y.clamp(0., first.size[1]),
    ];
    match drag.phase {
        Phase::Down => {
            let mut level = Spring::new(0.1, [60., 9.]);
            level.goal = 0.55;
            first.drawn = Some(Draft {
                from: at,
                to: at,
                level,
                wave: 0.,
                done: None,
                live: Live::new([0.; 4]),
            });
        }
        phase => {
            let Some(drawn) = first.drawn.as_mut().filter(|drawn| drawn.done.is_none()) else {
                return;
            };
            let moved = (at[0] - drawn.to[0]).hypot(at[1] - drawn.to[1]);
            drawn.wave += moved * 0.1;
            drawn.to = at;
            if phase == Phase::Up {
                let [w, h] = drawn.size();
                if drag.cancelled() || w < LEAST || h < LEAST {
                    first.small = !drag.cancelled();
                    first.drawn = None;
                } else {
                    drawn.level.pull = [120., 15.];
                    drawn.level.goal = 1.02;
                    drawn.done = Some(tx.clock());
                }
            }
        }
    }
    tx.wake_at(tx.clock());
}

fn sky(first: &First) -> El {
    static SPEC: OnceLock<ShaderSpec> = OnceLock::new();
    let whole = el()
        .key("first/ink")
        .pin(Some(0.), Some(0.), Some(0.), Some(0.))
        .inert();
    let Some(wet) = ink().wet else {
        return whole;
    };
    first.show();
    let spec = SPEC
        .get_or_init(|| ShaderSpec::new(include_str!("../wet/first.wgsl")))
        .clone();
    whole.shader(
        ElementShader::new(spec)
            .live_vec4(&first.sea)
            .live_vec4(&first.pen)
            .live_vec4(&first.fall)
            .uniform_color(wet.deep)
            .uniform_color(wet.blue)
            .uniform_color(wet.edge)
            .uniform_color(wet.line)
            .live_vec4(&first.ripple),
    )
}

fn main_button(label: &str) -> El {
    let caption = label.to_owned();
    keyboard_button(
        Button::new(label)
            .variant(ButtonVariant::Contrast)
            .label_with(move |font, color| {
                text(&caption)
                    .font(TextStyle { size: 13., ..font }.lh(16.))
                    .color(color)
            })
            .on_press(next)
            .build(&theme::action_kit(ButtonVariant::Contrast))
            .key("first/next")
            .h(40.)
            .px(15.)
            .min_w(200.),
    )
}

fn quiet(key: &'static str, label: &'static str, press: fn(&mut Ink, &mut Tx)) -> El {
    let k = &*kit();
    k.interactive_with(
        row()
            .key(key)
            .h(32.)
            .px(13.)
            .center()
            .role("button")
            .label(t(label))
            .focusable(true)
            .press_on_return()
            .focus_ring(1.5, 1., k.c.border_focus),
        Color::WHITE.alpha(0.07),
        Color::WHITE.alpha(0.12),
    )
    .on_press(press)
    .child(text(t(label)).font(k.ty.ui).color(k.c.text_weak))
}

fn words(first: &First, title: &str, about: &str, low: bool) -> El {
    let k = &*kit();
    let [size, line] = if low { [34., 40.] } else { [44., 52.] };
    let headline = TextStyle {
        size,
        ..ink().display
    };
    col()
        .key(format!("first/{:?}", first.step))
        .transition(rune::Transition::none())
        .live_offset(&first.rise)
        .live_opacity(&first.fade)
        .w_full()
        .items_center()
        .child(
            text(title)
                .font(headline.lh(line).tracking(-size * 0.03))
                .color(k.c.text_base)
                .role("heading"),
        )
        .child(
            text(about)
                .font(
                    TextStyle {
                        size: 15.,
                        ..k.ty.ui
                    }
                    .lh(22.),
                )
                .color(theme::between(k.c.text_muted, k.c.text_weak, 0.2))
                .mt(if low { 6. } else { 10. })
                .mb(if low { 16. } else { 28. }),
        )
}

fn fill(live: &Live<[f32; 4]>, mut wave: [f32; 4], [from, to, base]: [Color; 3]) -> El {
    static SPEC: OnceLock<ShaderSpec> = OnceLock::new();
    if settings::reduced_motion() {
        wave[1] = 0.;
    }
    live.snap(wave);
    let spec = SPEC.get_or_init(|| ShaderSpec::new(include_str!("fill.wgsl")));
    el().pin(Some(0.), Some(0.), Some(0.), Some(0.))
        .inert()
        .shader(
            ElementShader::new(spec.clone())
                .live_vec4(live)
                .uniform_color(from)
                .uniform_color(to)
                .uniform_color(base)
                .uniform_color(kit().c.bg_base),
        )
}

fn card(first: &First, agent: &Agent, at: usize, wide: f32, tall: f32) -> El {
    let k = &*kit();
    let name = agent.provider.name.as_str();
    let wet = ink().wet;
    let ends = wet.map_or([k.c.text_base; 2], |wet| wet.agent(name));
    let bed = match wet {
        Some(wet) if ends == wet.codex => theme::between(ends[0], wet.deep, 0.18),
        Some(wet) if ends == wet.other => theme::between(ends[0], wet.blue, 0.25),
        _ => ends[0],
    };
    let level = agent.fill.at.clamp(0., 1.);
    let active = (0.01..=0.99).contains(&level);
    let wave = if active {
        (agent.fill.speed.abs() * 8.).min(20.) + 2.5
    } else {
        0.
    };
    let rim = f32::from(u8::from(active));
    let mark = wide.clamp(1., 120.);
    let top = if tall < 216. { 6. } else { 20. };
    let name_y = if tall < 216. { 125. } else { 151. };
    let label = if agent.priority.is_some() {
        t("Draws with you")
    } else {
        t("Click to let in")
    };
    col()
        .key(format!("first/agent/{}", agent.provider.id))
        .size(wide, tall)
        .items_center()
        .fill(k.c.bg_base)
        .border(1., k.c.border_base)
        .role("checkbox")
        .label(name)
        .checked(agent.priority.is_some())
        .focusable(true)
        .press_on_return()
        .focus_ring(2., 2., k.c.border_focus)
        .on_press(move |s: &mut Ink, tx: &mut Tx| {
            let Some(agents) = state(s).and_then(|first| first.agents.as_mut()) else {
                return;
            };
            let next = agents
                .iter()
                .filter_map(|a| a.priority)
                .max()
                .map_or(0, |i| i + 1);
            let Some(agent) = agents.get_mut(at) else {
                return;
            };
            agent.priority = agent.priority.is_none().then_some(next);
            agent.fill.goal = f32::from(u8::from(agent.priority.is_some()));
            tx.wake_at(tx.clock());
        })
        .child(fill(
            &agent.live,
            [level * (tall + 8.), wave, first.phase + at as f32, rim],
            [ends[0], ends[1], bed],
        ))
        .child(chat::agent_drop_at(ends, mark, &first.sea).absolute((wide - mark) / 2., top))
        .child(
            text(name)
                .mt(name_y)
                .font(
                    TextStyle {
                        size: 14.,
                        ..k.ty.ui_medium
                    }
                    .lh(18.),
                )
                .color(k.c.text_base)
                .max_w(wide - 10.)
                .truncate(),
        )
        .child(
            text(label)
                .font(k.ty.ui)
                .color(if level > 0.5 {
                    Color::WHITE
                } else {
                    k.c.text_weak
                })
                .mt(if tall < 216. { 4. } else { 7. })
                .max_w(wide - 10.)
                .truncate(),
        )
}

fn go_on(agents: &[Agent]) -> String {
    match chosen(agents).as_slice() {
        [] => t("Go on alone").to_owned(),
        [one] => tf("Go on with {0}", &[&one.name]),
        [one, two] => tf("Go on with {0} and {1}", &[&one.name, &two.name]),
        selected => tf("Go on with {0} agents", &[&selected.len().to_string()]),
    }
}

fn drawn(first: &First) -> Option<El> {
    let k = &*kit();
    let drawn = first.drawn.as_ref()?;
    let wet = ink().wet?;
    let [w, h] = drawn.size();
    let [x, y] = [0, 1].map(|i| drawn.from[i].min(drawn.to[i]));
    let level = drawn.level.at.clamp(0., 1.);
    let wave = if settings::reduced_motion() {
        0.
    } else {
        (drawn.wave + drawn.level.speed.abs() * 14.)
            .clamp(2., 26.)
            .min(h * 0.2)
    };
    // The gradient spans the fill path, including the highest crest.
    let crest = (0..=16)
        .map(|i| {
            let u = i as f32 / 16.;
            let dy =
                (u * 7. + first.phase * 6.).sin() * 0.6 + (u * 13. - first.phase * 9.).sin() * 0.4;
            (level * h + wave * dy).min(h)
        })
        .fold(1., f32::max);
    let [width, height] = first.size;
    let label_y = if y + h + 34. > height {
        (y - 34.).max(0.)
    } else {
        y + h + 14.
    };
    let label_width = if w >= 1000. || h >= 1000. { 100. } else { 84. };
    let size = row()
        .absolute(
            (x + (w - label_width) * 0.5).clamp(0., (width - label_width).max(0.)),
            label_y,
        )
        .size(label_width, 20.)
        .center()
        .fill(Color::WHITE)
        .inert()
        .child(
            text(format!("{w:.0} × {h:.0}"))
                .font(k.ty.mono)
                .color(Color::BLACK),
        );
    Some(
        el().key("first/drawing")
            .pin(Some(0.), Some(0.), Some(0.), Some(0.))
            .inert()
            .child(el().absolute(x, y).size(w, h).fill(k.c.bg_base).child(fill(
                &drawn.live,
                [level * h, wave, first.phase, -crest],
                [wet.deep, wet.blue, wet.edge],
            )))
            .child(brand::corners(w + 12., h + 12., 13., Color::WHITE).absolute(x - 6., y - 6.))
            .children((w >= LEAST && h >= LEAST).then_some(size)),
    )
}

fn body(first: &First, [width, height]: [f32; 2]) -> El {
    let low = height <= 760.;
    let place = |share: f32| {
        col()
            .key("first/content")
            .absolute(0., share * height)
            .w(width)
    };
    let mut out = el()
        .key("setup")
        .w_full()
        .h_full()
        .fill(Color::BLACK)
        .hit()
        .on_pointer_move_local(|s: &mut Ink, event, _| {
            if let Some(first) = state(s) {
                first.pointer = [event.x, event.y];
                first.show();
            }
        })
        .child(sky(first));
    match first.step {
        Step::Welcome => {
            let page = words(
                first,
                t("Welcome to Ink"),
                t("Design on one canvas, together with the agents you already use."),
                low,
            )
            .child(main_button(t("Get started")))
            .child(quiet("first/skip", "Go straight in", home).mt(10.));
            out = out.child(place(0.545).child(page));
        }
        Step::Agents => {
            let agents = first.agents.as_deref().unwrap_or_default();
            let about = match first.agents.as_deref() {
                None => t("Looking for agents on this computer…"),
                Some([]) => t("Ink found no agent on this computer. You can add one any time."),
                Some(_) if cfg!(target_os = "macos") => {
                    t("These are on this Mac. You decide what each one may do, any time.")
                }
                Some(_) => {
                    t("These are on this computer. You decide what each one may do, any time.")
                }
            };
            let tall = if low { 180. } else { 216. };
            let wide = ((width - 36.) / agents.len().max(1) as f32 - 12.).min(196.);
            let cards = row().gap(12.).mb(if low { 16. } else { 28. }).children(
                agents
                    .iter()
                    .enumerate()
                    .map(|(at, agent)| card(first, agent, at, wide, tall)),
            );
            let page = words(first, t("Who draws with you?"), about, low)
                .children((!agents.is_empty()).then_some(cards))
                .child(main_button(&go_on(agents)))
                .child(quiet("first/connect", "Connect another tool", connect).mt(10.));
            let needed = if low { 368. } else { 450. };
            out = out.child(place(0.33_f32.min(1. - needed / height)).child(page));
        }
        Step::Draw => {
            out = out
                .cursor(rune::Cursor::Crosshair)
                .role("group")
                .label(t("Draw a box"))
                .description(t(
                    "Drag anywhere to draw your first sheet, or press Enter for a phone sheet.",
                ))
                .on_drag(draw);
            if first.drawn.is_none() {
                let about = if first.small {
                    t("A little bigger, then let go.")
                } else {
                    t("Drag anywhere. It becomes your first sheet.")
                };
                let page = words(first, t("Draw a box"), about, low).inert();
                out = out.child(place(0.36).inert().child(page));
            }
            out = out.children(drawn(first)).child(
                row()
                    .key("first/footer")
                    .pin(Some(0.), None, Some(0.), Some(24.))
                    .justify_center()
                    .child(quiet("first/home", "Show me Home instead", home)),
            );
        }
    }
    out.child(
        el().key("first/titlebar")
            .absolute(0., 0.)
            .w_full()
            .h(chrome::TITLEBAR)
            .window_drag(),
    )
}

pub fn view(s: &Ink, cx: &Cx<Ink>) -> Option<El> {
    let first = s.ext.onboarding.first.as_ref()?;
    if first.is_leaving() {
        return None;
    }
    let (width, height) = cx.window_size();
    Some(
        body(first, [width, height]).on_layout(|s: &mut Ink, [_, _, w, h]| {
            s.view.size = [w, h];
            if let Some(first) = state(s) {
                first.resize([w, h]);
            }
        }),
    )
}

/// The screen on its way out, over what comes next.
pub fn leaving(s: &Ink) -> Option<El> {
    static SPEC: OnceLock<ShaderSpec> = OnceLock::new();
    let first = s.ext.onboarding.first.as_ref()?;
    let leaving = first.leaving.as_ref()?;
    let wet = ink().wet?;
    let spec = SPEC
        .get_or_init(|| ShaderSpec::new(include_str!("../wet/wash.wgsl")))
        .clone();
    Some(
        el().key("first/leaving")
            .pin(Some(0.), Some(0.), Some(0.), Some(0.))
            .inert()
            .a11y_hidden()
            .child(body(first, first.size).inert())
            .shader(
                ElementShader::new(spec)
                    .live_vec4(&leaving.waves)
                    .live_vec4(&leaving.time)
                    .uniform_color(wet.deep)
                    .uniform_color(wet.blue)
                    .uniform_color(wet.edge),
            ),
    )
}
