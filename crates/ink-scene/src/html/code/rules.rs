//! What an element looks like, as declarations that a stylesheet and Tailwind can both write.

use crate::svg::n;

/// When a declaration applies. A variant that shows under the pointer or while held down becomes
/// `:hover` or `:active`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum State {
    Rest,
    Hover,
    Press,
}

#[derive(Clone, Debug)]
pub enum Utility {
    /// The class Tailwind has for it.
    Named(String),
    /// Written as `[property:value]`.
    Arbitrary,
    /// Too long for a class, such as an embedded image.
    Inline,
}

#[derive(Clone, Debug)]
pub struct Decl {
    pub state: State,
    pub property: String,
    pub value: String,
    pub utility: Utility,
}

impl PartialEq for Decl {
    fn eq(&self, other: &Self) -> bool {
        (self.state, &self.property, &self.value) == (other.state, &other.property, &other.value)
    }
}

impl Decl {
    /// The Tailwind class, without its variant.
    pub fn class(&self) -> Option<String> {
        match &self.utility {
            Utility::Named(class) => Some(class.clone()),
            Utility::Arbitrary => Some(format!("[{}:{}]", self.property, spaced(&self.value))),
            Utility::Inline => None,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum Length {
    Px(f32),
    /// A custom property, such as `--space-md`.
    Var(String),
    /// Any other CSS value, such as `100%`.
    Css(String),
}

impl Length {
    pub fn css(&self) -> String {
        match self {
            Self::Px(value) if value.abs() < 5e-4 => "0".into(),
            Self::Px(value) => format!("{}px", n(*value)),
            Self::Var(property) => format!("var({property})"),
            Self::Css(value) => value.clone(),
        }
    }

    /// A class on Tailwind's spacing scale, where one step is 4 pixels.
    pub fn class(&self, prefix: &str) -> String {
        match self {
            Self::Px(value) => {
                let size = value.abs();
                let sign = if *value < -5e-4 { "-" } else { "" };
                // Half steps and whole ones are on every scale.
                if (size - size.round()).abs() < 1e-3 && size.round() % 2. == 0. {
                    format!("{sign}{prefix}-{}", f64::from(size.round()) / 4.)
                } else if (size - 1.).abs() < 1e-3 {
                    format!("{sign}{prefix}-px")
                } else {
                    format!("{prefix}-[{}px]", n(*value))
                }
            }
            Self::Var(property) => format!("{prefix}-({property})"),
            Self::Css(value) => format!("{prefix}-[{}]", spaced(value)),
        }
    }

    /// The same length with some pixels taken off.
    pub fn less(&self, by: f32) -> Self {
        match self {
            _ if by.abs() < 5e-4 => self.clone(),
            Self::Px(value) => Self::Px(value - by),
            other => Self::Css(format!("calc({} - {}px)", other.css(), n(by))),
        }
    }
}

pub enum Tone {
    Plain(String),
    Var { property: String, opacity: f32 },
}

impl Tone {
    pub fn css(&self) -> String {
        match self {
            Self::Plain(color) => color.clone(),
            Self::Var { property, opacity } if *opacity >= 1. => format!("var({property})"),
            Self::Var { property, opacity } => format!(
                "color-mix(in srgb,var({property}) {}%,transparent)",
                n(opacity * 100.)
            ),
        }
    }

    /// `prefix` is `bg`, `text` or `border`. Variables are colours of the theme.
    pub fn class(&self, prefix: &str) -> String {
        match self {
            Self::Plain(color) => format!("{prefix}-[{color}]"),
            Self::Var { property, opacity } => {
                let name = property.trim_start_matches('-');
                let percent = opacity * 100.;
                if *opacity >= 1. {
                    format!("{prefix}-{name}")
                } else if (percent - percent.round()).abs() < 1e-3 {
                    format!("{prefix}-{name}/{}", percent.round())
                } else {
                    format!("{prefix}-{name}/[{}]", n(*opacity))
                }
            }
        }
    }
}

/// A value inside square brackets, where a space would end the class.
pub fn spaced(value: &str) -> String {
    value.replace('_', "\\_").replace(' ', "_")
}

#[derive(Default)]
pub struct Rules(pub Vec<Decl>);

impl Rules {
    fn put(&mut self, property: &str, value: String, utility: Utility) {
        self.0.retain(|decl| decl.property != property);
        self.0.push(Decl {
            state: State::Rest,
            property: property.into(),
            value,
            utility,
        });
    }

    pub fn has(&self, property: &str) -> bool {
        self.0.iter().any(|decl| decl.property == property)
    }

    /// A keyword that Tailwind has a class for.
    pub fn key(&mut self, property: &str, value: &str, class: &str) {
        self.put(property, value.into(), Utility::Named(class.into()));
    }

    pub fn named(&mut self, property: &str, value: String, class: String) {
        self.put(property, value, Utility::Named(class));
    }

    pub fn raw(&mut self, property: &str, value: String) {
        self.put(property, value, Utility::Arbitrary);
    }

    pub fn inline(&mut self, property: &str, value: String) {
        self.put(property, value, Utility::Inline);
    }

    pub fn length(&mut self, property: &str, prefix: &str, length: &Length) {
        self.put(property, length.css(), Utility::Named(length.class(prefix)));
    }

    pub fn tone(&mut self, property: &str, prefix: &str, tone: &Tone) {
        self.put(property, tone.css(), Utility::Named(tone.class(prefix)));
    }

    /// Declarations written as `a:b;c:d;`.
    pub fn parse(&mut self, css: &str) {
        for part in css.split(';') {
            if let Some((property, value)) = part.split_once(':') {
                self.raw(property.trim(), value.trim().into());
            }
        }
    }

    pub fn extend(&mut self, other: Self) {
        for decl in other.0 {
            self.put(&decl.property, decl.value, decl.utility);
        }
    }
}
