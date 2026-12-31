//! Boolean groups: making one from shapes and turning it into a path.

use super::*;
use ink_model::{Rect, Sizing, StyleKind};
use std::borrow::Cow;

/// Properties whose variables a boolean group takes over from its first shape.
const LOOKS: [&str; 5] = ["fill", "stroke", "shadow", "appearance", "opacity"];

impl Work {
    /// The list that shapes to combine are all in, if they can be combined where they are.
    pub(super) fn operands(&self, ids: &[String]) -> Result<List, String> {
        let [first, _, ..] = ids else {
            return Err("A boolean operation needs at least two shapes".into());
        };
        if ids.iter().collect::<HashSet<_>>().len() != ids.len() {
            return Err("Each shape can take part in a boolean operation once".into());
        }
        for id in ids {
            self.node(id)?;
        }
        let list = self.home(first).ok_or("The parent is missing")?;
        if ids.iter().any(|id| self.home(id).as_ref() != Some(&list)) {
            return Err(
                "Move the shapes into the same frame or group before combining them".into(),
            );
        }
        if let List::Layer(parent) = &list
            && self.node(parent)?.layout.direction != Direction::Free
        {
            return Err(
                "Shapes in a row or column have no fixed position. Turn off its layout first"
                    .into(),
            );
        }
        Ok(list)
    }

    /// Wraps shapes in a group that draws their combined outline and looks like the first one.
    pub(super) fn boolean_group(
        &mut self,
        ids: &[String],
        operation: BooleanOp,
        new_id: &str,
    ) -> Result<(), String> {
        let list = self.operands(ids)?;
        self.unused(new_id)?;
        for id in ids {
            self.fit(id);
            let node = self.node(id)?;
            node.check_operand()?;
            if [node.width_mode, node.height_mode].contains(&Sizing::Fill) {
                return Err(format!(
                    "“{}” fills its parent. Give it a fixed size before combining it",
                    node.name
                ));
            }
        }
        let nodes = self.resolved(ids)?;
        let boxes = ids
            .iter()
            .filter_map(|id| ink_paths::placed_box(&nodes, id));
        let area = boxes.reduce(union).unwrap_or_default();
        let places: Vec<Point> = ids
            .iter()
            .filter_map(|id| nodes.get(id))
            .map(|node| Point {
                x: node.x - area.x,
                y: node.y - area.y,
            })
            .collect();
        drop(nodes);

        let first = self.node(&ids[0])?;
        let name = match operation {
            BooleanOp::Union => "Union",
            BooleanOp::Subtract => "Subtract",
            BooleanOp::Intersect => "Intersect",
            BooleanOp::Xor => "Exclude",
        };
        let mut group = Node {
            id: new_id.into(),
            page_id: first.page_id.clone(),
            name: name.into(),
            kind: Kind::Group,
            x: area.x,
            y: area.y,
            width: area.width,
            height: area.height,
            opacity: first.opacity,
            fill: first.fill.clone(),
            stroke: first.stroke.clone(),
            shadow: first.shadow.clone(),
            appearance: first.appearance.clone(),
            ..Node::default()
        };
        group.shape.boolean = Some(operation);
        // Paths center their stroke unless told otherwise, and groups do not.
        group.appearance.stroke.align = Some(first.stroke_align());
        group.appearance.stroke.sides = None;
        group.design.theme = first.design.theme.clone();
        let bindings = first.design.bindings.iter();
        group.design.bindings = bindings
            .filter(|(path, _)| path.split('.').next().is_some_and(|p| LOOKS.contains(&p)))
            .map(|(path, name)| (path.clone(), name.clone()))
            .collect();
        let effects = first.design.styles.get(&StyleKind::Effects);
        group.design.styles = effects
            .map(|name| (StyleKind::Effects, name.clone()))
            .into_iter()
            .collect();

        let siblings = members(&self.doc, &list).ok_or("The parent is missing")?;
        let top = siblings
            .iter()
            .rposition(|id| ids.contains(id))
            .ok_or("The shapes are missing")?;
        let overrides = Overrides::remember(&self.doc);
        for id in ids {
            self.unlist(id);
        }
        self.doc.nodes.insert(new_id.into(), group);
        self.list(new_id, list, Some(top + 1 - ids.len()))?;
        for id in ids {
            self.list(id, List::Layer(new_id.into()), None)?;
        }
        overrides.restore(&mut self.doc, None);
        for (id, place) in ids.iter().zip(places) {
            let patch = [("x", place.x), ("y", place.y)];
            let patch = patch.map(|(field, value)| (field.to_owned(), json!(value)));
            self.update(id, Patch::from_iter(patch))?;
        }
        Ok(())
    }

    /// Replaces a shape or boolean group with the path it draws, under the same ID.
    pub(super) fn flatten(&mut self, id: &str) -> Result<(), String> {
        if let Some(mut path) = ink_paths::outlined(self.node(id)?) {
            let nodes = self.resolved(&[id.to_owned()])?;
            path.path = ink_paths::outline(&nodes[id]).ok_or("This layer has no outline")?;
            drop(nodes);
            // The outline has these values now, and a path has nowhere to put them.
            path.design
                .bindings
                .retain(|field, _| !matches!(field.split('.').next(), Some("radius" | "shape")));
            *self.node_mut(id)? = path;
            return Ok(());
        }
        let inside = self.subtree(id);
        for id in &inside {
            self.fit(id);
        }
        let group = self.node(id)?.clone();
        if [group.width_mode, group.height_mode].contains(&Sizing::Fill) {
            return Err(format!(
                "“{}” fills its parent. Give it a fixed size before flattening it",
                group.name
            ));
        }
        for id in inside.iter().skip(1) {
            if self.node(id)?.component {
                return Err(format!("{id} is a component and cannot be flattened away"));
            }
        }
        let parent = self.ancestors(Some(id)).get(1).copied();
        let is_laid_out = parent
            .and_then(|parent| self.doc.nodes.get(parent))
            .is_some_and(|parent| parent.layout.direction != Direction::Free);
        let nodes = self.resolved(std::slice::from_ref(&group.id))?;
        let path = ink_paths::flatten(&nodes, &group, is_laid_out)?;
        drop(nodes);
        let overrides = Overrides::remember(&self.doc);
        for child in &group.children {
            self.remove(child);
        }
        *self.node_mut(id)? = path;
        overrides.restore(&mut self.doc, None);
        Ok(())
    }

    /// The layers of the document, with variables resolved if these layers or any inside use them.
    fn resolved(&self, ids: &[String]) -> Result<Cow<'_, BTreeMap<String, Node>>, String> {
        let mut inside = ids.iter().flat_map(|id| self.subtree(id));
        let is_bound = inside.any(|id| {
            let node = self.doc.nodes.get(&id);
            node.is_some_and(|node| !node.design.bindings.is_empty())
        });
        Ok(if is_bound {
            Cow::Owned(self.doc.expanded()?.nodes)
        } else {
            Cow::Borrowed(&self.doc.nodes)
        })
    }
}

fn union(a: Rect, b: Rect) -> Rect {
    let (x, y) = (a.x.min(b.x), a.y.min(b.y));
    Rect {
        x,
        y,
        width: (a.x + a.width).max(b.x + b.width) - x,
        height: (a.y + a.height).max(b.y + b.height) - y,
    }
}
