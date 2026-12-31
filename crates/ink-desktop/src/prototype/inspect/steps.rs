//! The steps of a trigger: what happens, in order, with conditions around some of them.

use ink_model::{
    Action, Along, Beside, CLICK, Comparison, Dismiss, Easing, Edge, HELD, Interaction, Motion,
    Open as Entry, Operand, Overlay, Place, Scalar, Set, Test, Transition, When,
};
use rune::{El, col};

use super::{
    fields::{button, checkbox, name, text_box},
    links, pairs, screens, set_trigger, values_around, values_here, variants_here,
};
use crate::{
    inspector::note,
    settings::{t, tf},
    state::{Ink, new_id},
    theme::kit,
    widgets::{select, select_names, word_pair},
};

const NOTHING: &str = "";
const BACK: &str = "<back>";
const CLOSE: &str = "<close>";
const SET: &str = "<set>";
const WHEN: &str = "<when>";
const KEPT: &str = "<kept>";
const MAKE: &str = "<make>";
/// Before the component of a variant to change to. Layer IDs can't hold a slash.
const CHANGE: &str = "<change>/";
const ON_TOP: &str = "<open>/";

const MOTIONS: [(&str, &str, Motion); 6] = [
    ("instant", "Instant", Motion::Instant),
    ("dissolve", "Dissolve", Motion::Dissolve),
    ("push", "Push", Motion::Push),
    ("slide", "Slide over", Motion::Slide),
    ("ink", "Ink", Motion::Ink),
    MORPH,
];
pub(crate) fn motion_name(kind: Motion) -> &'static str {
    match kind {
        Motion::Instant => "At once",
        Motion::Dissolve => "Fade",
        Motion::Push => "Push",
        Motion::Slide => "Slide over",
        Motion::Ink => "Ink",
        Motion::Morph => "Glide",
    }
}
const MORPH: (&str, &str, Motion) = ("morph", "Move layers", Motion::Morph);
const EDGES: [(&str, &str, Edge); 4] = [
    ("right", "Right", Edge::Right),
    ("left", "Left", Edge::Left),
    ("bottom", "Bottom", Edge::Bottom),
    ("top", "Top", Edge::Top),
];
const EASINGS: [(&str, &str, Easing); 4] = [
    ("ease_out", "Ease out", Easing::EaseOut),
    ("ease_in_out", "Ease in and out", Easing::EaseInOut),
    ("ease_in", "Ease in", Easing::EaseIn),
    ("linear", "Linear", Easing::Linear),
];
const LENGTHS: [f32; 6] = [100., 200., 300., 400., 600., 1000.];

const PLACES: [(&str, &str, Place); 9] = [
    ("center", "Center", Place::Center),
    ("top", "Top", Place::Top),
    ("bottom", "Bottom", Place::Bottom),
    ("left", "Left", Place::Left),
    ("right", "Right", Place::Right),
    ("top_left", "Top left", Place::TopLeft),
    ("top_right", "Top right", Place::TopRight),
    ("bottom_left", "Bottom left", Place::BottomLeft),
    ("bottom_right", "Bottom right", Place::BottomRight),
];
const SIDES: [(&str, &str, Edge); 4] = [
    ("under", "Under this layer", Edge::Bottom),
    ("above", "Above this layer", Edge::Top),
    ("before", "Left of this layer", Edge::Left),
    ("after", "Right of this layer", Edge::Right),
];

pub const COMPARISONS: [(&str, &str, Comparison, bool); 11] = [
    ("equal", "is", Comparison::Equal, false),
    ("not_equal", "is not", Comparison::NotEqual, false),
    ("contains", "contains", Comparison::Contains, false),
    ("filled", "is filled in", Comparison::Filled, false),
    ("empty", "is empty", Comparison::Empty, false),
    ("more", "is more than", Comparison::More, false),
    ("less", "is less than", Comparison::Less, false),
    ("at_least", "is at least", Comparison::AtLeast, false),
    ("at_most", "is at most", Comparison::AtMost, false),
    (
        "longer",
        "has at least this many characters",
        Comparison::AtLeast,
        true,
    ),
    (
        "shorter",
        "has at most this many characters",
        Comparison::AtMost,
        true,
    ),
];

/// Where a step is: its trigger, the conditions around it and its place there.
#[derive(Clone)]
pub struct Spot {
    pub trigger: String,
    /// The place of each condition, and whether it is in what happens otherwise.
    around: Vec<(usize, bool)>,
    at: usize,
}

impl Spot {
    fn key(&self, part: &str) -> &'static str {
        let mut key = format!("prototype-{}", self.trigger);
        for (at, otherwise) in &self.around {
            key += &format!("-{at}{}", if *otherwise { "e" } else { "t" });
        }
        name(format!("{key}-{}-{part}", self.at))
    }
}

/// The list of steps that a spot is in.
fn list<'a>(
    mut steps: &'a mut Vec<Entry<Action>>,
    around: &[(usize, bool)],
) -> Option<&'a mut Vec<Entry<Action>>> {
    for (at, otherwise) in around {
        let Entry::Known(Action::When(when)) = steps.get_mut(*at)? else {
            return None;
        };
        steps = if *otherwise {
            &mut when.otherwise
        } else {
            &mut when.then
        };
    }
    Some(steps)
}

/// Edits the steps of a trigger. One without any goes.
fn edit(s: &mut Ink, spot: &Spot, label: &str, change: impl FnOnce(&mut Vec<Entry<Action>>)) {
    let Some(id) = s.single().map(str::to_owned) else {
        return;
    };
    if !s.finish_drafts() {
        return;
    }
    let base = s.revision();
    let own = s.committed().node(&id);
    let own = own.and_then(|node| {
        node.design
            .interactions
            .get(&spot.trigger)?
            .known()
            .cloned()
    });
    let mut interaction = own.unwrap_or_else(|| Interaction {
        actions: vec![],
        after_ms: (spot.trigger == ink_model::DELAY).then_some(1000.),
    });
    if let Some(steps) = list(&mut interaction.actions, &spot.around) {
        change(steps);
    }
    let kept = (!interaction.actions.is_empty()).then_some(interaction);
    set_trigger(s, base, (&id, &spot.trigger), label, kept);
}

/// Edits one step that is there already.
fn edit_step(s: &mut Ink, spot: &Spot, label: &str, change: impl FnOnce(&mut Action)) {
    let at = spot.at;
    edit(s, spot, label, |steps| {
        if let Some(Entry::Known(action)) = steps.get_mut(at) {
            change(action);
        }
    });
}

fn edit_transition(s: &mut Ink, spot: &Spot, change: impl FnOnce(&mut Transition)) {
    edit_step(s, spot, "Change transition", |action| {
        let transition = match action {
            Action::Go { transition, .. } => transition,
            Action::Open(overlay) | Action::Toggle(overlay) => &mut overlay.transition,
            _ => return,
        };
        let mut known = transition.known().copied().unwrap_or_default();
        change(&mut known);
        *transition = Entry::Known(known);
    });
}

fn edit_overlay(s: &mut Ink, spot: &Spot, label: &str, change: impl FnOnce(&mut Overlay)) {
    edit_step(s, spot, label, |action| {
        if let Action::Open(overlay) | Action::Toggle(overlay) = action {
            change(overlay);
        }
    });
}

/// Replaces a step with what someone chose, and keeps the settings that still apply.
fn choose(s: &mut Ink, spot: &Spot, value: &str) {
    if value == KEPT {
        return;
    }
    let name_of = |s: &Ink, id: &str| {
        let node = s.full().nodes.get(id);
        node.map_or(String::new(), |node| node.name.clone())
    };
    let held = HELD.contains(&spot.trigger.as_str());
    let named = values_here(s).into_iter().next();
    let (label, action) = if let Some(to) = value.strip_prefix(CHANGE) {
        let name = super::super::variant_name(s.full(), to).unwrap_or_default();
        (
            tf("Change to {0}", &[&name]),
            Some(Action::Change {
                to: to.into(),
                transition: None,
            }),
        )
    } else if let Some(to) = value.strip_prefix(ON_TOP) {
        let mut overlay = Overlay::new(to);
        if held {
            overlay.place = Entry::Known(Place::Beside(Beside {
                side: Edge::Top,
                align: Along::Center,
                gap: 6.,
            }));
        }
        (
            tf("Open {0} on top", &[&name_of(s, to)]),
            Some(Action::Open(overlay)),
        )
    } else {
        match value {
            NOTHING => (t("Remove step").to_owned(), None),
            BACK => (t("Link back").to_owned(), Some(Action::Back {})),
            CLOSE => (t("Close what is on top").to_owned(), Some(Action::Close {})),
            SET => (
                t("Set a value").to_owned(),
                Some(Action::Set(Set {
                    value: named.unwrap_or_else(|| "Value".into()),
                    be: Some(Operand::Scalar(Scalar::Text(String::new()))),
                    add: None,
                    flip: false,
                })),
            ),
            WHEN => (
                t("Add condition").to_owned(),
                Some(Action::When(When {
                    tests: vec![first_test(s, s.single().unwrap_or_default())],
                    any: false,
                    then: vec![],
                    otherwise: vec![],
                })),
            ),
            to => {
                let label = tf("Link to {0}", &[&name_of(s, to)]);
                let transition = Entry::Known(Transition::default());
                (
                    label,
                    Some(Action::Go {
                        to: to.into(),
                        transition,
                    }),
                )
            }
        }
    };
    let at = spot.at;
    edit(s, spot, &label, |steps| {
        let Some(action) = action else {
            if at < steps.len() {
                steps.remove(at);
            }
            return;
        };
        let Some(old) = steps.get_mut(at) else {
            steps.push(Entry::Known(action));
            return;
        };
        let next = match (old.known(), action) {
            (Some(Action::Go { transition, .. }), Action::Go { to, .. }) => Action::Go {
                to,
                transition: transition.clone(),
            },
            (Some(Action::Change { transition, .. }), Action::Change { to, .. }) => {
                Action::Change {
                    to,
                    transition: transition.clone(),
                }
            }
            // Another frame shows the same way as the last one.
            (Some(Action::Open(old)), Action::Go { to, .. }) => {
                Action::Open(Overlay { to, ..old.clone() })
            }
            (Some(Action::Toggle(old)), Action::Go { to, .. }) => {
                Action::Toggle(Overlay { to, ..old.clone() })
            }
            (Some(Action::Open(old)), Action::Open(new)) => Action::Open(Overlay {
                to: new.to,
                ..old.clone()
            }),
            // What it did so far now depends on the condition.
            (Some(_), Action::When(when)) => Action::When(When {
                then: vec![old.clone()],
                ..when
            }),
            (_, action) => action,
        };
        *old = Entry::Known(next);
    });
}

/// Every step of a trigger, and a way to add one.
pub fn steps(s: &Ink, layer: &mut Vec<El>, trigger: &str, label: &'static str) -> Vec<El> {
    let id = s.single().unwrap_or_default();
    let entry = s.shown().node(id);
    let entry = entry.and_then(|node| node.design.interactions.get(trigger));
    if entry.is_some_and(|entry| entry.known().is_none()) {
        let spot = Spot {
            trigger: trigger.into(),
            around: vec![],
            at: 0,
        };
        let options = [(NOTHING, t("Nothing")), (KEPT, t("Needs a newer Ink"))];
        let pick = spot.clone();
        return vec![select_names(
            s,
            layer,
            spot.key("does"),
            label,
            &options,
            Some(KEPT),
            move |s, value, _| {
                if value == NOTHING {
                    edit(s, &pick, t("Remove step"), Vec::clear);
                }
            },
        )];
    }
    let known = entry.and_then(Entry::known);
    let actions = known.map_or(&[][..], |interaction| &interaction.actions);
    branch(s, layer, trigger, &[], actions, label)
}

fn branch(
    s: &Ink,
    layer: &mut Vec<El>,
    trigger: &str,
    around: &[(usize, bool)],
    actions: &[Entry<Action>],
    label: &'static str,
) -> Vec<El> {
    let mut body = vec![];
    let adding = s.ext.prototype.adding.as_deref();
    let spot = |at| Spot {
        trigger: trigger.into(),
        around: around.to_vec(),
        at,
    };
    for (at, action) in actions.iter().enumerate() {
        let label = if at == 0 { label } else { "Then" };
        body.extend(step(
            s,
            layer,
            &spot(at),
            action.known(),
            Some(action),
            label,
        ));
    }
    let next = spot(actions.len());
    let held = HELD.contains(&trigger);
    let more = next.key("more");
    if actions.is_empty() || adding == Some(more) {
        let label = if actions.is_empty() { label } else { "Then" };
        body.extend(step(s, layer, &next, None, None, label));
    } else if !held && actions.len() < ink_model::MOST_ACTIONS {
        body.push(button(
            more,
            "Add step",
            |button| button,
            move |s, _| {
                s.ext.prototype.adding = Some(more.into());
            },
        ));
    }
    body
}

fn step(
    s: &Ink,
    layer: &mut Vec<El>,
    spot: &Spot,
    action: Option<&Action>,
    entry: Option<&Entry<Action>>,
    label: &'static str,
) -> Vec<El> {
    let held = HELD.contains(&spot.trigger.as_str());
    let id = s.single().unwrap_or_default();
    let doc = s.full();
    let variants = variants_here(s, id);
    let screens = screens(s);
    let own = s.shown().ancestry(id).last();
    let mut options: Vec<(String, String)> = vec![(NOTHING.into(), t("Nothing").into())];
    if !held {
        options.push((BACK.into(), t("Go back").into()));
        options.push((CLOSE.into(), t("Close what is on top").into()));
        options.push((SET.into(), t("Set a value").into()));
        if spot.around.len() < 4 {
            options.push((WHEN.into(), t("Do it only when…").into()));
        }
    }
    for (component, name) in &variants {
        let label = tf("Change to {0}", &[name]);
        options.push((format!("{CHANGE}{component}"), label));
    }
    let makes = held && doc.can_add_state(id, &spot.trigger);
    if makes {
        let make = super::held(&spot.trigger).map_or("", |held| held.make);
        options.push((MAKE.into(), t(make).into()));
    }
    for (to, name) in &screens {
        if Some(to.as_str()) != own {
            options.push(if held {
                (format!("{ON_TOP}{to}"), tf("Open {0} on top", &[name]))
            } else {
                (to.clone(), name.clone())
            });
        }
    }
    let current = match action {
        None if entry.is_some() => KEPT.to_owned(),
        None => NOTHING.to_owned(),
        Some(Action::Back {}) => BACK.into(),
        Some(Action::Close {}) => CLOSE.into(),
        Some(Action::Set(_)) => SET.into(),
        Some(Action::When(_)) => WHEN.into(),
        Some(Action::Change { to, .. }) => format!("{CHANGE}{to}"),
        Some(Action::Open(overlay)) if held => format!("{ON_TOP}{}", overlay.to),
        Some(Action::Open(overlay) | Action::Toggle(overlay)) => overlay.to.clone(),
        Some(Action::Go { to, .. }) => to.clone(),
    };
    let listed = options.iter().any(|(id, _)| *id == current);
    if !listed {
        let name = match action {
            Some(Action::Change { to, .. }) => super::super::variant_name(doc, to)
                .map(|name| tf("Change to {0}", &[&name]))
                .unwrap_or_else(|| t("Missing variant").into()),
            Some(action) => action
                .to()
                .and_then(|to| doc.nodes.get(to))
                .map_or_else(|| t("Missing screen").to_owned(), |node| node.name.clone()),
            None => t("Needs a newer Ink").into(),
        };
        options.push((current.clone(), name));
    }
    let named: Vec<(&str, &str)> = options
        .iter()
        .map(|(id, name)| (id.as_str(), name.as_str()))
        .collect();
    let (pick, chosen) = (spot.clone(), current.clone());
    let key = if spot.trigger == CLICK && spot.around.is_empty() && spot.at == 0 {
        "prototype-click"
    } else {
        spot.key("does")
    };
    let mut body = vec![select_names(
        s,
        layer,
        key,
        label,
        &named,
        Some(&current),
        move |s, value, _| {
            s.ext.prototype.adding = None;
            if value == chosen {
                return;
            }
            if value == MAKE {
                make(s, &pick.trigger);
            } else if value != KEPT {
                choose(s, &pick, value);
            }
        },
    )];
    let Some(action) = action else {
        return body;
    };
    match action {
        Action::Go { to, transition } => {
            if !doc.is_screen(to) {
                body.push(note(
                    "This goes to a layer that is gone or not a frame. Choose another one.",
                ));
            }
            body.push(shows(s, layer, spot, "next"));
            body.extend(motion(s, layer, spot, transition, false));
            let morphs = transition.known().is_some_and(|t| t.kind == Motion::Morph);
            if let Some(own) = own.filter(|own| morphs && own != to) {
                let pairs = pairs::controls(s, layer, own, to, spot.key("fades"));
                if !pairs.is_empty() {
                    body.push(
                        col()
                            .key(spot.key("pairs"))
                            .w_full()
                            .gap(6.)
                            .children(pairs),
                    );
                }
            }
        }
        Action::Open(overlay) | Action::Toggle(overlay) => {
            if !doc.is_screen(&overlay.to) {
                body.push(note(
                    "This opens a layer that is gone or not a frame. Choose another one.",
                ));
            }
            if !held {
                let toggles = matches!(action, Action::Toggle(_));
                body.push(shows(
                    s,
                    layer,
                    spot,
                    if toggles { "toggle" } else { "open" },
                ));
            }
            body.push(place(s, layer, spot, overlay));
            if !held {
                let place = spot.clone();
                let outside = overlay.is_dismissed_outside();
                body.push(checkbox(
                    "Close on a click outside",
                    outside,
                    move |s, on| {
                        edit_overlay(s, &place, "Change how it closes", |overlay| {
                            let dismiss = if on { Dismiss::Outside } else { Dismiss::Never };
                            overlay.dismiss = Entry::Known(dismiss);
                        });
                    },
                ));
                let place = spot.clone();
                body.push(checkbox(
                    "Darken the screen behind",
                    overlay.dim,
                    move |s, on| {
                        edit_overlay(s, &place, "Change what is behind", |overlay| {
                            overlay.dim = on;
                        });
                    },
                ));
                body.extend(motion(s, layer, spot, &overlay.transition, true));
            }
        }
        Action::Change { to, transition } => {
            let around = super::components(s, id);
            let fits =
                doc.is_component(to) && around.iter().any(|(own, _)| doc.can_change(own, to));
            if !fits {
                body.push(note(
                    "This layer is not in an instance that has this variant. Choose another one.",
                ));
            }
            if matches!(transition, Some(Entry::Later(_))) {
                body.push(note("Its transition needs a newer Ink."));
            } else {
                let known = transition.as_ref().and_then(Entry::known).copied();
                let place = spot.clone();
                body.extend(ease(
                    s,
                    layer,
                    spot.key("ease"),
                    &[MORPH],
                    known,
                    move |s, next| {
                        edit_step(s, &place, "Change transition", |action| {
                            if let Action::Change { transition, .. } = action {
                                *transition = next.map(Entry::Known);
                            }
                        });
                    },
                ));
            }
        }
        Action::Set(set) => body.extend(set_value(s, layer, spot, set)),
        Action::When(when) => {
            let place = spot.clone();
            body.extend(tests(
                s,
                layer,
                spot.key("test"),
                id,
                &when.tests,
                when.any,
                move |s, tests, any| {
                    edit_step(s, &place, "Change condition", |action| {
                        if let Action::When(when) = action {
                            (when.tests, when.any) = (tests, any);
                        }
                    });
                },
            ));
            for (otherwise, actions, label) in [
                (false, &when.then, "Then"),
                (true, &when.otherwise, "Otherwise"),
            ] {
                let mut around = spot.around.clone();
                around.push((spot.at, otherwise));
                let inner = branch(s, layer, &spot.trigger, &around, actions, label);
                body.push(
                    col()
                        .w_full()
                        .gap(8.)
                        .pl(8.)
                        .border_sides([0., 0., 0., 1.], kit().c.border_base)
                        .children(inner),
                );
            }
        }
        Action::Back {} | Action::Close {} => {}
    }
    body
}

/// Makes a variant for hover or press, and selects it.
fn make(s: &mut Ink, trigger: &str) {
    let Some((id, held)) = s.single().map(str::to_owned).zip(super::held(trigger)) else {
        return;
    };
    if !s.finish_drafts() {
        return;
    }
    let (copy, set) = (new_id("copy"), new_id("family"));
    match s.full().add_state(&id, trigger, &copy, &set) {
        Ok(commands) => {
            if s.apply(held.make, commands) {
                s.reveal_layer(&copy);
            }
        }
        Err(error) => s.fail(t("No variant made"), &error),
    }
}

/// Whether a frame comes as the next screen or on top of this one.
fn shows(s: &Ink, layer: &mut Vec<El>, spot: &Spot, current: &str) -> El {
    let options = [
        ("next", "As the next screen"),
        ("open", "On top of this screen"),
        ("toggle", "On top, and again to close"),
    ];
    let place = spot.clone();
    select(
        s,
        layer,
        spot.key("shows"),
        "Shows",
        &options,
        Some(current),
        move |s, value, _| {
            edit_step(s, &place, t("Change how it shows"), |action| {
                let Some(to) = action.to().map(str::to_owned) else {
                    return;
                };
                let transition = action.transition().cloned().unwrap_or_default();
                let mut overlay = match &*action {
                    Action::Open(overlay) | Action::Toggle(overlay) => overlay.clone(),
                    _ => Overlay::new(to.clone()),
                };
                if value == "next" {
                    *action = Action::Go { to, transition };
                    return;
                }
                // Both screens can't move when one is on top.
                overlay.transition = match transition {
                    Entry::Known(Transition {
                        kind: Motion::Push,
                        from,
                        ms,
                        easing,
                    }) => Entry::Known(Transition {
                        kind: Motion::Slide,
                        from,
                        ms,
                        easing,
                    }),
                    Entry::Known(transition)
                        if matches!(transition.kind, Motion::Morph | Motion::Ink) =>
                    {
                        Entry::Known(Transition {
                            kind: Motion::Dissolve,
                            ..transition
                        })
                    }
                    transition => transition,
                };
                *action = if value == "toggle" {
                    Action::Toggle(overlay)
                } else {
                    Action::Open(overlay)
                };
            });
        },
    )
}

fn place(s: &Ink, layer: &mut Vec<El>, spot: &Spot, overlay: &Overlay) -> El {
    let mut options: Vec<(&str, &str)> = SIDES.iter().map(|(id, name, _)| (*id, *name)).collect();
    options.extend(PLACES.iter().map(|(id, name, _)| (*id, *name)));
    let current = overlay.place.known().copied().unwrap_or_default();
    let shown = match current {
        Place::Beside(beside) => SIDES.iter().find(|side| side.2 == beside.side).map(|s| s.0),
        place => PLACES.iter().find(|known| known.2 == place).map(|p| p.0),
    };
    let spot_of = spot.clone();
    select(
        s,
        layer,
        spot.key("place"),
        "Place",
        &options,
        shown,
        move |s, value, _| {
            let side = SIDES.iter().find(|side| side.0 == value);
            let place = side.map(|side| {
                Place::Beside(Beside {
                    side: side.2,
                    ..match current {
                        Place::Beside(beside) => beside,
                        _ => Beside::default(),
                    }
                })
            });
            let known = || PLACES.iter().find(|place| place.0 == value).map(|p| p.2);
            if let Some(place) = place.or_else(known) {
                edit_overlay(s, &spot_of, "Move what opens", |overlay| {
                    overlay.place = Entry::Known(place);
                });
            }
        },
    )
}

/// A list of ways to do one part of the transition.
fn choice<T: Copy + PartialEq + 'static>(
    s: &Ink,
    layer: &mut Vec<El>,
    spot: &Spot,
    (key, label): (&'static str, &'static str),
    options: &[(&'static str, &'static str, T)],
    current: T,
    set: fn(&mut Transition, T),
) -> El {
    let names: Vec<_> = options.iter().map(|(id, name, _)| (*id, *name)).collect();
    let shown = options.iter().find(|(_, _, value)| *value == current);
    let shown = shown.map(|(id, ..)| *id);
    let (place, options) = (spot.clone(), options.to_vec());
    let key = spot.key(key);
    select(s, layer, key, label, &names, shown, move |s, id, _| {
        if let Some((_, _, value)) = options.iter().find(|(option, ..)| *option == id) {
            edit_transition(s, &place, |transition| set(transition, *value));
        }
    })
}

fn motion(
    s: &Ink,
    layer: &mut Vec<El>,
    spot: &Spot,
    transition: &Entry<Transition>,
    on_top: bool,
) -> Vec<El> {
    let Some(transition) = transition.known().copied() else {
        return vec![note("Its transition needs a newer Ink.")];
    };
    let wet = crate::theme::ink().wet.is_some();
    let kinds: Vec<_> = MOTIONS
        .into_iter()
        .filter(|(_, _, kind)| {
            !(on_top && matches!(kind, Motion::Push | Motion::Morph | Motion::Ink))
        })
        .map(|(key, name, kind)| (key, if wet { motion_name(kind) } else { name }, kind))
        .collect();
    let keys = ("motion", "Transition");
    let kind = choice(s, layer, spot, keys, &kinds, transition.kind, |t, kind| {
        if t.kind != kind && t.ms < 500. {
            if kind == Motion::Ink {
                t.ms = if crate::theme::ink().wet.is_some() {
                    700.
                } else {
                    800.
                };
            }
            if kind == Motion::Morph && crate::theme::ink().wet.is_some() {
                t.ms = 650.;
            }
        }
        t.kind = kind;
    });
    let mut out = vec![kind];
    if transition.kind == Motion::Instant {
        return out;
    }
    let place = spot.clone();
    let length = length(s, layer, spot.key("length"), transition.ms, move |s, ms| {
        edit_transition(s, &place, |transition| transition.ms = ms)
    });
    if matches!(transition.kind, Motion::Push | Motion::Slide | Motion::Ink) {
        let keys = ("from", "From");
        let from = choice(s, layer, spot, keys, &EDGES, transition.from, |t, from| {
            t.from = from;
        });
        out.push(word_pair(from, length));
    } else {
        out.push(length);
    }
    let keys = ("easing", "Easing");
    out.push(choice(
        s,
        layer,
        spot,
        keys,
        &EASINGS,
        transition.easing,
        |t, easing| t.easing = easing,
    ));
    out
}

fn length(
    s: &Ink,
    layer: &mut Vec<El>,
    key: &'static str,
    current: f32,
    set: impl Fn(&mut Ink, f32) + Clone + 'static,
) -> El {
    let mut lengths = if key == "prototype-state-length" && crate::theme::ink().wet.is_some() {
        (3..=40).map(|n| (n * 20) as f32).collect()
    } else if crate::theme::ink().wet.is_some() {
        (2..=30).map(|n| (n * 50) as f32).collect()
    } else {
        LENGTHS.to_vec()
    };
    if !lengths.contains(&current) {
        lengths.push(current);
        lengths.sort_by(f32::total_cmp);
    }
    times(s, layer, key, "Time", &lengths, current, set)
}

/// How something changes in place: at once, or in one of `kinds` with a time and an easing.
pub fn ease(
    s: &Ink,
    layer: &mut Vec<El>,
    key: &str,
    kinds: &[(&'static str, &'static str, Motion)],
    current: Option<Transition>,
    set: impl Fn(&mut Ink, Option<Transition>) + Clone + 'static,
) -> Vec<El> {
    let (instant, _, _) = MOTIONS[0];
    let current = current.filter(|transition| transition.kind != Motion::Instant);
    let kind = current.map(|transition| transition.kind);
    let mut kinds = kinds.to_vec();
    if let Some(kind) = kind.filter(|kind| !kinds.iter().any(|known| known.2 == *kind)) {
        kinds.extend(MOTIONS.into_iter().filter(|known| known.2 == kind));
    }
    let mut options = vec![(instant, "At once")];
    options.extend(kinds.iter().map(|(id, name, _)| (*id, *name)));
    let shown = kinds.iter().find(|known| Some(known.2) == kind);
    let pick = set.clone();
    let mut out = vec![select(
        s,
        layer,
        name(format!("{key}-motion")),
        "Transition",
        &options,
        Some(shown.map_or(instant, |known| known.0)),
        move |s, id, _| {
            let kind = kinds.iter().find(|known| known.0 == id);
            let next = kind.map(|known| Transition {
                kind: known.2,
                ..current.unwrap_or_default()
            });
            if next != current {
                pick(s, next);
            }
        },
    )];
    let Some(current) = current else {
        return out;
    };
    let pick = set.clone();
    out.push(length(
        s,
        layer,
        name(format!("{key}-length")),
        current.ms,
        move |s, ms| pick(s, Some(Transition { ms, ..current })),
    ));
    let easing = EASINGS.iter().find(|known| known.2 == current.easing);
    out.push(select(
        s,
        layer,
        name(format!("{key}-easing")),
        "Easing",
        &EASINGS.map(|(id, name, _)| (id, name)),
        easing.map(|known| known.0),
        move |s, id, _| {
            if let Some((_, _, easing)) = EASINGS.iter().find(|known| known.0 == id) {
                let easing = *easing;
                set(s, Some(Transition { easing, ..current }));
            }
        },
    ));
    out
}

/// A list of lengths of time.
pub fn times(
    s: &Ink,
    layer: &mut Vec<El>,
    key: &'static str,
    label: &'static str,
    lengths: &[f32],
    current: f32,
    set: impl Fn(&mut Ink, f32) + Clone + 'static,
) -> El {
    let words = |ms: f32| {
        if ms >= 1000. {
            tf("{0} s", &[&(ms / 1000.).to_string()])
        } else {
            format!("{ms} ms")
        }
    };
    let lengths: Vec<(String, String)> = lengths
        .iter()
        .map(|ms| (ms.to_string(), words(*ms)))
        .collect();
    let lengths: Vec<(&str, &str)> = lengths
        .iter()
        .map(|(id, name)| (id.as_str(), name.as_str()))
        .collect();
    let current = current.to_string();
    select_names(
        s,
        layer,
        key,
        label,
        &lengths,
        Some(&current),
        move |s, id, _| {
            if let Ok(ms) = id.parse() {
                set(s, ms);
            }
        },
    )
}

/// A value the way someone types it.
pub fn scalar(typed: &str) -> Scalar {
    match typed {
        "true" => Scalar::Flag(true),
        "false" => Scalar::Flag(false),
        typed => match typed.trim().parse::<f64>() {
            // A number someone could count with, and not a code such as 007.
            Ok(number) if number.is_finite() && number.to_string() == typed.trim() => {
                Scalar::Number(number)
            }
            _ => Scalar::Text(typed.into()),
        },
    }
}

fn operand(typed: &str, names: &[String]) -> Operand {
    match names.iter().find(|name| typed == format!("{{{name}}}")) {
        Some(name) => Operand::Other(ink_model::Named {
            value: name.clone(),
        }),
        None => Operand::Scalar(scalar(typed)),
    }
}

fn operand_text(operand: &Operand) -> String {
    match operand {
        Operand::Scalar(scalar) => scalar.shown(),
        Operand::Other(other) => format!("{{{}}}", other.value),
    }
}

/// The values a layer can choose from, with the one in use when nothing there has it.
fn value_names(s: &Ink, id: &str, current: &str) -> Vec<String> {
    let mut names = values_around(s, id);
    if !names.iter().any(|name| name == current) {
        names.push(current.into());
    }
    names
}

fn set_value(s: &Ink, layer: &mut Vec<El>, spot: &Spot, set: &Set) -> Vec<El> {
    let names = value_names(s, s.single().unwrap_or_default(), &set.value);
    let options: Vec<(&str, &str)> = names.iter().map(|n| (n.as_str(), n.as_str())).collect();
    let place = spot.clone();
    let mut body = vec![select_names(
        s,
        layer,
        spot.key("value"),
        "Value",
        &options,
        Some(&set.value),
        move |s, name, _| {
            edit_step(s, &place, "Set a value", |action| {
                if let Action::Set(set) = action {
                    set.value = name.into();
                }
            });
        },
    )];
    let how = match (&set.be, set.add) {
        (Some(_), _) => "be",
        (None, Some(_)) => "add",
        (None, None) => "flip",
    };
    let ways = [("be", "To"), ("add", "Adding"), ("flip", "To the opposite")];
    let place = spot.clone();
    body.push(select(
        s,
        layer,
        spot.key("way"),
        "Changes",
        &ways,
        Some(how),
        move |s, way, _| {
            if way == how {
                return;
            }
            edit_step(s, &place, "Set a value", |action| {
                if let Action::Set(set) = action {
                    set.be = (way == "be").then(|| Operand::Scalar(Scalar::Text(String::new())));
                    set.add = (way == "add").then_some(1.);
                    set.flip = way == "flip";
                }
            });
        },
    ));
    if how != "flip" {
        let shown = match (&set.be, set.add) {
            (Some(be), _) => operand_text(be),
            (None, add) => add.unwrap_or_default().to_string(),
        };
        let place = spot.clone();
        let label = if how == "be" { "Empty" } else { "Number" };
        body.push(text_box(
            s,
            spot.key("be").into(),
            label,
            &shown,
            move |s, typed| {
                let be = operand(typed, &values_here(s));
                edit_step(s, &place, "Set a value", |action| {
                    if let Action::Set(set) = action {
                        if set.add.is_some() {
                            set.add = typed.trim().parse().ok().or(set.add);
                        } else {
                            set.be = Some(be);
                        }
                    }
                });
            },
        ));
    }
    body
}

/// A test of a layer to begin with.
pub fn first_test(s: &Ink, id: &str) -> Test {
    Test {
        value: values_around(s, id)
            .into_iter()
            .next()
            .unwrap_or_else(|| "Value".into()),
        is: Comparison::Filled,
        than: None,
        length: false,
    }
}

/// Tests of the layer `id` to edit, and whether all of them have to pass.
pub fn tests(
    s: &Ink,
    layer: &mut Vec<El>,
    key: &'static str,
    id: &str,
    list: &[Test],
    any: bool,
    set: impl Fn(&mut Ink, Vec<Test>, bool) + Clone + 'static,
) -> Vec<El> {
    let mut body = vec![];
    if list.len() > 1 {
        let (kept, set) = (list.to_vec(), set.clone());
        let options = [("all", "All of these"), ("any", "Any of these")];
        let current = if any { "any" } else { "all" };
        let key = name(format!("{key}-any"));
        body.push(select(
            s,
            layer,
            key,
            "When",
            &options,
            Some(current),
            move |s, value, _| set(s, kept.clone(), value == "any"),
        ));
    }
    for (at, test) in list.iter().enumerate() {
        let change = {
            let (kept, set) = (list.to_vec(), set.clone());
            move |s: &mut Ink, change: &dyn Fn(&mut Test)| {
                let mut tests = kept.clone();
                if let Some(test) = tests.get_mut(at) {
                    change(test);
                }
                set(s, tests, any);
            }
        };
        let mut names = value_names(s, id, &test.value);
        let remove = t("Remove this test").to_owned();
        if list.len() > 1 {
            names.push(remove.clone());
        }
        let options: Vec<(&str, &str)> = names.iter().map(|n| (n.as_str(), n.as_str())).collect();
        let (edit, kept, set) = (change.clone(), list.to_vec(), set.clone());
        let whose = select_names(
            s,
            layer,
            name(format!("{key}-{at}-value")),
            if at == 0 && list.len() == 1 {
                "When"
            } else {
                ""
            },
            &options,
            Some(&test.value),
            move |s, name, _| {
                if name == remove {
                    let mut tests = kept.clone();
                    tests.remove(at);
                    set(s, tests, any);
                } else {
                    edit(s, &|test| test.value = name.into());
                }
            },
        );
        let options: Vec<(&str, &str)> = COMPARISONS.iter().map(|c| (c.0, c.1)).collect();
        let current = COMPARISONS
            .iter()
            .find(|known| known.2 == test.is && known.3 == test.length)
            .or_else(|| COMPARISONS.iter().find(|known| known.2 == test.is));
        let edit = change.clone();
        let how = select(
            s,
            layer,
            name(format!("{key}-{at}-is")),
            "",
            &options,
            current.map(|known| known.0),
            move |s, value, _| {
                let Some(known) = COMPARISONS.iter().find(|known| known.0 == value) else {
                    return;
                };
                edit(s, &|test| {
                    (test.is, test.length) = (known.2, known.3);
                    test.than = if known.2.is_binary() {
                        let empty = || Operand::Scalar(Scalar::Text(String::new()));
                        Some(test.than.take().unwrap_or_else(empty))
                    } else {
                        None
                    };
                });
            },
        );
        body.push(whose);
        body.push(how);
        if let Some(than) = &test.than {
            let (edit, id) = (change, id.to_owned());
            body.push(text_box(
                s,
                format!("{key}-{at}-than"),
                "Empty",
                &operand_text(than),
                move |s, typed| {
                    let than = operand(typed, &values_around(s, &id));
                    edit(s, &|test| test.than = Some(than.clone()));
                },
            ));
        }
    }
    if list.len() < 20 {
        let (kept, id) = (list.to_vec(), id.to_owned());
        let add = button(
            format!("{key}-add"),
            "Add test",
            |button| button,
            move |s, _| {
                let mut tests = kept.clone();
                tests.push(first_test(s, &id));
                set(s, tests, any);
            },
        );
        body.push(add);
    }
    body
}

/// Whether an entry only came with the component.
pub fn is_inherited(s: &Ink, id: &str, trigger: &str) -> bool {
    links::is_inherited(s, id, trigger)
}

/// How long a delay waits.
pub fn delay(s: &Ink, layer: &mut Vec<El>, after: f32) -> El {
    let mut lengths = vec![500., 1000., 2000., 3000., 5000., 10_000.];
    if !lengths.contains(&after) {
        lengths.push(after);
        lengths.sort_by(f32::total_cmp);
    }
    times(
        s,
        layer,
        "prototype-after",
        "Waits",
        &lengths,
        after,
        |s, ms| {
            let Some(id) = s.single().map(str::to_owned) else {
                return;
            };
            let base = s.revision();
            let own = s.committed().node(&id);
            let own = own.and_then(|n| {
                n.design
                    .interactions
                    .get(ink_model::DELAY)?
                    .known()
                    .cloned()
            });
            if let Some(mut interaction) = own {
                interaction.after_ms = Some(ms);
                let place = (id.as_str(), ink_model::DELAY);
                set_trigger(s, base, place, "Change delay", Some(interaction));
            }
        },
    )
}
