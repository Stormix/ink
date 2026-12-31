use rune::{Color, Drag, El, Key, Phase, TextEdit, Tx, col, el, row, text, text_input};
use rune_kit::Hsv;

use super::{Field, current, glyphs, join, pick, sample, start};
use crate::{
    settings::{reduced_motion, t, tf},
    state::Ink,
    theme::kit,
    wet::Spring,
    widgets::{keyboard_button, mini},
};

#[derive(Default)]
pub(super) struct Palette {
    colors: Option<[u32; 6]>,
    hex: TextEdit,
    editing: bool,
    changed: bool,
    pub(super) strength: bool,
    caption: Option<String>,
    lift: Option<Lift>,
}

struct Lift {
    source: usize,
    x: Spring,
    y: Spring,
    round: Spring,
    last: f64,
}

impl Palette {
    pub(super) fn open(&mut self, hsv: Hsv) {
        self.lift = None;
        self.strength = false;
        self.editing = false;
        self.changed = false;
        self.sync(hsv);
    }

    pub(super) fn sync(&mut self, hsv: Hsv) {
        if !self.editing {
            self.hex = TextEdit::new(&join((hsv, 1.))[1..]);
        }
    }

    pub(super) fn poll(&mut self, tx: &mut Tx) -> bool {
        let Some(lift) = &mut self.lift else {
            return false;
        };
        let dt = (tx.clock() - lift.last).clamp(0., 0.05) as f32;
        lift.last = tx.clock();
        let mut moving = false;
        for spring in [&mut lift.x, &mut lift.y, &mut lift.round] {
            if reduced_motion() {
                spring.at = spring.goal;
            } else {
                moving |= spring.step(dt, 0.02);
            }
        }
        if moving {
            tx.wake_at(tx.clock());
        }
        moving
    }

    fn colors(&self) -> [u32; 6] {
        self.colors
            .unwrap_or([0x0A3BFF, 0x4F9BFF, 0xF52047, 0xF2F200, 0x30D6F0, 0x80E86B])
    }
}

fn palette(s: &mut Ink) -> &mut Palette {
    &mut s.ext.appearance.picker.palette
}

fn update(s: &mut Ink, field: Field, done: bool) {
    let code = palette(s).hex.text.trim().trim_start_matches('#');
    let color = (code.len() == 6 && code.bytes().all(|c| c.is_ascii_hexdigit()))
        .then(|| Hsv::from_hex(&format!("#{code}")))
        .flatten();
    if let Some(hsv) = color {
        let (_, alpha) = current(s, field);
        pick(s, field, (hsv, alpha), done);
    } else {
        s.cancel_preview();
        let (hsv, _) = current(s, field);
        palette(s).sync(hsv);
    }
}

pub(super) fn controls(s: &Ink, field: Field) -> El {
    let k = &*kit();
    let state = &s.ext.appearance.picker.palette;
    let strength = keyboard_button(
        row()
            .key("palette-strength")
            .size(27., 28.)
            .center()
            .role("button")
            .expanded(state.strength)
            .label(t("Strength"))
            .help(t("Strength"))
            .hover(k.c.hover)
            .on_press(|s: &mut Ink| {
                let state = palette(s);
                state.strength = !state.strength;
            })
            .child(text("#").font(k.ty.mono).color(k.c.text_muted)),
    );
    let hex = text_input(&state.hex, k.ty.mono)
        .key("palette-hex")
        .single_line()
        .grow(1.)
        .min_w(0.)
        .h(28.)
        .py(7.)
        .label(t("Hex colour"))
        .select_all_on_focus(true)
        .color(k.c.text_base)
        .on_edit(|s: &mut Ink| &mut palette(s).hex)
        .on_input_change(move |s: &mut Ink, _| {
            palette(s).changed = true;
            update(s, field, false);
        })
        .on_focus_change(move |s: &mut Ink, focused, _| {
            let was_editing = palette(s).editing;
            palette(s).editing = focused;
            if !focused && was_editing && std::mem::take(&mut palette(s).changed) {
                update(s, field, true);
            }
        })
        .on_submit(|_: &mut Ink, tx| tx.blur())
        .on_input_key(move |s: &mut Ink, e, tx| {
            if e.key != Key::Escape {
                return false;
            }
            s.cancel_preview();
            let (hsv, _) = current(s, field);
            palette(s).open(hsv);
            tx.blur();
            true
        });
    row()
        .size(212., 28.)
        .items_center()
        .child(strength)
        .child(hex)
        .children(sample::AVAILABLE.then(|| {
            mini(
                "sample".into(),
                &glyphs::PICK,
                "Pick a colour from the screen",
                move |s, _| start(s, field),
            )
            .size(32., 28.)
        }))
}

fn mix(a: u32, b: u32) -> u32 {
    let mut result = 0;
    for shift in [0, 8, 16] {
        let x = ((a >> shift) & 255) as f32;
        let y = ((b >> shift) & 255) as f32;
        result |= (((x * x + y * y) / 2.).sqrt().round() as u32) << shift;
    }
    result
}

fn choose(s: &mut Ink, field: Field, source: usize, target: usize) {
    let state = palette(s);
    let mut colors = state.colors();
    if source != target {
        colors[target] = mix(colors[source], colors[target]);
        state.colors = Some(colors);
        state.caption = Some(tf("Mixed into {0}", &[&format!("{:06X}", colors[target])]));
    }
    let code = format!("#{:06X}", colors[target]);
    if let Some(color) = Hsv::from_hex(&code) {
        let (_, alpha) = current(s, field);
        pick(s, field, (color, alpha), true);
    }
}

fn drag(s: &mut Ink, field: Field, source: usize, d: &mut Drag, tx: &mut Tx) {
    let state = palette(s);
    let x = source as f32 * 36.;
    if d.phase == Phase::Up {
        state.lift = None;
        if !d.cancelled() {
            let over = ((x + d.dx) / 36.).round().clamp(0., 5.) as usize;
            let hit = (x + d.dx - over as f32 * 36.).abs() < 20. && d.dy.abs() < 24.;
            choose(s, field, source, if hit { over } else { source });
        }
    } else if d.dx.hypot(d.dy) > 5. || state.lift.is_some() {
        let lift = state.lift.get_or_insert_with(|| Lift {
            source,
            x: Spring::new(x, [700., 34.]),
            y: Spring::new(0., [700., 34.]),
            round: Spring::new(0., [260., 16.]),
            last: tx.clock(),
        });
        lift.x.goal = x + d.dx;
        lift.y.goal = d.dy;
        lift.round.goal = 1.;
        tx.wake_at(tx.clock());
    }
}

pub(super) fn swatches(s: &Ink, field: Field) -> El {
    let k = &*kit();
    let state = &s.ext.appearance.picker.palette;
    let caption = state
        .caption
        .as_deref()
        .unwrap_or(t("Lift one onto another to mix"));
    let colors = state.colors();
    let mut strip = row().size(212., 40.).gap(4.).items_center();
    for (i, code) in colors.into_iter().enumerate() {
        let moving = state.lift.as_ref().is_some_and(|lift| lift.source == i);
        let near = state.lift.as_ref().is_some_and(|lift| {
            !moving && (lift.x.at - i as f32 * 36.).abs() < 34. && lift.y.at.abs() < 34.
        });
        let button = row()
            .key(format!("palette/{i}"))
            .size(32., 32.)
            .radius(if near { 14. } else { 0. })
            .role("button")
            .label(format!("#{code:06X}"))
            .fill(if moving {
                Color::TRANSPARENT
            } else {
                Color::srgb(code)
            })
            .on_press(move |s: &mut Ink, tx: &mut Tx| {
                if tx.by_keys() {
                    choose(s, field, i, i);
                }
            })
            .on_drag(move |s: &mut Ink, d, tx| drag(s, field, i, d, tx));
        strip = strip.child(keyboard_button(button));
    }
    if let Some(lift) = &state.lift {
        let round = lift.round.at.clamp(0., 1.);
        let size = 32. - 3. * round;
        strip = strip.child(
            el().absolute(lift.x.at + 1.5 * round, 4. + lift.y.at + 1.5 * round)
                .size(size, size)
                .radius(14. * round)
                .fill(Color::srgb(colors[lift.source]))
                .a11y_hidden(),
        );
    }
    col()
        .w(212.)
        .child(
            row().h(20.).items_center().child(
                text(caption.to_owned())
                    .font(k.ty.ui)
                    .color(k.c.text_muted)
                    .truncate(),
            ),
        )
        .child(strip)
}
