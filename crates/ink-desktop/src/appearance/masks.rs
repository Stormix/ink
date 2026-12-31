//! The Mask section: which layer masks the ones above it, and by what. The reference is
//! `design/Layer masks.ink`.

use crate::wet::Pours;
use ink_model::{Command, Direction, MaskMode, Node};
use rune::El;
use rune_kit::{Menu, MenuItem, Placement};
use serde_json::json;

use super::act;
use crate::{
    icons,
    inspector::note,
    settings::{t, tf, tn},
    state::{Ink, Open, is_virtual, patch},
    theme::menu_kit,
    widgets::{mini, section, select, select_names, word_pair},
};

const MENU: &str = "add-mask";
const MODES: [(&str, &str); 3] = [
    ("shape", "Shape"),
    ("transparency", "Transparency"),
    ("brightness", "Brightness"),
];
/// The most layers to choose a mask from, starting at the back.
const MOST_CHOICES: usize = 50;

fn mode_name(mode: MaskMode) -> &'static str {
    match mode {
        MaskMode::Shape => "shape",
        MaskMode::Transparency => "transparency",
        MaskMode::Brightness => "brightness",
    }
}

fn mode_of(name: &str) -> MaskMode {
    MaskMode::ALL
        .into_iter()
        .find(|mode| mode_name(*mode) == name)
        .unwrap_or_default()
}

fn set(s: &Ink, id: &str, mode: Option<MaskMode>) -> Vec<Command> {
    s.set(id, patch([("appearance", json!({ "mask": mode }))]))
}

/// The layers in a frame, group or instance, from the back. None for a boolean group.
fn inside<'a>(s: &'a Ink, node: &'a Node) -> impl Iterator<Item = &'a Node> {
    let children = node.children.iter().filter(move |_| !node.is_boolean());
    children.filter_map(move |id| s.shown().node(id))
}

/// The layers next to one that it could mask or be masked by, from the back, with itself.
fn beside<'a>(s: &'a Ink, id: &str) -> Vec<&'a Node> {
    let shown = s.shown();
    let around = shown.parent(id).and_then(|parent| shown.node(parent));
    around.map_or(vec![], |around| inside(s, around).collect())
}

fn masks(node: &Node) -> bool {
    node.visible && node.is_mask()
}

/// The frames and groups with masks that the selected layer is or is in, innermost first. While
/// they are open, the masks and what they hide can be clicked.
pub fn open(s: &Ink) -> Vec<&str> {
    let shown = s.shown();
    let holds = |id: &&str| {
        let node = shown.node(id);
        node.is_some_and(|node| inside(s, node).any(masks))
    };
    let around = s.single().into_iter().flat_map(|id| shown.ancestry(id));
    around.filter(holds).collect()
}

/// Whether the selected layer has others next to it that it could mask.
pub fn can_mask(s: &Ink) -> bool {
    s.single().is_some_and(|id| {
        let beside = beside(s, id);
        beside.len() > 1 && beside.iter().any(|node| node.id == id && !node.is_mask())
    })
}

pub fn use_as_mask(s: &mut Ink) {
    if can_mask(s) {
        act(s, "Use as mask", |s, ids| {
            set(s, &ids[0], Some(MaskMode::Shape))
        });
    }
}

pub fn build_section(s: &Ink, layer: &mut Vec<El>) -> Option<El> {
    let id = s.single()?;
    let node = s.shown().node(id)?;
    let (trailing, body) = if let Some(mode) = node.appearance.mask {
        let body = vec![kind(s, layer, id, mode), note(&reach(s, id))];
        (vec![remove(id)], body)
    } else {
        let held: Vec<&Node> = inside(s, node).filter(|node| node.is_mask()).collect();
        match held.as_slice() {
            [] => {
                let add = add_menu(s, layer, node)?;
                let mask =
                    over(s, id).map(|mask| note(&tf("{0} masks this layer.", &[&mask.name])));
                (vec![add], mask.into_iter().collect())
            }
            [mask] => {
                let mode = mask.appearance.mask.unwrap_or_default();
                let source = source(s, layer, node, mask);
                let kind = kind(s, layer, &mask.id, mode);
                (vec![remove(&mask.id)], vec![word_pair(source, kind)])
            }
            masks => {
                let many = "{0} layers in here are masks. Select one to change it.";
                (vec![], vec![note(&tn(masks.len(), many, many))])
            }
        }
    };
    Some(section("Mask", trailing, body))
}

/// The mask that covers a layer.
fn over<'a>(s: &'a Ink, id: &str) -> Option<&'a Node> {
    let beside = beside(s, id);
    let at = beside.iter().position(|node| node.id == id)?;
    beside[..at].iter().rev().find(|node| masks(node)).copied()
}

/// What a mask does where it is.
fn reach(s: &Ink, id: &str) -> String {
    let beside = beside(s, id);
    let Some(at) = beside.iter().position(|node| node.id == id) else {
        return t("Put it in a frame or group with other layers to mask them.").into();
    };
    if !beside[at].visible {
        return t("A hidden mask shows everything above it.").into();
    }
    let above = beside[at + 1..].iter().take_while(|node| !masks(node));
    match above.count() {
        0 => t("No layer is above this one, so it masks nothing.").into(),
        count => tn(
            count,
            "Masks {0} layer above it.",
            "Masks {0} layers above it.",
        ),
    }
}

fn kind(s: &Ink, layer: &mut Vec<El>, id: &str, mode: MaskMode) -> El {
    let id = id.to_owned();
    select(
        s,
        layer,
        "mask-kind",
        "",
        &MODES,
        Some(mode_name(mode)),
        move |s, name, _| {
            let mode = mode_of(name);
            act(s, "Change mask", |s, _| set(s, &id, Some(mode)));
        },
    )
    .help(t("What decides how much shows"))
}

/// Picks the layer that masks the others in a frame or group.
fn source(s: &Ink, layer: &mut Vec<El>, holder: &Node, mask: &Node) -> El {
    let mut choices: Vec<&Node> = inside(s, holder).take(MOST_CHOICES).collect();
    if !choices.iter().any(|node| node.id == mask.id) {
        choices.push(mask);
    }
    // The same order as in Layers.
    let choices = choices.iter().rev();
    let choices: Vec<_> = choices
        .map(|node| (node.id.as_str(), node.name.as_str()))
        .collect();
    let (holder, old) = (holder.id.clone(), mask.id.clone());
    select_names(
        s,
        layer,
        "mask-layer",
        "Layer",
        &choices,
        Some(&mask.id),
        move |s, new, _| {
            if new != old {
                act(s, "Change mask layer", |s, _| swap(s, &holder, &old, new));
            }
        },
    )
    .help(t("The layer that masks the ones above it"))
}

fn swap(s: &Ink, holder: &str, old: &str, new: &str) -> Vec<Command> {
    let shown = s.committed();
    let (Some(holder), Some(mask)) = (shown.node(holder), shown.node(old)) else {
        return vec![];
    };
    let mut commands = set(s, old, None);
    commands.extend(set(s, new, mask.appearance.mask));
    // At the back it masks all the others. In a row or column that would move it.
    let is_free = holder.layout.direction == Direction::Free;
    let is_back = holder.children.first().is_some_and(|id| id == new);
    if is_free && !is_back && !is_virtual(new) {
        commands.push(Command::Reorder {
            id: new.into(),
            index: 0,
        });
    }
    commands
}

fn remove(id: &str) -> El {
    let id = id.to_owned();
    mini(
        "mask-remove".into(),
        &icons::MINUS,
        "Remove mask",
        move |s, _| act(s, "Remove mask", |s, _| set(s, &id, None)),
    )
}

/// Nothing when the layer has none to mask, next to it or inside.
fn add_menu(s: &Ink, layer: &mut Vec<El>, node: &Node) -> Option<El> {
    let back = inside(s, node).next().map(|back| back.id.clone());
    let back = back.filter(|_| inside(s, node).nth(1).is_some());
    let own = can_mask(s).then(|| node.id.clone());
    if own.is_none() && back.is_none() {
        return None;
    }
    let open = s.open == Some(Open::Select(MENU));
    let label = "Add mask";
    let mut menu = Menu::new(MENU)
        .label(t(label))
        .open(open)
        .placement(Placement::BottomEnd)
        .min_width(128.)
        .trigger(mini(
            format!("{MENU}/button"),
            &icons::PLUS,
            label,
            |_, _| {},
        ))
        .on_toggle(move |s: &mut Ink| s.open = (!open).then_some(Open::Select(MENU)))
        .on_close(|s: &mut Ink| s.open = None);
    for (label, id) in [("Use as mask", own), ("Mask what is inside", back)] {
        let Some(id) = id else { continue };
        menu = menu.item(MenuItem::new(t(label)).on_select_tx(move |s: &mut Ink, _| {
            s.open = None;
            act(s, "Add mask", |s, _| set(s, &id, Some(MaskMode::Shape)));
        }));
    }
    Some(menu.pour(&menu_kit(), layer))
}
