//! A layer's paints and effects as plain lists. The first entry of each lives in the layer's own
//! `fill`, `stroke` or `shadow` whenever those can hold it.

use ink_model::{
    Appearance, Command, Effect, Fill, Mix, Node, Paint, Patch, Source, Stroke,
};
use serde_json::{Value, json};

use super::{
    field::{Dial, paint_paths},
    shader_links,
};
use crate::state::{Ink, Shown, patch};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Stack {
    Fill,
    Stroke,
}

/// One paint of the selected layers.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Spot {
    pub stack: Stack,
    pub index: usize,
}

/// The bottom stroke color when only the paints over it are used. A stroke always has one.
const UNUSED: Mix = Mix {
    visible: false,
    opacity: 0.,
    blend: ink_model::Blend::Normal,
};

/// Whether the first paint of a stack is in the layer's own `fill` or `stroke`.
pub fn has_base(node: &Node, stack: Stack) -> bool {
    match stack {
        Stack::Fill => node.fill.is_some(),
        Stack::Stroke => node.stroke.is_some() && node.appearance.stroke.base != UNUSED,
    }
}

/// The path of what a paint shows. `None` for the one in the layer's own `fill` or `stroke`.
pub fn source_path(node: &Node, Spot { stack, index }: Spot) -> Option<String> {
    let at = index.checked_sub(usize::from(has_base(node, stack)))?;
    let list = match stack {
        Stack::Fill => "fills",
        Stack::Stroke => "stroke.paints",
    };
    Some(format!("appearance.{list}.{at}.source"))
}

/// Moves bindings along with the entries of a list that changed places. `paths` lists what can be
/// bound in one entry, in the same order for entries of one kind.
fn follow<T: PartialEq>(
    node: &Node,
    fields: &mut Patch,
    [old, new]: [&[T]; 2],
    paths: impl Fn(&Node, usize, &T) -> Vec<String>,
) {
    if node.design.bindings.is_empty() {
        return;
    }
    let Ok(after) = node.patched(fields) else {
        return;
    };
    let mut taken = vec![false; new.len()];
    let mut gone = vec![];
    let mut moved = Patch::new();
    for (index, entry) in old.iter().enumerate() {
        let same = |at: &usize| new.get(*at) == Some(entry);
        let to = Some(index).filter(same).or_else(|| {
            (0..new.len()).find(|at| !taken[*at] && old.get(*at) != new.get(*at) && same(at))
        });
        // An entry that was only edited stays where it is.
        let edited = to.is_none() && old.len() == new.len() && !old.contains(&new[index]);
        let to = to.or(edited.then_some(index));
        let now = to.map(|at| {
            taken[at] = true;
            paths(&after, at, &new[at])
        });
        for (part, path) in paths(node, index, entry).into_iter().enumerate() {
            let Some(variable) = node.design.bindings.get(&path) else {
                continue;
            };
            let next = now.as_ref();
            let next = next.and_then(|now| shader_links::moved([node, &after], &path, part, now));
            if next != Some(&path) {
                if let Some(next) = next {
                    moved.insert(next.clone(), json!(variable));
                }
                gone.push(path);
            }
        }
    }
    for path in gone {
        moved.entry(path).or_insert(Value::Null);
    }
    if !moved.is_empty() {
        fields.insert("design".into(), json!({ "bindings": moved }));
    }
}

pub fn size(shown: &Shown, id: &str) -> [f32; 2] {
    shown
        .local(id)
        .map_or([1., 1.], |local| [local.width, local.height])
}

/// Every paint, hidden ones included, from back to front.
pub fn paints(node: &Node, [width, height]: [f32; 2], stack: Stack) -> Vec<Paint> {
    let look = &node.appearance;
    let (base, more) = match stack {
        Stack::Fill => {
            let base = node.fill.as_ref();
            let base = base.map(|fill| Paint::new(Source::of(fill, width, height), look.fill));
            (base, &look.fills)
        }
        Stack::Stroke => {
            let Some(stroke) = &node.stroke else {
                return vec![];
            };
            let color = stroke.color.clone();
            let base = Paint::new(Source::Solid { color }, look.stroke.base);
            let used = look.stroke.base != UNUSED;
            (used.then_some(base), &look.stroke.paints)
        }
    };
    base.into_iter().chain(more.iter().cloned()).collect()
}

pub fn paint(shown: &Shown, id: &str, spot: Spot) -> Option<Paint> {
    let mut all = paints(shown.node(id)?, size(shown, id), spot.stack);
    (spot.index < all.len()).then(|| all.swap_remove(spot.index))
}

/// The plain fill for a paint: the current one when nothing about it changed, or one with new
/// colors when its gradient still lies the same way.
fn settle(old: Option<&Fill>, new: &Source, [width, height]: [f32; 2]) -> Option<Fill> {
    if let Some(old) = old {
        let mut same = Source::of(old, width, height);
        if same == *new {
            return Some(old.clone());
        }
        if let (Some(own), Some(stops)) = (same.stops_mut(), new.stops()) {
            own.clone_from(stops);
            if same == *new {
                let mut fill = old.clone();
                if let Fill::Linear { stops: own, .. } | Fill::Radial { stops: own, .. } = &mut fill
                {
                    own.clone_from(stops);
                }
                return Some(fill);
            }
        }
    }
    new.plain()
}

/// The change that makes `paints` a layer's whole stack.
pub fn store(node: &Node, size: [f32; 2], stack: Stack, mut paints: Vec<Paint>) -> Patch {
    match stack {
        Stack::Fill => {
            let fill = paints
                .first()
                .filter(|first| first.pattern.is_none())
                .and_then(|first| settle(node.fill.as_ref(), &first.source, size));
            let mix = if fill.is_some() {
                paints.remove(0).mix()
            } else {
                Mix::default()
            };
            patch([
                ("fill", json!(fill)),
                ("appearance", json!({ "fill": mix, "fills": paints })),
            ])
        }
        Stack::Stroke => {
            if paints.is_empty() {
                let style = ink_model::StrokeStyle {
                    base: Mix::default(),
                    paints,
                    ..node.appearance.stroke.clone()
                };
                return patch([
                    ("stroke", Value::Null),
                    ("appearance", json!({ "stroke": style })),
                ]);
            }
            let old = node.stroke.as_ref();
            let mut stroke = old.cloned().unwrap_or(Stroke {
                color: "#191918".into(),
                width: 1.,
            });
            let base = match &paints[0].source {
                Source::Solid { color } if paints[0].pattern.is_none() => {
                    stroke.color.clone_from(color);
                    paints.remove(0).mix()
                }
                _ => UNUSED,
            };
            let style = ink_model::StrokeStyle {
                base,
                paints,
                ..node.appearance.stroke.clone()
            };
            patch([
                ("stroke", json!(stroke)),
                ("appearance", json!({ "stroke": style })),
            ])
        }
    }
}

/// Commands that edit the paint stack of each layer. A layer `edit` returns false for stays.
pub fn edit_stack(
    s: &Ink,
    ids: &[String],
    stack: Stack,
    edit: impl Fn(&mut Vec<Paint>, [f32; 2]) -> bool,
) -> Vec<Command> {
    let shown = s.committed();
    let one = |id: &String| {
        let node = shown.node(id)?;
        let size = size(shown, id);
        let old = paints(node, size, stack);
        let mut all = old.clone();
        if !edit(&mut all, size) {
            return None;
        }
        let mut fields = store(node, size, stack, all.clone());
        follow(node, &mut fields, [&old, &all], |node, index, paint| {
            paint_paths(node, Spot { stack, index }, &paint.source)
        });
        Some(s.set(id, fields))
    };
    ids.iter().filter_map(one).flatten().collect()
}

pub fn edit_paint(
    s: &Ink,
    ids: &[String],
    spot: Spot,
    edit: impl Fn(&mut Paint, [f32; 2]) -> bool,
) -> Vec<Command> {
    edit_stack(s, ids, spot.stack, |paints, size| {
        paints
            .get_mut(spot.index)
            .is_some_and(|paint| edit(paint, size))
    })
}

/// Changes parts of the appearance other than the paint stacks.
pub fn edit_look(
    s: &Ink,
    ids: &[String],
    edit: impl Fn(&Node, &mut Appearance) -> Option<Patch>,
) -> Vec<Command> {
    let one = |id: &String| {
        let node = s.committed().node(id)?;
        let mut look = node.appearance.clone();
        let mut fields = edit(node, &mut look)?;
        let mut parts = Patch::new();
        if look.stroke != node.appearance.stroke {
            parts.insert("stroke".into(), json!(look.stroke));
        }
        if look.blend != node.appearance.blend {
            parts.insert("blend".into(), json!(look.blend));
        }
        if !parts.is_empty() {
            fields.insert("appearance".into(), Value::Object(parts));
        }
        (!fields.is_empty()).then(|| s.set(id, fields))
    };
    ids.iter().filter_map(one).flatten().collect()
}

pub fn edit_effects(
    s: &Ink,
    ids: &[String],
    edit: impl Fn(&mut Vec<Effect>) -> bool,
) -> Vec<Command> {
    let one = |id: &String| {
        let node = s.committed().node(id)?;
        let old = node.effect_list();
        let mut all = old.clone();
        if !edit(&mut all) {
            return None;
        }
        let mut fields = ink_model::effects_patch(all.clone());
        follow(node, &mut fields, [&old, &all], |node, index, effect| {
            let parts = Dial::ALL.iter().filter_map(|dial| dial.part(&effect.kind));
            parts
                .map(|part| node.effect_property(index, part))
                .chain(shader_links::effect_paths(node, index, effect))
                .collect()
        });
        Some(s.set(id, fields))
    };
    ids.iter().filter_map(one).flatten().collect()
}
