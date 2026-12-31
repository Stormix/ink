//! What the selected layer does in a prototype, in the inspector.

mod fields;
pub mod pairs;
mod reactions;
pub mod states;
mod steps;
mod values;

pub use fields::{Editing, checkbox, finish, text_box};
pub(super) use steps::motion_name;

use std::collections::BTreeMap;

use ink_model::{
    CLICK, DELAY, DRAG, DROP, ENTER, HOVER, KEY, KEYS, LEAVE, Node, Open as Entry, PRESS, TYPE,
    VariantFamily,
};
use rune::El;

use super::{PLAY, links, recording, set_trigger};
use crate::{
    icons::icon,
    inspector::note,
    settings::{Action as Command, t, tf},
    state::{Ink, is_virtual},
    widgets::{folded_section, section as open_section, select_names},
};
pub(super) use fields::button;
use fields::name;

/// The triggers that last, with the words for them.
const HELD: [Held; 2] = [
    Held {
        trigger: HOVER,
        label: "While hovering",
        make: "Make a Hover variant",
        all: "Use Hover variants",
    },
    Held {
        trigger: PRESS,
        label: "While pressing",
        make: "Make a Pressed variant",
        all: "Use Pressed variants",
    },
];

struct Held {
    trigger: &'static str,
    label: &'static str,
    make: &'static str,
    all: &'static str,
}

fn held(trigger: &str) -> Option<&'static Held> {
    HELD.iter().find(|held| held.trigger == trigger)
}

/// Triggers that few layers need, which show once they are chosen.
const OTHERS: [(&str, &str); 5] = [
    (ENTER, "When the pointer comes"),
    (LEAVE, "When the pointer goes"),
    (TYPE, "When someone types"),
    (DROP, "When it is let go"),
    (DELAY, "After a while"),
];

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
fn variants_here(s: &Ink, id: &str) -> Vec<(String, String)> {
    let around = &components(s, id)[..];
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
            out.push((id.clone(), name));
        }
    }
    out
}

/// The names of values that the selected layer can use.
fn values_here(s: &Ink) -> Vec<String> {
    values_around(s, s.single().unwrap_or_default())
}

/// The names of values that a layer can use, nearest first, and then those of other screens.
fn values_around(s: &Ink, id: &str) -> Vec<String> {
    let mut names: Vec<String> = vec![];
    let mut add = |node: &Node| {
        for name in node.design.values().into_keys() {
            if !names.contains(&name) {
                names.push(name);
            }
        }
    };
    let around: Vec<&str> = s.shown().ancestry(id).collect();
    around
        .into_iter()
        .filter_map(|id| s.shown().node(id))
        .for_each(&mut add);
    let doc = s.full();
    let screens = doc.roots.iter().filter_map(|id| doc.nodes.get(id));
    screens.filter(|node| !node.component).for_each(&mut add);
    names
}

fn play_button() -> Option<El> {
    let action = Command::find("play-prototype")?;
    let button = button(
        "prototype-play",
        "Play",
        |button| button.leading_with(|color| icon(&PLAY, 16.).color(color)),
        move |s, tx| action.perform(s, tx),
    );
    Some(button.help_keys(action.caps()))
}

/// Offers to make a whole set react when it has variants for that.
fn use_all(s: &Ink, id: &str) -> Option<El> {
    let (component, _) = components(s, id).into_iter().next()?;
    let unused = |held: &'static Held| {
        let pairs = s.full().unused_states(&component, held.trigger);
        (!pairs.is_empty()).then_some((held, pairs))
    };
    let (held, pairs) = HELD.iter().find_map(unused)?;
    let count = pairs.len().to_string();
    let press = move |s: &mut Ink, _: &mut rune::Tx| {
        if s.finish_drafts() {
            let commands = s.full().use_states(held.trigger, &pairs);
            s.apply(held.all, commands);
        }
    };
    let button = button("prototype-states", held.all, |button| button, press);
    Some(button.help(tf(
        "Changes the component for all its instances. Variants connected: {0}",
        &[&count],
    )))
}

/// The keys a layer reacts to, and the one being added.
fn keys(s: &Ink, layer: &mut Vec<El>, node: &Node, id: &str) -> Vec<El> {
    let own = node.design.interactions.keys();
    let own: Vec<&str> = own.filter_map(|name| name.strip_prefix(KEY)).collect();
    let mut body = vec![];
    for key in &own {
        body.push(note(&tf("On the {0} key", &[&key_words(key)])));
        body.extend(steps::steps(s, layer, &format!("{KEY}{key}"), "Does"));
    }
    if let Some(key) = adding(s, id).and_then(|trigger| trigger.strip_prefix(KEY)) {
        let all = KEYS.iter().map(|key| (*key).to_owned());
        let letters = ('a'..='z').chain('0'..='9').map(String::from);
        let all: Vec<(String, String)> = all
            .chain(letters)
            .filter(|key| !own.contains(&key.as_str()))
            .map(|key| (key.clone(), key_words(&key)))
            .collect();
        let options: Vec<(&str, &str)> = all
            .iter()
            .map(|(key, name)| (key.as_str(), name.as_str()))
            .collect();
        let target = id.to_owned();
        body.push(select_names(
            s,
            layer,
            "prototype-key",
            "Key",
            &options,
            Some(key),
            move |s, key, _| {
                s.ext.prototype.more = Some((target.clone(), format!("{KEY}{key}")));
            },
        ));
        if !key.is_empty() && !own.contains(&key) {
            body.extend(steps::steps(s, layer, &format!("{KEY}{key}"), "Does"));
        }
    }
    body
}

fn key_words(key: &str) -> String {
    match key {
        "ArrowLeft" => t("Left arrow").into(),
        "ArrowRight" => t("Right arrow").into(),
        "ArrowUp" => t("Up arrow").into(),
        "ArrowDown" => t("Down arrow").into(),
        "PageUp" => t("Page Up").into(),
        "PageDown" => t("Page Down").into(),
        key if key.chars().count() == 1 => key.to_uppercase(),
        key => key.into(),
    }
}

/// The trigger being added to a layer.
fn adding<'a>(s: &'a Ink, id: &str) -> Option<&'a str> {
    let (layer, trigger) = s.ext.prototype.more.as_ref()?;
    (layer == id).then_some(trigger)
}

pub fn section(s: &Ink, layer: &mut Vec<El>, node: &Node) -> Vec<El> {
    let Some(id) = s.single() else {
        return vec![];
    };
    let entries = &node.design.interactions;
    let mut body = vec![];
    if let Some(action) = entries.get(CLICK).and_then(Entry::known)
        && let Some(source) = s.shown().ancestry(id).last()
        && let Some((to, transition)) =
            action.actions.iter().find_map(|step| match step.known()? {
                ink_model::Action::Go { to, transition } => Some((to, *transition.known()?)),
                _ => None,
            })
        && source != to
        && s.full().is_screen(to)
    {
        body.extend(links::preview(
            s,
            "prototype-link-preview",
            source,
            to,
            transition,
        ));
    }
    body.extend(steps::steps(s, layer, CLICK, "On click"));
    // Only a component can show anything else for a moment, or a frame that opens.
    for held in &HELD {
        let useful = !variants_here(s, id).is_empty()
            || s.full().can_add_state(id, held.trigger)
            || adding(s, id) == Some(held.trigger);
        if useful || entries.contains_key(held.trigger) {
            body.extend(steps::steps(s, layer, held.trigger, held.label));
        }
    }
    let mut rest: Vec<(&str, &str)> = vec![];
    for held in &HELD {
        let shown = !variants_here(s, id).is_empty() || s.full().can_add_state(id, held.trigger);
        if !shown && !entries.contains_key(held.trigger) {
            rest.push((held.trigger, held.label));
        }
    }
    for (trigger, label) in OTHERS {
        let entry = entries.get(trigger);
        if trigger == TYPE && node.design.input().is_none() && entry.is_none() {
            continue;
        }
        if trigger == DROP && !node.design.prototype.contains_key(DRAG) && entry.is_none() {
            continue;
        }
        if entry.is_none() && adding(s, id) != Some(trigger) {
            rest.push((trigger, label));
            continue;
        }
        body.extend(steps::steps(s, layer, trigger, label));
        let after = entry.and_then(|entry| Entry::known(entry)?.after_ms);
        body.extend(after.map(|after| steps::delay(s, layer, after)));
    }
    body.extend(keys(s, layer, node, id));
    rest.push((KEY, "On a key"));
    let mut options = vec![("", t("Choose…"))];
    options.extend(rest.iter().map(|(trigger, label)| (*trigger, t(label))));
    let target = id.to_owned();
    body.push(select_names(
        s,
        layer,
        name("prototype-more".into()),
        "Another trigger",
        &options,
        Some(""),
        move |s, trigger, _| {
            s.ext.prototype.more =
                (!trigger.is_empty()).then(|| (target.clone(), trigger.to_owned()));
        },
    ));
    let reacts = !entries.is_empty();
    if node.component && !reacts && s.full().is_state(id) {
        body.push(note(
            "While it shows on hover or press, it does what the variant it replaces does.",
        ));
    }
    if entries
        .keys()
        .any(|trigger| steps::is_inherited(s, id, trigger))
    {
        body.push(note(
            "From its component. A change here is only for this instance.",
        ));
        // What a layer inside an instance does can come from any component around it.
        if let Some(action) = Command::find("go-to-component").filter(|_| !is_virtual(id)) {
            body.push(button(
                "prototype-component",
                "Go to component",
                |button| button,
                move |s, tx| action.perform(s, tx),
            ));
        }
    }
    body.extend(use_all(s, id));
    body.extend(pairs::choices(s, layer, id));
    body.push(crate::exports::prototype_actions(
        s,
        "prototype-export",
        play_button(),
    ));
    let mut out = vec![];
    let looks = states::controls(s, layer, id, node);
    if !looks.is_empty() {
        out.push(if states::is_set(s) {
            open_section("States", vec![], looks)
        } else {
            folded_section("states", "States", looks)
        });
    }
    let is_paired = node.design.pair().is_some() || node.design.is_unpaired();
    out.push(if reacts || is_paired || super::links_shown(s) {
        crate::widgets::block("Prototype", "When playing", false, vec![], body)
    } else {
        folded_section("prototype", "When playing", body)
    });
    let moving = reactions::controls(s, layer, id, node);
    out.push(if reactions::is_set(node) {
        open_section("Reactions", vec![], moving)
    } else {
        folded_section("prototype-reactions", "Reactions", moving)
    });
    let settings = values::controls(s, layer, id, node);
    if !settings.is_empty() {
        let title = values::title(node);
        out.push(if values::is_set(node) {
            open_section(&title, vec![], settings)
        } else {
            folded_section("prototype-values", &title, settings)
        });
    }
    if values::is_top(s, id, node) {
        let recorded = recording::controls(s, id);
        if !recorded.is_empty() {
            out.push(if node.design.recordings().is_empty() {
                folded_section("prototype-tests", "Tests", recorded)
            } else {
                open_section("Tests", vec![], recorded)
            });
        }
    }
    out
}
