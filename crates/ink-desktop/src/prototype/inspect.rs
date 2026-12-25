//! What a click on the selected layer does, in the inspector.

use std::collections::BTreeMap;

use ink_model::{
    Action, Easing, Edge, Interaction, Motion, Node, Open as Entry, Transition, VariantFamily,
};
use rune::{El, icon};
use rune_kit::{Button, ButtonVariant, ControlSize};

use super::{PLAY, click, links, set_click};
use crate::{
    inspector::note,
    settings::{Action as Command, t, tf},
    state::Ink,
    theme::kit,
    widgets::{CONTROL, folded_section, section as open_section, select, select_names, word_pair},
};

const NOTHING: &str = "";
const BACK: &str = "<back>";
const KEPT: &str = "<kept>";
/// Before the component of a variant to change to. Layer IDs can't hold a slash.
const CHANGE: &str = "<change>/";

const MOTIONS: [(&str, &str, Motion); 4] = [
    ("instant", "Instant", Motion::Instant),
    ("dissolve", "Dissolve", Motion::Dissolve),
    ("push", "Push", Motion::Push),
    ("slide", "Slide over", Motion::Slide),
];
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

/// What the click does, as far as these controls can show it.
enum Does<'a> {
    Nothing,
    Back,
    Go(&'a str, Option<Transition>),
    Change(&'a str),
    /// Several steps, or ones from a newer Ink.
    More(usize),
}

fn does(entry: Option<&Entry<Interaction>>) -> Does<'_> {
    let Some(entry) = entry else {
        return Does::Nothing;
    };
    let Some(interaction) = entry.known() else {
        return Does::More(1);
    };
    match interaction.actions.as_slice() {
        [Entry::Known(Action::Back {})] => Does::Back,
        [Entry::Known(Action::Go { to, transition })] => Does::Go(to, transition.known().copied()),
        [Entry::Known(Action::Change { to })] => Does::Change(to),
        actions => Does::More(actions.len()),
    }
}

/// Every top-level frame, named with its page when there are several.
fn screens(s: &Ink) -> Vec<(String, String)> {
    let doc = s.full();
    let several = doc.pages.len() > 1;
    let places: BTreeMap<&str, usize> = doc
        .pages
        .iter()
        .enumerate()
        .map(|(at, page)| (page.id.as_str(), at))
        .collect();
    let mut found: Vec<(usize, &String, &Node)> = doc
        .roots
        .iter()
        .filter_map(|id| {
            let node = doc.nodes.get(id)?;
            let screen = doc.is_screen(id) && !node.component && node.visible;
            screen.then_some((*places.get(node.page_id.as_str())?, id, node))
        })
        .collect();
    found.sort_by_key(|(page, ..)| *page);
    let name = |page: usize, node: &Node| {
        if several {
            format!("{} / {}", doc.pages[page].name, node.name)
        } else {
            node.name.clone()
        }
    };
    found
        .into_iter()
        .map(|(page, id, node)| (id.clone(), name(page, node)))
        .collect()
}

/// The components around a layer, nearest first, and whether it is inside that component itself and
/// not in an instance of it.
fn components(s: &Ink, id: &str) -> Vec<(String, bool)> {
    let doc = s.full();
    let mut found = vec![];
    for id in s.shown().ancestry(id) {
        let master = match doc.nodes.get(id) {
            Some(node) => {
                if node.component {
                    found.push((id.to_owned(), true));
                }
                node.master.clone()
            }
            None => doc.nested(id).ok().and_then(|node| node.master),
        };
        found.extend(master.map(|master| (master, false)));
    }
    found
}

/// The variants a layer can change to: those of every set around it, nearest first. The one that a
/// component is itself is left out.
fn variants(s: &Ink, around: &[(String, bool)]) -> Vec<(String, String)> {
    let doc = s.full();
    if doc.design.families.is_empty() {
        return vec![];
    }
    let mut sets: Vec<(&str, &VariantFamily, Option<&str>)> = vec![];
    for (component, own) in around {
        for id in doc.built_on(component) {
            if let Some((key, family)) = doc.family_of(id)
                && sets.iter().all(|(known, ..)| *known != key)
            {
                sets.push((key, family, own.then_some(component)));
            }
        }
    }
    let several = sets.len() > 1;
    let mut out = vec![];
    for (_, family, own) in sets {
        for id in family.variants.keys().filter(|id| Some(id.as_str()) != own) {
            let Some(node) = doc.nodes.get(id) else {
                continue;
            };
            let mut name = family.label(id).unwrap_or_else(|| node.name.clone());
            if several {
                name = format!("{} / {name}", family.name);
            }
            out.push((format!("{CHANGE}{id}"), tf("Change to {0}", &[&name])));
        }
    }
    out
}

fn choose(s: &mut Ink, value: &str) {
    let Some(id) = s.single().map(str::to_owned) else {
        return;
    };
    if value == KEPT || !s.finish_drafts() {
        return;
    }
    let kept = s
        .committed()
        .node(&id)
        .and_then(|node| links::transition(click(&node.design)?));
    let (label, interaction) = match (value, value.strip_prefix(CHANGE)) {
        (NOTHING, _) => ("Remove link".to_owned(), None),
        (BACK, _) => ("Link back".to_owned(), Some(Interaction::back())),
        (_, Some(to)) => {
            let name = super::variant_name(s.full(), to).unwrap_or_default();
            let label = tf("Change to {0} on click", &[&name]);
            (label, Some(Interaction::change(to)))
        }
        (to, None) => {
            let name = s.full().nodes.get(to).map_or("", |node| node.name.as_str());
            let label = tf("Link to {0}", &[name]);
            (label, Some(Interaction::go(to, kept.unwrap_or_default())))
        }
    };
    let base = s.revision();
    set_click(s, base, &id, &label, interaction);
}

fn change(s: &mut Ink, edit: impl FnOnce(&mut Transition)) {
    let Some(id) = s.single().map(str::to_owned) else {
        return;
    };
    if !s.finish_drafts() {
        return;
    }
    let Some(node) = s.committed().node(&id) else {
        return;
    };
    let Does::Go(to, transition) = does(click(&node.design)) else {
        return;
    };
    let mut transition = transition.unwrap_or_default();
    edit(&mut transition);
    let interaction = Interaction::go(to, transition);
    let base = s.revision();
    set_click(s, base, &id, "Change transition", Some(interaction));
}

/// A list of ways to do one part of the transition.
fn choice<T: Copy + PartialEq + 'static>(
    s: &Ink,
    layer: &mut Vec<El>,
    (key, label): (&'static str, &'static str),
    options: &'static [(&'static str, &'static str, T)],
    current: T,
    set: fn(&mut Transition, T),
) -> El {
    let names: Vec<_> = options.iter().map(|(id, name, _)| (*id, *name)).collect();
    let shown = options.iter().find(|(_, _, value)| *value == current);
    let shown = shown.map(|(id, ..)| *id);
    select(s, layer, key, label, &names, shown, move |s, id, _| {
        if let Some((_, _, value)) = options.iter().find(|(option, ..)| *option == id) {
            change(s, |transition| set(transition, *value));
        }
    })
}

fn motion(s: &Ink, layer: &mut Vec<El>, transition: Transition) -> Vec<El> {
    let keys = ("prototype-motion", "Transition");
    let kind = choice(s, layer, keys, &MOTIONS, transition.kind, |t, kind| {
        t.kind = kind;
    });
    let mut out = vec![kind];
    if transition.kind == Motion::Instant {
        return out;
    }
    let mut lengths = LENGTHS.to_vec();
    if !lengths.contains(&transition.ms) {
        lengths.push(transition.ms);
        lengths.sort_by(f32::total_cmp);
    }
    let lengths: Vec<(String, String)> = lengths
        .into_iter()
        .map(|ms| (ms.to_string(), format!("{ms} ms")))
        .collect();
    let lengths: Vec<(&str, &str)> = lengths
        .iter()
        .map(|(id, name)| (id.as_str(), name.as_str()))
        .collect();
    let current = transition.ms.to_string();
    let length = select_names(
        s,
        layer,
        "prototype-length",
        "Time",
        &lengths,
        Some(&current),
        |s, id, _| {
            if let Ok(ms) = id.parse() {
                change(s, |transition| transition.ms = ms);
            }
        },
    );
    if matches!(transition.kind, Motion::Push | Motion::Slide) {
        let keys = ("prototype-from", "From");
        let from = choice(s, layer, keys, &EDGES, transition.from, |t, from| {
            t.from = from;
        });
        out.push(word_pair(from, length));
    } else {
        out.push(length);
    }
    let keys = ("prototype-easing", "Easing");
    out.push(choice(
        s,
        layer,
        keys,
        &EASINGS,
        transition.easing,
        |t, easing| {
            t.easing = easing;
        },
    ));
    out
}

fn play_button() -> Option<El> {
    let action = Command::find("play-prototype")?;
    let button = Button::new(t("Play from this screen"))
        .variant(ButtonVariant::Neutral)
        .control_size(ControlSize::Regular)
        .leading_with(|color| icon(&PLAY, 14.).color(color))
        .on_press(move |s: &mut Ink, tx: &mut rune::Tx| action.perform(s, tx))
        .build(&kit())
        .key("prototype-play")
        .help_keys(action.caps())
        .h(CONTROL);
    Some(button)
}

pub fn section(s: &Ink, layer: &mut Vec<El>, node: &Node) -> Option<El> {
    let id = s.single()?;
    let entry = click(&node.design);
    let does = does(entry);
    let screens = screens(s);
    let around = components(s, id);
    let variants = variants(s, &around);
    let gone = match &does {
        Does::Go(to, _) => !s.full().is_screen(to),
        _ => false,
    };
    let own = s.shown().ancestry(id).last();
    let listed = |to: &str| screens.iter().any(|(id, _)| id == to);
    let (current, extra) = match &does {
        Does::Nothing => (NOTHING, None),
        Does::Back => (BACK, None),
        Does::Go(..) if gone => (KEPT, Some(t("Missing screen").to_owned())),
        Does::Go(to, _) if listed(to) => (*to, None),
        Does::Go(to, _) => {
            let node = s.full().nodes.get(*to);
            (KEPT, node.map(|node| node.name.clone()))
        }
        Does::Change(to) => {
            let mut listed = variants.iter();
            match listed.find(|(id, _)| id.strip_prefix(CHANGE) == Some(*to)) {
                Some((id, _)) => (id.as_str(), None),
                None => {
                    let name = super::variant_name(s.full(), to);
                    let name = name.map(|name| tf("Change to {0}", &[&name]));
                    (
                        KEPT,
                        Some(name.unwrap_or_else(|| t("Missing variant").into())),
                    )
                }
            }
        }
        Does::More(count) => (KEPT, Some(tf("{0} steps", &[&count.to_string()]))),
    };
    let mut options = vec![(NOTHING, t("Nothing")), (BACK, t("Go back"))];
    if let Some(name) = &extra {
        options.push((KEPT, name));
    }
    let named = variants.iter();
    options.extend(named.map(|(id, name)| (id.as_str(), name.as_str())));
    options.extend(
        screens
            .iter()
            .filter(|(to, _)| Some(to.as_str()) != own || to == current)
            .map(|(id, name)| (id.as_str(), name.as_str())),
    );
    let mut body = vec![select_names(
        s,
        layer,
        "prototype-click",
        "On click",
        &options,
        Some(current),
        |s, value, _| choose(s, value),
    )];
    match does {
        Does::Go(_, transition) => {
            if gone {
                body.push(note(
                    "This goes to a layer that is gone or not a frame. Choose another one.",
                ));
            }
            match transition {
                Some(transition) => body.extend(motion(s, layer, transition)),
                None => body.push(note("Its transition needs a newer Ink.")),
            }
        }
        Does::More(_) => body.push(note(
            "An agent or a newer Ink set this up. Choosing something else replaces it.",
        )),
        Does::Change(to)
            if !(s.full().is_component(to)
                && around.iter().any(|(id, _)| s.full().can_change(id, to))) =>
        {
            body.push(note(
                "This layer is not in an instance that has this variant. Choose another one.",
            ));
        }
        Does::Nothing
            if variants.is_empty() && screens.iter().all(|(to, _)| Some(to.as_str()) == own) =>
        {
            body.push(note("Add another frame to link to it."));
        }
        Does::Nothing | Does::Back | Does::Change(_) => {}
    }
    if entry.is_some() && links::is_inherited(s, id) {
        body.push(note(
            "From its component. A change here is only for this instance.",
        ));
    }
    body.extend(play_button());
    Some(if entry.is_some() || super::links_shown(s) {
        open_section("Prototype", vec![], body)
    } else {
        folded_section("prototype", "Prototype", body)
    })
}
