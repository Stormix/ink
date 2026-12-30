//! The selected key with its curve, or else how the whole animation runs.

use ink_model::{
    Animation, Curve, Ease, Easing, Endless, KeyValue, LONGEST_ANIMATION, Playback, Repeat, Spring,
    Springy,
};
use rune::{
    Color, Cursor, Drag, El, Key, LineCap, Phase, ScrollSpec, Shape, Tx, col, el, row, text,
};

use super::{
    Of, Picks, Sizes, change, drag, focus, grab, is_share, keys, let_go, picks, said, title, write,
};
use crate::{
    appearance::color_code,
    design::motion_styles,
    inspector::note,
    motion::reduced,
    overlay::number,
    prototype::{checkbox, text_box},
    settings::{self, t, tn},
    state::Ink,
    theme::{ink, kit},
    widgets::{CONTROL, select, select_names},
};

const PAD: f32 = 12.;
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
    key: &str,
    label: &str,
    help: &str,
    shown: &str,
    commit: impl Fn(&mut Ink, &str) + 'static,
) -> El {
    let k = &*kit();
    let input = text_box(s, format!("timeline/{key}"), help, shown, commit);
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
                .font(k.ty.ui)
                .color(k.c.text_muted)
                .pl(8.)
                .max_w(84.)
                .truncate(),
        )
        .child(input.h(28.).fill(Color::TRANSPARENT))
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
    let Some((property, index)) = picks.keys.first() else {
        return vec![];
    };
    let Some(track) = animation.track(property) else {
        return vec![];
    };
    let held = &track.keys[*index];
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
    let has_next = picks.keys.iter().any(|(property, index)| {
        let track = animation.track(property);
        track.is_some_and(|track| index + 1 < track.keys.len())
    });
    if !has_next {
        out.push(note("Nothing follows the last key, so it has no curve."));
        return out;
    }
    out.push(easings(s, layer, picks, held.easing));
    let next = track.keys.get(index + 1);
    let ms = next.map_or(animation.ms, |next| (next.at - held.at) * animation.ms);
    if let Some(Ease::Spring(Springy { spring })) = held.easing {
        out.push(spring_fields(s, picks, spring));
        out.push(plot(held.easing, ms, None, width, SPRING_PLOT));
    } else {
        out.push(plot(held.easing, ms, Some(&picks.of), width, PLOT).mt(6.));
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
    let place = field(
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
    let value = field(
        s,
        "value",
        &name,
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
    pair(place, value)
}

const LINEAR: &str = "linear";
const CUSTOM: &str = "custom";
const SPRINGS: &str = "spring";

fn easings(s: &Ink, layer: &mut Vec<El>, picks: &Picks, easing: Option<Ease>) -> El {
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
    let (of, keys) = (picks.of.clone(), picks.keys.clone());
    let pick = move |s: &mut Ink, id: &str, _: &mut Tx| {
        let easing = match id {
            "ease_in" => Some(Ease::Named(Easing::EaseIn)),
            "ease_out" => Some(Ease::Named(Easing::EaseOut)),
            "ease_in_out" => Some(Ease::Named(Easing::EaseInOut)),
            // It starts as the curve that is there.
            CUSTOM => Some(Ease::Curve(Curve {
                bezier: keys::handles(easing).unwrap_or([0.65, 0., 0.35, 1.]),
            })),
            SPRINGS => Some(Ease::Spring(Springy { spring: SPRING })),
            _ => None,
        };
        change(s, &of, "Change easing", |animation| {
            keys::set_easing(animation, &keys, easing);
        });
    };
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

fn spring_fields(s: &Ink, picks: &Picks, spring: Spring) -> El {
    let set = |edit: fn(&mut Spring, f32)| {
        let (of, keys) = (picks.of.clone(), picks.keys.clone());
        move |s: &mut Ink, text: &str| {
            typed(s, text, |s, value| {
                let mut spring = spring;
                edit(&mut spring, value.clamp(1., 10_000.));
                let easing = Some(Ease::Spring(Springy { spring }));
                change(s, &of, "Change spring", |animation| {
                    keys::set_easing(animation, &keys, easing);
                });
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
    shape = shape.stroke(curve, 1.5, k.c.text_base);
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
            let Some(chosen) = picks(s).map(|picks| picks.keys.clone()) else {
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
            drag(s, "Change curve", d.phase == Phase::Up, |animation| {
                keys::set_easing(animation, &chosen, ease(to));
            });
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
            if let Some(chosen) = picks(s).map(|picks| picks.keys.clone()) {
                change(s, &other, "Change curve", |animation| {
                    keys::set_easing(animation, &chosen, ease(moved(bezier, side, by)));
                });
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
        rune_kit::Button::new(t("Remove animation"))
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
