//! What a track can change. Names are the property paths that variables bind to, such as
//! `appearance.adjust.exposure`, and a few of their own for where a layer is.

use super::*;

/// The furthest a key can move or turn a layer, in either direction.
const FAR: AnimatedKind = number(-1_000_000., 1_000_000.);
const LENGTH: AnimatedKind = number(0., 10_000_000.);
const UNIT: AnimatedKind = number(0., 1.);
/// Points of a gradient or mesh, in fractions of the box.
const NEAR: AnimatedKind = number(-10_000., 10_000.);
/// Shares of a path. A closed one can be followed for many rounds.
const ROUNDS: AnimatedKind = number(-1_000., 1_000.);

/// A property that `limits` knows. Files with another one keep the animation as it is.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct Animated(String);

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum AnimatedKind {
    Number {
        min: f32,
        max: f32,
    },
    Color,
    /// The shape of a path layer.
    Path,
    /// A shader setting, which is a number or a color. Its shader says which.
    Setting,
}

const fn number(min: f32, max: f32) -> AnimatedKind {
    AnimatedKind::Number { min, max }
}

impl TryFrom<String> for Animated {
    type Error = String;

    fn try_from(path: String) -> Result<Self, String> {
        if limits(&path.split('.').collect::<Vec<_>>()).is_some() {
            return Ok(Self(path));
        }
        Err(format!(
            "{path} can't be animated. Use x, y, rotation, scale, opacity, width, height, fill, \
             path, along, tilt.x, tilt.y, tilt.distance, draw.start, draw.end, \
             or a property path such as shape.corners.0, stroke.width, fill.stops.0.color or \
             appearance.adjust.exposure"
        ))
    }
}

impl From<Animated> for String {
    fn from(property: Animated) -> Self {
        property.0
    }
}

impl std::fmt::Display for Animated {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

impl Animated {
    pub fn new(path: &str) -> Result<Self, String> {
        path.to_owned().try_into()
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }

    pub fn kind(&self) -> AnimatedKind {
        limits(&self.parts()).unwrap_or(AnimatedKind::Setting)
    }

    /// The smallest and largest number a key can hold. `None` for colors.
    pub fn limits(&self, relative: bool) -> Option<[f32; 2]> {
        match self.kind() {
            // Adding to a share can take it from one end to the other.
            AnimatedKind::Number { min, max } if relative && min >= -1. => {
                Some([min - max, max - min])
            }
            AnimatedKind::Number { min, max } => Some([min, max]),
            AnimatedKind::Setting => Some([-1_000_000., 1_000_000.]),
            AnimatedKind::Color | AnimatedKind::Path => None,
        }
    }

    /// Whether it is the share of a route that the layer has covered.
    pub fn is_along(&self) -> bool {
        self.0 == "along"
    }

    pub(super) fn parts(&self) -> Vec<&str> {
        self.0.split('.').collect()
    }

    /// A number this property can have. Springs swing past their keys. Where a layer is has no
    /// limits.
    pub(super) fn clamp(&self, value: f32) -> f32 {
        match self.kind() {
            AnimatedKind::Number { min, max } if self.kind() != FAR => value.clamp(min, max),
            _ => value,
        }
    }
}

/// Whether a part of a path is a place in a list, written the only way there is.
fn is_index(part: &str, count: usize) -> bool {
    part.parse::<usize>()
        .is_ok_and(|index| index < count && index.to_string() == part)
}

fn limits(parts: &[&str]) -> Option<AnimatedKind> {
    use AnimatedKind::Color;
    Some(match parts {
        ["x" | "y" | "rotation"] => FAR,
        ["scale"] => number(0., 100.),
        ["path"] => AnimatedKind::Path,
        ["along"] => ROUNDS,
        ["tilt", "x" | "y"] => FAR,
        ["tilt", "distance"] => number(1., 1_000_000.),
        ["draw", "start" | "end"] => UNIT,
        ["opacity"] => UNIT,
        ["width" | "height" | "radius"] => LENGTH,
        ["shape", "corners", side] if is_index(side, 4) => LENGTH,
        ["shape", "smoothing"] => UNIT,
        ["fill"] => Color,
        ["fill", "angle"] => FAR,
        ["fill", "center", "x" | "y"] => NEAR,
        ["fill", "radius"] => number(0., 10_000.),
        ["fill", rest @ ..] => return stop(rest),
        ["stroke", "color"] => Color,
        ["stroke", "width"] => LENGTH,
        ["shadow", part @ ("x" | "y" | "blur" | "spread" | "color")] => return shadow(part),
        ["appearance", rest @ ..] => return look(rest),
        _ => return None,
    })
}

fn stop(parts: &[&str]) -> Option<AnimatedKind> {
    match parts {
        ["stops", index, "color"] if is_index(index, 1024) => Some(AnimatedKind::Color),
        ["stops", index, "offset"] if is_index(index, 1024) => Some(UNIT),
        _ => None,
    }
}

fn shadow(part: &str) -> Option<AnimatedKind> {
    Some(match part {
        "x" | "y" | "spread" => FAR,
        "blur" => LENGTH,
        "color" => AnimatedKind::Color,
        "opacity" => UNIT,
        _ => return None,
    })
}

fn look(parts: &[&str]) -> Option<AnimatedKind> {
    use AnimatedKind::Color;
    let grain = number(*TEXTURE_SIZES.start(), *TEXTURE_SIZES.end());
    Some(match parts {
        ["fill" | "shadow", "opacity"] | ["stroke", "base", "opacity"] => UNIT,
        ["stroke", "sides", side] if is_index(side, 4) => LENGTH,
        ["stroke", "dashes", index] if is_index(index, 32) => LENGTH,
        ["stroke", "dash_offset"] => FAR,
        ["stroke", "miter"] => number(1., 1000.),
        ["fills", index, rest @ ..] | ["stroke", "paints", index, rest @ ..]
            if is_index(index, MAX_PAINTS) =>
        {
            return paint(rest);
        }
        ["effects", index, "kind", rest @ ..] if is_index(index, MAX_EFFECTS) => {
            return effect(rest);
        }
        [
            "adjust",
            "exposure" | "contrast" | "highlights" | "shadows" | "warmth" | "saturation",
        ] => number(-1., 1.),
        ["fade" | "motion_blur" | "bevel", "angle"] => FAR,
        ["fade", "start" | "end" | "opacity"] => UNIT,
        ["dissolve", "amount"] => UNIT,
        ["dissolve", "size"] => number(GRAIN[0], GRAIN[1]),
        ["motion_blur", "length"] => LENGTH,
        ["noise", "colors", index] if is_index(index, MAX_NOISE_COLORS) => Color,
        ["noise", "density" | "opacity"] => UNIT,
        ["noise" | "rough_edge", "size"] => grain,
        ["rough_edge", "depth"] => number(0., MAX_ROUGH_DEPTH),
        [
            "outer_glow" | "inner_glow",
            part @ ("blur" | "spread" | "color" | "opacity"),
        ] => return shadow(part),
        ["bevel" | "soft_edge", "depth"] => LENGTH,
        ["bevel", "light"] => UNIT,
        ["bevel", "highlight" | "shade"] => Color,
        ["headroom"] => number(0., MAX_HEADROOM),
        _ => return None,
    })
}

fn paint(parts: &[&str]) -> Option<AnimatedKind> {
    Some(match parts {
        ["opacity"] => UNIT,
        ["source", "color"] => AnimatedKind::Color,
        ["source", "from" | "to" | "side", "x" | "y"] => NEAR,
        ["source", "mesh", "points", index, "color"] if is_index(index, 1024) => {
            AnimatedKind::Color
        }
        ["source", "mesh", "points", index, "position", "x" | "y"] if is_index(index, 1024) => NEAR,
        ["source", "shader", "pen", "uniforms", rest @ ..] => return setting(rest),
        ["source", "model", rest @ ..] => return model(rest),
        ["source", rest @ ..] => return stop(rest),
        _ => return None,
    })
}

/// A view of a 3D model. It can circle the model more than once.
fn model(parts: &[&str]) -> Option<AnimatedKind> {
    Some(match parts {
        ["camera" | "light", "yaw"] => FAR,
        ["camera", "pitch"] => number(-MODEL_PITCH, MODEL_PITCH),
        ["camera", "lens"] => number(*MODEL_LENSES.start(), *MODEL_LENSES.end()),
        ["camera", "distance"] => number(1e-6, MODEL_LENGTH),
        ["camera", "target", "0" | "1" | "2"] => number(-MODEL_LENGTH, MODEL_LENGTH),
        ["light", "pitch"] => number(*MODEL_LIGHT_PITCH.start(), *MODEL_LIGHT_PITCH.end()),
        ["light", "color"] => AnimatedKind::Color,
        ["light", "strength" | "fill"] => number(0., 10.),
        ["camera", "blur" | "focus"] | ["light", "shadow"] => UNIT,
        // By name, which can have dots in it. The order of clips can change.
        ["poses", _, .., "at"] => UNIT,
        _ => return None,
    })
}

fn effect(parts: &[&str]) -> Option<AnimatedKind> {
    Some(match parts {
        ["radius" | "frost" | "depth"] | ["progressive", "start"] => LENGTH,
        ["tint"] => AnimatedKind::Color,
        ["refraction" | "light" | "color_split" | "light_spread"]
        | ["progressive", "from" | "to"] => UNIT,
        ["angle"] | ["progressive", "angle"] => FAR,
        ["pen", "uniforms", rest @ ..] => return setting(rest),
        [part] => return shadow(part),
        _ => return None,
    })
}

/// A setting by its name in the shader. A point has a number for each axis.
fn setting(parts: &[&str]) -> Option<AnimatedKind> {
    let named = |name: &str| {
        !name.is_empty()
            && name.len() <= 128
            && name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
    };
    match parts {
        [name] if named(name) => Some(AnimatedKind::Setting),
        [name, "0" | "1"] if named(name) => Some(FAR),
        _ => None,
    }
}
