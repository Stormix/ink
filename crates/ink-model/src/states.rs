//! Variants that show a component under the pointer or held down.

use super::*;
use serde_json::json;

/// What variants for a trigger are called, without regard to case. New ones get the first name.
fn names(trigger: &str) -> &'static [&'static str] {
    match trigger {
        HOVER => &["Hover", "Hovered", "Hovering"],
        PRESS => &["Pressed", "Press", "Pressing"],
        _ => &[],
    }
}

fn is_for(value: &str, trigger: &str) -> bool {
    names(trigger).iter().any(|n| n.eq_ignore_ascii_case(value))
}

fn is_state(value: &str) -> bool {
    HELD.iter().any(|trigger| is_for(value, trigger))
}

/// The value that components have while nothing happens to them, if the property is about that.
/// On and Off are not, because both of them can be hovered.
fn resting(property: &VariantProperty) -> Option<&String> {
    let usual = [
        "default", "normal", "rest", "resting", "idle", "base", "enabled", "regular",
    ];
    let mut values = property.values.iter().filter(|value| !is_state(value));
    let named = values.clone().find(|value| {
        let mut usual = usual.iter();
        usual.any(|name| name.eq_ignore_ascii_case(value))
    });
    named.or_else(|| {
        let only = values.next().filter(|_| values.next().is_none());
        only.filter(|_| property.values.len() > 1)
    })
}

impl Document {
    /// The variant for a trigger that is otherwise the same as this one.
    fn twin<'a>(
        &self,
        family: &'a VariantFamily,
        component: &str,
        property: &str,
        trigger: &str,
    ) -> Option<&'a String> {
        let own = family.variants.get(component)?;
        // A set can still list a component that is gone.
        let others = family.variants.iter();
        let mut others = others.filter(|(id, _)| *id != component && self.is_component(id));
        let found = others.find(|(_, other)| {
            let mut rest = own.iter().filter(|(name, _)| *name != property);
            other.len() == own.len()
                && other.get(property).is_some_and(|v| is_for(v, trigger))
                && rest.all(|(name, value)| other.get(name) == Some(value))
        });
        found.map(|(id, _)| id)
    }

    /// Variants in a component's set that don't react to a trigger yet, each with the one drawn
    /// for it. Those from a library are left out.
    pub fn unused_states(&self, component: &str, trigger: &str) -> Vec<(String, String)> {
        let Some((_, family)) = self.family_of(component) else {
            return vec![];
        };
        let free = |id: &str| {
            let node = self.nodes.get(id).filter(|node| node.component);
            node.is_some_and(|node| !self.said(node, "interactions").contains_key(trigger))
                && self.library_of(id).is_none()
        };
        let mut found = vec![];
        for property in &family.properties {
            let name = property.name.as_str();
            let Some(rest) = resting(property) else {
                continue;
            };
            for (id, choice) in &family.variants {
                if choice.get(name) == Some(rest)
                    && free(id)
                    && let Some(twin) = self.twin(family, id, name, trigger)
                {
                    found.push((id.clone(), twin.clone()));
                }
            }
        }
        found
    }

    /// Makes components show their variants for a trigger.
    pub fn use_states(&self, trigger: &str, pairs: &[(String, String)]) -> Vec<Command> {
        let use_one = |(id, twin): &(String, String)| {
            let entry = json!({ trigger: Interaction::change(twin) });
            set_layer(id, json!({ "design": { "interactions": entry } }))
        };
        pairs.iter().map(use_one).collect()
    }

    /// Whether a component is drawn for a trigger, and stands in for another variant meanwhile.
    pub fn is_state(&self, component: &str) -> bool {
        self.family_of(component).is_some_and(|(_, family)| {
            let mut values = family.variants[component].values();
            values.any(|value| is_state(value))
        })
    }

    /// Whether a variant for a trigger can be made from a component.
    pub fn can_add_state(&self, component: &str, trigger: &str) -> bool {
        self.is_component(component)
            && self.library_of(component).is_none()
            && self.family_of(component).is_none_or(|(_, family)| {
                let mut names = family.properties.iter().map(|property| &property.name);
                !family.variants[component].values().any(|v| is_state(v))
                    && !names.any(|name| self.twin(family, component, name, trigger).is_some())
            })
    }

    /// Copies a component as its variant for a trigger, and shows that one while it lasts. The
    /// copy follows what the component does otherwise. `family` is the ID of a new set, if it
    /// takes one.
    pub fn add_state(
        &self,
        component: &str,
        trigger: &str,
        id: &str,
        family: &str,
    ) -> Result<Vec<Command>, String> {
        const REST: &str = "Default";
        /// What the property for states is called, unless the set has another one with that name.
        const NAMES: [&str; 3] = ["State", "Interaction", "Pointer"];
        if !self.can_add_state(component, trigger) {
            return Err(format!("{component} can't get a variant for {trigger}"));
        }
        let node = &self.nodes[component];
        let state = names(trigger)[0];
        let (key, mut set) = match self.family_of(component) {
            Some((key, set)) => (key.to_owned(), set.clone()),
            None => {
                let set = VariantFamily {
                    name: node.name.clone(),
                    properties: vec![],
                    variants: [(component.to_owned(), BTreeMap::new())].into(),
                };
                (family.to_owned(), set)
            }
        };
        let own = &set.variants[component];
        // Other properties can have a Default as well, such as a size.
        let is_about = |property: &VariantProperty| {
            property.values.iter().any(|value| is_state(value))
                || NAMES.iter().any(|name| property.name.eq_ignore_ascii_case(name))
        };
        let fits = |property: &VariantProperty| {
            is_about(property) && resting(property).is_some_and(|v| own.get(&property.name) == Some(v))
        };
        let at = set.properties.iter().position(fits);
        let at = at.unwrap_or_else(|| {
            let free = |name: &&&str| set.properties.iter().all(|p| p.name != **name);
            let name = NAMES.iter().find(free);
            let name = name.map_or(trigger, |name| name);
            for choice in set.variants.values_mut() {
                choice.insert(name.into(), REST.into());
            }
            set.properties.push(VariantProperty {
                name: name.into(),
                values: vec![REST.into()],
            });
            set.properties.len() - 1
        });
        let property = &mut set.properties[at];
        let known = property.values.iter().find(|value| is_for(value, trigger));
        let value = known.cloned().unwrap_or_else(|| {
            property.values.push(state.into());
            state.into()
        });
        let mut choice = set.variants[component].clone();
        choice.insert(property.name.clone(), value);
        set.variants.insert(id.into(), choice);

        // Every state has its own place beside the component.
        let place = HELD.iter().position(|held| *held == trigger).unwrap_or(0) + 1;
        let mut commands = vec![
            Command::Duplicate {
                id: component.into(),
                new_id: id.into(),
                offset: Point {
                    x: (node.width + 40.) * place as f32,
                    y: 0.,
                },
            },
            set_layer(
                id,
                json!({ "name": format!("{} {state}", node.name), "design": { "interactions": null } }),
            ),
            set_design(json!({ "families": { key: set } })),
        ];
        commands.extend(self.use_states(trigger, &[(component.into(), id.into())]));
        Ok(commands)
    }
}
