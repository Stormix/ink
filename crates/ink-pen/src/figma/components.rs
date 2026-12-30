//! Turns expanded instances back into instances of the components imported with them.

use super::layers::{Layers, Trace};
use crate::patch::difference;
use ink_model::*;
use std::collections::{BTreeMap, HashMap, HashSet};

struct Plan {
    master: String,
    opacity: f32,
    overrides: BTreeMap<String, Patch>,
}

struct Linker<'a> {
    nodes: &'a BTreeMap<String, Node>,
    traces: &'a HashMap<String, Trace>,
    masters: HashMap<open_pencil_fig::index::RecordId, String>,
    /// Finished and failed plans by instance ID.
    plans: HashMap<String, Option<Plan>>,
    open: HashSet<String>,
}

pub fn link(layers: &mut Layers<'_>, roots: &[String]) -> Result<(), String> {
    let masters = layers
        .traces
        .iter()
        .filter(|(_, trace)| trace.is_component)
        .map(|(id, trace)| (trace.record, id.clone()))
        .collect();
    let instances: Vec<String> = layers
        .traces
        .iter()
        .filter(|(_, trace)| trace.component.is_some())
        .map(|(id, _)| id.clone())
        .collect();
    let mut linker = Linker {
        nodes: &layers.nodes,
        traces: &layers.traces,
        masters,
        plans: HashMap::new(),
        open: HashSet::new(),
    };
    for id in &instances {
        linker.plan(id)?;
    }
    let mut plans = linker.plans;

    let mut stack: Vec<String> = roots.to_vec();
    let mut dropped: Vec<String> = Vec::new();
    while let Some(id) = stack.pop() {
        let Some(node) = layers.nodes.get_mut(&id) else {
            continue;
        };
        let children = node.children.clone();
        match plans.remove(&id).flatten() {
            Some(plan) => {
                *node = Node {
                    id: node.id.clone(),
                    page_id: node.page_id.clone(),
                    name: node.name.clone(),
                    kind: Kind::Instance,
                    x: node.x,
                    y: node.y,
                    width: node.width,
                    height: node.height,
                    width_mode: node.width_mode,
                    height_mode: node.height_mode,
                    rotation: node.rotation,
                    flip_x: node.flip_x,
                    flip_y: node.flip_y,
                    flow: node.flow,
                    export_settings: std::mem::take(&mut node.export_settings),
                    visible: node.visible,
                    locked: node.locked,
                    opacity: plan.opacity,
                    master: Some(plan.master),
                    overrides: plan.overrides,
                    ..Node::default()
                };
                dropped.extend(children);
            }
            None => {
                if layers
                    .traces
                    .get(&id)
                    .is_some_and(|trace| trace.component.is_some())
                {
                    let name = node.name.clone();
                    layers.report.add(
                        "Instances became ordinary layers, because their component was not \
                         imported or they replace its content",
                        &name,
                    );
                }
                stack.extend(children);
            }
        }
    }
    while let Some(id) = dropped.pop() {
        if let Some(node) = layers.nodes.remove(&id) {
            dropped.extend(node.children);
        }
    }
    Ok(())
}

impl Linker<'_> {
    /// Works out how an instance differs from its component. False when it cannot be linked.
    fn plan(&mut self, id: &str) -> Result<bool, String> {
        if let Some(known) = self.plans.get(id) {
            return Ok(known.is_some());
        }
        // A component that holds its own instance was already repaired by the reader.
        if !self.open.insert(id.to_owned()) {
            return Ok(false);
        }
        let plan = self.compare(id)?;
        self.open.remove(id);
        let linked = plan.is_some();
        self.plans.insert(id.to_owned(), plan);
        Ok(linked)
    }

    fn compare(&mut self, id: &str) -> Result<Option<Plan>, String> {
        let nodes = self.nodes;
        let Some(master) = self
            .traces
            .get(id)
            .and_then(|trace| trace.component)
            .and_then(|component| self.masters.get(&component))
            .cloned()
        else {
            return Ok(None);
        };
        let (Some(base), Some(shown)) = (nodes.get(&master), nodes.get(id)) else {
            return Ok(None);
        };
        let mut overrides = BTreeMap::new();
        let mut root = difference(base, shown)?;
        root.retain(|key, _| !instance_owns(key));
        let opacity = if base.opacity == shown.opacity {
            1.
        } else if base.opacity > shown.opacity {
            shown.opacity / base.opacity
        } else {
            root.insert("opacity".into(), shown.opacity.into());
            1.
        };
        if !root.is_empty() {
            overrides.insert(master.clone(), root);
        }
        let linked = self.inside(&master, &master, id, "", &mut overrides)?;
        Ok(linked.then_some(Plan {
            master,
            opacity,
            overrides,
        }))
    }

    /// Compares the layers below two copies. `names` holds the IDs that override paths use: a
    /// nested instance's layers go by the IDs in its own component.
    fn inside(
        &mut self,
        names: &str,
        base: &str,
        shown: &str,
        path: &str,
        overrides: &mut BTreeMap<String, Patch>,
    ) -> Result<bool, String> {
        let nodes = self.nodes;
        let list = |id: &str| {
            nodes
                .get(id)
                .map_or(&[][..], |node| node.children.as_slice())
        };
        let (names, before, after) = (list(names), list(base), list(shown));
        if before.len() != after.len() || names.len() != before.len() {
            return Ok(false);
        }
        for ((name, before), after) in names.iter().zip(before).zip(after) {
            let (Some(old), Some(new)) = (nodes.get(before), nodes.get(after)) else {
                return Ok(false);
            };
            let (from, to) = (self.traces.get(before), self.traces.get(after));
            let same = match (from, to) {
                (Some(from), Some(to)) => {
                    from.record == to.record && from.component == to.component
                }
                // Frames made for masks have no record, and match by position.
                (None, None) => true,
                _ => false,
            };
            if !same || old.kind != new.kind {
                return Ok(false);
            }
            let path = if path.is_empty() {
                name.clone()
            } else {
                format!("{path}/{name}")
            };
            let mut patch = difference(old, new)?;
            if new.width_mode != Sizing::Fixed {
                patch.remove("width");
            }
            if new.height_mode != Sizing::Fixed {
                patch.remove("height");
            }
            if !patch.is_empty() {
                overrides.insert(path.clone(), patch);
            }
            // Linked instances inside the component keep only their own component's layers.
            let inner = from
                .and_then(|trace| trace.component)
                .and_then(|component| self.masters.get(&component))
                .cloned();
            let names = match inner {
                Some(inner) if self.plan(before)? => inner,
                _ => name.clone(),
            };
            if !self.inside(&names, before, after, &path, overrides)? {
                return Ok(false);
            }
        }
        Ok(true)
    }
}

/// Variant sets, read from component names such as `Size=Large, State=Hover`.
pub fn families(layers: &Layers<'_>) -> BTreeMap<String, VariantFamily> {
    let mut out = BTreeMap::new();
    for (id, _) in layers.traces.iter().filter(|(_, trace)| trace.is_family) {
        let Some(set) = layers.nodes.get(id) else {
            continue;
        };
        let mut family = VariantFamily {
            name: set.name.clone(),
            ..VariantFamily::default()
        };
        for child in &set.children {
            let Some(node) = layers.nodes.get(child).filter(|node| node.component) else {
                continue;
            };
            let choice: Option<BTreeMap<String, String>> = node
                .name
                .split(',')
                .map(|part| {
                    let (name, value) = part.split_once('=')?;
                    let (name, value) = (name.trim(), value.trim());
                    (!name.is_empty() && !value.is_empty())
                        .then(|| (name.to_owned(), value.to_owned()))
                })
                .collect();
            let Some(choice) = choice else { continue };
            for (name, value) in &choice {
                let at = family.properties.iter().position(|p| p.name == *name);
                let at = at.unwrap_or_else(|| {
                    family.properties.push(VariantProperty {
                        name: name.clone(),
                        values: vec![],
                    });
                    family.properties.len() - 1
                });
                let values = &mut family.properties[at].values;
                if !values.contains(value) {
                    values.push(value.clone());
                }
            }
            family.variants.insert(child.clone(), choice);
        }
        if !family.variants.is_empty() && !family.name.trim().is_empty() {
            out.insert(format!("family-{}", uuid::Uuid::new_v4().simple()), family);
        }
    }
    out
}
