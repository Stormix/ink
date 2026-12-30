use super::{MAX_SHADER_BYTES, Shader, parse_color};
use serde_json::{Value, json};
use std::sync::Arc;

#[derive(Clone, Debug)]
pub struct ShaderControl {
    pub name: String,
    pub label: String,
    pub value: ShaderValue,
}

#[derive(Clone, Debug)]
pub enum ShaderValue {
    Number {
        value: f32,
        min: f32,
        max: f32,
        step: f32,
    },
    Switch(bool),
    Color(String),
    Point([f32; 2]),
}

fn annotation<'a>(comment: &'a str, tag: &str) -> Option<&'a str> {
    comment.split('@').skip(1).find_map(|field| {
        let field = field.trim_end_matches([' ', '*', '\n', '\r', '\t']);
        let (key, value) = field.split_once(char::is_whitespace).unwrap_or((field, ""));
        (key == tag).then(|| value.trim())
    })
}

fn number(raw: &Value) -> Option<f32> {
    Some(raw.as_f64()? as f32).filter(|n| n.is_finite())
}

fn value(ty: &str, comment: &str, uniform: &Value) -> Option<ShaderValue> {
    let raw = uniform.get("value").unwrap_or(uniform);
    let default = annotation(comment, "default").unwrap_or_default();
    let setting = |key| {
        uniform.get(key).and_then(number).or_else(|| {
            annotation(comment, key)?
                .parse::<f32>()
                .ok()
                .filter(|v| v.is_finite())
        })
    };
    let flag = ty == "bool"
        || raw.is_boolean()
        || matches!(
            annotation(comment, "type"),
            Some("bool" | "boolean" | "toggle" | "switch")
        );
    if flag {
        return Some(ShaderValue::Switch(
            raw.as_bool()
                .or_else(|| number(raw).map(|v| v != 0.))
                .unwrap_or(matches!(default, "true" | "1" | "1.0")),
        ));
    }
    let mut defaults = default
        .split(',')
        .map(|s| s.trim().parse::<f32>().ok().filter(|x| x.is_finite()));
    match ty {
        "float" | "int" => {
            let value = number(raw)
                .or_else(|| defaults.next().flatten())
                .unwrap_or_default();
            let min = setting("min").unwrap_or(if value < 0. {
                -value.abs().max(1.).ceil()
            } else {
                0.
            });
            let max = setting("max").unwrap_or(if value.abs() > 1. {
                value.abs().ceil() * 2.
            } else {
                1.
            });
            if min >= max || !(max - min).is_finite() {
                return None;
            }
            let step = setting("step")
                .filter(|s| *s > 0.)
                .unwrap_or(if ty == "int" { 1. } else { (max - min) / 100. });
            Some(ShaderValue::Number {
                value,
                min,
                max,
                step,
            })
        }
        "vec2" => Some(ShaderValue::Point(std::array::from_fn(|i| {
            number(&raw[i])
                .or_else(|| defaults.next().flatten())
                .unwrap_or(0.5)
        }))),
        "vec3" | "vec4" => {
            let color = if let Some(color) =
                raw.as_str().or_else(|| raw.is_null().then_some(default))
                && let Some(color) = parse_color(color)
            {
                color
            } else {
                let mut color = String::from("#");
                for i in 0..if ty == "vec3" { 3 } else { 4 } {
                    let lane = number(&raw[i])
                        .or_else(|| defaults.next().flatten())
                        .unwrap_or(1.);
                    color.push_str(&format!(
                        "{:02X}",
                        (lane.clamp(0., 1.) * 255.).round() as u8
                    ));
                }
                color
            };
            Some(ShaderValue::Color(color))
        }
        _ => None,
    }
}

impl Shader {
    /// Seed controls only on paste. Imported shaders must preserve omitted defaults.
    pub fn from_glsl(code: &str) -> Self {
        let mut shader = Self::from_pen(json!({"type":"shader","code":code}));
        for control in shader.controls() {
            let value = match control.value {
                ShaderValue::Number { value, .. } => json!(value),
                ShaderValue::Color(color) => json!(color),
                ShaderValue::Point(point) => json!(point),
                ShaderValue::Switch(on) => json!(u8::from(on)),
            };
            shader.set_uniform(&control.name, value);
        }
        shader
    }

    pub fn controls(&self) -> Vec<ShaderControl> {
        let pen = self.pen_ref();
        let Some(code) = pen["code"]
            .as_str()
            .or(self.linked_code.as_deref())
            .filter(|s| s.len() <= MAX_SHADER_BYTES)
        else {
            return vec![];
        };
        let mut controls = Vec::new();
        let mut decl = String::new();
        let mut comment = "";
        let mut rest = code;
        while !rest.is_empty() && controls.len() < 64 {
            rest = rest.trim_start();
            if rest.starts_with("//") || rest.starts_with('#') {
                rest = rest.split_once('\n').map_or("", |(_, tail)| tail);
            } else if let Some(block) = rest.strip_prefix("/*") {
                let Some((note, tail)) = block.split_once("*/") else {
                    break;
                };
                comment = note;
                rest = tail;
            } else if let Some(tail) = rest.strip_prefix('}') {
                comment = "";
                decl.clear();
                rest = tail;
            } else if rest.starts_with(';') {
                let mut words = decl.split_ascii_whitespace();
                if words.next() == Some("uniform") {
                    let mut ty = words.next();
                    if matches!(ty, Some("highp" | "mediump" | "lowp")) {
                        ty = words.next();
                    }
                    if let (Some(ty), Some(name), None) = (ty, words.next(), words.next())
                        && !matches!(
                            name,
                            "uResolution"
                                | "iResolution"
                                | "uTime"
                                | "iTime"
                                | "uPointer"
                                | "iMouse"
                                | "uEdge"
                        )
                        && ![
                            "resolution",
                            "time",
                            "mouse",
                            "sdf",
                            "background",
                            "content",
                            "backdrop",
                        ]
                        .iter()
                        .any(|key| annotation(comment, key).is_some())
                        && let Some(value) = value(ty, comment, &pen["uniforms"][name])
                    {
                        let label = annotation(comment, "label")
                            .unwrap_or_else(|| name.strip_prefix("u_").unwrap_or(name));
                        controls.push(ShaderControl {
                            name: name.into(),
                            label: label.replace('_', " "),
                            value,
                        });
                    }
                }
                comment = "";
                decl.clear();
                rest = &rest[1..];
            } else {
                let len = rest
                    .find(|c: char| c.is_whitespace() || matches!(c, ';' | '/' | '}'))
                    .filter(|n| *n > 0)
                    .unwrap_or_else(|| if rest.starts_with('/') { 1 } else { rest.len() });
                decl.push_str(&rest[..len]);
                decl.push(' ');
                rest = &rest[len..];
            }
        }
        controls
    }

    pub fn set_mask(&mut self, mask: Option<String>) {
        self.mask = mask;
        if let Some(pen) = Arc::make_mut(&mut self.pen).as_object_mut() {
            for field in ["mask", "maskMode", "maskType"] {
                pen.remove(field);
            }
        }
    }

    pub fn set_channel(&mut self, index: usize, id: String) -> bool {
        if index >= super::MAX_SHADER_IMAGES {
            return false;
        }
        let pen = Arc::make_mut(&mut self.pen);
        if !self.image_uniforms.is_empty() {
            let Some(name) = self.image_uniforms.get(index) else {
                return false;
            };
            pen["uniforms"][name] = Value::String(String::new());
        } else if let Some(slot) = pen.get_mut("images").and_then(|a| a.get_mut(index)) {
            if slot.is_object() {
                slot["url"] = Value::String(String::new());
            } else {
                *slot = Value::Null;
            }
        }
        if self.images.len() <= index {
            self.images.resize(index + 1, None);
        }
        self.images[index] = Some(id);
        true
    }

    pub fn set_uniform(&mut self, name: &str, value: Value) -> bool {
        if !self.pen["uniforms"].is_null() && !self.pen["uniforms"].is_object() {
            return false;
        }
        let slot = &mut Arc::make_mut(&mut self.pen)["uniforms"][name];
        let slot = if slot.get("value").is_some() {
            &mut slot["value"]
        } else {
            slot
        };
        *slot = if let (Some(color), Some(lanes)) = (value.as_str(), slot.as_array())
            && matches!(lanes.len(), 3 | 4)
            && color.starts_with('#')
            && color.is_ascii()
            && matches!(color.len(), 7 | 9)
        {
            json!(
                (0..lanes.len())
                    .map(|i| color
                        .get(1 + i * 2..3 + i * 2)
                        .and_then(|s| u8::from_str_radix(s, 16).ok())
                        .unwrap_or(255) as f64
                        / 255.)
                    .collect::<Vec<_>>()
            )
        } else if slot.is_boolean() && value.is_number() {
            json!(value.as_f64() != Some(0.))
        } else {
            value
        };
        true
    }
}
