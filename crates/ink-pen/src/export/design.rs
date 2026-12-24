//! Ink's design system in Pen's terms.

use crate::report::Report;
use crate::source::Object;
use ink_model::*;
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet, HashMap};

/// What Pen calls a component: a layer, or one variant of a set.
pub struct Reference {
    pub id: String,
    pub variant: Option<Object>,
}

/// Names and roles that several layers need to agree on.
#[derive(Default)]
pub struct Design {
    /// Pen's name of each variable that a layer can refer to.
    names: HashMap<String, String>,
    /// Frames written as variant sets, with the family each one holds.
    pub sets: HashMap<String, String>,
    variants: HashMap<String, Reference>,
    /// The values each variant names itself. It matches any value of the others.
    own: HashMap<String, Object>,
}

impl Design {
    /// Pairs variables with names Pen accepts and finds families that share a frame.
    pub fn new(document: &Document, report: &mut Report) -> Self {
        let mut out = Self::default();
        let mut taken = BTreeSet::new();
        for name in document.design.variables.keys() {
            let mut own = name.replace(':', ".");
            while !taken.insert(own.clone()) {
                own.push('_');
            }
            if own != *name {
                report.add("Variables with a colon in their name were renamed", name);
            }
            out.names.insert(name.clone(), own);
        }
        let mut parents: HashMap<&str, &str> = HashMap::new();
        for node in document.nodes.values() {
            for child in &node.children {
                parents.insert(child, &node.id);
            }
        }
        for (key, family) in &document.design.families {
            match set(document, family, &parents) {
                Some((frame, picks)) if !out.sets.contains_key(frame) => {
                    for (id, choice) in picks {
                        let reference = Reference {
                            id: frame.to_owned(),
                            variant: Some(choices(&choice)),
                        };
                        out.variants.insert(id.to_owned(), reference);
                        out.own.insert(id.to_owned(), choices(&family.variants[id]));
                    }
                    out.sets.insert(frame.to_owned(), key.clone());
                }
                _ => report.add(
                    "Pen needs all variants of a family together in one frame, each with its own \
                     values, so these became separate components",
                    &family.name,
                ),
            }
        }
        out
    }

    pub fn variable(&self, name: &str) -> Option<&str> {
        self.names.get(name).map(String::as_str)
    }

    pub fn reference(&self, component: &str) -> Reference {
        match self.variants.get(component) {
            Some(known) => Reference {
                id: known.id.clone(),
                variant: known.variant.clone(),
            },
            None => Reference {
                id: component.to_owned(),
                variant: None,
            },
        }
    }

    /// The value of `reusable` for a component.
    pub fn reusable(&self, component: &str) -> Value {
        self.own
            .get(component)
            .map_or(true.into(), |choice| choice.clone().into())
    }

    pub fn write(&self, system: &DesignSystem, out: &mut Object) {
        if !system.themes.is_empty() {
            let mut themes = Object::new();
            for (axis, values) in &system.themes {
                // Pen starts from the first value, so the document's own choice goes there.
                let mut values = values.clone();
                if let Some(chosen) = system.theme.get(axis) {
                    values.retain(|value| value != chosen);
                    values.insert(0, chosen.clone());
                }
                themes.insert(axis.clone(), values.into());
            }
            out.insert("themes".into(), themes.into());
        }
        if system.variables.is_empty() {
            return;
        }
        let term = |term: &Term| match term {
            Term::Alias(target) => {
                let name = self.variable(&target.alias).unwrap_or(&target.alias);
                json!(format!("${name}"))
            }
            Term::Boolean(value) => json!(value),
            Term::Number(value) => super::number(*value),
            Term::Text(value) => json!(value),
        };
        let mut variables = Object::new();
        for (name, variable) in &system.variables {
            let kind = match variable.kind {
                VariableKind::Color => "color",
                VariableKind::Number => "number",
                VariableKind::Text => "string",
                VariableKind::Boolean => "boolean",
            };
            let value = match variable.values.as_slice() {
                [only] if only.theme.is_empty() => term(&only.value),
                all => all
                    .iter()
                    .map(|entry| {
                        let mut option = json!({ "value": term(&entry.value) });
                        if !entry.theme.is_empty() {
                            option["theme"] = json!(entry.theme);
                        }
                        option
                    })
                    .collect(),
            };
            let name = self.variable(name).unwrap_or(name);
            variables.insert(name.to_owned(), json!({ "type": kind, "value": value }));
        }
        out.insert("variables".into(), variables.into());
    }
}

fn choices(choice: &BTreeMap<String, String>) -> Object {
    choice
        .iter()
        .map(|(axis, value)| (axis.clone(), json!(value)))
        .collect()
}

type Choice = BTreeMap<String, String>;

/// The frame that holds a family's components and nothing else that is a component, and the values
/// that lead Pen to each of them.
fn set<'a>(
    document: &'a Document,
    family: &VariantFamily,
    parents: &HashMap<&str, &'a str>,
) -> Option<(&'a str, Vec<(&'a str, Choice)>)> {
    let (first, _) = family.variants.first_key_value()?;
    let frame = *parents.get(first.as_str())?;
    let node = document.nodes.get(frame)?;
    let shared = family
        .variants
        .keys()
        .all(|id| parents.get(id.as_str()) == Some(&frame));
    let only = node.children.iter().all(|id| {
        family.variants.contains_key(id) || document.nodes.get(id).is_some_and(|n| !n.component)
    });
    if node.kind != Kind::Frame || node.component || !shared || !only {
        return None;
    }
    let order: Vec<(&str, &Choice)> = node
        .children
        .iter()
        .filter_map(|id| Some((id.as_str(), family.variants.get(id)?)))
        .collect();
    let picks = order
        .iter()
        .map(|(id, own)| Some((*id, pick(family, &order, id, own)?)))
        .collect::<Option<_>>()?;
    Some((frame, picks))
}

/// A value for every property that shows this variant, since Pen takes the first that matches.
fn pick(
    family: &VariantFamily,
    order: &[(&str, &Choice)],
    wanted: &str,
    own: &Choice,
) -> Option<Choice> {
    const MOST: usize = 4096;
    let mut tries = vec![own.clone()];
    for property in &family.properties {
        if own.contains_key(&property.name) {
            continue;
        }
        if tries.len() * property.values.len() > MOST {
            return None;
        }
        tries = tries
            .iter()
            .flat_map(|choice| {
                property.values.iter().map(|value| {
                    let mut choice = choice.clone();
                    choice.insert(property.name.clone(), value.clone());
                    choice
                })
            })
            .collect();
    }
    let shown = |choice: &Choice| {
        let matches = |own: &Choice| {
            own.iter()
                .all(|(name, value)| choice.get(name) == Some(value))
        };
        order
            .iter()
            .find(|(_, own)| matches(own))
            .map(|(id, _)| *id)
    };
    tries
        .into_iter()
        .find(|choice| shown(choice) == Some(wanted))
}

pub fn axes(family: &VariantFamily) -> Value {
    let axes: Object = family
        .properties
        .iter()
        .map(|property| (property.name.clone(), json!(property.values)))
        .collect();
    axes.into()
}
