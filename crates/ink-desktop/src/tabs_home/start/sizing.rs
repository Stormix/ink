//! All six presets share one scale and the same lower left corner.
use crate::widgets::Button;
use rune::{Drag, El, Key, Live, Phase, Tx, col, el, row, text};
use rune_kit::ButtonVariant;

use super::{SHEETS, Sheet, WIDTH, make};
use crate::{
    settings::{t, tf},
    state::Ink,
    theme::{ink, kit, space},
    wet::{self, Spring},
    widgets::keyboard_button,
};

const DRAWING: [f32; 2] = [240., 228.];
const SCALE: f32 = 0.108;
const FOOT: [f32; 2] = [12., 216.];
const PULL: [f32; 2] = [240., 17.];
const LIMITS: [f32; 2] = [2000., 1920.];

// The drawing tool uses device presets. Home uses the six overlapping sheets in SHEETS.
const DEVICES: [Sheet; 5] = [
    Sheet::new("Phone", 402, 874),
    Sheet::new("Tablet", 834, 1194),
    Sheet::new("Desktop", 1440, 900),
    Sheet::new("A4", 595, 842),
    Sheet::new("Square", 1080, 1080),
];

pub(crate) fn reset_sheet_picker(s: &mut Ink) {
    s.home.start.picker_hint = None;
}

pub(crate) fn sheet_picker(s: &Ink, on_choose: fn(&mut Ink, &mut Tx, &str, [f32; 2])) -> El {
    let k = &*kit();
    let mut choices = row().h(108.).gap(2.).shrink_by(0.);
    for sheet in DEVICES {
        let [w, h] = sheet.size().map(|side| side * 0.05);
        let height = if sheet.name == "Phone" { h + 22. } else { h };
        let key = format!("sheet-picker/{}", sheet.name);
        let target = keyboard_button(
            col()
                .key(&key)
                .size(w + 20., 108.)
                .shrink_by(0.)
                .items_center()
                .justify_end()
                .pb(12.)
                .role("button")
                .label(format!("{}, {}", t(sheet.name), sheet.dimensions()))
                .child(el().size(w, height).border(1.3, k.c.icon_base).inert()),
        )
        .on_hover_change(move |s: &mut Ink, over, _| {
            if over {
                s.home.start.picker_hint = Some(sheet);
            }
        })
        .on_focus_change(move |s: &mut Ink, focused, _| {
            if focused {
                s.home.start.picker_hint = Some(sheet);
            }
        })
        .on_press(move |s: &mut Ink, tx: &mut Tx| on_choose(s, tx, sheet.name, sheet.size()));
        choices = choices.child(wet::quiet(key, wet::From::Foot, k.c.layer_01, target));
    }
    let mut caption = row().h(20.).items_center().gap(8.).role("status");
    if let Some(sheet) = s.home.start.picker_hint {
        caption = caption
            .child(text(t(sheet.name)).font(k.ty.ui).color(k.c.text_muted))
            .child(
                text(sheet.dimensions())
                    .font(k.ty.mono)
                    .color(k.c.text_muted),
            );
    } else {
        caption = caption.child(
            text(t("Draw one, or pick a size"))
                .font(k.ty.ui)
                .color(k.c.text_muted),
        );
    }
    col()
        .key("sheet-picker")
        .size(342., 150.)
        .padding(8.)
        .gap(6.)
        .items_center()
        .fill(k.c.layer_01)
        .border(1., k.c.border_base)
        .child(choices)
        .child(caption)
}

pub(super) struct Drawing {
    pub(super) size: [f32; 2],
    before: Option<[f32; 2]>,
    sides: [Spring; 2],
    phase: f32,
    at: Option<f64>,
    live: Live<[f32; 4]>,
}

impl Default for Drawing {
    fn default() -> Self {
        let size = SHEETS[0].size();
        Self {
            size,
            before: None,
            sides: size.map(|side| Spring::new(side * SCALE, PULL)),
            phase: 0.,
            at: None,
            live: Live::new([0.; 4]),
        }
    }
}

impl Drawing {
    pub(super) fn choose(&mut self, size: [f32; 2], instant: bool, tx: &mut Tx) {
        self.size = size;
        for (side, spring) in size.into_iter().zip(&mut self.sides) {
            spring.goal = side * SCALE;
            if instant {
                *spring = Spring::new(spring.goal, PULL);
            }
        }
        tx.wake_at(tx.clock());
    }

    pub(super) fn poll(&mut self, now: f64, tx: &mut Tx) -> bool {
        let dt = self.at.map_or(1. / 120., |at| (now - at).clamp(0., 0.05)) as f32;
        let [wide, tall] = &mut self.sides;
        let moved = wide.step(dt, 0.05) | tall.step(dt, 0.05);
        self.at = moved.then_some(now);
        if moved {
            self.phase += dt;
            tx.wake_at(now);
        }
        moved
    }

    fn dimensions(&self) -> String {
        let [w, h] = self.size;
        format!("{w} × {h}")
    }

    fn selected(&self) -> Option<Sheet> {
        SHEETS.into_iter().find(|sheet| sheet.size() == self.size)
    }

    pub(super) fn header(&self, height: f32, caption_on_right: bool) -> El {
        let k = &*kit();
        let title = if self.selected().is_some() {
            "New sheet"
        } else {
            "Your size"
        };
        let label = text(t(title)).font(ink().panel_title);
        let dimensions = text(self.dimensions())
            .font(k.ty.mono)
            .color(k.c.text_muted);
        let header = if caption_on_right {
            col().pt(8.).child(label).child(dimensions)
        } else {
            row()
                .pt(5.)
                .items_center()
                .child(label.grow(1.))
                .child(dimensions)
        };
        header.size(WIDTH, height).shrink_by(0.).px(space::EDGE)
    }

    pub(super) fn footer(&self) -> El {
        let k = &*kit();
        let label = match self.selected().map(|sheet| sheet.name) {
            Some("A4") => t("Make an A4 sheet").to_owned(),
            Some(name) => tf("Make a {0} sheet", &[&t(name).to_lowercase()]),
            None => tf("Make {0}", &[&self.dimensions()]),
        };
        row()
            .size(WIDTH, 67.)
            .shrink_by(0.)
            .px(space::EDGE)
            .items_center()
            .pb(1.)
            .child(
                Button::new(label)
                    .variant(ButtonVariant::Contrast)
                    .on_press(make)
                    .build(k)
                    .key("home-make")
                    .w_full()
                    .h(36.),
            )
    }

    pub(super) fn preset(&self, index: usize, sheet: Sheet) -> El {
        let k = &*kit();
        let active = self.size == sheet.size();
        let base = if active { ink().row } else { k.c.bg_base };
        let key = format!("home-size-{}", sheet.name.to_ascii_lowercase());
        let button = keyboard_button(
            row()
                .key(key.clone())
                .w_full()
                .h(27.)
                .shrink_by(0.)
                .px(9.)
                .items_center()
                .role("button")
                .checked(active)
                .fill(base)
                .label(format!("{}, {}", t(sheet.name), sheet.dimensions()))
                .child(text(t(sheet.name)).font(k.ty.ui).grow(1.).color(if active {
                    k.c.text_base
                } else {
                    k.c.text_weak
                }))
                .child(
                    text(sheet.dimensions())
                        .font(k.ty.mono)
                        .color(k.c.text_muted),
                ),
        )
        .on_press(move |s: &mut Ink, tx: &mut Tx| {
            s.home.start.selected = index;
            s.home.start.sizing.choose(sheet.size(), tx.by_keys(), tx);
        });
        wet::quiet(key, wet::From::Left, base, button)
    }

    pub(super) fn drawing(&self) -> El {
        let k = &*kit();
        let [wide, tall] = self.sides.map(|side| side.at.max(2.));
        let speed = self.sides[0].speed.abs() + self.sides[1].speed.abs();
        let wave = if speed > 0. {
            (speed * 0.03).min(9.) + 1.2
        } else {
            0.
        };
        let [left, foot] = FOOT;
        let mut out = el()
            .key("home-sheet")
            .size(DRAWING[0], DRAWING[1])
            .shrink_by(0.)
            .fill(k.c.bg_base)
            .cursor(rune::Cursor::Crosshair)
            .role("slider")
            .label(t("Sheet size"))
            .a11y_value(self.dimensions())
            .description(t(
                "Drag to resize, or use the arrow keys to change width and height.",
            ))
            .focusable(true)
            .focus_ring(1.5, -2., k.c.border_focus)
            .clip_rounded(0.);
        for [w, h] in SHEETS.map(Sheet::size) {
            let [w, h] = [w * SCALE, h * SCALE];
            out = out.child(
                el().absolute(left, foot - h)
                    .size(w, h)
                    .border(1., k.c.text_base.alpha(0.27))
                    .inert(),
            );
        }
        out = out.child(
            el().absolute(left, foot - tall)
                .size(wide, tall)
                .fill(ink().canvas)
                .inert()
                .child(wet::tank(
                    wet::From::Foot,
                    &self.live,
                    tall - 7.,
                    wave.max(1.6),
                    self.phase,
                )),
        );
        for (x, y, right, down) in [
            (left - 4., foot - tall - 4., false, false),
            (left + wide + 4., foot - tall - 4., true, false),
            (left - 4., foot + 4., false, true),
            (left + wide + 4., foot + 4., true, true),
        ] {
            let x = if right { x - 9. } else { x };
            let y = if down { y - 9. } else { y };
            let edges = [
                if down { 0. } else { 2. },
                if right { 2. } else { 0. },
                if down { 2. } else { 0. },
                if right { 0. } else { 2. },
            ];
            out = out.child(
                el().absolute(x, y)
                    .size(9., 9.)
                    .border_sides(edges, k.c.text_base)
                    .inert(),
            );
        }

        out.on_drag(|s: &mut Ink, drag: &mut Drag, tx: &mut Tx| {
            let drawing = &mut s.home.start.sizing;
            if drag.cancelled() {
                if let Some(size) = drawing.before.take() {
                    drawing.choose(size, false, tx);
                }
                return;
            }
            if drag.phase == Phase::Down {
                drawing.before = Some(drawing.size);
                tx.focus("home-sheet", false);
            } else if drag.phase == Phase::Up {
                drawing.before = None;
                return;
            }
            let side =
                |points: f32, most: f32| ((points / SCALE / 10.).round() * 10.).clamp(100., most);
            let size = [
                side(drag.x - FOOT[0], LIMITS[0]),
                side(FOOT[1] - drag.y, LIMITS[1]),
            ];
            let snapped = SHEETS.map(Sheet::size).into_iter().find(|known| {
                (known[0] - size[0]).abs() <= 26. && (known[1] - size[1]).abs() <= 26.
            });
            drawing.choose(snapped.unwrap_or(size), false, tx);
        })
        .on_key(|s: &mut Ink, event, tx| {
            let (axis, sign) = match event.key {
                Key::Left => (0, -1.),
                Key::Right => (0, 1.),
                Key::Down => (1, -1.),
                Key::Up => (1, 1.),
                _ => return false,
            };
            let drawing = &mut s.home.start.sizing;
            let mut size = drawing.size;
            let step = if event.mods.shift { 100. } else { 10. };
            size[axis] = (size[axis] + sign * step).clamp(100., LIMITS[axis]);
            drawing.choose(size, true, tx);
            true
        })
    }
}
