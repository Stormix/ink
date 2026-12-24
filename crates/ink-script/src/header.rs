//! The comment at the top of a script. It is read as text, so listing inputs never runs code.

use std::collections::BTreeMap;

use serde_json::{Value, json};

use crate::ScriptError;

#[derive(Clone, Debug, PartialEq)]
pub struct Header {
    pub name: Option<String>,
    pub description: String,
    /// Size of a new frame for the layers the script returns.
    pub size: [f32; 2],
    pub inputs: Vec<Input>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Input {
    pub name: String,
    pub kind: InputKind,
    pub default: Value,
}

#[derive(Clone, Debug, PartialEq)]
pub enum InputKind {
    Number { min: f64, max: f64, step: f64 },
    String,
    Boolean,
    Color,
    Enum(Vec<String>),
    /// The id of a component, or an empty string.
    Ref,
}

impl Default for Header {
    fn default() -> Self {
        Self {
            name: None,
            description: String::new(),
            size: [400., 300.],
            inputs: vec![],
        }
    }
}

impl Header {
    pub fn parse(source: &str) -> Result<Self, ScriptError> {
        let mut header = Self::default();
        let start = source.trim_start_matches('\u{feff}').trim_start();
        let Some(comment) = start
            .strip_prefix("/**")
            .and_then(|rest| rest.split_once("*/"))
            .map(|(comment, _)| comment)
        else {
            return Ok(header);
        };
        let first = source[..source.len() - start.len()].matches('\n').count() + 1;
        for (index, line) in comment.lines().enumerate() {
            let fail = |message: String| ScriptError {
                message,
                line: Some((first + index) as u32),
                logs: vec![],
            };
            let line = line.trim().trim_start_matches('*').trim();
            let Some((tag, rest)) = line
                .strip_prefix('@')
                .map(|line| line.split_once(char::is_whitespace).unwrap_or((line, "")))
            else {
                continue;
            };
            let rest = rest.trim();
            match tag {
                "name" => header.name = Some(rest.chars().take(80).collect()),
                "description" => header.description = rest.chars().take(400).collect(),
                "size" => {
                    let size = rest.split_once('x').and_then(|(width, height)| {
                        let side = |text: &str| {
                            let side: f32 = text.trim().parse().ok()?;
                            (1.0..=100_000.).contains(&side).then_some(side)
                        };
                        Some([side(width)?, side(height)?])
                    });
                    header.size =
                        size.ok_or_else(|| fail("Write the size as @size 400x300".into()))?;
                }
                "input" => {
                    let input = Input::parse(rest).map_err(&fail)?;
                    if header.inputs.iter().any(|other| other.name == input.name) {
                        return Err(fail(format!("The input {} is declared twice", input.name)));
                    }
                    if header.inputs.len() == 64 {
                        return Err(fail("A script can have up to 64 inputs".into()));
                    }
                    header.inputs.push(input);
                }
                _ => {}
            }
        }
        Ok(header)
    }

    /// Checks values against the declared inputs and fills in defaults.
    pub fn resolve(
        &self,
        values: &BTreeMap<String, Value>,
    ) -> Result<BTreeMap<String, Value>, ScriptError> {
        if let Some(name) = values
            .keys()
            .find(|name| self.inputs.iter().all(|input| input.name != **name))
        {
            return Err(ScriptError::new(format!("The script has no input {name}")));
        }
        self.inputs
            .iter()
            .map(|input| {
                let value = match values.get(&input.name) {
                    Some(value) => input
                        .kind
                        .accept(value)
                        .map_err(|m| ScriptError::new(format!("{}: {m}", input.name)))?,
                    None => input.default.clone(),
                };
                Ok((input.name.clone(), value))
            })
            .collect()
    }
}

impl Input {
    /// Reads `name: type(arguments) = default`.
    fn parse(text: &str) -> Result<Self, String> {
        let usage = || format!("Write an input as @input name: type = default, not “{text}”");
        let (name, rest) = text.split_once(':').ok_or_else(usage)?;
        let name = name.trim();
        let identifier = !name.is_empty()
            && !name.starts_with(|c: char| c.is_ascii_digit())
            && name
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '$');
        if !identifier || name == "__proto__" {
            return Err(format!("“{name}” cannot be used as an input name"));
        }
        let rest = rest.trim();
        let end = rest
            .find(|c: char| !c.is_ascii_alphanumeric())
            .unwrap_or(rest.len());
        let (kind, rest) = rest.split_at(end);
        let rest = rest.trim_start();
        let (arguments, rest) = match rest.strip_prefix('(') {
            Some(inner) => {
                let end = closing(inner).ok_or_else(usage)?;
                (split(&inner[..end]), &inner[end + 1..])
            }
            None => (vec![], rest),
        };
        let kind = InputKind::parse(kind, &arguments)?;
        let rest = rest.trim();
        let default = match rest.strip_prefix('=') {
            Some(value) => {
                let value = value.trim();
                let value = serde_json::from_str(value).unwrap_or_else(|_| json!(value));
                kind.accept(&value).map_err(|m| format!("{name}: {m}"))?
            }
            None if rest.is_empty() => kind.empty(),
            None => return Err(usage()),
        };
        Ok(Self {
            name: name.into(),
            kind,
            default,
        })
    }

    /// The name as a label: `barColor` becomes `Bar color`.
    pub fn label(&self) -> String {
        let mut label = String::new();
        for c in self.name.chars() {
            if label.is_empty() {
                label.extend(c.to_uppercase());
            } else if c == '_' {
                label.push(' ');
            } else if c.is_ascii_uppercase() {
                label.push(' ');
                label.push(c.to_ascii_lowercase());
            } else {
                label.push(c);
            }
        }
        label
    }
}

/// Where the bracket that is already open closes, ignoring quoted text.
fn closing(text: &str) -> Option<usize> {
    let mut quoted = false;
    text.char_indices().find_map(|(index, c)| {
        quoted ^= c == '"';
        (c == ')' && !quoted).then_some(index)
    })
}

fn split(text: &str) -> Vec<&str> {
    let mut quoted = false;
    text.split(|c| {
        quoted ^= c == '"';
        c == ',' && !quoted
    })
    .map(str::trim)
    .filter(|part| !part.is_empty())
    .collect()
}

impl InputKind {
    fn parse(kind: &str, arguments: &[&str]) -> Result<Self, String> {
        Ok(match kind {
            "number" => {
                let (mut min, mut max, mut step) = (-1e6, 1e6, 1.);
                for argument in arguments {
                    let (key, value) = argument
                        .split_once('=')
                        .ok_or("number takes min=, max= and step=")?;
                    let value: f64 = value
                        .trim()
                        .parse()
                        .ok()
                        .filter(|value: &f64| value.is_finite())
                        .ok_or_else(|| format!("{} needs a number", key.trim()))?;
                    match key.trim() {
                        "min" => min = value,
                        "max" => max = value,
                        "step" if value > 0. => step = value,
                        _ => return Err("number takes min=, max= and a positive step=".into()),
                    }
                }
                if min > max {
                    return Err("min is larger than max".into());
                }
                Self::Number { min, max, step }
            }
            "string" => Self::String,
            "boolean" => Self::Boolean,
            "color" => Self::Color,
            "ref" => Self::Ref,
            "enum" => {
                let options: Vec<String> = arguments
                    .iter()
                    .map(|option| serde_json::from_str(option))
                    .collect::<Result<_, _>>()
                    .map_err(|_| "Quote each enum option")?;
                if options.is_empty() {
                    return Err("enum needs at least one option".into());
                }
                Self::Enum(options)
            }
            _ => {
                return Err(format!(
                    "“{kind}” is not an input type. Use number, string, boolean, color, enum or ref"
                ));
            }
        })
    }

    fn empty(&self) -> Value {
        match self {
            Self::Number { min, max, .. } => json!(0f64.clamp(*min, *max)),
            Self::String | Self::Ref => json!(""),
            Self::Boolean => json!(false),
            Self::Color => json!("#000000"),
            Self::Enum(options) => json!(options[0]),
        }
    }

    /// The value as the script will see it. Numbers are kept within their limits.
    pub fn accept(&self, value: &Value) -> Result<Value, String> {
        match self {
            Self::Number { min, max, .. } => value
                .as_f64()
                .map(|number| json!(number.clamp(*min, *max)))
                .ok_or_else(|| "expected a number".into()),
            Self::String | Self::Ref => match value {
                Value::String(_) => Ok(value.clone()),
                Value::Number(_) | Value::Bool(_) => Ok(json!(value.to_string())),
                _ => Err("expected text".into()),
            },
            Self::Boolean => value
                .is_boolean()
                .then(|| value.clone())
                .ok_or_else(|| "expected true or false".into()),
            Self::Color => value
                .as_str()
                .and_then(color)
                .map(Value::String)
                .ok_or_else(|| "expected a colour such as #3B82F6".into()),
            Self::Enum(options) => options
                .iter()
                .any(|option| value == option.as_str())
                .then(|| value.clone())
                .ok_or_else(|| format!("expected one of {}", options.join(", "))),
        }
    }
}

fn color(text: &str) -> Option<String> {
    let digits = text.trim().trim_start_matches('#');
    if !digits.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    let digits: String = match digits.len() {
        3 | 4 => digits.chars().flat_map(|c| [c, c]).collect(),
        6 | 8 => digits.into(),
        _ => return None,
    };
    Some(format!("#{}", digits.to_uppercase()))
}
