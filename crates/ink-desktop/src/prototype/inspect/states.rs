//! States of a layer: picking one to edit, when it shows, and what the selected layer changes in it.

use std::collections::{BTreeMap, BTreeSet};

use ink_model::{Command, Document, IN, Kind, Moment, Motion, Node, SECTIONS, State};
use rune::{El, row, text};
use serde_json::{Map, Value, json};

use super::{
    fields::{button, text_box},
    steps::{ease, first_test, tests},
    values_around,
};
use crate::{
    design::property_names,
    icons,
    inspector::note,
    prototype::posing,
    settings::{t, tf},
    state::{Ink, is_virtual, patch},
    theme::kit,
    widgets::{mini, select, select_names},
};

const REST: &str = "";
/// Before the name of a state to show, and of one to make.
const SHOW: &str = "=";
const NEW: &str = "+";

/// States people often need, with what makes them show by themselves.
const USUAL: [(&str, Option<Moment>); 4] = [
    ("Hover", Some(Moment::Hover)),
    ("Pressed", Some(Moment::Press)),
    ("Checked", None),
    ("Error", None),
];

const KINDS: [(&str, &str, Motion); 2] = [
    ("morph", "Move layers", Motion::Morph),
    ("dissolve", "Dissolve", Motion::Dissolve),
];

fn has(node: &Node) -> bool {
    node.design.prototype.contains_key("states")
}

fn nearest<'a>(s: &'a Ink, id: &'a str, wanted: impl Fn(&'a str) -> bool) -> Option<&'a str> {
    s.shown().ancestry(id).find(|id| wanted(id))
}

/// The layer whose states are listed: the one being shown in a state, or the nearest that has any.
pub(in crate::prototype) fn owner<'a>(s: &'a Ink, id: &'a str) -> Option<&'a str> {
    let shown = s.shown();
    let posed = posing::current(s).map(|posing| posing.owner.as_str());
    nearest(s, id, |id| posed == Some(id))
        .or_else(|| nearest(s, id, |id| shown.node(id).is_some_and(has)))
}

/// The layer that a new state is for.
fn home<'a>(s: &'a Ink, id: &'a str) -> Option<&'a str> {
    let shown = s.shown();
    nearest(s, id, |id| {
        let node = shown.node(id);
        node.is_some_and(|node| {
            matches!(node.kind, Kind::Frame | Kind::Group | Kind::Instance)
                || node.component
                || shown.is_instance(id)
        })
    })
}

/// Whether the selected layer or one around it has states.
pub fn is_set(s: &Ink) -> bool {
    s.single().is_some_and(|id| owner(s, id).is_some())
}

fn name_of(s: &Ink, id: &str) -> String {
    let node = s.shown().node(id);
    node.map_or_else(String::new, |node| node.name.clone())
}

fn states_of(s: &Ink, id: &str) -> BTreeMap<String, State> {
    let node = s.shown().node(id);
    node.map_or_else(BTreeMap::new, |node| node.design.states())
}

/// Whether a layer has states that this version can't read, and must not write over.
fn is_newer(s: &Ink, id: &str) -> bool {
    let stored = s
        .shown()
        .node(id)
        .and_then(|node| node.design.prototype.get("states"));
    let is_empty = |value: &Value| value.as_object().is_some_and(Map::is_empty);
    stored.is_some_and(|stored| !is_empty(stored)) && states_of(s, id).is_empty()
}

pub fn controls(s: &Ink, layer: &mut Vec<El>, id: &str, node: &Node) -> Vec<El> {
    let (owner, home) = (owner(s, id), home(s, id));
    let states = owner.map_or_else(BTreeMap::new, |owner| states_of(s, owner));
    let make = (crate::theme::ink().wet.is_some()
        && owner.is_none()
        && crate::prototype::button::insert::can_react(s))
    .then(|| {
        button(
            "prototype-react",
            if node.kind == Kind::Text || crate::prototype::button::insert::adds_label(node) {
                "Make it a button"
            } else {
                "Let it react"
            },
            |button| button,
            crate::prototype::button::insert::react,
        )
    });
    let newer = |id: &str| is_newer(s, id);
    let showing = posing::current(s)
        .filter(|posing| Some(posing.owner.as_str()) == owner)
        .and_then(|posing| states.get_key_value(&posing.state));
    let mut options = vec![(REST.to_owned(), t("At rest").to_owned())];
    let listed = states
        .keys()
        .map(|name| (format!("{SHOW}{name}"), name.clone()));
    options.extend(listed);
    let has_values = !values_around(s, home.or(owner).unwrap_or(id)).is_empty();
    if let Some(home) = home.filter(|home| !newer(home)) {
        let own = states_of(s, home);
        let make = |name: &str| {
            // Say where it goes when that is not where the listed states are.
            if owner.is_some_and(|owner| owner != home) {
                tf("New state of {0}: {1}", &[&name_of(s, home), name])
            } else {
                tf("New state: {0}", &[name])
            }
        };
        for (name, moment) in USUAL {
            if !own.contains_key(name) && (moment.is_some() || has_values) {
                options.push((format!("{NEW}{name}"), make(t(name))));
            }
        }
        if has_values {
            options.push((NEW.into(), make(t("Another one"))));
        }
    }
    if options.len() == 1 {
        return match owner {
            Some(owner) if newer(owner) => vec![note("Its states need a newer Ink.")],
            _ => make.into_iter().collect(),
        };
    }
    let named: Vec<(&str, &str)> = options
        .iter()
        .map(|(id, name)| (id.as_str(), name.as_str()))
        .collect();
    let current = showing.map_or(REST.to_owned(), |(name, _)| format!("{SHOW}{name}"));
    let (whose, target) = (owner.map(str::to_owned), home.map(str::to_owned));
    let mut body = vec![select_names(
        s,
        layer,
        "prototype-state",
        "Shows",
        &named,
        Some(&current),
        move |s, value, _| {
            if let Some(name) = value.strip_prefix(SHOW) {
                if let Some(owner) = &whose {
                    posing::begin(s, owner, name);
                }
            } else if let Some(name) = value.strip_prefix(NEW) {
                if let Some(target) = &target {
                    add(s, target, name);
                }
            } else {
                posing::end(s);
            }
        },
    )];
    if let Some(make) = make {
        body.insert(0, make);
    }
    if let Some(owner) = owner
        && let Some(well) = crate::prototype::button::well(s, owner, &states)
    {
        body.insert(0, well);
    }
    if let Some(owner) = owner.filter(|owner| *owner != id) {
        body.push(note(&tf("States of {0}", &[&name_of(s, owner)])));
    }
    if owner.is_some_and(newer) {
        body.push(note("Its states need a newer Ink."));
        return body;
    }
    let Some((owner, (name, state))) = owner.zip(showing) else {
        if states.is_empty() {
            body.push(note(
                "A state is another look of the same layers, such as on hover. Choose one, then change the layers.",
            ));
        }
        if !has_values {
            body.push(note(
                "Other states, such as Checked and Error, show by a value. Add a value to the screen first.",
            ));
        }
        return body;
    };
    body.push(title(s, owner, name));
    body.extend(trigger(s, layer, owner, name, state));
    if crate::theme::ink().wet.is_some() && owner == id && state.on.is_some() {
        body.extend(state_ink(s, id, node));
        body.extend(state_size(s, id, node));
    }
    let place = (owner.to_owned(), name.to_owned());
    body.extend(ease(
        s,
        layer,
        "prototype-state",
        &KINDS,
        state.transition,
        move |s, transition| {
            edit(s, &place, "Change transition", |state| {
                state.transition = transition;
            });
        },
    ));
    let decides = nearest(s, id, |id| states_of(s, id).contains_key(name));
    if decides == Some(owner) {
        body.extend(changes(id, node, name));
    }
    body
}

fn state_ink(s: &Ink, id: &str, node: &Node) -> Option<El> {
    let rest = s.resting_node(id)?;
    if !matches!(rest.fill, Some(ink_model::Fill::Solid { .. }))
        || !rest.appearance.fills.is_empty()
        || s.shown().is_locked(id)
    {
        return None;
    }
    let ink = crate::edit::solid(crate::prototype::button::insert::BLUE);
    if rest.fill == ink || (node.fill != rest.fill && node.fill != ink) {
        return None;
    }
    let id = id.to_owned();
    let name = posing::current(s)?.state.clone();
    Some(super::checkbox(
        "Ink fills it",
        node.fill == ink,
        move |s, enabled| {
            if !posing::current(s).is_some_and(|p| p.owner == id && p.state == name)
                || !s.finish_drafts()
            {
                return;
            }
            let Some(rest) = s.resting_node(&id) else {
                return;
            };
            let fill = if enabled { &ink } else { &rest.fill };
            let mut commands = s.set(&id, patch([("fill", json!(fill))]));
            let white = crate::edit::solid("#FFFFFF");
            for child in &rest.children {
                let Some(label) = s.resting_node(child).filter(|n| n.kind == Kind::Text) else {
                    continue;
                };
                if !matches!(label.fill, Some(ink_model::Fill::Solid { .. }))
                    || !posing::covers(s, child)
                    || s.shown().is_locked(child)
                    || !s
                        .shown()
                        .node(child)
                        .is_some_and(|n| n.fill == white || n.fill == label.fill)
                {
                    continue;
                }
                let fill = if enabled { &white } else { &label.fill };
                commands.extend(s.set(child, patch([("fill", json!(fill))])));
            }
            s.apply("Change state fill", commands);
        },
    ))
}

fn state_size(s: &Ink, id: &str, node: &Node) -> Option<El> {
    let rest = s.resting_node(id)?;
    if rest.width <= 0. || node.width <= 0. || s.shown().is_locked(id) {
        return None;
    }
    let percent = (100. * node.width / rest.width).round();
    let shown = format!("{percent}%");
    let slider = rune_kit::headless::Slider::new("prototype-state-size", percent.clamp(80., 120.))
        .range(80. ..=120.)
        .step(1.)
        .label(t("Size"))
        .value_text(shown.clone())
        .on_change(|s: &mut Ink, value, done| {
            let Some(posing) = posing::current(s) else {
                return;
            };
            let owner = posing.owner.clone();
            if s.single() != Some(owner.as_str()) || s.committed().is_locked(&owner) {
                return;
            }
            let Some(current) = s.committed().node(&owner) else {
                return;
            };
            let Some(rest) = s.resting_node(&owner) else {
                return;
            };
            if current.width <= 0. || rest.width <= 0. {
                return;
            }
            let by = rest.width * value / (100. * current.width);
            let pivot = s.committed().world(&owner).apply(ink_model::Point {
                x: current.width / 2.,
                y: current.height / 2.,
            });
            let base = crate::inspector::grab(s).base;
            let commands = crate::canvas_tools::scaled(s, &[owner], by, pivot);
            if done {
                s.apply_from(base, "Change state size", commands);
            } else {
                s.preview(commands);
            }
        });
    let k = kit();
    Some(
        row()
            .w_full()
            .gap(8.)
            .items_center()
            .child(text(t("Size")).font(k.ty.ui).color(k.c.text_base))
            .child(crate::widgets::slider(slider).grow(1.))
            .child(text(shown).font(k.ty.small).color(k.c.text_base)),
    )
}

/// The name of a state, and a way to remove it.
fn title(s: &Ink, owner: &str, name: &str) -> El {
    let (whose, before) = (owner.to_owned(), name.to_owned());
    let key = format!("prototype-state-name-{name}");
    let named = text_box(s, key, "Name", name, move |s, typed| {
        rename(s, &whose, &before, typed.trim());
    });
    let (whose, gone) = (owner.to_owned(), name.to_owned());
    let remove = mini(
        "prototype-state-remove".into(),
        &icons::CLOSE,
        "Remove state",
        move |s, _| remove(s, &whose, &gone),
    );
    row()
        .w_full()
        .gap(6.)
        .items_center()
        .child(named)
        .child(remove)
}

/// What makes a state show.
fn trigger(s: &Ink, layer: &mut Vec<El>, owner: &str, name: &str, state: &State) -> Vec<El> {
    let mut options = vec![("hover", "On hover"), ("press", "On press")];
    if state.on.is_none() || !values_around(s, owner).is_empty() {
        options.push(("values", "By values"));
    }
    let current = match state.on {
        Some(Moment::Hover) => "hover",
        Some(Moment::Press) => "press",
        None => "values",
    };
    let place = (owner.to_owned(), name.to_owned());
    let pick = place.clone();
    let mut body = vec![select(
        s,
        layer,
        "prototype-state-on",
        "Starts",
        &options,
        Some(current),
        move |s, value, _| {
            if value == current {
                return;
            }
            let on = match value {
                "hover" => Some(Moment::Hover),
                "press" => Some(Moment::Press),
                _ => None,
            };
            let first = on.is_none().then(|| first_test(s, &pick.0));
            edit(s, &pick, "Change when it shows", |state| {
                state.on = on;
                state.tests = first.into_iter().collect();
                state.any = false;
            });
        },
    )];
    if state.on.is_none() {
        body.extend(tests(
            s,
            layer,
            "prototype-state-test",
            owner,
            &state.tests,
            state.any,
            move |s, tests, any| {
                edit(s, &place, "Change when it shows", |state| {
                    (state.tests, state.any) = (tests, any);
                });
            },
        ));
    }
    body
}

/// What a property is called, or a part of one such as `typography.align`. Each has its own name,
/// because each has its own reset.
fn property(field: &str, value: &Value) -> String {
    let name = match field {
        "x" => "Horizontal position",
        "y" => "Vertical position",
        "width" => "Width",
        "height" => "Height",
        "width_mode" => "How wide it gets",
        "height_mode" => "How high it gets",
        "flip_x" => "Flipped sideways",
        "flip_y" => "Flipped upside down",
        "radius" => "Corner radius",
        "font_family" => "Font",
        "font_size" => "Font size",
        "font_weight" => "Font weight",
        "appearance.fill" => "Fill blending",
        "appearance.fills" => "More fills",
        "appearance.stroke" => "Stroke style",
        "appearance.shadow" => "Shadow blending",
        "appearance.noise" => "Noise",
        "appearance.rough_edge" => "Rough edge",
        _ => {
            let part = field.split_once('.').map_or(field, |(_, part)| part);
            return property_names(&patch([(part, value.clone())]));
        }
    };
    t(name).to_owned()
}

/// What a layer changes in a state, each with a way back to how it is at rest.
fn changes(id: &str, node: &Node, state: &str) -> Vec<El> {
    let k = &*kit();
    let changes = node.design.changes_in(state).unwrap_or_default();
    if changes.is_empty() {
        return vec![note(
            "This layer is the same as at rest. What you change on it now is only for this state.",
        )];
    }
    let mut body = vec![note("This layer changes")];
    let reset = |field: Option<&str>| {
        let (id, state, field) = (id.to_owned(), state.to_owned(), field.map(str::to_owned));
        move |s: &mut Ink, _: &mut rune::Tx| posing::reset(s, &id, &state, field.as_deref())
    };
    let mut rows: Vec<(String, String)> = vec![];
    for (field, value) in &changes {
        let parts = value
            .as_object()
            .filter(|_| SECTIONS.contains(&field.as_str()));
        match parts {
            Some(parts) => rows.extend(parts.iter().map(|(part, value)| {
                let path = format!("{field}.{part}");
                let name = property(&path, value);
                (path, name)
            })),
            None => rows.push((field.clone(), property(field, value))),
        }
    }
    let several = rows.len() > 1;
    for (field, name) in rows {
        let help = tf("Reset {0}", &[&name.to_lowercase()]);
        let back = mini(
            format!("prototype-state-reset-{field}"),
            &icons::UNDO,
            &help,
            reset(Some(&field)),
        );
        body.push(
            row()
                .w_full()
                .gap(4.)
                .items_center()
                .child(
                    text(name)
                        .font(k.ty.small)
                        .color(k.c.text_base)
                        .truncate()
                        .grow(1.),
                )
                .child(back),
        );
    }
    if several {
        body.push(button(
            "prototype-state-reset",
            "Reset all",
            |button| button,
            reset(None),
        ));
    }
    body
}

// Editing

fn stored(s: &Ink, owner: &str) -> BTreeMap<String, State> {
    let node = s.committed().node(owner);
    node.map_or_else(BTreeMap::new, |node| node.design.states())
}

fn write(s: &mut Ink, owner: &str, label: &str, states: &BTreeMap<String, State>) -> bool {
    let base = s.revision();
    let design = json!({ "prototype": { "states": states } });
    let commands = s.set(owner, patch([("design", design)]));
    s.apply_from(base, label, commands)
}

/// Adds a state and shows it. Without a name it gets one.
fn add(s: &mut Ink, owner: &str, name: &str) {
    if !s.finish_drafts() {
        return;
    }
    let mut states = stored(s, owner);
    let mut name = name.to_owned();
    let mut count = 1;
    while name.is_empty() || states.contains_key(&name) {
        name = match count {
            1 => t("State").into(),
            count => format!("{} {count}", t("State")),
        };
        count += 1;
    }
    let usual = USUAL.iter().find(|(usual, _)| *usual == name);
    let on = usual.and_then(|(_, on)| *on);
    let tests = on.is_none().then(|| first_test(s, owner));
    let tests = tests.into_iter().collect();
    let state = State {
        on,
        tests,
        ..State::default()
    };
    states.insert(name.clone(), state);
    if write(s, owner, &tf("Add state {0}", &[&name]), &states) {
        posing::begin(s, owner, &name);
    }
}

fn edit(s: &mut Ink, place: &(String, String), label: &str, change: impl FnOnce(&mut State)) {
    if !s.finish_drafts() {
        return;
    }
    let (owner, name) = place;
    let mut states = stored(s, owner);
    if let Some(state) = states.get_mut(name) {
        change(state);
        write(s, owner, label, &states);
    }
}

fn remove(s: &mut Ink, owner: &str, name: &str) {
    if !s.finish_drafts() {
        return;
    }
    posing::end(s);
    let commands = rewrite(s, owner, name, None);
    s.apply(&tf("Remove state {0}", &[name]), commands);
}

fn rename(s: &mut Ink, owner: &str, from: &str, to: &str) {
    if to.is_empty() || to == from {
        return;
    }
    if stored(s, owner).contains_key(to) {
        s.fail(
            t("State not renamed"),
            tf("There is already a state called {0}", &[to]),
        );
        return;
    }
    if !s.finish_drafts() {
        return;
    }
    if clashes(s, owner, from, to) {
        s.fail(
            t("State not renamed"),
            tf(
                "Layers in it already have looks for a state called {0}",
                &[to],
            ),
        );
        return;
    }
    let commands = rewrite(s, owner, from, Some(to));
    if s.apply(&tf("Rename state to {0}", &[to]), commands) {
        posing::begin(s, owner, to);
    }
}

/// The layers that a state of `owner` is about, as they are found when it shows.
fn inside(s: &Ink, owner: &str, state: &str) -> BTreeSet<String> {
    let mut found = BTreeSet::new();
    let mut stack = vec![owner.to_owned()];
    while let Some(id) = stack.pop() {
        let Some(node) = s.resting_node(&id) else {
            continue;
        };
        if id != owner && node.design.states().contains_key(state) {
            continue;
        }
        stack.extend(node.children.iter().cloned());
        found.insert(id);
    }
    found
}

/// Every place where an owner is drawn, on any page: itself, and what instances make of it.
fn copies(s: &Ink, owner: &str) -> Vec<String> {
    let doc = s.full();
    let (path, is_component) = (format!("/{owner}"), doc.is_component(owner));
    let is_copy = |id: &str| {
        if id == owner || id.ends_with(&path) {
            return true;
        }
        let source = doc.nodes.get(id.rsplit('/').next().unwrap_or(id));
        if !is_component || source.is_some_and(|node| node.kind != Kind::Instance) {
            return false;
        }
        let master = doc.nested(id).ok().and_then(|node| node.master);
        master.is_some_and(|master| doc.built_on(&master).any(|on| on == owner))
    };
    let all = s.expanded_document().nodes.keys();
    all.filter(|id| is_copy(id)).cloned().collect()
}

/// Whether renaming a state would mix it up with another one of the same name, which can belong
/// to a layer around the owner or in it.
fn clashes(s: &Ink, owner: &str, from: &str, to: &str) -> bool {
    let nodes = &s.expanded_document().nodes;
    let looks = |id: &String, state: &str| {
        let changes = nodes.get(id).and_then(|node| node.design.changes_in(state));
        changes.is_some_and(|changes| !changes.is_empty())
    };
    copies(s, owner).iter().any(|owner| {
        let (before, after) = (inside(s, owner, from), inside(s, owner, to));
        nodes[owner].design.states().contains_key(to)
            || after.iter().any(|id| looks(id, to))
            || before.difference(&after).any(|id| looks(id, from))
    })
}

/// What has to change in the settings of a layer so that a state is called `to`, or is gone.
fn renamed<'a>(
    read: impl Fn(&str) -> Option<&'a Value>,
    from: &str,
    to: Option<&str>,
) -> Map<String, Value> {
    let mut out = Map::new();
    if let Some(Value::Object(states)) = read("states")
        && states.contains_key(from)
    {
        let mut states = states.clone();
        let state = states.remove(from);
        if let Some((to, state)) = to.zip(state) {
            states.insert(to.into(), state);
        }
        let states = if states.is_empty() {
            Value::Null
        } else {
            Value::Object(states)
        };
        out.insert("states".into(), states);
    }
    let own = format!("{IN}{from}");
    if let Some(changes) = read(&own).filter(|changes| !changes.is_null()) {
        if let Some(to) = to {
            out.insert(format!("{IN}{to}"), changes.clone());
        }
        out.insert(own, Value::Null);
    }
    out
}

/// Settings that an instance changes on its component or a layer in it.
fn overridden<'a>(patch: &'a ink_model::Patch, setting: &str) -> Option<&'a Value> {
    patch.get("design")?.get("prototype")?.get(setting)
}

/// Whether what a layer looks like in a state was changed here, and not only in its component.
fn is_changed_here(doc: &Document, id: &str, setting: &str) -> bool {
    let (root, target) = match id.split_once('/') {
        Some((root, target)) => (root, Some(target)),
        None => (id, None),
    };
    let Some(node) = doc.nodes.get(root) else {
        return false;
    };
    let own = target.is_none() && node.design.prototype.contains_key(setting);
    let target = target.or(node.master.as_deref());
    let patch = target.and_then(|target| node.overrides.get(target));
    own || patch.is_some_and(|patch| overridden(patch, setting).is_some())
}

/// Renames or removes a state with everything that layers change in it, also in instances.
fn rewrite(s: &Ink, owner: &str, from: &str, to: Option<&str>) -> Vec<Command> {
    let doc = s.full();
    let covered = inside(s, owner, from);
    let is_copy = is_virtual(owner) || s.committed().is_instance(owner);
    let own = format!("{IN}{from}");
    let mut commands = vec![];
    for id in &covered {
        // Without the state, what the component says about it no longer matters.
        if to.is_none() && is_copy && id != owner && !is_changed_here(doc, id, &own) {
            continue;
        }
        let Some(node) = s.committed().node(id) else {
            continue;
        };
        let change = renamed(|name| node.design.prototype.get(name), from, to);
        if !change.is_empty() {
            let design = json!({ "prototype": change });
            commands.extend(s.set(id, patch([("design", design)])));
        }
    }
    let copies = copies(s, owner);
    let copied = copies.iter().flat_map(|copy| inside(s, copy, from));
    let copied: BTreeSet<String> = copied.collect();
    let mut elsewhere = vec![];
    for (id, node) in &doc.nodes {
        for (target, changed) in &node.overrides {
            let path = if node.master.as_ref() == Some(target) {
                id.clone()
            } else {
                format!("{id}/{target}")
            };
            if covered.contains(&path) || !copied.contains(&path) {
                continue;
            }
            let change = renamed(|name| overridden(changed, name), from, to);
            if !change.is_empty() {
                elsewhere.push(Command::Override {
                    id: id.clone(),
                    target: target.clone(),
                    patch: patch([("design", json!({ "prototype": change }))]),
                });
            }
        }
    }
    if !elsewhere.is_empty() {
        commands.insert(0, Command::DocumentScope);
        commands.extend(elsewhere);
    }
    commands
}
