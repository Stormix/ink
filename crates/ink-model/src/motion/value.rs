//! What a key holds, and what is between two of them.

use super::*;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(try_from = "Written", into = "Written")]
pub enum KeyValue {
    Number(f32),
    /// `#RRGGBB` or `#RRGGBBAA`, in the layer's own color space.
    Color(String),
    /// The shape of a path layer, in the space of its own path.
    Path(Outline),
}

#[derive(Serialize, Deserialize)]
#[serde(untagged, expecting = "a key needs a number, a color or SVG path data")]
enum Written {
    Number(f32),
    Color(String),
}

impl TryFrom<Written> for KeyValue {
    type Error = String;

    fn try_from(value: Written) -> Result<Self, String> {
        match value {
            Written::Number(number) => Ok(Self::Number(number)),
            Written::Color(text) if Outline::is_written(&text) => {
                Outline::try_from(text).map(Self::Path)
            }
            Written::Color(text) => parse_color(&text)
                .map(Self::Color)
                .ok_or_else(|| format!("{text} is not a color")),
        }
    }
}

impl From<KeyValue> for Written {
    fn from(value: KeyValue) -> Self {
        match value {
            KeyValue::Number(number) => Self::Number(number),
            KeyValue::Color(color) => Self::Color(color),
            KeyValue::Path(outline) => Self::Color(outline.into()),
        }
    }
}

impl From<f32> for KeyValue {
    fn from(number: f32) -> Self {
        Self::Number(number)
    }
}

impl KeyValue {
    pub fn number(&self) -> Option<f32> {
        match self {
            Self::Number(number) => Some(*number),
            Self::Color(_) | Self::Path(_) => None,
        }
    }

    /// The value part of the way to another. A spring takes numbers past it, and colors stop there.
    pub fn toward(&self, to: &Self, along: f32) -> Self {
        match (self, to) {
            (Self::Number(from), Self::Number(to)) => Self::Number(from + (to - from) * along),
            (Self::Color(from), Self::Color(to)) => {
                Self::Color(mix_color(from, to, along.clamp(0., 1.)))
            }
            (Self::Path(from), Self::Path(to)) => Self::Path(from.toward(to, along)),
            _ => self.clone(),
        }
    }
}

/// Colors mix by how much of them shows, so that a clear one doesn't darken the other.
pub fn mix_color(from: &str, to: &str, at: f32) -> String {
    if from == to {
        return to.into();
    }
    let channels = |color: &str| {
        let channel = |at: usize| u8::from_str_radix(color.get(at..at + 2)?, 16).ok();
        let [r, g, b] = [1, 3, 5].map(|at| channel(at).unwrap_or(0));
        [r, g, b, channel(7).unwrap_or(255)].map(|value| f32::from(value) / 255.)
    };
    let ([r, g, b, from], [to_r, to_g, to_b, to]) = (channels(from), channels(to));
    let number = |from: f32, to: f32| from + (to - from) * at;
    let alpha = number(from, to);
    let mix = |first: f32, last: f32| match alpha {
        0. => last,
        _ => number(first * from, last * to) / alpha,
    };
    let mixed = [mix(r, to_r), mix(g, to_g), mix(b, to_b), alpha];
    let [r, g, b, a] = mixed.map(|channel| (channel * 255.).round() as u8);
    format!("#{r:02X}{g:02X}{b:02X}{a:02X}")
}
