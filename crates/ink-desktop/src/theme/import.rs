//! Reads T3 Code theme files (`ThemeFile` version 1). Only colours are used.

use std::fmt;

use rune::Color;
use serde_json::{Map, Value, json};

use super::{
    css,
    roles::{Role, Roles},
};

/// T3 allows 100,000 characters of CSS, which Ink skips, so a real theme fits well inside this.
pub const MAX_THEME_BYTES: usize = 1024 * 1024;
const MAX_NAME: usize = 48;

/// A theme read from a file. It has colours for dark, light or both.
#[derive(Clone, Debug, PartialEq)]
pub struct Imported {
    name: String,
    dark: Option<Roles>,
    light: Option<Roles>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum ThemeError {
    TooLarge,
    NotJson,
    Version,
    Name,
    Appearance,
    NoColors,
    Color { role: String, value: String },
}

impl fmt::Display for ThemeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::TooLarge => "The theme file is larger than 1 MB",
            Self::NotJson => "The file isn’t a JSON theme",
            Self::Version => "Only version 1 theme files are supported",
            Self::Name => "The theme needs a name of 48 characters or fewer",
            Self::Appearance => "The theme’s appearance must be light or dark",
            Self::NoColors => "The theme has no colours Ink can use",
            Self::Color { role, value } => {
                return write!(f, "The colour for {role} can’t be read: {value}");
            }
        })
    }
}

impl std::error::Error for ThemeError {}

impl Imported {
    pub fn parse(text: &str) -> Result<Self, ThemeError> {
        if text.len() > MAX_THEME_BYTES {
            return Err(ThemeError::TooLarge);
        }
        let text = text.trim_start_matches('\u{feff}');
        let file: Value = serde_json::from_str(text).map_err(|_| ThemeError::NotJson)?;
        let file = file.as_object().ok_or(ThemeError::NotJson)?;
        if file.get("version").and_then(Value::as_f64) != Some(1.) {
            return Err(ThemeError::Version);
        }
        let name = file
            .get("name")
            .and_then(Value::as_str)
            .unwrap_or("")
            .trim();
        if name.is_empty() || name.chars().count() > MAX_NAME || name.chars().any(char::is_control)
        {
            return Err(ThemeError::Name);
        }
        let (base, other) = match file.get("appearance").and_then(Value::as_str) {
            Some("dark") => ("dark", "light"),
            Some("light") => ("light", "dark"),
            _ => return Err(ThemeError::Appearance),
        };

        let mut colors = roles(file.get("colors"))?;
        // T3 also takes these two outside `colors`, as the start of a derived palette.
        for role in [Role::Canvas, Role::Accent] {
            if colors.get(role).is_none()
                && let Some(value) = file.get(role.name())
            {
                colors.set(role, color(role, value)?);
            }
        }
        if colors.is_empty() {
            return Err(ThemeError::NoColors);
        }
        let variant = file
            .get("variants")
            .and_then(|variants| variants.get(other));
        let variant = Some(roles(variant)?).filter(|roles| !roles.is_empty());
        let (dark, light) = if base == "dark" {
            (Some(colors), variant)
        } else {
            (variant, Some(colors))
        };
        Ok(Self {
            name: name.into(),
            dark,
            light,
        })
    }

    pub fn name(&self) -> &str {
        &self.name
    }

    /// Whether the theme has colours for this appearance.
    pub fn has(&self, dark: bool) -> bool {
        self.roles(dark).is_some()
    }

    pub(super) fn roles(&self, dark: bool) -> Option<&Roles> {
        if dark { &self.dark } else { &self.light }.as_ref()
    }

    /// The theme as a T3 file with only the colours Ink uses. `parse` reads it back.
    pub fn to_json(&self) -> String {
        let base = if self.has(true) { "dark" } else { "light" };
        let mut file = json!({
            "version": 1,
            "name": self.name,
            "appearance": base,
            "colors": write(self.roles(base == "dark")),
        });
        if self.has(true) && self.has(false) {
            file["variants"] = json!({ "light": write(self.roles(false)) });
        }
        file.to_string()
    }
}

fn roles(colors: Option<&Value>) -> Result<Roles, ThemeError> {
    let mut out = Roles::default();
    let Some(colors) = colors.and_then(Value::as_object) else {
        return Ok(out);
    };
    for role in Role::ALL {
        if let Some(value) = colors.get(role.name()) {
            out.set(*role, color(*role, value)?);
        }
    }
    Ok(out)
}

fn color(role: Role, value: &Value) -> Result<Color, ThemeError> {
    value.as_str().and_then(css::parse).ok_or_else(|| {
        let text = value
            .as_str()
            .map_or_else(|| value.to_string(), str::to_owned);
        ThemeError::Color {
            role: role.name().into(),
            value: text.chars().take(MAX_NAME).collect(),
        }
    })
}

fn write(roles: Option<&Roles>) -> Value {
    let colors: Map<_, _> = Role::ALL
        .iter()
        .filter_map(|role| {
            let code = roles?.get(*role)?.hex();
            let code = code
                .strip_suffix("ff")
                .filter(|c| c.len() == 7)
                .unwrap_or(&code);
            Some((role.name().to_owned(), code.into()))
        })
        .collect();
    Value::Object(colors)
}
