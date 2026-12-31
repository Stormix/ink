//! The selected key with its curve, or else how the whole animation runs.

use ink_model::{
    Animation, Curve, Ease, Easing, Endless, KeyValue, LONGEST_ANIMATION, Playback, Repeat, Spring,
    Springy,
};
use rune::{
    Color, Cursor, Drag, El, Key, LineCap, Phase, ScrollSpec, Shape, Tx, col, el, icon, row, text,
    text_input,
};
use rune_kit::{Placement, Popover, headless::Slider};

use super::{
    Of, Picks, Sizes, change, curve_picks, drag, focus, grab, is_share, keys, let_go, picks,
    preview_curve, said, title, write,
};
use crate::{
    appearance::color_code,
    design::motion_styles,
    inspector::note,
    motion::reduced,
    overlay::number,
    prototype::{checkbox, text_box},
    settings::{self, t, tn},
    state::{Ink, Open},
    theme::{ink, kit},
    wet::Pours,
    widgets::{CONTROL, keyboard_button, select, select_names, slider},
};

const PAD: f32 = 12.;
const KEY_MENU: &str = "timeline-key";

pub(super) fn open(s: &mut Ink) {
    s.ext.motion.timeline.editing = None;
    s.open = Some(Open::Select(KEY_MENU));
}

fn close(s: &mut Ink) {
    s.open = None;
    if s.ext.motion.timeline.hold.is_some() {
        let_go(s);
    }
}

pub(super) fn popup(s: &Ink, layer: &mut Vec<El>) -> Option<El> {
    if s.open != Some(Open::Select(KEY_MENU)) {
        return None;
    }
    let picks = picks(s)?;
    let (property, index) = picks.keys.first()?;
    let node = s.shown().node(&picks.of.layer)?;
    let anchor = format!(
        "timeline/key/{}/{}/{property}/{index}",
        picks.of.layer, picks.of.name
    );
    let k = &*kit();
    let heading = row()
        .w_full()
        .h(24.)
        .px(2.)
        .pb(4.)
        .gap(8.)
        .items_center()
        .child(
            text(title(node, property))
                .font(k.ty.ui_medium)
                .color(k.c.text_base)
                .truncate(),
        )
        .child(
            text(node.name.clone())
                .font(k.ty.ui)
                .color(k.c.text_muted)
                .min_w(0.)
                .truncate(),
        );
    let remove = keyboard_button(
        k.interactive(
            row()
                .key("timeline/key/remove")
                .w_full()
                .h(32.)
                .px(11.)
                .gap(10.)
                .items_center()
                .role("button")
                .label(t("Remove key")),
        ),
    )
    .on_press(|s: &mut Ink, tx: &mut Tx| {
        close(s);
        super::remove_picked(s);
        tx.focus(super::PANEL, false);
    })
    .child(icon(&crate::icons::TRASH, 16.).color(k.c.icon_muted))
    .child(
        text(t("Remove key"))
            .font(k.ty.ui)
            .color(k.c.text_base)
            .grow(1.),
    )
    .child(text("⌫").font(k.ty.ui).color(k.c.text_muted));
    let content = col()
        .w_full()
        .child(heading)
        .children(key(s, layer, picks, 260.))
        .child(remove)
        .on_key(|s: &mut Ink, e, tx: &mut Tx| {
            if tx.text_focused() || !matches!(e.key, Key::Delete | Key::Backspace) {
                return false;
            }
            close(s);
            super::remove_picked(s);
            tx.focus(super::PANEL, false);
            true
        });
    Some(
        Popover::new(KEY_MENU)
            .label(t("Key and curve"))
            .anchor_key(anchor.clone())
            .focus_return_key(anchor)
            .open(true)
            .placement(Placement::Top)
            .gutter(8.)
            .padding(8.)
            .width(276.)
            .close_on_escape(true)
            .on_close(close)
            .child(content)
            .pour_up(k, layer),
    )
}
const PLOT: f32 = 124.;
/// The plot of a spring, which has two fields above it.
const SPRING_PLOT: f32 = 74.;
const INSET: f32 = 10.;
/// Where the ends of a curve are in the plot, from its top. Handles can go as far past them.
const TOP: f32 = 0.22;
const TALL: f32 = 0.56;
const KNOB: f32 = 10.;
/// What a press on a knob can hit.
const GRIP: f32 = 18.;
/// A spring that settles within a second.
const SPRING: Spring = Spring {
    stiffness: 180.,
    damping: 18.,
};

pub fn build(s: &Ink, layer: &mut Vec<El>, sizes: Sizes, width: f32) -> El {
    let inner = width - PAD * 2.;
    let body = match (picks(s), focus(s)) {
        (Some(picks), _) => key(s, layer, picks, inner),
        (None, Some(of)) => animation(s, layer, &of),
        (None, None) => vec![note(
            "Select a key to change its curve, or a layer to change how it moves.",
        )],
    };
    col()
        .key("timeline-side")
        .w(width)
        .h(sizes.body())
        .shrink_by(0.)
        .scroll(ScrollSpec::default())
        .child(
            col()
                .w_full()
                .shrink_by(0.)
                .px(PAD)
                .py(12.)
                .gap(6.)
                .children(body),
        )
}

/// A value with its name in front, which turns into a text field when it is pressed.
fn field(
    s: &Ink,
    key: &'static str,
    label: &str,
    help: &str,
    shown: &str,
    commit: impl Fn(&mut Ink, &str) + 'static,
) -> El {
    let k = &*kit();
    let popup = s.open == Some(Open::Select(KEY_MENU));
    let input = if popup && settings::number(shown).is_some() {
        number_input(s, key, help, shown, commit)
    } else {
        text_box(s, format!("timeline/{key}"), help, shown, commit)
    };
    row()
        .h(28.)
        .grow(1.)
        .min_w(0.)
        .items_center()
        .radius(k.radius.sm)
        .fill(ink().field)
        .help(t(help))
        .child(
            text(label.to_owned())
                .font(if popup { k.ty.mono } else { k.ty.ui })
                .color(k.c.text_muted)
                .pl(8.)
                .max_w(84.)
                .truncate(),
        )
        .child(input.h(28.).fill(Color::TRANSPARENT))
}

fn number_input(
    s: &Ink,
    key: &'static str,
    help: &str,
    shown: &str,
    commit: impl Fn(&mut Ink, &str) + 'static,
) -> El {
    let k = &*kit();
    let name = format!("timeline/{key}");
    let shown = shown.to_owned();
    let timeline = &s.ext.motion.timeline;
    if timeline.editing != Some(key) {
        return keyboard_button(
            k.interactive(
                row()
                    .key(name.clone())
                    .grow(1.)
                    .min_w(0.)
                    .px(8.)
                    .items_center()
                    .role("button")
                    .label(t(help))
                    .a11y_value(shown.clone()),
            ),
        )
        .child(
            text(shown.clone())
                .font(k.ty.mono)
                .color(k.c.text_base)
                .truncate(),
        )
        .on_press(move |s: &mut Ink, tx: &mut Tx| {
            let timeline = &mut s.ext.motion.timeline;
            timeline.editing = Some(key);
            timeline.edit.replace_text(shown.clone());
            tx.focus(format!("{name}/edit"), false);
        });
    }
    let chosen = picks(s).cloned();
    text_input(&timeline.edit, k.ty.mono)
        .key(format!("{name}/edit"))
        .single_line()
        .grow(1.)
        .min_w(0.)
        .px(8.)
        .label(t(help))
        .color(k.c.text_base)
        .caret(k.c.text_base, ink().selection.alpha(0.4))
        .select_all_on_focus(true)
        .on_edit(|s: &mut Ink| &mut s.ext.motion.timeline.edit)
        .on_submit(|_: &mut Ink, tx| tx.blur())
        .on_focus_change(move |s: &mut Ink, focused, _| {
            if focused || s.ext.motion.timeline.editing != Some(key) {
                return;
            }
            s.ext.motion.timeline.editing = None;
            let value = s.ext.motion.timeline.edit.text.to_string();
            if value != shown && picks(s) == chosen.as_ref() {
                let before = s.revision();
                commit(s, &value);
                if s.revision() != before {
                    preview_curve(s);
                }
            }
        })
        .on_input_key(move |s: &mut Ink, e, tx| match e.key {
            Key::Escape => {
                s.ext.motion.timeline.editing = None;
                tx.blur();
                true
            }
            Key::Up | Key::Down => {
                let edit = &mut s.ext.motion.timeline.edit;
                if let Some(value) = settings::number(&edit.text) {
                    let sign = if e.key == Key::Up { 1. } else { -1. };
                    let step = if e.mods.shift { 10. } else { 1. };
                    edit.replace_text(number(value + step * sign));
                }
                true
            }
            _ => false,
        })
}

fn pair(first: El, second: El) -> El {
    row().w_full().gap(4.).child(first).child(second)
}

/// Stores a typed number, or says why it can't.
fn typed(s: &mut Ink, text: &str, then: impl FnOnce(&mut Ink, f32)) {
    match settings::number(text) {
        Some(value) if value.is_finite() => then(s, value),
        _ => s.fail(
            settings::tf("“{0}” isn’t a number", &[text]),
            t("Type a number or a sum, such as (100-8)/2"),
        ),
    }
}

// A key

fn key(s: &Ink, layer: &mut Vec<El>, picks: &Picks, width: f32) -> Vec<El> {
    let Some(animation) = super::animation(s, &picks.of) else {
        return vec![];
    };
    let mut out = vec![];
    if picks.keys.len() == 1 {
        out.push(place_and_value(s, picks, animation));
    } else {
        let count = tn(picks.keys.len(), "{0} key selected", "{0} keys selected");
        let count = text(count)
            .font(kit().ty.ui_medium)
            .color(kit().c.text_base);
        out.push(row().h(CONTROL).items_center().child(count));
    }
    let Some(curves) = curve_picks(s) else {
        out.push(note("It starts here."));
        return out;
    };
    let picks = &curves;
    let segment = picks.keys.iter().find_map(|(property, index)| {
        let track = animation.track(property)?;
        Some((&track.keys[*index], track.keys.get(index + 1)?))
    });
    let Some((held, next)) = segment else {
        out.push(note("Nothing follows the last key, so it has no curve."));
        return out;
    };
    let ms = (next.at - held.at) * animation.ms;
    out.push(easings(s, layer, picks, held.easing, width, ms));
    if s.open == Some(Open::Select(KEY_MENU)) {
        out.push(plot(held.easing, ms, None, width, 96.).mt(1.).mb(6.));
        if let Some(Ease::Spring(Springy { spring })) = held.easing {
            out.push(spring_slider(picks, spring, true));
            out.push(spring_slider(picks, spring, false));
        }
    } else if let Some(Ease::Spring(Springy { spring })) = held.easing {
        out.push(spring_fields(s, picks, spring));
        out.push(plot(held.easing, ms, None, width, SPRING_PLOT));
    } else {
        let height = if ink().wet.is_some() { 96. } else { PLOT };
        out.push(plot(held.easing, ms, Some(&picks.of), width, height).mt(6.));
    }
    out
}

fn place_and_value(s: &Ink, picks: &Picks, animation: &Animation) -> El {
    let (property, index) = picks.keys[0].clone();
    let Some(track) = animation.track(&property) else {
        return el();
    };
    let held = &track.keys[index];
    let node = s.shown().node(&picks.of.layer);
    let name = node.map_or_else(|| property.to_string(), |node| title(node, &property));
    let when = keys::when(animation, held.at);
    let (of, key) = (picks.of.clone(), picks.keys.clone());
    let popup = s.open == Some(Open::Select(KEY_MENU));
    let mut place = field(
        s,
        "at",
        t("At"),
        "When the key shows, in milliseconds",
        &number(when),
        move |s, text| {
            typed(s, text, |s, to| {
                change(s, &of, "Move key", |animation| {
                    super::lanes::nudge(animation, &key, to - when);
                });
            });
        },
    );
    let of = picks.of.clone();
    let unit = match property.as_str() {
        "x" | "y" | "width" | "height" => Some("px"),
        "rotation" => Some("°"),
        _ => None,
    };
    let mut value = field(
        s,
        "value",
        if popup { t("To") } else { &name },
        "What the key sets",
        &said(&property, &held.value),
        move |s, text| {
            let value = if matches!(property.kind(), ink_model::AnimatedKind::Color) {
                color_code(text).map(KeyValue::Color)
            } else if property.kind() == ink_model::AnimatedKind::Path {
                let outline = ink_model::Outline::try_from(text.to_owned());
                outline.ok().map(KeyValue::Path)
            } else {
                let share = if is_share(&property) { 100. } else { 1. };
                let value = settings::number(text).filter(|value| value.is_finite());
                let value = value.map(|value| KeyValue::Number(value / share));
                // A shader setting is either.
                value.or_else(|| color_code(text).map(KeyValue::Color))
            };
            let Some(value) = value else {
                s.fail(
                    settings::tf("“{0}” isn’t a value for this key", &[text]),
                    "",
                );
                return;
            };
            change(s, &of, "Change key", |animation| {
                let mut tracks = animation.tracks.iter_mut();
                if let Some(track) = tracks.find(|track| track.property == property)
                    && index < track.keys.len()
                {
                    track.keys[index].value = keys::within(track, value);
                }
            });
        },
    );
    if popup {
        let unit_label = |label: &'static str| {
            text(label)
                .font(kit().ty.mono)
                .color(kit().c.text_muted)
                .pr(10.)
        };
        place = place.child(unit_label("ms"));
        value = value.children(unit.map(unit_label));
        pair(place, value).gap(1.).mb(10.)
    } else {
        pair(place, value)
    }
}

const LINEAR: &str = "linear";
const CUSTOM: &str = "custom";
const SPRINGS: &str = "spring";

fn easings(
    s: &Ink,
    layer: &mut Vec<El>,
    picks: &Picks,
    easing: Option<Ease>,
    width: f32,
    ms: f32,
) -> El {
    let current = match easing {
        None | Some(Ease::Named(Easing::Linear)) => LINEAR,
        Some(Ease::Named(Easing::EaseIn)) => "ease_in",
        Some(Ease::Named(Easing::EaseOut)) => "ease_out",
        Some(Ease::Named(Easing::EaseInOut)) => "ease_in_out",
        Some(Ease::Curve(_)) => CUSTOM,
        Some(Ease::Spring(_)) => SPRINGS,
    };
    let options = [
        (LINEAR, "Linear"),
        ("ease_in", "Ease in"),
        ("ease_out", "Ease out"),
        ("ease_in_out", "Ease in and out"),
        (CUSTOM, "Custom curve"),
        (SPRINGS, "Spring"),
    ];
    let wet = ink().wet;
    let option = move |id: &str| {
        match id {
            "ease_in" => Some(Ease::Named(Easing::EaseIn)),
            "ease_out" => Some(Ease::Named(Easing::EaseOut)),
            "ease_in_out" => Some(Ease::Named(Easing::EaseInOut)),
            // It starts as the curve that is there.
            CUSTOM => Some(Ease::Curve(Curve {
                bezier: keys::handles(easing).unwrap_or([0.65, 0., 0.35, 1.]),
            })),
            SPRINGS => Some(Ease::Spring(Springy {
                spring: if wet.is_some() {
                    Spring {
                        stiffness: 260.,
                        damping: 22.,
                    }
                } else {
                    SPRING
                },
            })),
            _ => None,
        }
    };
    let (of, keys) = (picks.of.clone(), picks.keys.clone());
    let pick = move |s: &mut Ink, id: &str, _: &mut Tx| {
        let easing = option(id);
        let before = s.revision();
        change(s, &of, "Change easing", |animation| {
            keys::set_easing(animation, &keys, easing);
        });
        if s.revision() != before {
            preview_curve(s);
        }
    };
    if let Some(wet) = wet {
        let popup = s.open == Some(Open::Select(KEY_MENU));
        let gap = if popup { 1. } else { 2. };
        let count = if popup { 5. } else { 6. };
        let size = (width - gap * (count - 1.)) / count;
        let mut buttons = row().w_full().h(44.).gap(gap).shrink_by(0.);
        for (id, name) in options {
            if popup && id == CUSTOM {
                continue;
            }
            let selected = id == current;
            let curve =
                if selected { easing } else { option(id) }.unwrap_or(Ease::Named(Easing::Linear));
            let points = (0..=32)
                .map(|i| {
                    let at = i as f32 / 32.;
                    [
                        5. + at * (size - 10.),
                        34. - 24. * curve.ease(at, ms.max(1.)),
                    ]
                })
                .collect::<Vec<_>>();
            let k = &*kit();
            let color = if selected {
                k.c.text_base
            } else {
                k.c.text_muted
            };
            let base = if selected { wet.chosen } else { ink().field };
            let key = format!("timeline/easing/{id}");
            let choose = pick.clone();
            let button = k
                .interactive(
                    el().key(key.clone())
                        .size(size, 44.)
                        .fill(base)
                        .role("button")
                        .label(t(name))
                        .help(t(name))
                        .a11y_selected(selected),
                )
                .keyboard_focus_only()
                .on_press(move |s: &mut Ink, tx: &mut Tx| choose(s, id, tx))
                .child(
                    el().size(size, 44.)
                        .clip_rounded(0.)
                        .inert()
                        .shape(Shape::new().stroke(points, 1.5, color)),
                );
            buttons = buttons.child(crate::wet::quiet(key, crate::wet::From::Foot, base, button));
        }
        return buttons;
    }
    crate::widgets::select_menu(
        s,
        layer,
        "timeline-easing",
        "",
        &options,
        Some(current),
        |trigger| trigger.h(28.),
        pick,
    )
}

fn spring_slider(picks: &Picks, spring: Spring, stiffness: bool) -> El {
    let (id, label, value, range) = if stiffness {
        ("stiffness", "Pull", spring.stiffness, 40. ..=900.)
    } else {
        ("damping", "Drag", spring.damping, 4. ..=60.)
    };
    let (of, chosen) = (picks.of.clone(), picks.keys.clone());
    let k = &*kit();
    let control = Slider::new(format!("timeline/{id}"), value)
        .range(range)
        .step(1.)
        .label(t(label))
        .value_text(number(value))
        .on_change(move |s: &mut Ink, value, done| {
            if s.ext.motion.timeline.hold.is_none() {
                grab(s, &of);
            }
            let mut next = spring;
            if stiffness {
                next.stiffness = value;
            } else {
                next.damping = value;
            }
            let easing = Some(Ease::Spring(Springy { spring: next }));
            let before = s.revision();
            drag(s, "Change spring", done, |animation| {
                keys::set_easing(animation, &chosen, easing)
            });
            if done && s.revision() != before {
                preview_curve(s);
            }
        })
        .on_cancel(let_go);
    row()
        .w_full()
        .h(28.)
        .px(2.)
        .gap(8.)
        .items_center()
        .child(text(t(label)).font(k.ty.ui).color(k.c.text_base).w(40.))
        .child(slider(control).w(170.))
        .child(
            row()
                .w(30.)
                .justify_end()
                .child(text(number(value)).font(k.ty.mono).color(k.c.text_base)),
        )
}

fn spring_fields(s: &Ink, picks: &Picks, spring: Spring) -> El {
    let set = |edit: fn(&mut Spring, f32)| {
        let (of, keys) = (picks.of.clone(), picks.keys.clone());
        move |s: &mut Ink, text: &str| {
            typed(s, text, |s, value| {
                let mut spring = spring;
                edit(&mut spring, value.clamp(1., 10_000.));
                let easing = Some(Ease::Spring(Springy { spring }));
                let before = s.revision();
                change(s, &of, "Change spring", |animation| {
                    keys::set_easing(animation, &keys, easing);
                });
                if s.revision() != before {
                    preview_curve(s);
                }
            });
        }
    };
    pair(
        field(
            s,
            "stiffness",
            t("Pull"),
            "How hard the spring pulls",
            &number(spring.stiffness),
            set(|spring, value| spring.stiffness = value),
        ),
        field(
            s,
            "damping",
            t("Drag"),
            "How soon the spring stops swinging",
            &number(spring.damping),
            set(|spring, value| spring.damping = value),
        ),
    )
}

/// The easing as a line from the bottom left to the top right. With an animation to change, its
/// two handles drag.
fn plot(easing: Option<Ease>, ms: f32, of: Option<&Of>, width: f32, height: f32) -> El {
    let k = &*kit();
    let across = width - INSET * 2.;
    let point = move |x: f32, y: f32| [INSET + x * across, height * (TOP + (1. - y) * TALL)];
    let ease = easing.unwrap_or(Ease::Named(Easing::Linear));
    let steps = 64;
    let curve: Vec<_> = (0..=steps)
        .map(|step| {
            let at = step as f32 / steps as f32;
            point(at, ease.ease(at, ms))
        })
        .collect();
    let mut shape = Shape::new();
    for n in 1..4 {
        let part = n as f32 / 4.;
        shape = shape
            .rect([0., height * part, width, 1.], k.c.border_base)
            .rect([width * part, 0., 1., height], k.c.border_base);
    }
    let handles = of.zip(keys::handles(easing));
    let mut knobs = vec![];
    if let Some((of, bezier)) = handles {
        let [x1, y1, x2, y2] = bezier;
        for (side, from, at) in [(0, point(0., 0.), [x1, y1]), (1, point(1., 1.), [x2, y2])] {
            let at = [at[0], at[1].clamp(lowest(), highest())];
            let to = point(at[0], at[1]);
            shape = shape.line(from, to, 1., LineCap::Round, k.c.icon_faint);
            knobs.push(knob(of, side, bezier, to, [across, height * TALL]));
        }
    }
    shape = match ink().wet {
        Some(wet) => shape.stroke(curve, 2.5, wet.line),
        None => shape.stroke(curve, 1.5, k.c.text_base),
    };
    el().key("timeline/curve")
        .w(width)
        .h(height)
        .shrink_by(0.)
        .radius(k.radius.sm)
        .clip_rounded(k.radius.sm)
        .fill(ink().context.cell)
        .shape(shape)
        .children(knobs)
}

fn lowest() -> f32 {
    1. - (1. - TOP) / TALL
}

fn highest() -> f32 {
    1. + TOP / TALL
}

fn moved(bezier: [f32; 4], side: usize, by: [f32; 2]) -> [f32; 4] {
    let mut to = bezier;
    let y = to[side * 2 + 1].clamp(lowest(), highest());
    to[side * 2] = (to[side * 2] + by[0]).clamp(0., 1.);
    to[side * 2 + 1] = (y + by[1]).clamp(lowest(), highest());
    // Hundredths are as fine as a pointer gets, and they stay readable.
    to.map(|part| (part * 100.).round() / 100.)
}

fn knob(of: &Of, side: usize, bezier: [f32; 4], at: [f32; 2], scale: [f32; 2]) -> El {
    let k = &*kit();
    let (own, other) = (of.clone(), of.clone());
    let label = ["First handle", "Second handle"][side];
    let ease = |bezier| Some(Ease::Curve(Curve { bezier }));
    el().key(format!("timeline/handle/{side}"))
        .absolute(at[0] - GRIP / 2., at[1] - GRIP / 2.)
        .size(GRIP, GRIP)
        .center()
        .child(
            el().size(KNOB, KNOB)
                .fill(k.c.bg_base)
                .border(1.5, k.c.bg_accent),
        )
        .cursor(Cursor::Move)
        .role("slider")
        .label(t(label))
        .focusable(true)
        .focus_ring(2., 1., k.c.border_focus)
        .on_drag(move |s: &mut Ink, d: &mut Drag, tx: &mut Tx| {
            tx.instant();
            if d.phase == Phase::Down {
                d.data_rect = bezier;
                grab(s, &own);
                return;
            }
            if d.cancelled() {
                let_go(s);
                return;
            }
            let Some(chosen) = curve_picks(s).map(|picks| picks.keys) else {
                let_go(s);
                return;
            };
            if d.dx == 0. && d.dy == 0. {
                if d.phase == Phase::Up {
                    let_go(s);
                }
                return;
            }
            let to = moved(d.data_rect, side, [d.dx / scale[0], -d.dy / scale[1]]);
            let before = s.revision();
            drag(s, "Change curve", d.phase == Phase::Up, |animation| {
                keys::set_easing(animation, &chosen, ease(to));
            });
            if d.phase == Phase::Up && s.revision() != before {
                preview_curve(s);
            }
        })
        .on_key(move |s: &mut Ink, e, tx: &mut Tx| {
            let step = if e.mods.shift { 0.1 } else { 0.01 };
            let by = match e.key {
                Key::Left => [-step, 0.],
                Key::Right => [step, 0.],
                Key::Up => [0., step],
                Key::Down => [0., -step],
                _ => return false,
            };
            tx.instant();
            if let Some(chosen) = curve_picks(s).map(|picks| picks.keys) {
                let before = s.revision();
                change(s, &other, "Change curve", |animation| {
                    keys::set_easing(animation, &chosen, ease(moved(bezier, side, by)));
                });
                if s.revision() != before {
                    preview_curve(s);
                }
            }
            true
        })
}

// The animation

fn animation(s: &Ink, layer: &mut Vec<El>, of: &Of) -> Vec<El> {
    let Some(animation) = super::animation(s, of) else {
        return vec![];
    };
    let mut out = vec![];
    let node = s.shown().node(&of.layer);
    let motion = node.map(|node| &node.design.motion);
    let names: Vec<(&str, &str)> = motion
        .into_iter()
        .flat_map(keys::known)
        .map(|(name, _)| (name.as_str(), name.as_str()))
        .collect();
    if names.len() > 1 {
        let current = Some(of.name.as_str());
        let pick = |s: &mut Ink, name: &str, _: &mut Tx| {
            s.ext.motion.timeline.chosen = Some(name.to_owned());
        };
        out.push(select_names(
            s,
            layer,
            "timeline-name",
            "",
            &names,
            current,
            pick,
        ));
    }
    out.extend(motion_styles::rows(s, layer, &of.layer, &of.name));
    let shared = node.and_then(|node| node.design.shared_motion.get(&of.name));
    if shared.is_some_and(|own| own.reduced.is_some()) {
        let on = reduced::is_chosen(s);
        out.push(checkbox("Preview reduced motion", on, reduced::choose));
    }
    let own = of.clone();
    let length = field(
        s,
        "length",
        t("ms"),
        "How long one round takes, in milliseconds",
        &number(animation.ms),
        move |s, text| {
            typed(s, text, |s, ms| {
                change(s, &own, "Change duration", |animation| {
                    animation.ms = ms.clamp(1., LONGEST_ANIMATION);
                });
            });
        },
    );
    let own = of.clone();
    let wait = field(
        s,
        "wait",
        t("Wait"),
        "How long it waits first, in milliseconds. A negative wait starts partway through",
        &number(animation.delay_ms),
        move |s, text| {
            typed(s, text, |s, ms| {
                change(s, &own, "Change delay", |animation| {
                    animation.delay_ms = ms.clamp(-LONGEST_ANIMATION, LONGEST_ANIMATION);
                });
            });
        },
    );
    out.push(pair(length, wait));
    out.push(repeats(s, layer, of, animation.repeat));
    out.push(directions(s, layer, of, animation.direction));
    out.extend(super::follow::turns(s, of));
    let own = of.clone();
    out.push(crate::widgets::text_action(
        crate::widgets::Button::new(t("Remove animation"))
            .variant(rune_kit::ButtonVariant::Ghost)
            .on_press(move |s: &mut Ink| {
                if s.finish_drafts() {
                    let base = s.revision();
                    write(s, base, &own, "Remove animation", None, true);
                }
            })
            .build(&kit())
            .key("timeline/remove"),
    ));
    out
}

const FOREVER: &str = "forever";

fn repeats(s: &Ink, layer: &mut Vec<El>, of: &Of, repeat: Repeat) -> El {
    let (current, own) = match repeat {
        Repeat::Times(times) => (times.to_string(), tn(times as usize, "Once", "{0} times")),
        Repeat::Endless(_) => (FOREVER.to_owned(), t("Forever").to_owned()),
    };
    let mut options = vec![
        ("1", t("Once")),
        ("2", t("2 times")),
        ("3", t("3 times")),
        (FOREVER, t("Forever")),
    ];
    if options.iter().all(|(id, _)| *id != current) {
        options.push((current.as_str(), own.as_str()));
    }
    let of = of.clone();
    let pick = move |s: &mut Ink, id: &str, _: &mut Tx| {
        let repeat = match id.parse() {
            Ok(times) => Repeat::Times(times),
            Err(_) => Repeat::Endless(Endless::Forever),
        };
        change(s, &of, "Change repeat", |animation| {
            animation.repeat = repeat
        });
    };
    let label = "Repeat";
    select_names(
        s,
        layer,
        "timeline-repeat",
        label,
        &options,
        Some(&current),
        pick,
    )
}

fn directions(s: &Ink, layer: &mut Vec<El>, of: &Of, direction: Playback) -> El {
    let current = match direction {
        Playback::Normal => "normal",
        Playback::Reverse => "reverse",
        Playback::Alternate => "alternate",
    };
    let options = [
        ("normal", "Forward"),
        ("reverse", "Backward"),
        ("alternate", "Alternate"),
    ];
    let of = of.clone();
    let pick = move |s: &mut Ink, id: &str, _: &mut Tx| {
        let direction = match id {
            "reverse" => Playback::Reverse,
            "alternate" => Playback::Alternate,
            _ => Playback::Normal,
        };
        change(s, &of, "Change direction", |animation| {
            animation.direction = direction
        });
    };
    select(
        s,
        layer,
        "timeline-direction",
        "Direction",
        &options,
        Some(current),
        pick,
    )
}
