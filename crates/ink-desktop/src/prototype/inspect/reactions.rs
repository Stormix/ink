//! What moves the selected layer while someone plays, and how they can drag it.

use ink_model::{
    Carried, Cause, DRAG, DragAxis, DragStop, Dragging, Followed, Moving, Node, Reaction, Scrolled,
    Spring, Stretch,
};
use rune::{El, col, el, row, text};
use serde_json::{Map, Value, json};

use super::{
    fields::{name, text_box},
    values::set,
    values_here,
};
use crate::{
    icons,
    inspector::note,
    settings::{t, tf},
    state::Ink,
    theme::kit,
    widgets::{is_tight, mini, select, select_names},
};

const NONE: &str = "";
const REACTIONS: &str = "reactions";

/// What a reaction can follow, with the name a new one gets.
const CAUSES: [(&str, &str, &str); 6] = [
    ("hover", "While hovering", "Hover"),
    ("press", "While pressing", "Press"),
    ("tap", "Each tap", "Tap"),
    ("drag", "While dragging", "Lift"),
    ("scroll", "Scrolling", "Scroll"),
    ("value", "A value", "Follow"),
];

const MOVES: [(Moving, &str, &str); 5] = [
    (Moving::X, "x", "Across"),
    (Moving::Y, "y", "Down"),
    (Moving::Rotation, "rotation", "Turn"),
    (Moving::Scale, "scale", "Scale"),
    (Moving::Opacity, "opacity", "Fade"),
];

/// Springs by how they feel, as stiffness and damping.
const FEELS: [(&str, &str, [f32; 2]); 4] = [
    ("gentle", "Gentle", [170., 26.]),
    ("smooth", "Smooth", [300., 30.]),
    ("snappy", "Snappy", [500., 38.]),
    ("bouncy", "Bouncy", [400., 14.]),
];
const CUSTOM: &str = "custom";

const AXES: [(&str, &str); 4] = [
    (NONE, "Off"),
    ("x", "Sideways"),
    ("y", "Up and down"),
    ("both", "Any way"),
];

fn stored(s: &Ink, setting: &str) -> Option<Value> {
    let node = s.committed().node(s.single()?)?;
    node.design.prototype.get(setting).cloned()
}

fn all(s: &Ink) -> Map<String, Value> {
    match stored(s, REACTIONS) {
        Some(Value::Object(all)) => all,
        _ => Map::new(),
    }
}

fn write(s: &mut Ink, label: &str, all: Map<String, Value>) {
    let value = if all.is_empty() {
        Value::Null
    } else {
        Value::Object(all)
    };
    set(s, label, REACTIONS, value);
}

fn edit(s: &mut Ink, own: &str, change: impl FnOnce(&mut Reaction)) {
    let mut all = all(s);
    let known = all.get(own).cloned().map(serde_json::from_value);
    let Some(Ok(mut reaction)) = known else {
        return;
    };
    change(&mut reaction);
    all.insert(own.into(), json!(reaction));
    write(s, "Change reaction", all);
}

fn edit_drag(s: &mut Ink, change: impl FnOnce(&mut Dragging)) {
    let known = stored(s, DRAG).map(serde_json::from_value);
    if let Some(Ok(mut drag)) = known {
        change(&mut drag);
        set(s, "Change dragging", DRAG, json!(drag));
    }
}

fn free(all: &Map<String, Value>, wanted: &str) -> String {
    let mut names = (1..).map(|count| match count {
        1 => wanted.to_owned(),
        count => format!("{wanted} {count}"),
    });
    names
        .find(|name| !all.contains_key(name))
        .unwrap_or_default()
}

fn cause(s: &Ink, id: &str) -> Cause {
    match id {
        "press" => Cause::Press,
        "tap" => Cause::Tap,
        "drag" => Cause::Drag,
        "scroll" => Cause::Scroll(Scrolled {
            axis: DragAxis::Y,
            from: 0.,
            to: 120.,
        }),
        "value" => Cause::Value(Followed {
            value: values_here(s).into_iter().next().unwrap_or_default(),
            from: 0.,
            to: 1.,
        }),
        _ => Cause::Hover,
    }
}

fn cause_id(by: &Cause) -> &'static str {
    match by {
        Cause::Hover => "hover",
        Cause::Press => "press",
        Cause::Tap => "tap",
        Cause::Drag => "drag",
        Cause::Scroll(_) => "scroll",
        Cause::Value(_) => "value",
    }
}

/// The causes that can work here. A value needs one to follow.
fn causes(s: &Ink, current: Option<&str>) -> Vec<(&'static str, &'static str)> {
    let has_values = !values_here(s).is_empty();
    let fits = |id: &str| id != "value" || has_values || current == Some(id);
    let causes = CAUSES.iter().filter(|(id, ..)| fits(id));
    causes.map(|(id, label, _)| (*id, *label)).collect()
}

fn add(s: &mut Ink, id: &str) {
    let mut all = all(s);
    let Some((_, _, called)) = CAUSES.iter().find(|(known, ..)| *known == id) else {
        return;
    };
    let by = cause(s, id);
    let follows = matches!(by, Cause::Scroll(_) | Cause::Value(_));
    let (moving, to) = if follows {
        (Moving::Opacity, 0.)
    } else {
        (Moving::Scale, if id == "press" { 0.96 } else { 1.04 })
    };
    let [stiffness, damping] = FEELS[2].2;
    let reaction = Reaction {
        by,
        moves: [(moving, Stretch::To(to))].into(),
        // What follows the hand itself is already smooth.
        spring: (!follows).then_some(Spring { stiffness, damping }),
    };
    all.insert(free(&all, t(called)), json!(reaction));
    write(s, "Add reaction", all);
}

fn rename(s: &mut Ink, from: &str, typed: &str) {
    let to: String = typed.trim().chars().take(80).collect();
    let to = to.trim_end();
    let mut all = all(s);
    if to.is_empty() || all.contains_key(to) {
        return;
    }
    if let Some(own) = all.remove(from) {
        all.insert(to.into(), own);
        write(s, "Rename reaction", all);
    }
}

/// A number the way people read it.
fn shown(value: f64) -> String {
    ((value * 1e4).round() / 1e4).to_string()
}

fn number(typed: &str) -> Option<f64> {
    let typed = typed.trim().replace(',', ".");
    typed.parse().ok().filter(|value: &f64| value.is_finite())
}

/// A word in front of what it is about.
fn labelled(label: &str) -> El {
    let k = &*kit();
    let (font, width) = if is_tight() {
        (k.ty.small, 44.)
    } else {
        (k.ty.ui, 58.)
    };
    row().w_full().gap(6.).items_center().child(
        text(t(label))
            .font(font)
            .color(k.c.text_muted)
            .w(width)
            .shrink_by(0.)
            .truncate(),
    )
}

fn heads() -> El {
    let k = &*kit();
    let head = |label: &str| {
        text(t(label))
            .font(k.ty.small)
            .color(k.c.text_muted)
            .grow(1.)
            .min_w(0.)
    };
    labelled(NONE)
        .child(head("From"))
        .child(head("To"))
        .child(el().size(24., 1.).shrink_by(0.))
}

/// Two numbers and what they are about. Text that is no number leaves them alone.
fn range(
    s: &Ink,
    key: &str,
    label: &'static str,
    ends: Option<[f64; 2]>,
    end: Option<El>,
    commit: impl Fn(&mut Ink, usize, Option<f64>) + Clone + 'static,
) -> El {
    let field = |at: usize| {
        let commit = commit.clone();
        let value = ends.map_or(String::new(), |ends| shown(ends[at]));
        // Without a number there is no limit.
        let place = if ends.is_none() {
            "No limit"
        } else if at == 0 {
            "From"
        } else {
            "To"
        };
        text_box(s, format!("{key}-{at}"), place, &value, move |s, typed| {
            if typed.trim().is_empty() {
                commit(s, at, None);
            } else if let Some(value) = number(typed) {
                commit(s, at, Some(value));
            }
        })
    };
    labelled(label)
        .child(field(0))
        .child(field(1))
        .child(end.unwrap_or_else(|| el().size(24., 1.).shrink_by(0.)))
}

/// Settings under what they belong to.
fn inset(body: Vec<El>) -> El {
    col()
        .w_full()
        .gap(8.)
        .pl(9.)
        .border_sides([0., 0., 0., 1.], kit().c.border_base)
        .children(body)
}

/// How a spring feels. `None` in `current` is without one.
fn feel(
    s: &Ink,
    layer: &mut Vec<El>,
    key: &str,
    none: &'static str,
    current: Option<Spring>,
    change: impl Fn(&mut Ink, Option<Spring>) + Clone + 'static,
) -> Vec<El> {
    let is = |spring: Spring, [stiffness, damping]: [f32; 2]| {
        spring.stiffness == stiffness && spring.damping == damping
    };
    let known = current.and_then(|spring| FEELS.iter().find(|feel| is(spring, feel.2)));
    let id = match (current, known) {
        (None, _) => NONE,
        (_, Some(feel)) => feel.0,
        _ => CUSTOM,
    };
    let mut options = vec![(NONE, none)];
    options.extend(FEELS.iter().map(|(id, label, _)| (*id, *label)));
    options.push((CUSTOM, "Custom"));
    let pick = change.clone();
    let mut body = vec![select(
        s,
        layer,
        name(format!("{key}-feel")),
        "Feel",
        &options,
        Some(id),
        move |s, id, _| {
            let feel = FEELS.iter().find(|feel| feel.0 == id);
            let next = match (id, feel) {
                (NONE, _) => None,
                (_, Some((_, _, [stiffness, damping]))) => Some(Spring {
                    stiffness: *stiffness,
                    damping: *damping,
                }),
                // One step away from the last, so it is a spring of its own.
                _ => {
                    let from = current.unwrap_or(Spring {
                        stiffness: 300.,
                        damping: 30.,
                    });
                    Some(Spring {
                        damping: from.damping + 1.,
                        ..from
                    })
                }
            };
            if next != current {
                pick(s, next);
            }
        },
    )];
    if let Some(spring) = current.filter(|_| id == CUSTOM) {
        for (part, label, value) in [
            ("stiffness", "Stiffness", spring.stiffness),
            ("damping", "Damping", spring.damping),
        ] {
            let change = change.clone();
            let field = text_box(
                s,
                format!("{key}-{part}"),
                label,
                &shown(value.into()),
                move |s, typed| {
                    let Some(value) = number(typed) else {
                        return;
                    };
                    let value = (value as f32).clamp(1., 10_000.);
                    let next = if part == "damping" {
                        Spring {
                            damping: value,
                            ..spring
                        }
                    } else {
                        Spring {
                            stiffness: value,
                            ..spring
                        }
                    };
                    change(s, Some(next));
                },
            );
            body.push(labelled(label).child(field));
        }
    }
    body
}

fn keep(moving: Moving, value: f64) -> f32 {
    let value = value as f32;
    match moving {
        Moving::Opacity => value.clamp(0., 1.),
        Moving::Scale => value.clamp(0., 100.),
        _ => value.clamp(-1e6, 1e6),
    }
}

/// How far the cause goes, for one that has a distance.
fn source(s: &Ink, layer: &mut Vec<El>, key: &str, own: &str, by: &Cause) -> Vec<El> {
    let owned = own.to_owned();
    match by {
        Cause::Scroll(scroll) => {
            let whose = owned.clone();
            let ends = [scroll.from.into(), scroll.to.into()];
            let axis = if scroll.axis == DragAxis::X { "x" } else { "y" };
            let way = select(
                s,
                layer,
                name(format!("{key}-axis")),
                "Direction",
                &AXES[1..3],
                Some(axis),
                move |s, axis, _| {
                    let axis = if axis == "x" {
                        DragAxis::X
                    } else {
                        DragAxis::Y
                    };
                    edit(s, &whose, |reaction| {
                        if let Cause::Scroll(scroll) = &mut reaction.by {
                            scroll.axis = axis;
                        }
                    });
                },
            );
            let far = range(
                s,
                &format!("{key}-by"),
                "Scrolled",
                Some(ends),
                None,
                move |s, at, value| {
                    let value = value.unwrap_or_default().clamp(-1e6, 1e6) as f32;
                    edit(s, &owned, |reaction| {
                        if let Cause::Scroll(scroll) = &mut reaction.by {
                            *(if at == 0 {
                                &mut scroll.from
                            } else {
                                &mut scroll.to
                            }) = value;
                        }
                    });
                },
            );
            vec![way, heads(), far]
        }
        Cause::Value(follow) => {
            let mut names = values_here(s);
            if !names.contains(&follow.value) {
                names.push(follow.value.clone());
            }
            let options: Vec<(&str, &str)> = names
                .iter()
                .map(|name| (name.as_str(), name.as_str()))
                .collect();
            let whose = owned.clone();
            let which = select_names(
                s,
                layer,
                name(format!("{key}-value")),
                "Value",
                &options,
                Some(&follow.value),
                move |s, picked, _| {
                    edit(s, &whose, |reaction| {
                        if let Cause::Value(follow) = &mut reaction.by {
                            follow.value = picked.into();
                        }
                    });
                },
            );
            let far = range(
                s,
                &format!("{key}-by"),
                "Value",
                Some([follow.from, follow.to]),
                None,
                move |s, at, value| {
                    let value = value.unwrap_or_default();
                    edit(s, &owned, |reaction| {
                        if let Cause::Value(follow) = &mut reaction.by {
                            *(if at == 0 {
                                &mut follow.from
                            } else {
                                &mut follow.to
                            }) = value;
                        }
                    });
                },
            );
            vec![which, heads(), far]
        }
        _ => vec![heads()],
    }
}

fn reaction(s: &Ink, layer: &mut Vec<El>, own: &str, reaction: &Reaction) -> El {
    let key = format!("prototype-reaction-{own}");
    let whose = own.to_owned();
    let current = cause_id(&reaction.by);
    let mut body = vec![select(
        s,
        layer,
        name(format!("{key}-cause")),
        "Follows",
        &causes(s, Some(current)),
        Some(current),
        move |s, id, _| {
            if id != current {
                let by = cause(s, id);
                edit(s, &whose, |reaction| reaction.by = by);
            }
        },
    )];
    body.extend(source(s, layer, &key, own, &reaction.by));
    let several = reaction.moves.len() > 1;
    for (moving, part, label) in MOVES {
        let Some(stretch) = reaction.moves.get(&moving) else {
            continue;
        };
        let ends = stretch.ends(moving);
        let whose = own.to_owned();
        let remove = several.then(|| {
            let whose = own.to_owned();
            let label = tf("Remove {0}", &[&t(label).to_lowercase()]);
            mini(
                format!("{key}-{part}-remove"),
                &icons::CLOSE,
                &label,
                move |s, _| {
                    edit(s, &whose, |reaction| {
                        reaction.moves.remove(&moving);
                    });
                },
            )
        });
        body.push(range(
            s,
            &format!("{key}-{part}"),
            label,
            Some(ends.map(f64::from)),
            remove,
            move |s, at, value| {
                let mut ends = ends;
                ends[at] = value.map_or(moving.rest(), |value| keep(moving, value));
                edit(s, &whose, |reaction| {
                    reaction.moves.insert(moving, Stretch::Between(ends));
                });
            },
        ));
    }
    let rest = MOVES
        .iter()
        .filter(|(moving, ..)| !reaction.moves.contains_key(moving));
    let mut options = vec![(NONE, "Choose…")];
    options.extend(rest.map(|(_, part, label)| (*part, *label)));
    if options.len() > 1 {
        let whose = own.to_owned();
        body.push(select(
            s,
            layer,
            name(format!("{key}-more")),
            "Also",
            &options,
            Some(NONE),
            move |s, picked, _| {
                if let Some((moving, ..)) = MOVES.iter().find(|(_, part, _)| *part == picked) {
                    edit(s, &whose, |reaction| {
                        let ends = [moving.rest(); 2];
                        reaction.moves.insert(*moving, Stretch::Between(ends));
                    });
                }
            },
        ));
    }
    let whose = own.to_owned();
    body.extend(feel(
        s,
        layer,
        &key,
        "At once",
        reaction.spring,
        move |s, spring| edit(s, &whose, |reaction| reaction.spring = spring),
    ));
    card(s, &key, own, inset(body))
}

/// A reaction with its name and a way to remove it.
fn card(s: &Ink, key: &str, own: &str, body: El) -> El {
    let from = own.to_owned();
    let named = text_box(s, format!("{key}-name"), "Name", own, move |s, typed| {
        rename(s, &from, typed);
    });
    let gone = own.to_owned();
    let remove = mini(
        format!("{key}-remove"),
        &icons::CLOSE,
        t("Remove reaction"),
        move |s, _| {
            let mut all = all(s);
            all.remove(&gone);
            write(s, "Remove reaction", all);
        },
    );
    let head = row().w_full().gap(6.).items_center();
    col()
        .key(key.to_owned())
        .w_full()
        .gap(8.)
        .child(head.child(named).child(remove))
        .child(body)
}

fn axis_id(axis: DragAxis) -> &'static str {
    match axis {
        DragAxis::X => "x",
        DragAxis::Y => "y",
        DragAxis::Both => "both",
    }
}

/// Stops the way someone types them: `0, 120` for one direction and `0 0, 80 120` for both.
fn stops_text(stops: &[DragStop]) -> String {
    let stop = |stop: &DragStop| match stop {
        DragStop::Along(at) => shown((*at).into()),
        DragStop::At([x, y]) => format!("{} {}", shown((*x).into()), shown((*y).into())),
    };
    stops.iter().map(stop).collect::<Vec<_>>().join(", ")
}

fn stops_typed(typed: &str, axis: DragAxis) -> Option<Vec<DragStop>> {
    let parts = typed.split([',', ';']).map(str::trim);
    let parts = parts.filter(|part| !part.is_empty());
    let stop = |part: &str| {
        let numbers: Option<Vec<f64>> = part.split_whitespace().map(number).collect();
        match (numbers?.as_slice(), axis) {
            ([x, y], DragAxis::Both) => Some(DragStop::At([*x as f32, *y as f32])),
            ([at], DragAxis::X | DragAxis::Y) => Some(DragStop::Along(*at as f32)),
            _ => None,
        }
    };
    parts.map(stop).collect()
}

/// Drops the stops that the limits no longer reach.
fn fit(drag: &mut Dragging) {
    let within = |stop: &DragStop| {
        let at = match (stop, drag.axis) {
            (DragStop::At(at), _) => *at,
            (DragStop::Along(at), DragAxis::X) => [*at, 0.],
            (DragStop::Along(at), _) => [0., *at],
        };
        drag.within(at) == at
    };
    let kept = drag.stops.iter().filter(|stop| within(stop)).copied();
    drag.stops = kept.collect();
}

fn dragging(s: &Ink, layer: &mut Vec<El>, node: &Node) -> Vec<El> {
    let own = node.design.dragging();
    if own.is_none() && node.design.prototype.contains_key(DRAG) {
        return vec![note("How it is dragged needs a newer Ink.")];
    }
    let kept = own.clone();
    let mut body = vec![select(
        s,
        layer,
        "prototype-drag",
        "Dragging",
        &AXES,
        Some(own.as_ref().map_or(NONE, |own| axis_id(own.axis))),
        move |s, axis, _| {
            let axis = match axis {
                "x" => DragAxis::X,
                "y" => DragAxis::Y,
                "both" => DragAxis::Both,
                _ => return set(s, "Stop dragging", DRAG, Value::Null),
            };
            if kept.as_ref().is_some_and(|kept| kept.axis == axis) {
                return;
            }
            // Limits, stops and the value were about the other direction.
            let drag = Dragging {
                axis,
                x: None,
                y: None,
                stops: vec![],
                spring: kept.as_ref().and_then(|kept| kept.spring),
                sets: None,
            };
            set(s, "Change dragging", DRAG, json!(drag));
        },
    )];
    let Some(own) = own else {
        return body;
    };
    let mut rows = vec![heads()];
    for (axis, other, label) in [
        (DragAxis::X, DragAxis::Y, "Across"),
        (DragAxis::Y, DragAxis::X, "Down"),
    ] {
        if own.axis == other {
            continue;
        }
        let is_x = axis == DragAxis::X;
        let limits = if is_x { own.x } else { own.y };
        let key = format!("prototype-drag-{}", axis_id(axis));
        rows.push(range(
            s,
            &key,
            label,
            limits.map(|limits| limits.map(f64::from)),
            None,
            move |s, at, value| {
                edit_drag(s, |drag| {
                    let limits = if is_x { &mut drag.x } else { &mut drag.y };
                    *limits = value.map(|value| {
                        let value = value as f32;
                        let mut next = limits.unwrap_or_default();
                        // The drawn place always stays in reach.
                        next[at] = if at == 0 {
                            value.clamp(-1e6, 0.)
                        } else {
                            value.clamp(0., 1e6)
                        };
                        next
                    });
                    fit(drag);
                    let limits = if is_x { drag.x } else { drag.y };
                    if limits.is_none_or(|[low, high]| low == high)
                        && let Some(sets) = &mut drag.sets
                    {
                        sets.at = None;
                    }
                });
            },
        ));
    }
    let axis = own.axis;
    let stops = text_box(
        s,
        "prototype-drag-stops".into(),
        "Anywhere",
        &stops_text(&own.stops),
        move |s, typed| match stops_typed(typed, axis) {
            Some(stops) => edit_drag(s, |drag| {
                drag.stops = stops;
                fit(drag);
            }),
            None => {
                let example = if axis == DragAxis::Both {
                    "Write pairs such as 0 0, 80 120"
                } else {
                    "Write numbers such as 0, 120, 240"
                };
                s.fail(t("Stops not changed"), t(example));
            }
        },
    );
    rows.push(labelled("Stops at").child(stops));
    rows.extend(feel(
        s,
        layer,
        "prototype-drag",
        "Standard",
        own.spring,
        |s, spring| edit_drag(s, |drag| drag.spring = spring),
    ));
    rows.extend(tracked(s, layer, &own));
    body.push(inset(rows));
    body
}

/// The value that keeps track of where a dragged layer is.
fn tracked(s: &Ink, layer: &mut Vec<El>, own: &Dragging) -> Vec<El> {
    if own.axis == DragAxis::Both {
        return vec![];
    }
    let mut names = values_here(s);
    let current = own.sets.as_ref().map(|sets| sets.value.clone());
    if let Some(current) = current.clone().filter(|name| !names.contains(name)) {
        names.push(current);
    }
    if names.is_empty() {
        return vec![note(
            "Add a value to the screen to use where the layer is in conditions and other reactions.",
        )];
    }
    let mut options = vec![(NONE, t("Nothing"))];
    options.extend(names.iter().map(|name| (name.as_str(), name.as_str())));
    let mut body = vec![select_names(
        s,
        layer,
        "prototype-drag-sets",
        "Sets value",
        &options,
        Some(current.as_deref().unwrap_or(NONE)),
        |s, picked, _| {
            edit_drag(s, |drag| {
                let at = drag.sets.take().and_then(|sets| sets.at);
                drag.sets = (picked != NONE).then(|| Carried {
                    value: picked.into(),
                    at,
                });
            });
        },
    )];
    let limits = if own.axis == DragAxis::X {
        own.x
    } else {
        own.y
    };
    let limits = limits.filter(|[low, high]| low < high);
    if let Some((sets, limits)) = own.sets.as_ref().zip(limits) {
        // Without other numbers, the value is the distance.
        let ends = sets.at.unwrap_or(limits.map(f64::from));
        body.push(range(
            s,
            "prototype-drag-at",
            "Value",
            Some(ends),
            None,
            move |s, at, value| {
                edit_drag(s, |drag| {
                    if let Some(sets) = &mut drag.sets {
                        let mut next = ends;
                        next[at] = value.unwrap_or_default();
                        sets.at = Some(next).filter(|[first, last]| first != last);
                    }
                });
            },
        ));
    }
    body
}

pub fn controls(s: &Ink, layer: &mut Vec<El>, _: &str, node: &Node) -> Vec<El> {
    let mut body = vec![];
    let known = node.design.reactions();
    let own = node.design.prototype.get(REACTIONS);
    let names = own.and_then(Value::as_object).into_iter().flatten();
    for (own, _) in names {
        body.push(match known.get(own) {
            Some(known) => reaction(s, layer, own, known),
            None => {
                let key = format!("prototype-reaction-{own}");
                card(s, &key, own, note("This reaction needs a newer Ink."))
            }
        });
    }
    let mut options = vec![(NONE, "Choose…")];
    options.extend(causes(s, None));
    body.push(select(
        s,
        layer,
        "prototype-reaction-add",
        "Add reaction",
        &options,
        Some(NONE),
        |s, id, _| {
            if id != NONE {
                add(s, id);
            }
        },
    ));
    body.extend(dragging(s, layer, node));
    if !is_set(node) {
        body.push(note(
            "A reaction moves the layer while someone hovers, taps, scrolls or drags in the player.",
        ));
    }
    body
}

pub fn is_set(node: &Node) -> bool {
    let settings = &node.design.prototype;
    settings.contains_key(REACTIONS) || settings.contains_key(DRAG)
}
