//! Variants that show under the pointer or while held down, as `:hover` and `:active`.
//!
//! The screen is laid out again with those variants showing. A state is written when the same
//! elements then only have other styles. Anything else is left out, and the report says so.

use super::{
    Builder, El, Inside, Place, noted,
    rules::{Decl, State, Utility},
};
use ink_model::{Action, Document, HOVER, Look, Looks, Open, PRESS};

/// Adds the states of every instance in an exported layer to its elements.
pub(super) fn hold(builder: &mut Builder, root: usize, layer: &mut El) {
    let scene = builder.scene;
    let document = builder.document;
    let id = scene.items[root].node.id.clone();
    // Only a layer of the design can be laid out by itself.
    if id.contains('/') || !document.nodes.contains_key(&id) {
        return;
    }
    let mut turns: [Vec<(String, String, usize)>; 2] = Default::default();
    let mut waiting = vec![root];
    while let Some(index) = waiting.pop() {
        let item = &scene.items[index];
        if !item.node.visible {
            continue;
        }
        waiting.extend(item.children.iter().rev());
        for (slot, trigger) in [HOVER, PRESS].into_iter().enumerate() {
            let entry = item.node.design.interactions.get(trigger);
            let Some(entry) = entry.and_then(Open::known) else {
                continue;
            };
            let [Open::Known(Action::Change { to, .. })] = entry.actions.as_slice() else {
                continue;
            };
            let part = builder.part(&item.node.id);
            let own = part.filter(|part| {
                part.path.is_empty() && document.can_change(&part.component, to)
            });
            match own {
                Some(part) => turns[slot].push((part.instance, to.clone(), index)),
                None => {
                    let note = format!(
                        "its {trigger} variant starts on a layer inside a component and was left out"
                    );
                    builder.report.states_left_out.push(noted(item, note));
                }
            }
        }
    }
    if turns.iter().all(Vec::is_empty) {
        return;
    }
    let Some(rest) = stage(builder, &id, &Looks::new()) else {
        return;
    };
    for (slot, state) in [State::Hover, State::Press].into_iter().enumerate() {
        if turns[slot].is_empty() {
            continue;
        }
        let looks: Looks = turns[slot]
            .iter()
            .map(|(instance, to, _)| {
                let look = Look {
                    lasting: None,
                    held: Some(to.clone()),
                };
                (instance.clone(), look)
            })
            .collect();
        let held = stage(builder, &id, &looks);
        for (instance, _, index) in &turns[slot] {
            let pair = find(&rest, instance).zip(held.as_ref().and_then(|held| find(held, instance)));
            let changes = pair.ok_or("could not be laid out").and_then(|(rest, held)| {
                let mut changes = Vec::new();
                differ(rest, held, state, &mut changes).map(|()| changes)
            });
            match changes {
                Ok(changes) => {
                    for (id, decls) in changes {
                        if let Some(el) = find_mut(layer, &id) {
                            el.rules.extend(decls);
                        }
                    }
                }
                Err(why) => {
                    let trigger = [HOVER, PRESS][slot];
                    let note = format!("its {trigger} variant {why} and was left out");
                    builder
                        .report
                        .states_left_out
                        .push(noted(&scene.items[*index], note));
                }
            }
        }
    }
}

/// The exported layer by itself, with some instances showing another component.
fn stage(builder: &Builder, id: &str, looks: &Looks) -> Option<El> {
    let document = builder.document;
    let staged = document.staged(id, looks).ok()?;
    let posed = Document {
        nodes: staged.nodes,
        roots: vec![id.to_owned()],
        ..document.clone_without_nodes()
    };
    let scene = crate::resolve_expanded(&posed, &builder.scene.images);
    let root = *scene.index.get(id)?;
    let roots = [root];
    let area = scene.items[root].reach;
    let mut other = Builder::new(document, &scene, area, &roots, builder.options, builder.names);
    other.heads.clone_from(&builder.heads);
    crate::with_stack(scene.depth, || other.layer(root, Place::Root, false))
}

fn find<'a>(el: &'a El, id: &str) -> Option<&'a El> {
    if el.id == id {
        return Some(el);
    }
    match &el.inside {
        Inside::Layers { layers, .. } => layers.iter().find_map(|layer| find(layer, id)),
        _ => None,
    }
}

fn find_mut<'a>(el: &'a mut El, id: &str) -> Option<&'a mut El> {
    if el.id == id {
        return Some(el);
    }
    match &mut el.inside {
        Inside::Layers { layers, .. } => layers.iter_mut().find_map(|layer| find_mut(layer, id)),
        _ => None,
    }
}

/// The value that takes a style away again.
fn neutral(property: &str) -> Option<&'static str> {
    Some(match property {
        "background-color" => "transparent",
        "box-shadow" | "text-shadow" | "filter" | "backdrop-filter" | "-webkit-backdrop-filter"
        | "transform" | "background-image" | "outline" => "none",
        "opacity" => "1",
        "border-width" | "outline-offset" | "padding" | "gap" | "border-radius" => "0",
        "mix-blend-mode" => "normal",
        _ => return None,
    })
}

/// What `held` styles differently from `rest`, by layer.
fn differ(
    rest: &El,
    held: &El,
    state: State,
    out: &mut Vec<(String, Vec<Decl>)>,
) -> Result<(), &'static str> {
    if rest.tag != held.tag || rest.id != held.id {
        return Err("has other layers");
    }
    let mut decls = Vec::new();
    for decl in held.rules.iter().filter(|decl| !rest.rules.contains(decl)) {
        decls.push(Decl {
            state,
            ..decl.clone()
        });
    }
    let dropped = |decl: &&Decl| !held.rules.iter().any(|other| other.property == decl.property);
    for decl in rest.rules.iter().filter(dropped) {
        let value = neutral(&decl.property).ok_or("drops a style that has no neutral value")?;
        decls.push(Decl {
            state,
            property: decl.property.clone(),
            value: value.into(),
            utility: Utility::Arbitrary,
        });
    }
    match (&rest.inside, &held.inside) {
        (Inside::Text(before), Inside::Text(after)) if before == after => {}
        (Inside::Text(_), Inside::Text(_)) => return Err("has other text"),
        (Inside::Markup(before), Inside::Markup(after)) if before == after => {}
        (Inside::Markup(_), Inside::Markup(_)) => return Err("changes a drawing"),
        (
            Inside::Layers {
                under,
                layers,
                over,
            },
            Inside::Layers {
                under: under_held,
                layers: layers_held,
                over: over_held,
            },
        ) if under == under_held && over == over_held && layers.len() == layers_held.len() => {
            for (rest, held) in layers.iter().zip(layers_held) {
                differ(rest, held, state, out)?;
            }
        }
        _ => return Err("has other layers"),
    }
    if !decls.is_empty() {
        out.push((rest.id.clone(), decls));
    }
    Ok(())
}
