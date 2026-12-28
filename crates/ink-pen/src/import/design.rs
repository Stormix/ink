//! Pen variables, themes and variant sets as Ink's design system.

use crate::paint;
use crate::report::Report;
use crate::source::{Object, Variables, children, each_layer, text};
use ink_model::{
    DesignSystem, Term, Theme, ThemedValue, Variable, VariableKind, VariantFamily, VariantProperty,
};
use serde_json::Value;
use std::collections::{BTreeMap, HashMap};

/// Reads variables and themes, or nothing when they break a rule Ink relies on.
pub fn system(document: &Object, variables: &Variables, report: &mut Report) -> DesignSystem {
    let mut out = DesignSystem::default();
    let themes = document.get("themes").and_then(Value::as_object);
    for (axis, values) in themes.into_iter().flatten() {
        let values: Vec<String> = values
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|value| value.as_str().map(str::to_owned))
            .collect();
        if !values.is_empty() {
            out.themes.insert(axis.clone(), values);
        }
    }
    for (name, value) in variables.values() {
        match variable(value, variables, &out) {
            Some(variable) => {
                out.variables.insert(name.clone(), variable);
            }
            None => report.add("Variables that could not be read were left out", name),
        }
    }
    if let Err(error) = out.validate() {
        report.note(format!(
            "Variables and themes became fixed values, because Ink cannot hold them: {error}"
        ));
        return DesignSystem::default();
    }
    out
}

fn variable(value: &Value, all: &Variables, system: &DesignSystem) -> Option<Variable> {
    let kind = match value.get("type")?.as_str()? {
        "color" => VariableKind::Color,
        "number" => VariableKind::Number,
        "string" => VariableKind::Text,
        "boolean" => VariableKind::Boolean,
        _ => return None,
    };
    let same_kind = |name: &str| {
        all.values().get(name).and_then(|other| other.get("type")) == value.get("type")
    };
    let term = |value: &Value| -> Option<Term> {
        if let Some(name) = all.name(value) {
            return same_kind(name).then(|| Term::alias(name));
        }
        Some(match kind {
            VariableKind::Color => Term::Text(paint::color(value.as_str()?)?),
            VariableKind::Number => Term::Number(value.as_f64()? as f32),
            VariableKind::Text => Term::Text(value.as_str()?.to_owned()),
            VariableKind::Boolean => Term::Boolean(value.as_bool()?),
        })
    };
    let value = value.get("value")?;
    let mut values = Vec::new();
    match value.as_array() {
        None => values.push(ThemedValue {
            value: term(value)?,
            theme: Theme::new(),
        }),
        Some(options) => {
            for option in options {
                let theme: Theme = option
                    .get("theme")
                    .and_then(Value::as_object)
                    .into_iter()
                    .flatten()
                    .filter_map(|(axis, value)| Some((axis.clone(), value.as_str()?.to_owned())))
                    .collect();
                values.push(ThemedValue {
                    value: term(option.get("value")?)?,
                    theme,
                });
            }
        }
    }
    if values.first().is_none_or(|first| !first.theme.is_empty()) {
        // Pen falls back to an empty value of the type. When the choices on one axis cover all of
        // it, that never shows, and the first choice makes a better default.
        if covers(&values, system) {
            values[0].theme.clear();
        } else {
            let value = match kind {
                VariableKind::Color => Term::Text("#000000".into()),
                VariableKind::Number => Term::Number(0.),
                VariableKind::Text => Term::Text(String::new()),
                VariableKind::Boolean => Term::Boolean(false),
            };
            values.insert(
                0,
                ThemedValue {
                    value,
                    theme: Theme::new(),
                },
            );
        }
    }
    Some(Variable {
        kind,
        values,
        ..Variable::default()
    })
}

fn covers(values: &[ThemedValue], system: &DesignSystem) -> bool {
    let Some((axis, _)) = values
        .first()
        .and_then(|first| first.theme.first_key_value())
    else {
        return false;
    };
    let single = values
        .iter()
        .all(|entry| entry.theme.len() == 1 && entry.theme.contains_key(axis));
    single
        && system.themes.get(axis).is_some_and(|all| {
            all.iter().all(|value| {
                values
                    .iter()
                    .any(|entry| entry.theme.get(axis) == Some(value))
            })
        })
}

/// The components of a variant set in document order: those not inside another one, at any depth.
/// One that is just `reusable: true` names no values and so matches every choice.
fn components(set: &Object, out: &mut Vec<(String, Object)>) {
    for child in children(set).iter().filter_map(Value::as_object) {
        match child.get("reusable") {
            Some(Value::Object(choice)) => out.push((text(child, "id").to_owned(), choice.clone())),
            Some(Value::Bool(true)) => out.push((text(child, "id").to_owned(), Object::new())),
            _ if text(child, "type") != "variants" => components(child, out),
            _ => {}
        }
    }
}

/// Turns variant sets into frames of components, points instances at the variant they show and
/// returns the families.
pub fn variants(roots: &mut [Value], report: &mut Report) -> BTreeMap<String, VariantFamily> {
    let mut families = BTreeMap::new();
    let mut choices: HashMap<String, Vec<(String, Object)>> = HashMap::new();
    for root in roots.iter_mut() {
        each_layer(root, &mut |layer| {
            if text(layer, "type") != "variants" {
                return;
            }
            let id = text(layer, "id").to_owned();
            let axes = layer.get("reusable").and_then(Value::as_object).cloned();
            let mut family = VariantFamily {
                name: crate::source::label(layer),
                properties: axes
                    .iter()
                    .flatten()
                    .map(|(name, values)| VariantProperty {
                        name: name.clone(),
                        values: values
                            .as_array()
                            .into_iter()
                            .flatten()
                            .filter_map(|value| value.as_str().map(str::to_owned))
                            .collect(),
                    })
                    .collect(),
                variants: BTreeMap::new(),
            };
            let mut list = Vec::new();
            let mut found = Vec::new();
            components(layer, &mut found);
            for (id, choice) in found {
                let known: BTreeMap<String, String> = choice
                    .iter()
                    .filter_map(|(axis, value)| Some((axis.clone(), value.as_str()?.to_owned())))
                    .filter(|(axis, value)| {
                        family
                            .properties
                            .iter()
                            .any(|p| p.name == *axis && p.values.contains(value))
                    })
                    .collect();
                family.variants.insert(id.clone(), known);
                list.push((id, choice));
            }
            choices.insert(id.clone(), list);
            families.insert(id, family);
            layer.insert("type".into(), "frame".into());
            layer.remove("reusable");
        });
    }
    if families.is_empty() {
        return families;
    }
    for root in roots.iter_mut() {
        each_layer(root, &mut |layer| {
            // A variant names its choices where other components just say true.
            if layer.get("reusable").is_some_and(Value::is_object) {
                layer.insert("reusable".into(), true.into());
            }
            let Some(list) = choices.get(text(layer, "ref")) else {
                return;
            };
            let family = &families[text(layer, "ref")];
            let wanted = layer.remove("variant");
            let choice = |axis: &str| -> Option<String> {
                let own = wanted
                    .as_ref()
                    .and_then(|wanted| wanted.get(axis)?.as_str());
                let first = || {
                    let property = family.properties.iter().find(|p| p.name == axis)?;
                    property.values.first().map(String::as_str)
                };
                own.or_else(first).map(str::to_owned)
            };
            let shown = list.iter().find(|(_, variant)| {
                variant
                    .iter()
                    .all(|(axis, value)| choice(axis).as_deref() == value.as_str())
            });
            if shown.is_none() {
                report.add(
                    "An instance asks for a variant that does not exist and shows the first one",
                    &crate::source::label(layer),
                );
            }
            // Pen shows the first component of the set when none matches.
            if let Some((id, _)) = shown.or(list.first()) {
                layer.insert("ref".into(), id.clone().into());
            }
        });
    }
    families
}
