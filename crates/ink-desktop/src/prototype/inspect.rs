//! What the selected layer does in a prototype, in the inspector.

use std::collections::BTreeMap;

use ink_model::{
    Action, CLICK, Easing, Edge, HOVER, Interaction, Motion, Node, Open as Entry, PRESS,
    Transition, VariantFamily,
};
use rune::{El, icon};
use rune_kit::{Button, ButtonVariant, ControlSize};

use super::{PLAY, links, set_trigger};
use crate::{
    inspector::note,
    settings::{Action as Command, t, tf},
    state::{Ink, is_virtual, new_id},
    theme::kit,
    widgets::{CONTROL, folded_section, section as open_section, select, select_names, word_pair},
};

const NOTHING: &str = "";
const BACK: &str = "<back>";
const KEPT: &str = "<kept>";
/// Before the component of a variant to change to. Layer IDs can't hold a slash.
const CHANGE: &str = "<change>/";
const MAKE: &str = "<make>";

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

/// The triggers that last, with their control and the words for them.
const HELD: [Held; 2] = [
    Held {
        trigger: HOVER,
        key: "prototype-hover",
        label: "While hovering",
        change: "Change to {0} on hover",
        make: "Make a Hover variant",
        all: "Use Hover variants",
    },
    Held {
        trigger: PRESS,
        key: "prototype-press",
        label: "While pressing",
        change: "Change to {0} on press",
        make: "Make a Pressed variant",
        all: "Use Pressed variants",
    },
];

struct Held {
    trigger: &'static str,
    key: &'static str,
    label: &'static str,
    change: &'static str,
    make: &'static str,
    all: &'static str,
}

/// What a trigger does, as far as these controls can show it.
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
        .and_then(|node| links::transition(node.design.interactions.get(CLICK)?));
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
    set_trigger(s, base, (&id, CLICK), &label, interaction);
}

/// Sets what a layer shows while a trigger lasts.
fn choose_held(s: &mut Ink, held: &'static Held, value: &str) {
    let Some(id) = s.single().map(str::to_owned) else {
        return;
    };
    if value == KEPT || !s.finish_drafts() {
        return;
    }
    if value == MAKE {
        let (copy, set) = (new_id("copy"), new_id("family"));
        match s.full().add_state(&id, held.trigger, &copy, &set) {
            Ok(commands) => {
                if s.apply(held.make, commands) {
                    s.reveal_layer(&copy);
                }
            }
            Err(error) => s.fail(t("No variant made"), &error),
        }
        return;
    }
    let to = value.strip_prefix(CHANGE);
    let label = match to {
        Some(to) => {
            let name = super::variant_name(s.full(), to).unwrap_or_default();
            tf(held.change, &[&name])
        }
        None => t("Remove interaction").to_owned(),
    };
    let base = s.revision();
    let place = (id.as_str(), held.trigger);
    set_trigger(s, base, place, &label, to.map(Interaction::change));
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
    let Does::Go(to, transition) = does(node.design.interactions.get(CLICK)) else {
        return;
    };
    let mut transition = transition.unwrap_or_default();
    edit(&mut transition);
    let interaction = Interaction::go(to, transition);
    let base = s.revision();
    set_trigger(
        s,
        base,
        (&id, CLICK),
        "Change transition",
        Some(interaction),
    );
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

fn button(
    key: &'static str,
    label: &str,
    dress: impl FnOnce(Button) -> Button,
    press: impl Fn(&mut Ink, &mut rune::Tx) + 'static,
) -> El {
    dress(Button::new(t(label)))
        .variant(ButtonVariant::Neutral)
        .control_size(ControlSize::Regular)
        .on_press(press)
        .build(&kit())
        .key(key)
        .h(CONTROL)
}

fn play_button() -> Option<El> {
    let action = Command::find("play-prototype")?;
    let glyph = |button: Button| button.leading_with(|color| icon(&PLAY, 14.).color(color));
    let button = button(
        "prototype-play",
        "Play from this screen",
        glyph,
        move |s, tx| action.perform(s, tx),
    );
    Some(button.help_keys(action.caps()))
}

/// What is around the selected layer that decides what it can do.
struct Place<'a> {
    id: &'a str,
    node: &'a Node,
    /// The components around it, nearest first, and whether it is inside that component itself.
    around: Vec<(String, bool)>,
    variants: Vec<(String, String)>,
}

impl Place<'_> {
    fn entry(&self, trigger: &str) -> Option<&Entry<Interaction>> {
        self.node.design.interactions.get(trigger)
    }

    /// The option for a variant to change to, with a name when it is not one of `variants`.
    fn variant(&self, s: &Ink, to: &str) -> (&str, Option<String>) {
        let mut listed = self.variants.iter();
        if let Some((id, _)) = listed.find(|(id, _)| id.strip_prefix(CHANGE) == Some(to)) {
            return (id, None);
        }
        let name = super::variant_name(s.full(), to);
        let name = name.map(|name| tf("Change to {0}", &[&name]));
        (
            KEPT,
            Some(name.unwrap_or_else(|| t("Missing variant").into())),
        )
    }

    /// Says so when the layer can't change to a variant.
    fn unfit(&self, s: &Ink, to: &str) -> Option<El> {
        let doc = s.full();
        let fits = doc.is_component(to) && self.around.iter().any(|(id, _)| doc.can_change(id, to));
        (!fits).then(|| {
            note("This layer is not in an instance that has this variant. Choose another one.")
        })
    }
}

fn steps(count: usize) -> String {
    match count {
        1 => t("Needs a newer Ink").into(),
        _ => tf("{0} steps", &[&count.to_string()]),
    }
}

fn on_click(s: &Ink, layer: &mut Vec<El>, place: &Place) -> Vec<El> {
    let does = does(place.entry(CLICK));
    let screens = screens(s);
    let gone = match &does {
        Does::Go(to, _) => !s.full().is_screen(to),
        _ => false,
    };
    let own = s.shown().ancestry(place.id).last();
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
        Does::Change(to) => place.variant(s, to),
        Does::More(count) => (KEPT, Some(steps(*count))),
    };
    let mut options = vec![(NOTHING, t("Nothing")), (BACK, t("Go back"))];
    if let Some(name) = &extra {
        options.push((KEPT, name));
    }
    let named = place.variants.iter();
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
        Does::Change(to) => body.extend(place.unfit(s, to)),
        Does::Nothing
            if place.variants.is_empty()
                && screens.iter().all(|(to, _)| Some(to.as_str()) == own) =>
        {
            body.push(note("Add another frame to link to it."));
        }
        Does::Nothing | Does::Back => {}
    }
    body
}

/// What the layer shows while a trigger lasts. Only something in a component can show anything.
fn while_held(s: &Ink, layer: &mut Vec<El>, place: &Place, held: &'static Held) -> Vec<El> {
    let entry = place.entry(held.trigger);
    let makes = s.full().can_add_state(place.id, held.trigger);
    if entry.is_none() && place.variants.is_empty() && !makes {
        return vec![];
    }
    let does = does(entry);
    let (current, extra) = match &does {
        Does::Nothing => (NOTHING, None),
        Does::Change(to) => place.variant(s, to),
        Does::Go(..) | Does::Back => (KEPT, Some(steps(1))),
        Does::More(count) => (KEPT, Some(steps(*count))),
    };
    let mut options = vec![(NOTHING, t("Nothing"))];
    if let Some(name) = &extra {
        options.push((KEPT, name));
    }
    let named = place.variants.iter();
    options.extend(named.map(|(id, name)| (id.as_str(), name.as_str())));
    if makes {
        options.push((MAKE, t(held.make)));
    }
    let select = select_names(
        s,
        layer,
        held.key,
        held.label,
        &options,
        Some(current),
        move |s, value, _| choose_held(s, held, value),
    );
    let mut body = vec![select];
    if let Does::Change(to) = does {
        body.extend(place.unfit(s, to));
    }
    body
}

/// Offers to make a whole set react when it has variants for that.
fn use_all(s: &Ink, place: &Place) -> Option<El> {
    let (component, _) = place.around.first()?;
    let unused = |held: &'static Held| {
        let pairs = s.full().unused_states(component, held.trigger);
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

pub fn section(s: &Ink, layer: &mut Vec<El>, node: &Node) -> Option<El> {
    let id = s.single()?;
    let around = components(s, id);
    let place = Place {
        id,
        node,
        variants: variants(s, &around),
        around,
    };
    let mut body = on_click(s, layer, &place);
    for held in &HELD {
        body.extend(while_held(s, layer, &place, held));
    }
    let reacts = links::entries(node).next().is_some();
    if node.component && !reacts && s.full().is_state(id) {
        body.push(note(
            "While it shows on hover or press, it does what the variant it replaces does.",
        ));
    }
    if links::entries(node).any(|(trigger, _)| links::is_inherited(s, id, trigger)) {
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
    body.extend(use_all(s, &place));
    body.extend(play_button());
    Some(if reacts || super::links_shown(s) {
        open_section("Prototype", vec![], body)
    } else {
        folded_section("prototype", "Prototype", body)
    })
}
