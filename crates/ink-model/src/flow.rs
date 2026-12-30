use super::*;
use std::collections::BTreeSet;

/// How a layer takes part in the row or column around it, and what its own does with strokes.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Flow {
    /// Leaves the parent's row or column and uses `x` and `y`, like a layer in a free frame.
    pub absolute: bool,
    /// For a row or column: its own stroke pushes the content in, and strokes painted outside its
    /// layers keep them apart.
    pub include_stroke: bool,
    /// Width of a fitted layer with nothing in it, or of a filling one with nothing to fill.
    /// Without it, an empty layer collapses and a filling one keeps `width`.
    pub width_fallback: Option<f32>,
    /// The same for `height`.
    pub height_fallback: Option<f32>,
    /// Limits that hold in every sizing mode. The smallest size wins over the largest.
    pub min_width: Option<f32>,
    pub max_width: Option<f32>,
    pub min_height: Option<f32>,
    pub max_height: Option<f32>,
    /// Columns and rows this layer covers in a grid.
    pub column_span: u16,
    pub row_span: u16,
}

impl Default for Flow {
    fn default() -> Self {
        Self {
            absolute: false,
            include_stroke: false,
            width_fallback: None,
            height_fallback: None,
            min_width: None,
            max_width: None,
            min_height: None,
            max_height: None,
            column_span: 1,
            row_span: 1,
        }
    }
}

impl Flow {
    pub fn validate(&self) -> Result<(), String> {
        let fine = |side: &f32| (0.0..=10_000_000.0).contains(side);
        if [self.width_fallback, self.height_fallback]
            .iter()
            .flatten()
            .all(fine)
        {
            self.validate_limits()
        } else {
            Err("a fallback size must be zero or more".into())
        }
    }

    /// An instance decides where it goes and how big it is. Its component decides the rest.
    pub fn on_instance(self, component: Self) -> Self {
        Self {
            include_stroke: component.include_stroke,
            ..self
        }
    }
}

/// Whether an instance stores a property itself instead of overriding its component's.
pub fn instance_owns(field: &str) -> bool {
    matches!(
        field,
        "name"
            | "x"
            | "y"
            | "width"
            | "height"
            | "width_mode"
            | "height_mode"
            | "rotation"
            | "flip_x"
            | "flip_y"
            | "flow"
            | "export_settings"
            | "visible"
            | "locked"
            | "opacity"
    )
}

impl Node {
    /// Multiplies every length this layer stores, except its position.
    pub fn scale(&mut self, by: f32) {
        for length in [
            &mut self.width,
            &mut self.height,
            &mut self.radius,
            &mut self.font_size,
            &mut self.layout.gap,
        ] {
            *length *= by;
        }
        self.layout.padding = self.layout.padding.map(|side| side * by);
        for track in self.layout.tracks.iter_mut().flatten() {
            if let ColumnTrack::Px(width) = track {
                *width *= by;
            }
        }
        for side in [
            &mut self.flow.width_fallback,
            &mut self.flow.height_fallback,
            &mut self.flow.min_width,
            &mut self.flow.max_width,
            &mut self.flow.min_height,
            &mut self.flow.max_height,
            &mut self.layout.line_gap,
            &mut self.layout.min_column,
        ] {
            *side = side.map(|side| side * by);
        }
        if let Some(stroke) = &mut self.stroke {
            stroke.width *= by;
        }
        if let Some(shadow) = &mut self.shadow {
            shadow.x *= by;
            shadow.y *= by;
            shadow.blur *= by;
            shadow.spread *= by;
        }
        self.appearance.scale(by);
        self.shape.scale(by);
        self.typography.scale(by);
        // Curves in a view box already follow the layer's size.
        if self.view_box.is_some() {
            return;
        }
        let grow = |p: Point| Point {
            x: p.x * by,
            y: p.y * by,
        };
        for anchor in self.path.contours.iter_mut().flat_map(|c| &mut c.anchors) {
            anchor.position = grow(anchor.position);
            anchor.incoming = anchor.incoming.map(grow);
            anchor.outgoing = anchor.outgoing.map(grow);
        }
    }
}

/// The properties that differ between two states of a layer. Sections only list the fields that
/// do, so an override leaves the rest to the component.
fn changed(before: &Node, after: &Node) -> Result<Patch, String> {
    let fields = |node: &Node| match serde_json::to_value(node) {
        Ok(Value::Object(fields)) => Ok(fields),
        Ok(_) => Err("invalid node".to_owned()),
        Err(error) => Err(error.to_string()),
    };
    let old = fields(before)?;
    let mut out = Patch::new();
    for (key, new) in fields(after)? {
        let old = &old[&key];
        if *old == new {
            continue;
        }
        let new = match (old, new) {
            (Value::Object(old), Value::Object(new)) if SECTIONS.contains(&key.as_str()) => new
                .into_iter()
                .filter(|(field, value)| old.get(field) != Some(value))
                .collect(),
            (_, new) => new,
        };
        out.insert(key, new);
    }
    Ok(out)
}

impl Document {
    /// Scales layers with everything in them: sizes, type, strokes, spacing and curves.
    ///
    /// Each layer comes with the point that stays put, in its parent's coordinates. Leave out
    /// layers whose ancestor is in the list. IDs inside instances, like `instance/child`, work and
    /// become overrides.
    pub fn scale(&self, layers: &[(String, Point)], by: f32) -> Result<Vec<Command>, String> {
        if !by.is_finite() || by <= 0. {
            return Err("scale by a number above zero".into());
        }
        let expanded = self.expanded()?;
        let mut real = BTreeSet::new();
        let mut queue: Vec<&str> = layers.iter().map(|(id, _)| id.as_str()).collect();
        while let Some(id) = queue.pop() {
            if let Some(node) = self.nodes.get(id)
                && real.insert(id)
            {
                queue.extend(node.children.iter().map(String::as_str));
            }
        }

        let mut commands = vec![];
        let mut queue: Vec<(&str, Point)> = layers
            .iter()
            .rev()
            .map(|(id, pivot)| (id.as_str(), *pivot))
            .collect();
        while let Some((id, pivot)) = queue.pop() {
            let node = expanded
                .nodes
                .get(id)
                .ok_or_else(|| format!("missing layer {id}"))?;
            let patch = scaled(node, pivot, by)?;
            let raw = self.nodes.get(id);
            let Some((instance, master)) = raw.and_then(|raw| Some((raw, raw.master.as_deref()?)))
            else {
                commands.push(match id.split_once('/') {
                    Some((instance, target)) => Command::Override {
                        id: instance.into(),
                        target: target.into(),
                        patch,
                    },
                    None => Command::Update {
                        id: id.into(),
                        patch,
                    },
                });
                let inside = node.children.iter().rev();
                queue.extend(inside.map(|child| (child.as_str(), Point::default())));
                continue;
            };

            let (own, inherited): (Patch, Patch) =
                patch.into_iter().partition(|(key, _)| instance_owns(key));
            commands.push(Command::Update {
                id: id.into(),
                patch: own,
            });
            // When the component is scaled too, only what this instance overrides is left to do.
            if real.contains(master) {
                for (target, stored) in &instance.overrides {
                    let mut patch = if target == master {
                        inherited.clone()
                    } else {
                        let inner = format!("{id}/{target}");
                        let node = expanded
                            .nodes
                            .get(&inner)
                            .ok_or_else(|| format!("missing layer {inner}"))?;
                        scaled(node, Point::default(), by)?
                    };
                    patch.retain(|key, _| stored.contains_key(key));
                    keep_states(&mut patch, stored);
                    if !patch.is_empty() {
                        commands.push(Command::Override {
                            id: id.into(),
                            target: target.clone(),
                            patch,
                        });
                    }
                }
                continue;
            }
            if !inherited.is_empty() {
                commands.push(Command::Override {
                    id: id.into(),
                    target: master.into(),
                    patch: inherited,
                });
            }
            let inside = node.children.iter().rev();
            queue.extend(inside.map(|child| (child.as_str(), Point::default())));
        }
        commands.retain(|command| {
            !matches!(command, Command::Update { patch, .. } | Command::Override { patch, .. }
                if patch.is_empty())
        });
        Ok(commands)
    }
}

/// Leaves out the states of a component that an override says nothing about.
fn keep_states(patch: &mut Patch, stored: &Patch) {
    let design = patch.get_mut("design");
    let states = design.and_then(|design| design.get_mut("prototype")?.as_object_mut());
    let Some(states) = states else {
        return;
    };
    let said = stored.get("design").and_then(|design| design.get("prototype"));
    states.retain(|name, _| said.is_some_and(|said| said.get(name).is_some()));
    if states.is_empty() {
        patch.remove("design");
    }
}

/// What scaling changes in a layer, and in what its states say about it.
fn scaled(node: &Node, pivot: Point, by: f32) -> Result<Patch, String> {
    let mut patch = lengths(node, pivot, by)?;
    let mut states = Patch::new();
    for (name, value) in &node.design.prototype {
        let Some(changes) = value.as_object().filter(|_| name.starts_with(IN)) else {
            continue;
        };
        let Ok(posed) = node.patched(changes) else {
            continue;
        };
        let mut new = lengths(&posed, pivot, by)?;
        new.retain(|key, value| match (changes.get(key), value) {
            (Some(Value::Object(own)), Value::Object(parts))
                if SECTIONS.contains(&key.as_str()) =>
            {
                parts.retain(|part, _| own.contains_key(part));
                !parts.is_empty()
            }
            (own, _) => own.is_some(),
        });
        // A place that scaling keeps has to be said, or it would move along with the layer.
        if !new.is_empty() || changes.contains_key("x") || changes.contains_key("y") {
            let mut next = changes.clone();
            merge_patch(&mut next, &new);
            states.insert(name.clone(), Value::Object(next));
        }
    }
    if !states.is_empty() {
        let design = Patch::from_iter([("prototype".to_owned(), Value::Object(states))]);
        patch.insert("design".into(), Value::Object(design));
    }
    Ok(patch)
}

fn lengths(node: &Node, pivot: Point, by: f32) -> Result<Patch, String> {
    let mut new = node.clone();
    new.scale(by);
    new.x = pivot.x + (node.x - pivot.x) * by;
    new.y = pivot.y + (node.y - pivot.y) * by;
    changed(node, &new)
}
