//! Edits to motion styles, as the commands that make them.

use super::styles::renamed;
use super::usage::held_layers;
use super::*;
use serde_json::json;

/// The entries of a patch's `design.motion` that follow a style.
fn links(patch: &Patch) -> impl Iterator<Item = (&String, MotionLink)> {
    let motion = patch
        .get("design")
        .and_then(|design| design.get("motion")?.as_object());
    let entries = motion.into_iter().flatten();
    entries.filter_map(|(name, value)| Some((name, MotionLink::read(value)?)))
}

/// Replaces every entry that follows `style`, in the layer and in what it holds. Null removes one.
/// True when something changed.
fn rewrite(node: &mut Node, style: &str, to: &dyn Fn(&MotionLink) -> Value) -> bool {
    let mut changed = false;
    node.design.motion.retain(|_, entry| {
        let link = MotionLink::of(entry).filter(|link| link.style == style);
        let Some(link) = link else { return true };
        changed = true;
        let value = to(&link);
        let stays = !value.is_null();
        *entry = serde_json::from_value(value).unwrap_or_else(|_| Open::Later(Value::Null));
        stays
    });
    for patch in node.overrides.values_mut() {
        let found: Vec<_> = links(patch)
            .filter(|(_, link)| link.style == style)
            .map(|(name, link)| (name.clone(), to(&link)))
            .collect();
        if found.is_empty() {
            continue;
        }
        changed = true;
        let motion = patch
            .get_mut("design")
            .and_then(|design| design.get_mut("motion")?.as_object_mut());
        if let Some(motion) = motion {
            motion.extend(found);
        }
    }
    for content in node.design.replacements.values_mut() {
        for inner in content.nodes.values_mut() {
            changed |= rewrite(inner, style, to);
        }
    }
    changed
}

/// Every motion style that a layer and what it holds follow, with the layer that does.
pub(super) fn mention(node: &Node, at: &str, out: &mut Vec<(String, String)>) {
    for entry in node.design.motion.values() {
        out.extend(MotionLink::of(entry).map(|link| (link.style, at.to_owned())));
    }
    for (target, patch) in &node.overrides {
        let layer = if Some(target) == node.master.as_ref() {
            at.to_owned()
        } else {
            format!("{at}/{target}")
        };
        out.extend(links(patch).map(|(_, link)| (link.style, layer.clone())));
    }
    for (path, content) in &node.design.replacements {
        for (inner, place) in held_layers(content, &format!("{at}/{path}")) {
            mention(inner, &place, out);
        }
    }
}

fn animate(id: &str, animation: &str, entry: Value) -> Command {
    set_layer(id, json!({ "design": { "motion": { animation: entry } } }))
}

impl Document {
    fn motion_style(&self, name: &str) -> Result<&MotionStyle, String> {
        self.design
            .motion_styles
            .get(name)
            .ok_or_else(|| format!("There is no motion style {name}"))?
            .known()
            .ok_or_else(|| format!("The motion style {name} needs a newer version of Ink"))
    }

    /// An animation as a resolved layer plays it, with the version for less motion it has.
    fn animation_of(
        &self,
        id: &str,
        animation: &str,
    ) -> Result<(Animation, Option<ReducedMotion>), String> {
        let mut nodes = self.expanded()?.nodes;
        let node = nodes
            .remove(id)
            .ok_or_else(|| format!("There is no layer {id}"))?;
        let own = node.design.motion.get(animation).and_then(Open::known);
        let own = own.ok_or_else(|| format!("{} has no animation {animation}", node.name))?;
        let shared = node.design.shared_motion.get(animation);
        Ok((own.clone(), shared.and_then(|own| own.reduced.clone())))
    }

    /// Every layer that follows a motion style, with the path to it when it is inside an instance.
    pub fn motion_style_uses(&self, name: &str) -> Vec<String> {
        let mut found = Vec::new();
        for node in self.nodes.values() {
            mention(node, &node.id, &mut found);
        }
        let layers: BTreeSet<String> = found
            .into_iter()
            .filter(|(style, _)| style == name)
            .map(|(_, layer)| layer)
            .collect();
        layers.into_iter().collect()
    }

    /// The motion styles that some layers follow, to go with a copy of them.
    pub fn motion_styles_of<'a>(&self, nodes: impl Iterator<Item = &'a Node>) -> MotionStyles {
        let mut found = Vec::new();
        for node in nodes {
            mention(node, "", &mut found);
        }
        let named: BTreeSet<String> = found.into_iter().map(|(style, _)| style).collect();
        let styles = named.into_iter().filter_map(|name| {
            let style = self.design.motion_styles.get(&name)?.clone();
            Some((name, style))
        });
        styles.collect()
    }

    /// Makes a layer follow a motion style. Without the name of an animation to replace it adds
    /// one, named after the style.
    pub fn apply_motion_style(
        &self,
        id: &str,
        animation: Option<&str>,
        name: &str,
        delay_ms: Option<f32>,
    ) -> Result<Vec<Command>, String> {
        self.motion_style(name)?;
        let nodes = self.expanded()?.nodes;
        let node = nodes
            .get(id)
            .ok_or_else(|| format!("There is no layer {id}"))?;
        let mut shared = node.design.shared_motion.iter();
        let same = shared.find(|(_, own)| own.style == name);
        let key = match (animation, same) {
            (Some(own), _) => own.to_owned(),
            (None, Some((own, _))) => own.clone(),
            (None, None) => {
                let base = name.rsplit('/').next().unwrap_or(name).trim();
                let numbered = (2..).map(|number| format!("{base}_{number}"));
                let mut names = std::iter::once(base.to_owned()).chain(numbered);
                let free = names.find(|name| !node.design.motion.contains_key(name));
                free.unwrap_or_default()
            }
        };
        let link = MotionLink {
            style: name.into(),
            delay_ms,
        };
        Ok(vec![animate(id, &key, json!(link))])
    }

    /// Makes a motion style from an animation, and makes the layer follow it.
    pub fn create_motion_style(
        &self,
        id: &str,
        animation: &str,
        name: &str,
    ) -> Result<Vec<Command>, String> {
        if self.design.motion_styles.contains_key(name) {
            return Err(format!("There is already a motion style {name}"));
        }
        let (own, reduced) = self.animation_of(id, animation)?;
        let style = MotionStyle {
            reduced,
            ..MotionStyle::new(own)
        };
        Ok(vec![
            set_design(json!({ "motion_styles": { name: style } })),
            animate(id, animation, json!(MotionLink::to(name))),
        ])
    }

    /// Gives a motion style the animation of a layer. Everything else that follows it changes too.
    pub fn update_motion_style(
        &self,
        name: &str,
        id: &str,
        animation: &str,
    ) -> Result<Vec<Command>, String> {
        let old = self.motion_style(name)?;
        let (own, _) = self.animation_of(id, animation)?;
        let style = old.with_animation(own);
        Ok(vec![
            set_design(json!({ "motion_styles": { name: style } })),
            animate(id, animation, json!(MotionLink::to(name))),
        ])
    }

    /// Chooses what plays for people who ask for less motion.
    pub fn reduce_motion_style(
        &self,
        name: &str,
        reduced: Option<ReducedMotion>,
    ) -> Result<Vec<Command>, String> {
        let style = MotionStyle {
            reduced,
            ..self.motion_style(name)?.clone()
        };
        style.check()?;
        Ok(vec![set_design(
            json!({ "motion_styles": { name: style } }),
        )])
    }

    /// Stops following a motion style. The layer keeps the animation as its own, without the
    /// version for less motion.
    pub fn detach_motion_style(&self, id: &str, animation: &str) -> Result<Vec<Command>, String> {
        let (own, _) = self.animation_of(id, animation)?;
        Ok(vec![animate(id, animation, json!(own))])
    }

    /// Renames a motion style everywhere it is used.
    pub fn rename_motion_style(&self, from: &str, to: &str) -> Result<Vec<Command>, String> {
        let mut style = self.motion_style(from)?.clone();
        if self.design.motion_styles.contains_key(to) {
            return Err(format!("There is already a motion style {to}"));
        }
        renamed(&mut style.origin, from, to);
        let mut commands = vec![
            Command::DocumentScope,
            set_design(json!({ "motion_styles": { from: null, to: style } })),
        ];
        commands.extend(self.rewrite_motion(from, &|link| {
            json!(MotionLink {
                style: to.into(),
                ..link.clone()
            })
        }));
        Ok(commands)
    }

    /// Deletes a motion style. Layers that followed it keep its animation as their own.
    pub fn delete_motion_style(&self, name: &str) -> Result<Vec<Command>, String> {
        let style = self
            .design
            .motion_styles
            .get(name)
            .ok_or_else(|| format!("There is no motion style {name}"))?
            .known();
        let mut commands = vec![Command::DocumentScope];
        commands.extend(self.rewrite_motion(name, &|link| {
            style.map_or(Value::Null, |style| json!(link.animation(style)))
        }));
        commands.push(set_design(json!({ "motion_styles": { name: null } })));
        Ok(commands)
    }

    fn rewrite_motion(&self, style: &str, to: &dyn Fn(&MotionLink) -> Value) -> Vec<Command> {
        let mut commands = Vec::new();
        for node in self.nodes.values() {
            let root = node.master.as_ref().and_then(|id| node.overrides.get(id));
            let said = |name: &String| {
                let motion = root.and_then(|patch| patch.get("design")?.get("motion"));
                motion.is_some_and(|motion| motion.get(name).is_some())
            };
            let own = node.design.motion.iter().filter_map(|(name, entry)| {
                let link = MotionLink::of(entry).filter(|link| link.style == style)?;
                // What an instance says about its root wins over this, and is changed below.
                (!said(name)).then(|| (name.clone(), to(&link)))
            });
            let own: Patch = own.collect();
            if !own.is_empty() {
                commands.push(set_layer(&node.id, json!({ "design": { "motion": own } })));
            }
            for (target, patch) in &node.overrides {
                let own = links(patch).filter(|(_, link)| link.style == style);
                let own: Patch = own.map(|(name, link)| (name.clone(), to(&link))).collect();
                if !own.is_empty() {
                    let patch = json!({ "design": { "motion": own } });
                    commands.push(Command::Override {
                        id: node.id.clone(),
                        target: target.clone(),
                        patch: patch.as_object().cloned().unwrap_or_default(),
                    });
                }
            }
            let mut contents = Patch::new();
            for (path, content) in &node.design.replacements {
                let mut content = content.clone();
                let mut changed = false;
                for inner in content.nodes.values_mut() {
                    changed |= rewrite(inner, style, to);
                }
                if changed {
                    contents.insert(path.clone(), json!(content));
                }
            }
            if !contents.is_empty() {
                let change = json!({ "design": { "replacements": contents } });
                commands.push(set_layer(&node.id, change));
            }
        }
        commands
    }
}
