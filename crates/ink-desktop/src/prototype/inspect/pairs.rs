//! Which layers of two screens belong together when a link moves them, and correcting that.

use std::{cell::RefCell, collections::BTreeMap, rc::Rc};

use ink_model::{Action, Command, Document, Kind, Motion, NO_PAIR, Node, Open as Entry, set_layer};
use ink_scene::play::{Morph, Pair, PairedBy, Shot, View};
use rune::{El, row, text};
use serde_json::{Value, json};

use super::fields::name;
use crate::{
    icons,
    icons::icon,
    inspector::note,
    settings::{self, t, tf, tn},
    state::{Ink, new_id},
    theme::kit,
    widgets::select_names,
};

/// Pairs listed at once.
const MOST: usize = 12;
const LIST: &str = "prototype-pairs";
const ITSELF: &str = "";
const NOTHING: &str = "<nothing>";

struct Found {
    pairs: Vec<Pair>,
    comes: Vec<String>,
    goes: Vec<String>,
}

/// What is known about one revision of the document in a tab.
#[derive(Default)]
struct Known {
    at: (u64, u64),
    /// The screens that links on a screen move layers to.
    targets: BTreeMap<String, Rc<Vec<String>>>,
    found: BTreeMap<(String, String), Option<Rc<Found>>>,
}

thread_local! {
    static KNOWN: RefCell<Known> = RefCell::default();
}

/// Reads what is known about the current revision, after forgetting older ones.
fn known<T>(s: &Ink, read: impl FnOnce(&mut Known) -> T) -> T {
    KNOWN.with_borrow_mut(|known| {
        let at = (s.tab_id, s.full().revision);
        if known.at != at {
            *known = Known {
                at,
                ..Known::default()
            };
        }
        read(known)
    })
}

fn found(s: &Ink, from: &str, to: &str) -> Option<Rc<Found>> {
    let key = (from.to_owned(), to.to_owned());
    if let Some(found) = known(s, |known| known.found.get(&key).cloned()) {
        return found;
    }
    let found = pair_up(s, from, to).map(Rc::new);
    known(s, |known| known.found.insert(key, found.clone()));
    found
}

fn pair_up(s: &Ink, from: &str, to: &str) -> Option<Found> {
    let snapshot = s.owner.snapshot();
    let (document, scene) = (&*snapshot.document, &*snapshot.scene);
    let view = |screen: &str| {
        let shot = Shot {
            screen: screen.into(),
            ..Shot::default()
        };
        View::new(document, scene, shot).ok()
    };
    let morph = Morph::new(document, &view(from)?, &view(to)?);
    let mut pairs = morph.pairs;
    pairs.retain(|pair| pair.from != from && pair.to != to);
    Some(Found {
        pairs,
        comes: morph.comes,
        goes: morph.goes,
    })
}

fn node<'a>(s: &'a Ink, id: &str) -> Option<&'a Node> {
    s.resting_node(id)
}

fn name_of(s: &Ink, id: &str) -> String {
    node(s, id).map_or_else(String::new, |node| node.name.clone())
}

/// Every layer in a screen, in the order they are drawn, without the screen itself.
fn layers<'a>(doc: &'a Document, screen: &str) -> Vec<(&'a String, &'a Node)> {
    let mut out = vec![];
    let children = |node: &'a Node| node.children.iter().rev();
    let mut stack: Vec<&String> = doc
        .nodes
        .get(screen)
        .into_iter()
        .flat_map(children)
        .collect();
    while let Some(id) = stack.pop() {
        if let Some(node) = doc.nodes.get(id) {
            out.push((id, node));
            stack.extend(children(node));
        }
    }
    out
}

fn moves_to(actions: &[Entry<Action>], out: &mut Vec<String>) {
    for action in actions.iter().filter_map(Entry::known) {
        match action {
            Action::Go { to, transition } => {
                let morphs = transition.known().is_some_and(|t| t.kind == Motion::Morph);
                if morphs && !out.contains(to) {
                    out.push(to.clone());
                }
            }
            Action::When(when) => {
                moves_to(&when.then, out);
                moves_to(&when.otherwise, out);
            }
            _ => {}
        }
    }
}

/// The screens that links on a screen move its layers to.
fn targets(s: &Ink, screen: &str) -> Rc<Vec<String>> {
    if let Some(targets) = known(s, |known| known.targets.get(screen).cloned()) {
        return targets;
    }
    let doc = s.expanded_document();
    let own = doc.nodes.get(screen);
    let mut out = vec![];
    for node in own
        .into_iter()
        .chain(layers(doc, screen).into_iter().map(|(_, node)| node))
    {
        for interaction in node.design.interactions.values().filter_map(Entry::known) {
            moves_to(&interaction.actions, &mut out);
        }
    }
    out.retain(|to| to != screen && doc.is_screen(to));
    let out = Rc::new(out);
    known(s, |known| known.targets.insert(screen.into(), out.clone()));
    out
}

fn why(by: PairedBy) -> &'static str {
    t(match by {
        PairedBy::Choice => "Chosen",
        PairedBy::Same => "Same layer",
        PairedBy::Component => "Same component",
        PairedBy::Name => "Same name",
        PairedBy::Content => "Same content",
    })
}

fn summary(found: &Found) -> String {
    if found.pairs.is_empty() {
        return t("No layer is on both screens, so they fade").into();
    }
    let mut words = vec![tn(found.pairs.len(), "{0} layer moves", "{0} layers move")];
    if !found.comes.is_empty() {
        words.push(tn(found.comes.len(), "{0} comes", "{0} come"));
    }
    if !found.goes.is_empty() {
        words.push(tn(found.goes.len(), "{0} goes", "{0} go"));
    }
    words.join(", ")
}

/// What moves when a link goes from one screen to another, and why.
pub fn controls(s: &Ink, layer: &mut Vec<El>, from: &str, to: &str, key: &'static str) -> Vec<El> {
    let Some(found) = found(s, from, to) else {
        return vec![];
    };
    let line = summary(&found);
    let wet = crate::theme::ink().wet.is_some();
    if found.pairs.is_empty() && (!wet || (found.comes.is_empty() && found.goes.is_empty())) {
        return vec![note(&line)];
    }
    let k = &*kit();
    let open = settings::prefs().unfolded.iter().any(|id| id == LIST);
    let glyph = if open {
        &icons::CHEVRON_DOWN
    } else {
        &icons::CHEVRON_RIGHT
    };
    let head = k
        .interactive(
            row()
                .key(LIST)
                .w_full()
                .h(24.)
                .gap(4.)
                .items_center()
                .radius(k.radius.sm)
                .role("button")
                .label(line.clone())
                .expanded(open),
        )
        .keyboard_focus_only()
        .on_press(|_: &mut Ink| {
            settings::change(|p| match p.unfolded.iter().position(|id| id == LIST) {
                Some(at) => {
                    p.unfolded.remove(at);
                }
                None => p.unfolded.push(LIST.into()),
            });
        })
        .child(text(line).font(k.ty.small).color(k.c.text_muted).truncate())
        .child(icon(glyph, 12.).color(k.c.icon_muted));
    let mut body = vec![head];
    if !open {
        return body;
    }
    for pair in found.pairs.iter().take(MOST) {
        body.push(pair_row(s, pair));
    }
    let more = found.pairs.len().saturating_sub(MOST);
    if more > 0 {
        body.push(note(&tn(more, "{0} more layer", "{0} more layers")));
    }
    if wet {
        let names = found
            .goes
            .iter()
            .map(|id| (id, "Fade out"))
            .chain(found.comes.iter().map(|id| (id, "Fade in")));
        let mut more = vec![];
        for (i, (id, label)) in names.enumerate() {
            let name = name_of(s, id);
            if i < 3 {
                let target = id.clone();
                body.push(
                    k.interactive(
                        row()
                            .key(format!("{key}/{id}"))
                            .w_full()
                            .h(24.)
                            .gap(8.)
                            .items_center()
                            .label(tf("Show {0}", &[&name])),
                    )
                    .on_press(move |s: &mut Ink| {
                        s.reveal_layer(&target);
                    })
                    .child(
                        text(name)
                            .font(k.ty.small)
                            .color(k.c.text_base)
                            .truncate()
                            .grow(1.),
                    )
                    .child(text(t(label)).font(k.ty.small).color(k.c.text_muted)),
                );
            } else {
                more.push((id.as_str(), format!("{name}, {}", t(label))));
            }
        }
        if !more.is_empty() {
            let summary = tn(more.len(), "{0} more fades", "{0} more fade");
            let options: Vec<_> = std::iter::once(("", summary.as_str()))
                .chain(more.iter().map(|(id, name)| (*id, name.as_str())))
                .collect();
            body.push(select_names(
                s,
                layer,
                key,
                "Unmatched",
                &options,
                Some(""),
                |s, id, _| {
                    if !id.is_empty() {
                        s.reveal_layer(id);
                    }
                },
            ));
        }
    }
    body.push(note(
        "Select a layer on this screen to choose where it moves.",
    ));
    body
}

fn pair_row(s: &Ink, pair: &Pair) -> El {
    let k = &*kit();
    let (from, to) = (name_of(s, &pair.from), name_of(s, &pair.to));
    let shown = if from == to {
        from.clone()
    } else {
        format!("{from} → {to}")
    };
    let layer = pair.from.clone();
    k.interactive(
        row()
            .key(format!("pair/{}", pair.from))
            .w_full()
            .min_w(0.)
            .h(24.)
            .gap(8.)
            .items_center()
            .radius(k.radius.sm)
            .role("button")
            .label(tf("Show {0}", &[&from]))
            .help(shown.clone()),
    )
    .keyboard_focus_only()
    .hover(k.c.hover)
    .on_press(move |s: &mut Ink| {
        s.reveal_layer(&layer);
    })
    .child(
        text(shown)
            .font(k.ty.small)
            .color(k.c.text_base)
            .truncate()
            .grow(1.),
    )
    .child(text(why(pair.by)).font(k.ty.small).color(k.c.text_muted))
}

/// Where the selected layer moves when a link on its screen moves the layers.
pub fn choices(s: &Ink, layer: &mut Vec<El>, id: &str) -> Vec<El> {
    let Some(screen) = s.shown().ancestry(id).last().filter(|root| *root != id) else {
        return vec![];
    };
    let mut body = vec![];
    for (at, to) in targets(s, screen).iter().enumerate() {
        if let Some(found) = found(s, screen, to) {
            body.push(note(&tf(
                "When this screen goes to {0}",
                &[&name_of(s, to)],
            )));
            body.push(choice(s, layer, at, (id, screen, to), &found));
        }
    }
    body
}

fn choice(
    s: &Ink,
    layer: &mut Vec<El>,
    at: usize,
    (id, screen, to): (&str, &str, &str),
    found: &Found,
) -> El {
    let own = node(s, id);
    let word = own.and_then(|node| node.design.pair());
    let is_unpaired = own.is_some_and(|node| node.design.is_unpaired());
    let pair = found.pairs.iter().find(|pair| pair.from == id);
    let itself = match pair.filter(|_| word.is_none()) {
        Some(pair) => tf("By itself: {0}", &[&name_of(s, &pair.to)]),
        None => t("By itself").into(),
    };
    let mut options = vec![
        (ITSELF.to_owned(), itself),
        (NOTHING.to_owned(), t("Nothing").to_owned()),
    ];
    let doc = s.expanded_document();
    let candidates: Vec<(&String, &Node)> = layers(doc, to)
        .into_iter()
        .filter(|(_, node)| own.is_some_and(|own| own.kind == node.kind))
        .collect();
    let mut names: BTreeMap<&str, usize> = BTreeMap::new();
    for (_, node) in &candidates {
        *names.entry(&node.name).or_default() += 1;
    }
    let mut parents: BTreeMap<&str, &str> = BTreeMap::new();
    for (_, node) in layers(doc, to) {
        for child in &node.children {
            parents.insert(child, &node.name);
        }
    }
    for (id, node) in &candidates {
        let parent = parents.get(id.as_str());
        let name = match parent.filter(|_| names[node.name.as_str()] > 1) {
            Some(parent) => format!("{parent} / {}", node.name),
            None => node.name.clone(),
        };
        options.push(((*id).clone(), name));
    }
    let current = match (&word, pair) {
        _ if is_unpaired => NOTHING,
        (None, _) => ITSELF,
        (Some(_), Some(pair)) => pair.to.as_str(),
        (Some(_), None) => NOTHING,
    };
    if !options.iter().any(|(id, _)| id == current) {
        options.push((current.to_owned(), name_of(s, current)));
    }
    let named: Vec<(&str, &str)> = options
        .iter()
        .map(|(id, name)| (id.as_str(), name.as_str()))
        .collect();
    let place = (id.to_owned(), screen.to_owned(), to.to_owned());
    let before = current.to_owned();
    select_names(
        s,
        layer,
        name(format!("prototype-pair-{at}")),
        "Moves to",
        &named,
        Some(current),
        move |s, value, _| {
            if value != before {
                choose(s, &place, value);
            }
        },
    )
}

/// Stores the word that pairs a layer up, wherever the layer is.
fn set_pair(doc: &Document, id: &str, word: &Value) -> Command {
    let fields = json!({ "design": { "prototype": { "pair": word } } });
    let instance = doc.nodes.get(id).filter(|node| node.kind == Kind::Instance);
    match instance.and_then(|node| node.master.as_ref()) {
        // An instance keeps this among the changes to its component.
        Some(master) => set_layer(&format!("{id}/{master}"), fields),
        None => set_layer(id, fields),
    }
}

fn choose(s: &mut Ink, (id, screen, to): &(String, String, String), value: &str) {
    if !s.finish_drafts() {
        return;
    }
    let doc = s.expanded_document();
    let words = |screen: &str| -> Vec<(String, String)> {
        let layers = layers(doc, screen).into_iter();
        layers
            .filter_map(|(id, node)| Some((id.clone(), node.design.pair()?)))
            .collect()
    };
    let (here, there) = (words(screen), words(to));
    let word_of = |list: &[(String, String)], id: &str| {
        let own = list.iter().find(|(layer, _)| layer == id);
        own.map(|(_, word)| word.clone())
    };
    let own = word_of(&here, id);
    // Layers of the next screen that a word belongs to, apart from one.
    let others = |word: &str, but: &str| -> Vec<String> {
        let same = there.iter().filter(|(id, own)| own == word && id != but);
        same.map(|(id, _)| id.clone()).collect()
    };
    // Whether layers other than these two and their screen's use a word to find each other.
    let is_shared = |word: &str| {
        let is_there = |id: &str| there.iter().any(|(layer, _)| layer == id);
        let mut all = doc.nodes.iter();
        all.any(|(layer, node)| {
            layer != id && node.design.pair().as_deref() == Some(word) && !is_there(layer)
        })
    };
    let mut changes: Vec<(String, Value)> = vec![];
    let label = match value {
        ITSELF => {
            // The other layer is free again as well, unless a third screen finds it by the word.
            let freed = own.iter().filter(|word| !is_shared(word));
            let freed = freed.flat_map(|word| others(word, ""));
            changes.extend(freed.map(|id| (id, Value::Null)));
            changes.push((id.clone(), Value::Null));
            "Move layer by itself"
        }
        NOTHING => {
            changes.push((id.clone(), json!(NO_PAIR)));
            "Move layer to nothing"
        }
        target => {
            // Keeping a word that one of them has keeps it paired up on other screens too.
            let is_free = |word: &String| !here.iter().any(|(at, own)| own == word && at != id);
            let theirs = word_of(&there, target).filter(is_free);
            let own = own.filter(is_free);
            let word = match (own, theirs) {
                (Some(own), Some(theirs)) if !is_shared(&own) && is_shared(&theirs) => Some(theirs),
                (own, theirs) => own.or(theirs),
            };
            let word = word.unwrap_or_else(|| new_id("pair"));
            changes.extend(
                others(&word, target)
                    .into_iter()
                    .map(|id| (id, Value::Null)),
            );
            changes.push((id.clone(), json!(word)));
            changes.push((target.to_owned(), json!(word)));
            "Choose where layer moves"
        }
    };
    let full = s.full();
    let page = |id: &str| full.page_of(id.split('/').next().unwrap_or(id));
    let crosses = changes.iter().any(|(layer, _)| page(layer) != page(id));
    let mut commands = vec![];
    if crosses {
        commands.push(Command::DocumentScope);
    }
    let edits = changes.iter().map(|(id, word)| set_pair(full, id, word));
    commands.extend(edits);
    s.apply(t(label), commands);
}
