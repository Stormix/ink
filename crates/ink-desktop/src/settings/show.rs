//! The pictures on the settings page. Each one does what its setting does, so you can try it.

mod water;

use rune::{Color, Cursor, Drag, El, Key, Phase, Tx, WheelEvent, el, row, text};

use super::prefs::{Wheel, prefs};
use crate::{
    overlay,
    settings::{reduced_motion, t, tn},
    state::Ink,
    theme::{ink, kit},
    wet::Spring,
};

pub const TALL: f32 = 150.;
const WATER: f32 = 210.;
pub(super) const GAP: f32 = 20.;
const FOLLOW: [f32; 2] = [900., 46.];
const GLIDE: f32 = 46.;
const CELL: f32 = 15.;
const NEAR: f32 = 8.;

pub(super) fn card_width(width: f32) -> f32 {
    let columns = if width >= 980. {
        3.
    } else if width >= 640. {
        2.
    } else {
        1.
    };
    ((width - GAP * (columns - 1.)) / columns).floor()
}

#[derive(Clone, Copy)]
struct Thing {
    at: [f32; 2],
    speed: [f32; 2],
    held: bool,
}

impl Thing {
    const fn new(x: f32, y: f32) -> Self {
        Self {
            at: [x, y],
            speed: [0.; 2],
            held: false,
        }
    }
}

pub struct Show {
    water: water::Water,
    voice_held: bool,
    voice_until: f64,
    voice_time: f32,
    changes: Vec<Thing>,
    versions: Spring,
    wide: Spring,
    pub(super) shortcut: String,
    pub(super) modifiers: rune::Mods,
    phase: f32,
    snap: Thing,
    snapped: [Spring; 2],
    guide: Spring,
    guides: [Option<f32>; 2],
    pixel: Thing,
    pixel_pos: [Spring; 2],
    zoom: Spring,
    pan: [Spring; 2],
    glide: Thing,
    trail: Vec<[f32; 2]>,
    trail_elapsed: f32,
    throw_at: Option<f64>,
    grid: Spring,
    cells: Vec<[u8; 2]>,
    cursor: Option<[u8; 2]>,
    fills: bool,
    nudged: Spring,
    at: Option<f64>,
}

impl Default for Show {
    fn default() -> Self {
        let cells = (0..6u8).flat_map(|row| (0..=row * 2).map(move |x| [11 + x - row, 2 + row]));
        Self {
            water: water::Water::default(),
            voice_held: false,
            voice_until: 0.,
            voice_time: 0.,
            changes: Vec::new(),
            versions: Spring::new(30., [190., 17.]),
            wide: Spring::new(0., [60., 13.]),
            shortcut: String::new(),
            modifiers: Default::default(),
            phase: 0.,
            snap: Thing::new(189.2, 74.),
            snapped: [Spring::new(189.2, FOLLOW), Spring::new(74., FOLLOW)],
            guide: Spring::new(0., [190., 22.]),
            guides: [None; 2],
            pixel: Thing::new(127.84, 50.4),
            pixel_pos: [Spring::new(135., FOLLOW), Spring::new(45., FOLLOW)],
            zoom: Spring::new(1., [170., 24.]),
            pan: std::array::from_fn(|_| Spring::new(0., [170., 24.])),
            glide: Thing::new(68.8, 52.),
            trail: Vec::new(),
            trail_elapsed: 0.,
            throw_at: None,
            grid: Spring::new(1., [120., 18.]),
            cells: cells.collect(),
            cursor: None,
            fills: true,
            nudged: Spring::new(0., [700., 34.]),
            at: None,
        }
    }
}

fn show(s: &mut Ink) -> &mut Show {
    &mut s.ext.settings.show
}

fn voice_poll(s: &mut Ink, now: f64, tx: &mut Tx) -> bool {
    let width = super::window::content_width(s);
    let demo = show(s);
    let dt = demo.at.map_or(1. / 120., |at| (now - at).clamp(0., 0.05)) as f32;
    let active = demo.voice_held || now < demo.voice_until;
    let before = demo.voice_time;
    if active {
        demo.voice_time = if reduced_motion() { 1.5 } else { before + dt };
        let t = demo.voice_time;
        demo.water.hit(
            width / 2.,
            width,
            (t * 9.).sin() * (t * 3.7).sin() * 46.,
            34.,
        );
        demo.water.hit(
            width / 2. + (t * 5.).sin() * 120.,
            width,
            (t * 15.).sin() * 20.,
            18.,
        );
    } else {
        demo.voice_time = 0.;
    }
    let moved = demo.water.wave(width, dt) || before != demo.voice_time;
    if active && reduced_motion() {
        if !demo.voice_held {
            tx.wake_at(demo.voice_until);
        }
    } else if active || moved {
        tx.wake_at(now);
    }
    demo.at = (active || moved).then_some(now);
    moved || (active && !reduced_motion())
}

pub(super) fn voice(s: &Ink, width: f32) -> El {
    let demo = &s.ext.settings.show;
    let words = [
        "Turn",
        "Turn the",
        "Turn the pixel",
        "Turn the pixel grid",
        "Turn the pixel grid off",
    ];
    let spoken = ((demo.voice_time / 0.3).ceil() as usize).min(words.len());
    let sentence = words[..spoken].last();
    let k = &*kit();
    let label = t("Press and hold here, or Space");
    frame("show/voice", width, WATER)
        .role("button")
        .label(label)
        .description(t("This preview does not use your microphone."))
        .focusable(true)
        .press_on_return()
        .focus_ring(1.5, -1., k.c.border_focus)
        .on_pressing_change(|s: &mut Ink, active, tx| {
            show(s).voice_held = active;
            tx.wake_at(tx.clock());
        })
        .on_key(|s: &mut Ink, e, tx| {
            if !matches!(&e.key, Key::Text(key) if key == " ") {
                return false;
            }
            show(s).voice_held = true;
            tx.wake_at(tx.clock());
            true
        })
        .on_key_up(|s: &mut Ink, e, tx| {
            if !matches!(&e.key, Key::Text(key) if key == " ") {
                return false;
            }
            show(s).voice_held = false;
            tx.wake_at(tx.clock());
            true
        })
        .on_focus_lost(|s: &mut Ink, tx| {
            show(s).voice_held = false;
            tx.wake_at(tx.clock());
        })
        .on_press(|s: &mut Ink, tx: &mut Tx| {
            if tx.press_point().is_none() {
                show(s).voice_until = tx.clock() + 1.6;
            }
            tx.wake_at(tx.clock());
        })
        .child(demo.water.paint(width, WATER, WATER * 0.6))
        .child(
            row().absolute(0., 43.).w_full().center().inert().child(
                text(sentence.map_or(label, |phrase| t(phrase)))
                    .font(rune::TextStyle::new(20., 500.).lh(26.))
                    .color(if sentence.is_some() {
                        k.c.text_base
                    } else {
                        k.c.text_muted
                    }),
            ),
        )
        .child(
            row()
                .absolute(0., WATER - 32.)
                .w_full()
                .center()
                .inert()
                .child(
                    text(t("This preview does not use your microphone."))
                        .font(k.ty.ui)
                        .color(Color::WHITE),
                ),
        )
}

fn add_change(s: &mut Ink, tx: &mut Tx) {
    let width = card_width(super::window::content_width(s));
    let demo = show(s);
    if demo.changes.len() < 7 {
        let x = tx.press_point().map_or(width / 2., |point| point.x);
        demo.changes.push(Thing::new(x, -12.));
        tx.wake_at(tx.clock());
    }
}

fn files_poll(s: &mut Ink, now: f64, tx: &mut Tx) -> bool {
    let width = card_width(super::window::content_width(s));
    let p = prefs();
    let demo = show(s);
    let dt = demo.at.map_or(1. / 120., |at| (now - at).clamp(0., 0.05)) as f32;
    demo.wide.goal = if p.wide_colour { 1. } else { 0. };
    let mut moved = demo.wide.step(dt, 0.001) | demo.versions.step(dt, 0.01);
    let water = &mut demo.water;
    demo.changes.retain_mut(|change| {
        let floor = TALL - if p.autosave { 42. } else { 64. };
        if change.at[1] < floor {
            moved = true;
            change.speed[1] += 900. * dt;
            change.at[1] = if reduced_motion() {
                floor
            } else {
                (change.at[1] + change.speed[1] * dt).min(floor)
            };
        }
        if p.autosave && change.at[1] >= floor {
            water.hit(change.at[0], width, 150., 14.);
            return false;
        }
        true
    });
    moved |= water.wave(width, dt);
    if moved {
        demo.phase += dt;
        tx.wake_at(now);
    }
    demo.at = moved.then_some(now);
    moved
}

const HISTORY_LIMIT: usize = 90;

pub(super) fn versions(s: &Ink, width: f32) -> El {
    let k = &*kit();
    let history = if s.at_home {
        &s.history[..0]
    } else {
        &s.history[s.history.len().saturating_sub(HISTORY_LIMIT)..]
    };
    let example = history.is_empty();
    let count = if example {
        HISTORY_LIMIT
    } else {
        history.len()
    };
    let min = if example { 1. } else { 0. };
    let max = count as f32;
    let spring = s.ext.settings.show.versions;
    let at = spring.at.clamp(min, max);
    let goal = spring.goal.clamp(min, max);
    let step = goal as usize;
    let message = if example {
        t("Example only. Your history stays the same.")
    } else if step == 0 {
        t("Drag to see what changed")
    } else {
        history[step - 1].label.as_str()
    };
    let amount = if example {
        tn(step, "{0} day", "{0} days")
    } else {
        tn(step, "{0} step", "{0} steps")
    };
    let span = (width - 24.).max(1.);
    let gap = span / max;
    let x = 12. + at * gap;
    let blue = ink().wet.map_or(ink().selection, |wet| wet.blue);
    let bars = (0..count).map(|i| {
        let entry = history.get(i);
        let height = match entry {
            Some(edit) => 21. + edit.layers.len().min(8) as f32 * 2.,
            None if (i + 1) % 10 == 0 => 38.,
            None if (i + 1) % 5 == 0 => 32.,
            None => 24.,
        };
        let filled = (i as f32) < at && !entry.is_some_and(|edit| edit.undone);
        el().absolute(12. + i as f32 * gap, 100. - height)
            .size((gap - 1.).clamp(1., 3.), height)
            .fill(if filled { blue } else { k.c.layer_03 })
            .inert()
    });
    let set = move |s: &mut Ink, value: f32, tx: &mut Tx| {
        show(s).versions.goal = value.round().clamp(min, max);
        tx.wake_at(tx.clock());
    };
    frame("show/versions", width, TALL)
        .role("slider")
        .label(t("Older versions"))
        .description(message)
        .range_value(goal.into(), min.into(), max.into())
        .a11y_value(amount.clone())
        .focusable(true)
        .focus_ring(1.5, 0., k.c.border_focus)
        .cursor(Cursor::ResizeEw)
        .on_step(move |s: &mut Ink, by, tx| set(s, goal + by as f32, tx))
        .on_drag(move |s: &mut Ink, d: &mut Drag, tx| {
            if d.phase == Phase::Down {
                d.data_xy[0] = goal;
            }
            set(
                s,
                if d.cancelled() {
                    d.data_xy[0]
                } else {
                    (d.x - 12.) / gap
                },
                tx,
            );
        })
        .on_key(move |s: &mut Ink, e, tx| {
            let value = match e.key {
                Key::Left | Key::Down => goal - 1.,
                Key::Right | Key::Up => goal + 1.,
                Key::Home => min,
                Key::End => max,
                _ => return false,
            };
            set(s, value, tx);
            true
        })
        .child(
            text(message)
                .absolute(12., 12.)
                .font(k.ty.ui)
                .color(k.c.text_muted)
                .max_w(span)
                .truncate()
                .inert(),
        )
        .children(bars)
        .child(
            el().absolute(x - 1., 36.)
                .size(2., 73.)
                .fill(Color::WHITE)
                .inert(),
        )
        .child(
            row()
                .absolute((x - 34.).clamp(0., (width - 68.).max(0.)), 110.)
                .size(68., 18.)
                .fill(Color::WHITE)
                .center()
                .inert()
                .child(text(amount).font(k.ty.mono).color(Color::BLACK)),
        )
}

pub(super) fn wide(s: &Ink, width: f32) -> El {
    let demo = &s.ext.settings.show;
    let Some(wet) = ink().wet else { return el() };
    let front = demo.wide.at * (width + 30.) - 6.;
    let amplitude = (demo.wide.speed.abs() * 9.).min(16.);
    let mut fill = (0..=22)
        .map(|i| {
            let v = i as f32 / 22.;
            let wave =
                0.6 * (v * 7. + demo.phase * 15.).sin() + 0.4 * (v * 13. - demo.phase * 21.).sin();
            [(front + amplitude * wave).clamp(0., width), TALL * v]
        })
        .collect::<Vec<_>>();
    fill.extend([[0., TALL], [0., 0.]]);
    el().size(width, TALL)
        .fill(wet.deep)
        .shape(rune::Shape::new().fill(fill, wet.blue))
        .child(
            text(t(if prefs().wide_colour {
                "Display P3 requested"
            } else {
                "The blue every screen has"
            }))
            .absolute(12., TALL - 26.)
            .font(kit().ty.ui)
            .color(Color::WHITE),
        )
}

pub(super) fn saving(s: &Ink, width: f32) -> El {
    let demo = &s.ext.settings.show;
    let on = prefs().autosave;
    let k = &*kit();
    let picture = frame("show/save", width, TALL)
        .role("button")
        .label(t("Try saving a change"))
        .description(t("This example does not change your design."))
        .focusable(true)
        .press_on_return()
        .focus_ring(1.5, 0., k.c.border_focus)
        .on_press(add_change)
        .children(demo.changes.iter().map(|change| {
            el().absolute(change.at[0] - 6., change.at[1])
                .size(12., 12.)
                .fill(if on { Color::WHITE } else { k.c.danger.fg })
                .inert()
        }))
        .child(demo.water.paint(width, TALL, TALL - 48.));
    picture.child(
        text(t(if on {
            "Nothing to save by hand"
        } else {
            "Save to write your changes to the file."
        }))
        .font(k.ty.ui)
        .color(k.c.text_muted)
        .absolute(12., 12.)
        .wrap()
        .max_w((width - 24.).max(0.)),
    )
}

pub(super) fn poll(s: &mut Ink, now: f64, tx: &mut Tx) -> bool {
    let state = &s.ext.settings;
    if state.open.is_none()
        || ink().wet.is_none()
        || !state.search.text.trim().is_empty()
        || state.colors_open
    {
        return false;
    }
    if state.open == Some(super::Panel::Settings(super::Section::Voice)) {
        return voice_poll(s, now, tx);
    }
    if state.open == Some(super::Panel::Settings(super::Section::Files)) {
        return files_poll(s, now, tx);
    }
    if state.open != Some(super::Panel::Settings(super::Section::Canvas)) {
        return false;
    }
    let panel = super::window::content_width(s);
    let width = card_width(panel);
    let preferences = prefs();
    let still = reduced_motion() || !preferences.momentum;
    let show = show(s);
    let dt = show.at.map_or(1. / 120., |at| (now - at).clamp(0., 0.05)) as f32;
    show.grid.goal = if preferences.pixel_grid { 1. } else { 0. };
    for axis in 0..2 {
        let at = show.pixel.at[axis];
        show.pixel_pos[axis].goal = if preferences.snap_pixels {
            (at / CELL).round() * CELL
        } else {
            at
        };
        show.snapped[axis].goal = show.snap.at[axis];
    }
    if !preferences.snap_layers {
        show.guide.goal = 0.;
    }
    let mut moved = show.zoom.step(dt, 0.002)
        | show.pan[0].step(dt, 0.05)
        | show.pan[1].step(dt, 0.05)
        | show.nudged.step(dt, 0.05)
        | show.snapped[0].step(dt, 0.05)
        | show.snapped[1].step(dt, 0.05)
        | show.pixel_pos[0].step(dt, 0.05)
        | show.pixel_pos[1].step(dt, 0.05)
        | show.grid.step(dt, 0.001)
        | show.guide.step(dt, 0.005)
        | show.water.step(panel, dt);
    let glide = &mut show.glide;
    if let Some(at) = show.throw_at {
        if glide.held || still {
            show.throw_at = None;
        } else if now >= at {
            glide.speed = [620., -90.];
            show.throw_at = None;
        } else {
            tx.wake_at(at);
        }
    }
    if still {
        glide.speed = [0.; 2];
        show.trail.clear();
    }
    if !glide.held && glide.speed != [0.; 2] {
        let most = [(width - GLIDE).max(0.), TALL - GLIDE];
        for (axis, most) in most.into_iter().enumerate() {
            glide.at[axis] += glide.speed[axis] * dt;
            if glide.at[axis] < 0. || glide.at[axis] > most {
                glide.at[axis] = glide.at[axis].clamp(0., most);
                glide.speed[axis] *= -0.72;
            }
            glide.speed[axis] *= (-dt * 2.1).exp();
        }
        if glide.speed[0].hypot(glide.speed[1]) < 6. {
            glide.speed = [0.; 2];
        }
        moved = true;
    }
    if !still && (glide.held || glide.speed != [0.; 2] || !show.trail.is_empty()) {
        show.trail_elapsed += dt;
        if show.trail_elapsed >= 0.045 {
            show.trail_elapsed = 0.;
            show.trail.insert(0, glide.at);
            show.trail.truncate(9);
            if glide.speed == [0.; 2] && !glide.held && show.trail.iter().all(|at| *at == glide.at)
            {
                show.trail.clear();
            }
        }
        moved = true;
    }
    if moved {
        tx.wake_at(now);
    }
    show.at = moved.then_some(now);
    moved
}

pub(super) fn opened(s: &mut Ink, tx: &mut Tx) {
    let width = card_width(super::window::content_width(s));
    let versions = if s.at_home || s.history.is_empty() {
        30.
    } else {
        s.history.len().min(HISTORY_LIMIT) as f32
    };
    let demo = show(s);
    demo.versions = Spring::new(versions, [190., 17.]);
    demo.water = water::Water::default();
    demo.voice_time = 0.;
    demo.voice_held = false;
    demo.voice_until = 0.;
    demo.wide = Spring::new(if prefs().wide_colour { 1. } else { 0. }, [60., 13.]);
    demo.changes = vec![Thing::new(width * 0.5, -12.)];
    demo.glide = Thing::new(width * 0.2, 52.);
    demo.trail.clear();
    demo.throw_at = Some(tx.clock() + 0.7);
    demo.at = None;
    tx.wake_at(tx.clock());
}

fn corners(x: f32, y: f32, w: f32, h: f32) -> Vec<El> {
    colored_corners(x, y, w, h, Color::WHITE)
}

fn colored_corners(x: f32, y: f32, w: f32, h: f32, color: Color) -> Vec<El> {
    const ARM: f32 = 8.;
    [
        (x - 4., y - 4., [2., 0., 0., 2.]),
        (x + w + 4. - ARM, y - 4., [2., 2., 0., 0.]),
        (x - 4., y + h + 4. - ARM, [0., 0., 2., 2.]),
        (x + w + 4. - ARM, y + h + 4. - ARM, [0., 2., 2., 0.]),
    ]
    .into_iter()
    .map(|(x, y, sides)| {
        el().absolute(x, y)
            .size(ARM, ARM)
            .border_sides(sides, color)
            .inert()
    })
    .collect()
}

fn frame(key: &'static str, width: f32, height: f32) -> El {
    let k = &*kit();
    el().key(key)
        .size(width, height)
        .shrink_by(0.)
        .clip_soft(0.)
        .fill(k.c.bg_base)
        .border(1., k.c.border_base)
}

fn paper(x: f32, y: f32, w: f32, h: f32) -> El {
    let k = &*kit();
    el().absolute(x, y)
        .size(w, h)
        .fill(k.c.layer_03)
        .border(1.5, k.c.icon_muted)
        .inert()
}

fn lines(width: f32, color: Color) -> Vec<El> {
    let across = (1..(width / CELL) as usize + 1).map(|i| {
        el().absolute(i as f32 * CELL, 0.)
            .size(1., TALL)
            .fill(color)
            .inert()
    });
    let down = (1..(TALL / CELL) as usize).map(|i| {
        el().absolute(0., i as f32 * CELL)
            .size(width, 1.)
            .fill(color)
            .inert()
    });
    across.chain(down).collect()
}

fn dragged(
    picture: El,
    size: [f32; 2],
    pick: fn(&mut Show) -> &mut Thing,
    done: fn(&mut Show, bool),
) -> El {
    picture
        .cursor(Cursor::Grab)
        .focusable(true)
        .focus_ring(1.5, 0., kit().c.border_focus)
        .description(t("Use the arrow keys to move the box."))
        .on_key(move |s: &mut Ink, e, tx| {
            let (axis, sign) = match e.key {
                Key::Left => (0, -1.),
                Key::Right => (0, 1.),
                Key::Up => (1, -1.),
                Key::Down => (1, 1.),
                _ => return false,
            };
            let width = card_width(super::window::content_width(s));
            let demo = show(s);
            let thing = pick(demo);
            let extent = [width, TALL][axis];
            thing.at[axis] =
                (thing.at[axis] + sign * CELL).clamp(0., (extent - size[axis]).max(0.));
            thing.speed = [0.; 2];
            thing.speed[axis] = sign * 160.;
            done(demo, false);
            tx.wake_at(tx.clock());
            true
        })
        .on_drag(move |s: &mut Ink, drag: &mut Drag, tx: &mut Tx| {
            let most = [drag.w - size[0], drag.h - size[1]];
            let show = show(s);
            let thing = pick(show);
            if drag.phase == Phase::Down {
                drag.data_xy = [thing.at[0].min(most[0].max(0.)), thing.at[1]];
                thing.speed = [0.; 2];
            }
            thing.held = drag.phase != Phase::Up;
            thing.at = [
                (drag.data_xy[0] + drag.dx).clamp(0., most[0].max(0.)),
                (drag.data_xy[1] + drag.dy).clamp(0., most[1].max(0.)),
            ];
            if drag.phase == Phase::Up {
                thing.speed = drag.velocity;
            }
            let held = thing.held;
            done(show, held);
            tx.wake_at(tx.clock());
        })
}

pub(super) use water::view as water;

const STAY: [f32; 4] = [51.6, 32., 84., 78.];
const MOVES: [f32; 2] = [92., 46.];

pub(super) fn snap(s: &Ink, width: f32) -> El {
    let k = &*kit();
    let show = &s.ext.settings.show;
    let [left, y] = show.snapped.each_ref().map(|spring| spring.at);
    let x = left.min((width - MOVES[0]).max(0.));
    let line = ink().wet.map_or(ink().guide, |wet| wet.edge);
    let visible = show.guide.at.clamp(0., 1.);
    let [across, down] = show.guides;
    let picture = frame("show/snap", width, TALL)
        .label(t("Drag the outlined box to align it"))
        .child(
            el().absolute(STAY[0], STAY[1])
                .size(STAY[2], STAY[3])
                .fill(k.c.layer_02)
                .border(1., k.c.border_strong)
                .inert(),
        )
        .children(across.map(|x| {
            el().absolute(x, 10.)
                .size(2., (TALL - 20.) * visible)
                .fill(line)
                .inert()
        }))
        .children(down.map(|y| {
            el().absolute(0., y)
                .size(width * visible, 2.)
                .fill(line)
                .inert()
        }))
        .child(paper(x, y, MOVES[0], MOVES[1]))
        .children(corners(x, y, MOVES[0], MOVES[1]));
    dragged(
        picture,
        MOVES,
        |show| &mut show.snap,
        |show, held| {
            show.guide.goal = 0.;
            if !prefs().snap_layers {
                return;
            }
            let mut guides = [None; 2];
            for axis in 0..2 {
                let side = MOVES[axis];
                let own = show.snap.at[axis];
                let stay = [
                    STAY[axis],
                    STAY[axis] + STAY[axis + 2] / 2.,
                    STAY[axis] + STAY[axis + 2],
                ];
                let found = stay
                    .into_iter()
                    .flat_map(|line| [0., side / 2., side].map(|part| (line, line - part)))
                    .min_by(|a, b| (a.1 - own).abs().total_cmp(&(b.1 - own).abs()));
                if let Some((line, to)) = found.filter(|(_, to)| (to - own).abs() < NEAR) {
                    show.snap.at[axis] = to;
                    guides[axis] = held.then_some(line);
                }
            }
            if guides.iter().any(Option::is_some) {
                show.guides = guides;
                show.guide.goal = 1.;
            }
        },
    )
}

pub(super) fn pixels(s: &Ink, width: f32) -> El {
    const BOX: [f32; 2] = [105., 60.];
    let k = &*kit();
    let show = &s.ext.settings.show;
    let [left, y] = show.pixel_pos.each_ref().map(|spring| spring.at);
    let x = left.min((width - BOX[0]).max(0.));
    let mut picture =
        frame("show/pixels", width, TALL).label(t("Drag the box to try pixel snapping"));
    let [left, top] = [x, y].map(|at| (at / CELL).floor() * CELL);
    for i in 0..=7 {
        let px = left + i as f32 * CELL;
        let w = (x + BOX[0]).min(px + CELL) - x.max(px);
        for j in 0..=4 {
            let py = top + j as f32 * CELL;
            let h = (y + BOX[1]).min(py + CELL) - y.max(py);
            let coverage = w * h / (CELL * CELL);
            if coverage > 0.01 {
                picture = picture.child(
                    el().absolute(px, py)
                        .size(CELL, CELL)
                        .fill(ink().paper.alpha(0.96 * coverage))
                        .inert(),
                );
            }
        }
    }
    let picture = picture
        .children(lines(width, Color::WHITE.alpha(0.08)))
        .child(
            row()
                .absolute(x, y)
                .size(BOX[0], BOX[1])
                .center()
                .inert()
                .child(
                    row().size(48., 18.).center().fill(ink().canvas).child(
                        text(format!(
                            "X {}",
                            overlay::number((x / CELL * 10.).round() / 10.)
                        ))
                        .font(k.ty.mono)
                        .color(Color::WHITE),
                    ),
                ),
        )
        .children(colored_corners(
            x,
            y,
            BOX[0],
            BOX[1],
            ink().wet.map_or(ink().guide, |wet| wet.edge),
        ));
    dragged(picture, BOX, |show| &mut show.pixel, |_, _| {})
}

fn scroll(s: &mut Ink, dx: f32, dy: f32, ctrl: bool, tx: &mut Tx) -> bool {
    let prefs = prefs();
    let demo = show(s);
    let by = dy * prefs.scroll_speed;
    if ctrl || prefs.wheel == Wheel::Zoom {
        let by = if prefs.reverse_zoom { -by } else { by };
        demo.zoom.goal = (demo.zoom.goal * (by * 0.004).exp()).clamp(0.4, 3.4);
    } else {
        demo.pan[0].goal = (demo.pan[0].goal + dx * prefs.scroll_speed).clamp(-120., 120.);
        demo.pan[1].goal = (demo.pan[1].goal + by).clamp(-90., 90.);
    }
    tx.wake_at(tx.clock());
    true
}

pub(super) fn wheel(s: &Ink, width: f32) -> El {
    let k = &*kit();
    let show = &s.ext.settings.show;
    let zoom = show.zoom.at.clamp(0.2, 4.);
    let [w, h] = [68. * zoom, 102. * zoom];
    let [x, y] = [
        (width - w) / 2. + show.pan[0].at,
        (TALL - h) / 2. + show.pan[1].at,
    ];
    let wet = ink().wet;
    let mut sheet = el().absolute(x, y).size(w, h).inert();
    sheet = match wet {
        Some(wet) => sheet.linear_gradient(
            std::f32::consts::PI,
            [(0., wet.pale), (0.45, wet.blue), (1., Color::BLACK)],
        ),
        None => sheet.fill(k.c.bg_accent),
    };
    frame("show/wheel", width, TALL)
        .child(sheet)
        .children(corners(x, y, w, h))
        .child(
            text(format!("{:.0}%", zoom * 100.))
                .font(k.ty.mono)
                .color(k.c.text_muted)
                .absolute(12., TALL - 24.)
                .inert(),
        )
        .label(t("Use the wheel here"))
        .focusable(true)
        .focus_ring(1.5, 0., k.c.border_focus)
        .description(t("Use Up or Down to try scrolling. Hold Ctrl to zoom."))
        .cursor(Cursor::Grab)
        .on_drag(|s: &mut Ink, d: &mut Drag, tx: &mut Tx| {
            let demo = self::show(s);
            if d.phase == Phase::Down {
                if d.clicks == 2 {
                    demo.zoom.goal = 1.;
                    demo.pan[0].goal = 0.;
                    demo.pan[1].goal = 0.;
                }
                d.data_xy = demo.pan.each_ref().map(|p| p.goal);
            }
            demo.pan[0].goal = (d.data_xy[0] + d.dx).clamp(-120., 120.);
            demo.pan[1].goal = (d.data_xy[1] + d.dy).clamp(-90., 90.);
            tx.wake_at(tx.clock());
        })
        .on_wheel(|s: &mut Ink, e: WheelEvent, tx| {
            scroll(s, e.dx, e.dy, e.mods.ctrl || e.mods.cmd, tx)
        })
        .on_key(|s: &mut Ink, e, tx| match e.key {
            Key::Up => scroll(s, 0., 24., e.mods.ctrl || e.mods.cmd, tx),
            Key::Down => scroll(s, 0., -24., e.mods.ctrl || e.mods.cmd, tx),
            _ => false,
        })
}

pub(super) fn glide(s: &Ink, width: f32) -> El {
    const BOX: [f32; 2] = [GLIDE; 2];
    let [left, y] = s.ext.settings.show.glide.at;
    let x = left.min((width - BOX[0]).max(0.));
    let picture = frame("show/glide", width, TALL)
        .label(t("Throw the box"))
        .children(
            s.ext
                .settings
                .show
                .trail
                .iter()
                .enumerate()
                .filter_map(|(i, &[a, b])| {
                    let color = ink().wet?.edge.alpha(0.75 - i as f32 * 0.08);
                    ((a - x).hypot(b - y) > 2.).then(|| {
                        el().absolute(a, b)
                            .size(GLIDE, GLIDE)
                            .border(1., color)
                            .inert()
                    })
                }),
        )
        .child(paper(x, y, BOX[0], BOX[1]))
        .children(corners(x, y, BOX[0], BOX[1]));
    dragged(
        picture,
        BOX,
        |show| &mut show.glide,
        |show, held| {
            show.throw_at = None;
            let [vx, vy] = &mut show.glide.speed;
            *vx = vx.clamp(-1600., 1600.);
            *vy = vy.clamp(-1200., 1200.);
            if !held && (!prefs().momentum || reduced_motion()) {
                show.glide.speed = [0.; 2];
            }
        },
    )
}

pub(super) fn grid(s: &Ink, width: f32) -> El {
    let k = &*kit();
    let show = &s.ext.settings.show;
    let fill = ink().wet.map_or(k.c.bg_accent, |wet| wet.blue);
    let cells = show.cells.iter().map(|[x, y]| {
        el().absolute(f32::from(*x) * CELL, f32::from(*y) * CELL)
            .size(CELL, CELL)
            .fill(fill)
            .inert()
    });
    let mut picture = frame("show/grid", width, TALL).children(cells);
    let reach = (show.grid.at * (width + 40.)).clamp(0., width);
    if reach > 0. {
        picture = picture.children(lines(reach, Color::WHITE.alpha(0.17)));
        if reach < width {
            picture = picture.child(
                el().absolute(reach, 0.)
                    .size(3., TALL)
                    .fill(ink().wet.map_or(ink().guide, |wet| wet.edge))
                    .inert(),
            );
        }
    }
    if let Some([x, y]) = show.cursor {
        picture = picture.child(
            el().absolute(f32::from(x) * CELL, f32::from(y) * CELL)
                .size(CELL, CELL)
                .border(2., k.c.text_base)
                .inert(),
        );
    }
    picture
        .cursor(Cursor::Crosshair)
        .label(t("Draw on the grid"))
        .focusable(true)
        .keyboard_focus_only()
        .focus_ring(1.5, 0., k.c.border_focus)
        .description(t(
            "Move with the arrow keys. Press Enter to fill or erase a cell.",
        ))
        .on_focus_change(|s: &mut Ink, focused, _| {
            self::show(s).cursor = focused.then_some([11, 4]);
        })
        .on_key(move |s: &mut Ink, e, _| {
            let demo = self::show(s);
            let [x, y] = demo.cursor.unwrap_or([11, 4]);
            let next = match e.key {
                Key::Up => [x, y.saturating_sub(1)],
                Key::Down => [x, (y + 1).min((TALL / CELL) as u8 - 1)],
                Key::Left => [x.saturating_sub(1), y],
                Key::Right => [(x + 1).min(((width / CELL) as u8).saturating_sub(1)), y],
                Key::Enter => {
                    if demo.cells.contains(&[x, y]) {
                        demo.cells.retain(|cell| *cell != [x, y]);
                    } else {
                        demo.cells.push([x, y]);
                    }
                    [x, y]
                }
                _ => return false,
            };
            demo.cursor = Some(next);
            true
        })
        .on_drag(|s: &mut Ink, drag: &mut Drag, _: &mut Tx| {
            let inside = drag.x >= 0. && drag.y >= 0. && drag.x < drag.w && drag.y < drag.h;
            if !inside || drag.phase == Phase::Up {
                return;
            }
            let cell = [drag.x, drag.y].map(|at| (at / CELL) as u8);
            let show = self::show(s);
            let has = show.cells.contains(&cell);
            if drag.phase == Phase::Down {
                show.fills = !has;
            }
            match (show.fills, has) {
                (true, false) => show.cells.push(cell),
                (false, true) => show.cells.retain(|other| *other != cell),
                _ => {}
            }
        })
}

pub(super) fn nudge(s: &mut Ink, by: f32, tx: &mut Tx) {
    let bound = ((card_width(super::window::content_width(s)) - GLIDE) / 2. - 8.).max(0.) / 4.;
    let nudged = &mut show(s).nudged;
    nudged.goal = by.clamp(-bound, bound);
    tx.wake_at(tx.clock());
}

pub(super) fn arrows(s: &Ink, width: f32) -> El {
    let k = &*kit();
    let show = &s.ext.settings.show;

    let x = ((width - GLIDE) / 2. + show.nudged.at * 4.).clamp(0., (width - GLIDE).max(0.));
    let marks = (0..=((width - 16.) / 8.) as usize).map(|i| {
        let tall = if i % 5 == 0 { 11. } else { 6. };
        el().absolute(8. + i as f32 * 8., TALL - 30.)
            .size(1., tall)
            .fill(if i % 5 == 0 {
                k.c.icon_muted
            } else {
                k.c.border_strong
            })
            .inert()
    });
    frame("show/arrows", width, TALL)
        .focusable(true)
        .focus_ring(1.5, 0., k.c.border_focus)
        .label(t("Try the arrow key distances"))
        .on_press(move |s: &mut Ink, tx: &mut Tx| {
            let sign = if tx.press_point().is_some_and(|p| p.x < x + GLIDE / 2.) {
                -1.
            } else {
                1.
            };
            let p = prefs();
            let step = if tx.mods().shift {
                p.nudge_large
            } else {
                p.nudge_small
            };
            let goal = s.ext.settings.show.nudged.goal + sign * step;
            nudge(s, goal, tx);
        })
        .on_key(|s: &mut Ink, e, tx| {
            let sign = match e.key {
                Key::Left => -1.,
                Key::Right => 1.,
                _ => return false,
            };
            let p = prefs();
            let step = if e.mods.shift {
                p.nudge_large
            } else {
                p.nudge_small
            };
            let goal = s.ext.settings.show.nudged.goal + sign * step;
            nudge(s, goal, tx);
            true
        })
        .children(marks)
        .child(
            el().absolute(x - 1., 96.)
                .size(2., 22.)
                .fill(ink().wet.map_or(ink().selection, |wet| wet.edge))
                .inert(),
        )
        .child(paper(x, 42., GLIDE, GLIDE))
        .children(corners(x, 42., GLIDE, GLIDE))
}
