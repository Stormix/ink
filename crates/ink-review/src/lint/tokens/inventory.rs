use std::collections::{BTreeMap, BTreeSet};

use ink_model::{
    ColorSpace, Direction, Document, EffectKind, Fill, Mix, Node, Patch, Source, Term, Theme,
};

#[derive(Clone, Debug, PartialEq)]
pub struct PaintUse {
    pub id: String,
    pub property: String,
    pub stroke: bool,
    pub index: usize,
    pub color: String,
    pub color_space: Option<ColorSpace>,
    pub opacity: f32,
    pub binding: Option<String>,
    pub editable: bool,
}

impl PaintUse {
    /// Read the same slot from a resolved preview, including its themed opacity.
    pub(crate) fn in_preview(&self, node: &Node) -> Option<Self> {
        let layer = Layer {
            node,
            pinned: Theme::new(),
            locked: true,
            inherited: false,
            patch: None,
        };
        let mut found = None;
        layer.solids(|paint| {
            if paint.property == self.property {
                found = Some(paint);
            }
        });
        found
    }
}

pub(super) struct Layer<'a> {
    pub node: &'a Node,
    pub pinned: Theme,
    pub locked: bool,
    inherited: bool,
    patch: Option<&'a Patch>,
}

impl Layer<'_> {
    pub fn authored(&self, path: &str) -> bool {
        let design = &self.node.design;
        if design.styles.keys().any(|kind| {
            kind.covering(path)
                .is_some_and(|key| design.local.get(key) != Some(&true))
        }) {
            return false;
        }
        if !self.inherited {
            return true;
        }
        let Some(patch) = self.patch else {
            return false;
        };
        let mut parts = path.split('.');
        let Some(head) = parts.next() else {
            return false;
        };
        let Some(value) = patch.get(head) else {
            return false;
        };
        head != "appearance" || parts.next().is_some_and(|key| value.get(key).is_some())
    }

    pub fn solids(&self, mut add: impl FnMut(PaintUse)) {
        let node = self.node;
        let look = &node.appearance;
        let mut solid = |property: String, stroke, index, color: &str, opacity| {
            add(PaintUse {
                id: node.id.clone(),
                binding: node.design.bindings.get(&property).cloned(),
                editable: !self.locked && !self.inherited && self.authored(&property),
                property,
                stroke,
                index,
                color: color.into(),
                opacity,
                color_space: look.color_space,
            });
        };
        if let Some(Fill::Solid { color }) = &node.fill {
            solid("fill".into(), false, 0, color, look.fill.opacity);
        }
        // The desktop uses an invisible, zero-opacity base when the first stroke is a gradient.
        let unused = Mix {
            visible: false,
            opacity: 0.,
            ..Mix::default()
        };
        let base = look.stroke.base != unused;
        for (stroke, prefix, first, paints) in [
            (false, "fills", node.fill.is_some(), &look.fills),
            (true, "stroke.paints", base, &look.stroke.paints),
        ] {
            if stroke {
                let Some(line) = &node.stroke else { continue };
                if base {
                    solid(
                        "stroke.color".into(),
                        true,
                        0,
                        &line.color,
                        look.stroke.base.opacity,
                    );
                }
            }
            for (at, paint) in paints.iter().enumerate() {
                if let Source::Solid { color } = &paint.source
                    && paint.pattern.is_none()
                {
                    solid(
                        format!("appearance.{prefix}.{at}.source.color"),
                        stroke,
                        at + usize::from(first),
                        color,
                        paint.opacity,
                    );
                }
            }
        }
    }

    pub fn literals(&self, mut add: impl FnMut(&str, Term)) {
        let node = self.node;
        let look = &node.appearance;
        let bindings = &node.design.bindings;
        let mut color = |path: &str, value: &str| {
            if !bindings.contains_key(path) && self.authored(path) {
                add(path, Term::Text(value.into()));
            }
        };
        self.solids(|paint| color(&paint.property, &paint.color));
        if !bindings.contains_key("fill")
            && let Some(Fill::Linear { stops, .. } | Fill::Radial { stops, .. }) = &node.fill
        {
            for (i, stop) in stops.iter().enumerate() {
                color(&format!("fill.stops.{i}.color"), &stop.color);
            }
        }
        for (stack, paints) in [
            ("fills", &look.fills),
            ("stroke.paints", &look.stroke.paints),
        ] {
            if stack == "stroke.paints" && node.stroke.is_none() {
                continue;
            }
            for (i, paint) in paints
                .iter()
                .enumerate()
                .filter(|(_, p)| p.pattern.is_none())
            {
                match &paint.source {
                    Source::Gradient { stops, .. } => {
                        for (j, stop) in stops.iter().enumerate() {
                            color(
                                &format!("appearance.{stack}.{i}.source.stops.{j}.color"),
                                &stop.color,
                            );
                        }
                    }
                    Source::Mesh { mesh } => {
                        for (j, point) in mesh.points.iter().enumerate() {
                            color(
                                &format!("appearance.{stack}.{i}.source.mesh.points.{j}.color"),
                                &point.color,
                            );
                        }
                    }
                    _ => {}
                }
            }
        }
        if let Some(shadow) = &node.shadow {
            color("shadow.color", &shadow.color);
        }
        for (i, effect) in look.effects.iter().enumerate() {
            match &effect.kind {
                EffectKind::DropShadow(shadow) | EffectKind::InnerShadow(shadow) => {
                    color(&format!("appearance.effects.{i}.kind.color"), &shadow.color)
                }
                EffectKind::Glass(glass) => {
                    color(&format!("appearance.effects.{i}.kind.tint"), &glass.tint)
                }
                _ => {}
            }
        }
        if let Some(glow) = &look.outer_glow {
            color("appearance.outer_glow.color", &glow.color);
        }
        if let Some(glow) = &look.inner_glow {
            color("appearance.inner_glow.color", &glow.color);
        }
        if let Some(bevel) = &look.bevel {
            color("appearance.bevel.highlight", &bevel.highlight);
            color("appearance.bevel.shade", &bevel.shade);
        }
        let layout = &node.layout;
        if layout.direction == Direction::Free {
            return;
        }
        let mut space = |path: &str, value: f32| {
            if value != 0. && !bindings.contains_key(path) && self.authored(path) {
                add(path, Term::Number(value));
            }
        };
        space("layout.gap", layout.gap);
        if (layout.wrap || layout.direction == Direction::Grid)
            && let Some(gap) = layout.line_gap
        {
            space("layout.line_gap", gap);
        }
        if bindings.contains_key("layout.padding") {
            return;
        }
        if layout.padding == [layout.padding[0]; 4]
            && !bindings
                .keys()
                .any(|key| key.starts_with("layout.padding."))
        {
            space("layout.padding", layout.padding[0]);
        } else {
            for (i, value) in layout.padding.iter().enumerate() {
                space(&format!("layout.padding.{i}"), *value);
            }
        }
    }
}

fn parents(doc: &Document) -> BTreeMap<&str, &str> {
    doc.nodes
        .values()
        .flat_map(|node| {
            node.children
                .iter()
                .map(|child| (child.as_str(), node.id.as_str()))
        })
        .collect()
}

/// Traverse overlapping selections once, inheriting locks and theme choices from outside them.
pub(super) fn visit(
    doc: &Document,
    roots: &[String],
    mut inspect: impl FnMut(Layer<'_>),
) -> Result<(), String> {
    let shown = if roots.is_empty() {
        doc.expanded()?
    } else {
        let parent = parents(doc);
        let outer: BTreeSet<_> = roots
            .iter()
            .filter_map(|root| {
                let id = root.split('/').next()?;
                std::iter::successors(Some(id), |id| parent.get(id).copied())
                    .take(doc.nodes.len())
                    .last()
            })
            .collect();
        doc.expanded_roots(
            doc.roots
                .iter()
                .filter(|id| outer.contains(id.as_str()))
                .cloned()
                .collect(),
        )?
    };
    let selection: BTreeSet<_> = roots.iter().collect();
    let mut stack: Vec<_> = shown
        .roots
        .iter()
        .rev()
        .map(|id| (id, roots.is_empty(), false, Theme::new()))
        .collect();
    while let Some((id, selected, locked, mut pinned)) = stack.pop() {
        let Some(node) = shown.nodes.get(id) else {
            continue;
        };
        let selected = selected || selection.contains(id);
        let locked = locked || node.locked || node.script.is_some();
        pinned.extend(node.design.theme.clone());
        stack.extend(
            node.children
                .iter()
                .rev()
                .map(|child| (child, selected, locked, pinned.clone())),
        );
        if selected {
            let (owner, target) = match id.split_once('/') {
                Some((instance, path)) => (doc.nodes.get(instance), Some(path)),
                None => (
                    doc.nodes.get(id),
                    doc.nodes.get(id).and_then(|n| n.master.as_deref()),
                ),
            };
            let patch = owner.and_then(|n| n.overrides.get(target?));
            inspect(Layer {
                node,
                pinned,
                locked,
                inherited: target.is_some(),
                patch,
            });
        }
    }
    Ok(())
}

/// Solid paint slots, back to front within each stack. Colors and opacity reflect the active theme.
pub fn paints(doc: &Document, roots: &[String]) -> Vec<PaintUse> {
    let mut out = Vec::new();
    let _ = visit(doc, roots, |layer| layer.solids(|paint| out.push(paint)));
    out
}

pub(super) fn combinations(doc: &Document, pinned: &Theme) -> Result<Vec<Theme>, String> {
    let mut themes = vec![pinned.clone()];
    for (axis, values) in &doc.design.themes {
        if pinned.contains_key(axis) {
            continue;
        }
        if values.is_empty() || themes.len().saturating_mul(values.len()) > 256 {
            return Err("Choose a theme on the frame to preview up to 256 combinations".into());
        }
        let mut next = Vec::with_capacity(themes.len() * values.len());
        for theme in themes {
            for value in values {
                let mut theme = theme.clone();
                theme.insert(axis.clone(), value.clone());
                next.push(theme);
            }
        }
        themes = next;
    }
    Ok(themes)
}

/// All effective themes at this layer. Choices on ancestors override the document's axes.
pub fn themes(doc: &Document, id: &str) -> Result<Vec<Theme>, String> {
    if doc.nodes.get(id).is_some_and(|node| node.master.is_none()) {
        let parent = parents(doc);
        let mut pinned = Theme::new();
        for id in
            std::iter::successors(Some(id), |id| parent.get(id).copied()).take(doc.nodes.len())
        {
            for (axis, value) in &doc.nodes[id].design.theme {
                pinned.entry(axis.clone()).or_insert_with(|| value.clone());
            }
        }
        return combinations(doc, &pinned);
    }
    let mut result = Err(format!("There is no layer {id}"));
    visit(doc, &[id.into()], |layer| {
        if layer.node.id == id {
            result = combinations(doc, &layer.pinned);
        }
    })?;
    result
}
