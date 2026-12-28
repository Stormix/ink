//! Variables behind shader settings, such as
//! `appearance.fills.0.source.shader.pen.uniforms.tint`. A coordinate ends in `.0` or `.1`.
//!
//! What a setting accepts depends on the shader's source, so these paths need the layer.

use super::*;
use serde_json::json;

const SETTINGS: &str = "pen.uniforms.";

/// A property path taken apart.
#[derive(Clone, Copy)]
pub(crate) struct Setting<'a> {
    /// The path of the shader itself.
    owner: &'a str,
    name: &'a str,
    lane: Option<usize>,
}

impl<'a> Setting<'a> {
    pub(crate) fn parse(path: &'a str) -> Option<Self> {
        let (owner, rest) = path
            .strip_prefix("appearance.")
            .and_then(|_| path.split_once(".pen.uniforms."))?;
        let (name, lane) = split_lane(rest);
        Some(Self { owner, name, lane })
    }

    fn shader(self, node: &Node) -> Option<&Shader> {
        let look = &node.appearance;
        let (list, index) = place(self.owner)?;
        let paints = match list {
            List::Effects => {
                return match &look.effects.get(index)?.kind {
                    EffectKind::Shader(shader) => Some(shader),
                    _ => None,
                };
            }
            List::Fills => &look.fills,
            List::Strokes => &look.stroke.paints,
        };
        match &paints.get(index)?.source {
            Source::Shader { shader } => Some(shader),
            _ => None,
        }
    }

    fn shader_mut(self, node: &mut Node) -> Option<&mut Shader> {
        let look = &mut node.appearance;
        let (list, index) = place(self.owner)?;
        let paints = match list {
            List::Effects => {
                return match &mut look.effects.get_mut(index)?.kind {
                    EffectKind::Shader(shader) => Some(shader),
                    _ => None,
                };
            }
            List::Fills => &mut look.fills,
            List::Strokes => &mut look.stroke.paints,
        };
        match &mut paints.get_mut(index)?.source {
            Source::Shader { shader } => Some(shader),
            _ => None,
        }
    }

    /// The value stored in a serialized layer, without the settings Pen can keep around it.
    pub(crate) fn peek(self, node: &Value) -> Option<Value> {
        let owner = self
            .owner
            .split('.')
            .try_fold(node, |value, key| match value {
                Value::Array(items) => items.get(key.parse::<usize>().ok()?),
                _ => value.get(key),
            })?;
        let raw = stored(owner.get("pen")?, self.name)?;
        match self.lane {
            Some(lane) => raw.get(lane).cloned(),
            None => Some(raw.clone()),
        }
    }
}

enum List {
    Fills,
    Strokes,
    Effects,
}

fn place(owner: &str) -> Option<(List, usize)> {
    let rest = owner.strip_prefix("appearance.")?;
    let (list, rest, end) = if let Some(rest) = rest.strip_prefix("fills.") {
        (List::Fills, rest, ".source.shader")
    } else if let Some(rest) = rest.strip_prefix("stroke.paints.") {
        (List::Strokes, rest, ".source.shader")
    } else {
        (List::Effects, rest.strip_prefix("effects.")?, ".kind")
    };
    Some((list, rest.strip_suffix(end)?.parse().ok()?))
}

fn split_lane(rest: &str) -> (&str, Option<usize>) {
    match rest.rsplit_once('.') {
        Some((name, "0")) => (name, Some(0)),
        Some((name, "1")) => (name, Some(1)),
        _ => (rest, None),
    }
}

fn stored<'a>(pen: &'a Value, name: &str) -> Option<&'a Value> {
    let raw = pen.get("uniforms")?.get(name)?;
    Some(raw.get("value").unwrap_or(raw))
}

/// The value of a control as a variable would hold it. A point has one for each coordinate.
fn term(value: &ShaderValue, lane: Option<usize>) -> Option<Term> {
    Some(match (value, lane) {
        (ShaderValue::Number { value, .. }, None) => Term::Number(*value),
        (ShaderValue::Switch(on), None) => Term::Boolean(*on),
        (ShaderValue::Color(color), None) => Term::Text(color.clone()),
        (ShaderValue::Point(point), Some(lane)) => Term::Number(*point.get(lane)?),
        _ => return None,
    })
}

fn kind(term: &Term) -> VariableKind {
    match term {
        Term::Number(_) => VariableKind::Number,
        Term::Boolean(_) => VariableKind::Boolean,
        Term::Text(_) | Term::Alias(_) => VariableKind::Color,
    }
}

/// Whether a path names a setting of a shader.
pub fn is_shader_setting(path: &str) -> bool {
    Setting::parse(path).is_some()
}

/// The value a shader setting has, or `None` when the layer has no such setting.
pub fn shader_setting(node: &Node, path: &str) -> Option<Term> {
    let setting = Setting::parse(path)?;
    let shader = setting.shader(node)?;
    setting_in(shader, setting.name, setting.lane)
}

fn setting_in(shader: &Shader, name: &str, lane: Option<usize>) -> Option<Term> {
    let control = shader.controls().into_iter().find(|c| c.name == name)?;
    term(&control.value, lane)
}

/// The type of variable a shader setting of this layer takes.
pub fn shader_setting_kind(node: &Node, path: &str) -> Option<VariableKind> {
    shader_setting(node, path).as_ref().map(kind)
}

/// The same for a part of an effect in a style, such as `pen.uniforms.tint`.
pub(super) fn part_kind(shader: &Shader, part: &str) -> Option<VariableKind> {
    let (name, lane) = split_lane(part.strip_prefix(SETTINGS)?);
    setting_in(shader, name, lane).as_ref().map(kind)
}

/// The settings of a shader that can follow a variable: the part, a label and the type. Put the
/// shader's own path before the part.
pub fn shader_parts(shader: &Shader) -> Vec<(String, String, VariableKind)> {
    let mut out = Vec::new();
    for control in shader.controls() {
        let lanes: &[(Option<usize>, &str)] = match control.value {
            ShaderValue::Point(_) => &[(Some(0), " x"), (Some(1), " y")],
            _ => &[(None, "")],
        };
        for (lane, suffix) in lanes {
            let Some(term) = term(&control.value, *lane) else {
                continue;
            };
            let part = match lane {
                Some(lane) => format!("{SETTINGS}{}.{lane}", control.name),
                None => format!("{SETTINGS}{}", control.name),
            };
            out.push((part, format!("{}{suffix}", control.label), kind(&term)));
        }
    }
    out
}

pub(super) fn offered(node: &Node) -> Vec<Bindable> {
    let look = &node.appearance;
    let paint = |list: &str, index: usize, paint: &Paint| match &paint.source {
        Source::Shader { shader } => Some((
            format!("appearance.{list}.{index}.source.shader"),
            shader.clone(),
        )),
        _ => None,
    };
    let fills = look.fills.iter().enumerate();
    let fills = fills.filter_map(|(index, own)| paint("fills", index, own));
    let strokes = look.stroke.paints.iter().enumerate();
    let strokes = strokes.filter_map(|(index, own)| paint("stroke.paints", index, own));
    let effects = look.effects.iter().enumerate();
    let effects = effects.filter_map(|(index, own)| match &own.kind {
        EffectKind::Shader(shader) => {
            Some((format!("appearance.effects.{index}.kind"), shader.clone()))
        }
        _ => None,
    });
    fills
        .chain(strokes)
        .chain(effects)
        .flat_map(|(owner, shader)| {
            let parts = shader_parts(&shader).into_iter();
            parts.map(move |(part, label, kind)| Bindable {
                path: format!("{owner}.{part}"),
                label: format!("Shader: {label}"),
                kind,
            })
        })
        .collect()
}

/// Writes resolved variables into shader settings, reading each shader's source once. A setting
/// that is gone or has another type now is left alone, like a property whose owner is absent.
pub(super) fn write<'a>(
    node: &mut Node,
    values: impl IntoIterator<Item = (Setting<'a>, &'a Term)>,
) {
    let mut read: Option<(&str, Vec<ShaderControl>)> = None;
    for (setting, value) in values {
        let Some(shader) = setting.shader_mut(node) else {
            continue;
        };
        if read
            .as_ref()
            .is_none_or(|(owner, _)| *owner != setting.owner)
        {
            read = Some((setting.owner, shader.controls()));
        }
        let controls = read.iter_mut().flat_map(|(_, controls)| controls);
        let Some(control) = controls.into_iter().find(|c| c.name == setting.name) else {
            continue;
        };
        let Some(now) = term(&control.value, setting.lane) else {
            continue;
        };
        if !value.suits(kind(&now)) {
            continue;
        }
        // Writing copies the whole Pen object, so leave one that already has the value.
        if now == *value && stored(shader.pen_ref(), setting.name).is_some() {
            continue;
        }
        let next = match (&mut control.value, value) {
            (ShaderValue::Point(point), Term::Number(value)) => {
                point[setting.lane.unwrap_or_default()] = *value;
                json!(point)
            }
            (_, Term::Boolean(on)) => json!(u8::from(*on)),
            (_, value) => json!(value),
        };
        shader.set_uniform(setting.name, next);
    }
}

/// Why a shader setting does not follow its variable, if it doesn't.
pub(super) fn problem(node: &Node, path: &str, variable: &Variable) -> Option<String> {
    let setting = Setting::parse(path)?;
    match shader_setting_kind(node, path) {
        None => Some(format!(
            "The shader has no setting {} for its variable",
            setting.name
        )),
        Some(kind) if kind != variable.kind => Some(format!(
            "The variable of shader setting {} has another type",
            setting.name
        )),
        Some(_) => None,
    }
}
