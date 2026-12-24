//! Properties a component offers its instances by name: a text, whether something shows, or which
//! component is used in a place.
//!
//! Setting one writes an ordinary override or swap, so variants, resets and library refreshes treat
//! it like any other change to the instance.

use super::*;
use serde_json::json;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PropertyKind {
    #[default]
    Text,
    Visible,
    Swap,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct ComponentProperty {
    pub kind: PropertyKind,
    /// The layer it changes. One inside a nested instance follows that instance after a slash.
    pub target: String,
    /// Components offered first for a swap.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub suggestions: Vec<String>,
}

/// A property of one instance, with what it is now.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct InstanceProperty {
    pub name: String,
    pub kind: PropertyKind,
    /// The layer it changes, inside the instance.
    pub layer: String,
    pub value: PropertyValue,
    /// Whether the instance has its own value.
    pub changed: bool,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub suggestions: Vec<String>,
}

/// A text or the ID of a component, or whether a layer shows.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum PropertyValue {
    Visible(bool),
    Text(String),
}

impl PropertyKind {
    /// What a layer can offer.
    pub fn offered(node: &Node) -> Vec<Self> {
        let mut out = Vec::new();
        if node.kind == Kind::Text {
            out.push(Self::Text);
        }
        if node.kind == Kind::Instance {
            out.push(Self::Swap);
        }
        out.push(Self::Visible);
        out
    }

    fn field(self) -> Option<&'static str> {
        match self {
            Self::Text => Some("text"),
            Self::Visible => Some("visible"),
            Self::Swap => None,
        }
    }
}

impl ComponentProperty {
    /// Points a copied component's property at the copied layers.
    pub(crate) fn relink(&mut self, ids: &BTreeMap<String, String>) {
        let (first, rest) = match self.target.split_once('/') {
            Some((first, rest)) => (first, Some(rest)),
            None => (self.target.as_str(), None),
        };
        if let Some(copy) = ids.get(first) {
            self.target = match rest {
                Some(rest) => format!("{copy}/{rest}"),
                None => copy.clone(),
            };
        }
        for id in &mut self.suggestions {
            if let Some(copy) = ids.get(id) {
                id.clone_from(copy);
            }
        }
    }
}

fn describe(properties: Value) -> Value {
    json!({ "design": { "properties": properties } })
}

impl Document {
    /// The path from a component to the layer a property names, as overrides write it.
    pub fn property_path(&self, component: &Node, target: &str) -> Option<String> {
        let (_, base) = self.component_chain(component).ok()?;
        let (first, rest) = match target.split_once('/') {
            Some((first, rest)) => (first, Some(rest)),
            None => (target, None),
        };
        let parts = self.parts(base);
        let part = parts.iter().find(|part| part.node.id == first)?;
        let path = part.path.join("/");
        Some(match rest {
            Some(rest) => format!("{path}/{rest}"),
            None => path,
        })
    }

    /// The component a layer belongs to, not counting the layer itself.
    pub fn component_around(&self, layer: &str) -> Option<&Node> {
        let mut parents: BTreeMap<&str, &str> = BTreeMap::new();
        for node in self.nodes.values() {
            for child in &node.children {
                parents.insert(child, &node.id);
            }
        }
        let start = layer.split('/').next().unwrap_or(layer);
        let inside = start != layer;
        let mut at = if inside {
            Some(start)
        } else {
            parents.get(start).copied()
        };
        while let Some(id) = at {
            let node = self.nodes.get(id)?;
            if node.component {
                return Some(node);
            }
            at = parents.get(id).copied();
        }
        None
    }

    /// What an instance can set by name. Pass the resolved document.
    pub fn instance_properties(&self, expanded: &Document, id: &str) -> Vec<InstanceProperty> {
        let Some(node) = expanded.nodes.get(id) else {
            return Vec::new();
        };
        let Some(master) = self.nested(id).ok().and_then(|node| node.master) else {
            return Vec::new();
        };
        let Some(component) = self.nodes.get(&master) else {
            return Vec::new();
        };
        let (root, inside) = match id.split_once('/') {
            Some((root, inside)) => (root, Some(inside)),
            None => (id, None),
        };
        let owner = self.nodes.get(root);
        let one = |(name, property): (&String, &ComponentProperty)| {
            let path = self.property_path(component, &property.target)?;
            let layer = format!("{id}/{path}");
            let shown = expanded.nodes.get(&layer)?;
            let path = match inside {
                Some(inside) => format!("{inside}/{path}"),
                None => path,
            };
            let changed = owner.is_some_and(|owner| match property.kind.field() {
                Some(field) => {
                    let patch = owner.overrides.get(&path);
                    patch.is_some_and(|patch| patch.contains_key(field))
                }
                None => owner.design.replacements.contains_key(&path),
            });
            let value = match property.kind {
                PropertyKind::Text => PropertyValue::Text(shown.text.clone()),
                PropertyKind::Visible => PropertyValue::Visible(shown.visible),
                PropertyKind::Swap => PropertyValue::Text(self.nested(&layer).ok()?.master?),
            };
            Some(InstanceProperty {
                name: name.clone(),
                kind: property.kind,
                layer,
                value,
                changed,
                suggestions: property.suggestions.clone(),
            })
        };
        node.design.properties.iter().filter_map(one).collect()
    }

    fn instance_property(&self, id: &str, name: &str) -> Result<InstanceProperty, String> {
        let expanded = self.expanded()?;
        self.instance_properties(&expanded, id)
            .into_iter()
            .find(|property| property.name == name)
            .ok_or_else(|| format!("{id} has no property {name}"))
    }

    /// Sets a property of an instance. A swap takes the ID of a component.
    pub fn set_property(&self, id: &str, name: &str, value: &PropertyValue) -> Result<Swap, String> {
        let property = self.instance_property(id, name)?;
        let commands = match (property.kind, value) {
            (PropertyKind::Text, PropertyValue::Text(text)) => {
                vec![set_layer(&property.layer, json!({ "text": text }))]
            }
            (PropertyKind::Visible, PropertyValue::Visible(on)) => {
                vec![set_layer(&property.layer, json!({ "visible": on }))]
            }
            (PropertyKind::Swap, PropertyValue::Text(master)) => {
                return self.swap_layer(&property.layer, master);
            }
            (PropertyKind::Visible, _) => return Err(format!("{name} is on or off")),
            _ => return Err(format!("{name} needs text")),
        };
        Ok(Swap {
            commands,
            lost: Vec::new(),
        })
    }

    /// Gives a property the component's value again and keeps other changes to the same layer.
    pub fn reset_property(&self, id: &str, name: &str) -> Result<Vec<Command>, String> {
        let property = self.instance_property(id, name)?;
        let Some(field) = property.kind.field() else {
            return self.restore_content(&property.layer);
        };
        let (root, path) = property
            .layer
            .split_once('/')
            .ok_or_else(|| format!("{id} is not an instance"))?;
        let mut commands = self.restore_layer(root, path);
        let kept = self.nodes.get(root).and_then(|node| node.overrides.get(path));
        if let Some(mut patch) = kept.cloned() {
            patch.remove(field);
            if let Some(Value::Object(bindings)) = patch
                .get_mut("design")
                .and_then(|design| design.get_mut("bindings"))
            {
                bindings.remove(field);
            }
            if !patch.is_empty() {
                commands.push(Command::Override {
                    id: root.into(),
                    target: path.into(),
                    patch,
                });
            }
        }
        Ok(commands)
    }

    /// Commands that put one layer of an instance back to its component's, keeping changes to
    /// layers inside it and content it holds.
    pub fn restore_layer(&self, root: &str, path: &str) -> Vec<Command> {
        let Some(node) = self.nodes.get(root) else {
            return Vec::new();
        };
        let mut commands = vec![Command::Reset {
            id: root.into(),
            target: Some(path.into()),
        }];
        let below = |key: &str| {
            key.strip_prefix(path)
                .is_some_and(|rest| rest.starts_with('/'))
        };
        let contents = node.design.replacements.iter();
        let contents: Patch = contents
            .filter(|(key, _)| *key == path || below(key))
            .map(|(key, content)| (key.clone(), json!(content)))
            .collect();
        if !contents.is_empty() {
            let change = json!({ "design": { "replacements": contents } });
            commands.push(set_layer(root, change));
        }
        let inside = node.overrides.iter().filter(|(key, _)| below(key));
        commands.extend(inside.map(|(target, patch)| Command::Override {
            id: root.into(),
            target: target.clone(),
            patch: patch.clone(),
        }));
        commands
    }

    /// Offers a layer of a component to its instances. Variants of the component that have the same
    /// layer get the property too, unless they already have one by that name.
    pub fn offer_property(
        &self,
        layer: &str,
        kind: PropertyKind,
        name: &str,
    ) -> Result<Vec<Command>, String> {
        let component = self
            .component_around(layer)
            .ok_or_else(|| format!("{layer} is not inside a component"))?;
        if component.kind == Kind::Instance {
            return Err("Offer this from the component it comes from".into());
        }
        let shown = self.expanded()?;
        let node = shown
            .nodes
            .get(layer)
            .ok_or_else(|| format!("There is no layer {layer}"))?;
        let fits = match kind {
            PropertyKind::Text => node.kind == Kind::Text,
            PropertyKind::Visible => true,
            PropertyKind::Swap => self.nested(layer)?.kind == Kind::Instance,
        };
        if !fits {
            return Err(format!("{} can’t offer that", node.name));
        }
        if component.design.properties.contains_key(name) {
            return Err(format!("There is already a property {name}"));
        }
        let property = |target: &str| {
            let property = ComponentProperty {
                kind,
                target: target.into(),
                suggestions: Vec::new(),
            };
            describe(json!({ name: property }))
        };
        let mut commands = vec![set_layer(&component.id, property(layer))];
        if let Some((_, family)) = self.family_of(&component.id)
            && !layer.contains('/')
        {
            for id in family.variants.keys().filter(|id| **id != component.id) {
                let Some(other) = self.nodes.get(id).filter(|n| n.kind != Kind::Instance) else {
                    continue;
                };
                let twin = self.counterpart(component, layer, self, other);
                if let Some(twin) = twin.as_ref().and_then(|path| path.last())
                    && !other.design.properties.contains_key(name)
                {
                    commands.push(set_layer(id, property(twin)));
                }
            }
        }
        if commands.len() > 1 {
            commands.insert(0, Command::DocumentScope);
        }
        Ok(commands)
    }

    /// The component and its variants that have a property by this name.
    fn offering(&self, component: &str, name: &str) -> Result<Vec<&Node>, String> {
        let node = self
            .nodes
            .get(component)
            .filter(|node| node.design.properties.contains_key(name))
            .ok_or_else(|| format!("{component} has no property {name}"))?;
        let kind = node.design.properties[name].kind;
        let others = self.family_of(component).into_iter();
        let others = others.flat_map(|(_, family)| family.variants.keys());
        let others = others.filter(|id| *id != component);
        let others = others.filter_map(|id| self.nodes.get(id)).filter(|other| {
            let own = other.design.properties.get(name);
            own.is_some_and(|own| own.kind == kind)
        });
        Ok(std::iter::once(node).chain(others).collect())
    }

    /// Renames a property on a component and its variants.
    pub fn rename_property(
        &self,
        component: &str,
        from: &str,
        to: &str,
    ) -> Result<Vec<Command>, String> {
        let mut commands = vec![Command::DocumentScope];
        for node in self.offering(component, from)? {
            if node.design.properties.contains_key(to) {
                return Err(format!("There is already a property {to}"));
            }
            let change = json!({ from: null, to: node.design.properties[from] });
            commands.push(set_layer(&node.id, describe(change)));
        }
        Ok(commands)
    }

    /// Stops offering a property on a component and its variants. Instances keep what they set.
    pub fn remove_property(&self, component: &str, name: &str) -> Result<Vec<Command>, String> {
        let mut commands = vec![Command::DocumentScope];
        for node in self.offering(component, name)? {
            commands.push(set_layer(&node.id, describe(json!({ name: null }))));
        }
        Ok(commands)
    }

    /// Chooses the components a swap offers first, on a component and its variants.
    pub fn suggest_swaps(
        &self,
        component: &str,
        name: &str,
        suggestions: &[String],
    ) -> Result<Vec<Command>, String> {
        let mut commands = vec![Command::DocumentScope];
        for node in self.offering(component, name)? {
            let property = ComponentProperty {
                suggestions: suggestions.to_vec(),
                ..node.design.properties[name].clone()
            };
            commands.push(set_layer(&node.id, describe(json!({ name: property }))));
        }
        Ok(commands)
    }
}
