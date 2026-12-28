//! Variables on shader settings: the property behind each control, the rows that show them, and
//! keeping them while shaders move or get new source.

use std::collections::BTreeSet;

use ink_model::{
    Effect, EffectKind, Node, Shader, ShaderValue, Source, is_shader_setting, shader_parts,
    shader_setting_kind,
};
use rune::El;
use serde_json::json;

use super::{
    field::{Field, linked},
    shaders::Target,
    stack::{Spot, Stack, has_base, paints},
};
use crate::{
    design::tokens::{self, Subject},
    state::Ink,
    widgets::word_pair,
};

/// The part of a shader setting that one variable drives.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Setting {
    Number,
    Switch,
    X,
    Y,
}

impl Setting {
    pub fn suffix(self) -> &'static str {
        match self {
            Self::Number | Self::Switch => "",
            Self::X => ".0",
            Self::Y => ".1",
        }
    }
}

/// Where a layer keeps the shader of a paint or an effect.
fn owner(node: &Node, target: Target) -> Option<String> {
    match target {
        Target::Paint(Spot { stack, index }) => {
            let at = index.checked_sub(usize::from(has_base(node, stack)))?;
            let list = match stack {
                Stack::Fill => "fills",
                Stack::Stroke => "stroke.paints",
            };
            Some(format!("appearance.{list}.{at}.source.shader"))
        }
        Target::Effect(index) => {
            let own = usize::from(node.shadow.is_some());
            Some(format!(
                "appearance.effects.{}.kind",
                index.checked_sub(own)?
            ))
        }
    }
}

fn shader(node: &Node, target: Target) -> Option<Shader> {
    match target {
        Target::Paint(spot) => {
            // The box only matters to gradients.
            match paints(node, [1., 1.], spot.stack)
                .into_iter()
                .nth(spot.index)?
                .source
            {
                Source::Shader { shader } => Some(shader),
                _ => None,
            }
        }
        Target::Effect(index) => match node.effect_list().into_iter().nth(index)?.kind {
            EffectKind::Shader(shader) => Some(shader),
            _ => None,
        },
    }
}

/// The property behind a control, by its place among the shader's controls.
pub fn path(node: &Node, target: Target, index: usize, suffix: &str) -> Option<String> {
    let control = shader(node, target)?.controls().into_iter().nth(index)?;
    let owner = owner(node, target)?;
    Some(format!("{owner}.pen.uniforms.{}{suffix}", control.name))
}

fn paths(node: &Node, target: Target, shader: &Shader) -> Vec<String> {
    if node
        .design
        .bindings
        .keys()
        .all(|path| !is_shader_setting(path))
    {
        return vec![];
    }
    let Some(owner) = owner(node, target) else {
        return vec![];
    };
    let parts = shader_parts(shader).into_iter();
    parts.map(|(part, ..)| format!("{owner}.{part}")).collect()
}

pub fn paint_paths(node: &Node, spot: Spot, source: &Source) -> Vec<String> {
    match source {
        Source::Shader { shader } => paths(node, Target::Paint(spot), shader),
        _ => vec![],
    }
}

pub fn effect_paths(node: &Node, index: usize, effect: &Effect) -> Vec<String> {
    match &effect.kind {
        EffectKind::Shader(shader) => paths(node, Target::Effect(index), shader),
        _ => vec![],
    }
}

/// Where a bound property of an entry is once the entry has moved to `now`. Shader settings go by
/// name, because new source can declare them in another order.
pub fn moved<'a>(
    [before, after]: [&Node; 2],
    path: &str,
    part: usize,
    now: &'a [String],
) -> Option<&'a String> {
    let name = |path: &str| {
        let (_, name) = path.split_once(".pen.uniforms.")?;
        is_shader_setting(path).then(|| name.to_owned())
    };
    let Some(wanted) = name(path) else {
        return now.get(part).filter(|next| name(next).is_none());
    };
    let next = now
        .iter()
        .find(|next| name(next).as_ref() == Some(&wanted))?;
    (shader_setting_kind(before, path) == shader_setting_kind(after, next)).then_some(next)
}

/// Names of a shader's settings that follow a variable on any of these layers.
pub fn followed(s: &Ink, target: Target, ids: &[String]) -> BTreeSet<String> {
    let mut out = BTreeSet::new();
    for node in ids.iter().filter_map(|id| s.committed().node(id)) {
        let Some(prefix) = owner(node, target).map(|own| format!("{own}.pen.uniforms.")) else {
            continue;
        };
        for path in node.design.bindings.keys() {
            if let Some(name) = path.strip_prefix(&prefix) {
                let name = name
                    .strip_suffix(".0")
                    .or(name.strip_suffix(".1"))
                    .unwrap_or(name);
                out.insert(name.to_owned());
            }
        }
    }
    out
}

/// Keeps the values of settings that follow variables when a shader gets new source, so that
/// they still do. A setting that is gone or has another type starts over.
pub fn carry(from: &Shader, to: &mut Shader, names: &BTreeSet<String>) {
    if names.is_empty() {
        return;
    }
    let declared = to.controls();
    for control in from
        .controls()
        .into_iter()
        .filter(|c| names.contains(&c.name))
    {
        let same = declared.iter().any(|other| {
            other.name == control.name
                && std::mem::discriminant(&other.value) == std::mem::discriminant(&control.value)
        });
        if !same {
            continue;
        }
        let stored = &from.pen_ref()["uniforms"][&control.name];
        let stored = stored.get("value").unwrap_or(stored);
        let value = if stored.is_null() {
            match control.value {
                ShaderValue::Number { value, .. } => json!(value),
                ShaderValue::Switch(on) => json!(u8::from(on)),
                ShaderValue::Color(color) => json!(color),
                ShaderValue::Point(point) => json!(point),
            }
        } else {
            stored.clone()
        };
        // Written over a clean slot, so it keeps the form the old shader had.
        to.set_uniform(&control.name, json!(null));
        to.set_uniform(&control.name, value);
    }
}

/// A setting's row with its control, or with the variable it follows.
pub fn control(
    s: &Ink,
    layer: &mut Vec<El>,
    line: El,
    field: Field,
    plain: impl FnOnce(El) -> El,
) -> El {
    let subject = Subject::Look(field);
    let bound = tokens::is_bound(s, subject);
    let control = tokens::control(s, layer, subject, "", |_, link| plain(link));
    let control = if bound { control.w(122.) } else { control };
    line.child(control.shrink_by(0.))
}

/// Both coordinates of a point.
pub fn coordinates(s: &Ink, layer: &mut Vec<El>, target: Target, index: usize) -> El {
    let mut axis = |setting, label, help| {
        linked(
            s,
            layer,
            Field::Setting(target, index, setting),
            label,
            help,
        )
    };
    let x = axis(
        Setting::X,
        "X",
        "Distance from the left, where 1 is the whole width",
    );
    let y = axis(
        Setting::Y,
        "Y",
        "Distance from the bottom, where 1 is the whole height",
    );
    word_pair(x, y)
}

fn value(shader: &Shader, index: usize) -> Option<(String, ShaderValue)> {
    let control = shader.controls().into_iter().nth(index)?;
    Some((control.name, control.value))
}

pub fn read(shader: &Shader, index: usize, setting: Setting) -> Option<f32> {
    match (value(shader, index)?.1, setting) {
        (ShaderValue::Number { value, .. }, Setting::Number) => Some(value),
        (ShaderValue::Point([x, _]), Setting::X) => Some(x),
        (ShaderValue::Point([_, y]), Setting::Y) => Some(y),
        _ => None,
    }
}

pub fn write(shader: &mut Shader, index: usize, setting: Setting, to: f32) -> bool {
    let Some((name, now)) = value(shader, index) else {
        return false;
    };
    let next = match (now, setting) {
        (ShaderValue::Number { .. }, Setting::Number) => json!(to),
        (ShaderValue::Point([_, y]), Setting::X) => json!([to, y]),
        (ShaderValue::Point([x, _]), Setting::Y) => json!([x, to]),
        _ => return false,
    };
    shader.set_uniform(&name, next)
}
