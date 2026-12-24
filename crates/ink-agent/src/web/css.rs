//! Reads the computed CSS values that turn into layer styles.

use std::collections::HashMap;

/// Colors as the browser resolved them, by their CSS text.
pub type Colors = HashMap<String, String>;

const COLOR_FUNCTIONS: [&str; 12] = [
    "rgb",
    "rgba",
    "hsl",
    "hsla",
    "hwb",
    "lab",
    "lch",
    "oklab",
    "oklch",
    "color",
    "color-mix",
    "light-dark",
];

/// Splits at a separator outside parentheses and quotes.
pub fn split(text: &str, separator: char) -> Vec<&str> {
    let mut parts = Vec::new();
    let (mut depth, mut quoted, mut start) = (0, false, 0);
    for (at, c) in text.char_indices() {
        match c {
            '"' => quoted = !quoted,
            '(' if !quoted => depth += 1,
            ')' if !quoted => depth -= 1,
            c if c == separator && depth == 0 && !quoted => {
                parts.push(text[start..at].trim());
                start = at + c.len_utf8();
            }
            _ => {}
        }
    }
    parts.push(text[start..].trim());
    parts.retain(|part| !part.is_empty());
    parts
}

fn is_color(token: &str) -> bool {
    token == "transparent"
        || token.starts_with('#')
        || token
            .split_once('(')
            .is_some_and(|(name, _)| COLOR_FUNCTIONS.contains(&name))
}

/// Every color inside a computed value.
pub fn colors(value: &str) -> Vec<&str> {
    split(value, ',')
        .into_iter()
        .flat_map(|part| split(part, ' '))
        .flat_map(|token| {
            if is_color(token) {
                return vec![token];
            }
            match token.split_once("gradient(") {
                Some((_, body)) => colors(body.strip_suffix(')').unwrap_or(body)),
                None => vec![],
            }
        })
        .collect()
}

pub fn px(text: &str) -> Option<f64> {
    match text.strip_suffix("px") {
        Some(number) => number.parse().ok(),
        None if text == "0" => Some(0.),
        None => None,
    }
    .filter(|value: &f64| value.is_finite())
}

/// A length in pixels, with percentages taken from `whole`.
pub fn length(text: &str, whole: f64) -> Option<f64> {
    match text.strip_suffix('%') {
        Some(number) => number.parse::<f64>().ok().map(|share| share / 100. * whole),
        None => px(text),
    }
}

/// `#RRGGBB` or `#RRGGBBAA` with its alpha multiplied.
pub fn fade(color: &str, opacity: f64) -> String {
    let alpha = color
        .get(7..9)
        .and_then(|hex| u8::from_str_radix(hex, 16).ok())
        .unwrap_or(255);
    let alpha = (f64::from(alpha) * opacity.clamp(0., 1.)).round() as u8;
    let base = color.get(..7).unwrap_or("#000000");
    if alpha == 255 {
        base.to_owned()
    } else {
        format!("{base}{alpha:02X}")
    }
}

pub fn is_clear(color: &str) -> bool {
    color.len() == 9 && color.ends_with("00")
}

pub struct Shadow {
    pub inset: bool,
    pub x: f64,
    pub y: f64,
    pub blur: f64,
    pub spread: f64,
    pub color: String,
}

/// Visible entries of `box-shadow` or `text-shadow`, front first as CSS lists them.
pub fn shadows(value: &str, colors: &Colors) -> Vec<Shadow> {
    split(value, ',')
        .into_iter()
        .filter_map(|entry| {
            let tokens = split(entry, ' ');
            let color = tokens.iter().find_map(|token| colors.get(*token))?.clone();
            let lengths: Vec<_> = tokens.iter().filter_map(|token| px(token)).collect();
            let at = |index: usize| lengths.get(index).copied().unwrap_or_default();
            let shadow = Shadow {
                inset: tokens.contains(&"inset"),
                x: at(0),
                y: at(1),
                blur: at(2),
                spread: at(3),
                color,
            };
            let flat = lengths.iter().all(|length| *length == 0.);
            (!is_clear(&shadow.color) && !flat).then_some(shadow)
        })
        .collect()
}

pub enum Shape {
    /// Degrees clockwise, 0 running left to right.
    Linear(f64),
    /// Center and radii in pixels.
    Radial {
        center: (f64, f64),
        radii: (f64, f64),
    },
    /// Center in pixels and the starting direction in degrees clockwise from the right.
    Conic { center: (f64, f64), angle: f64 },
}

pub struct Gradient {
    pub shape: Shape,
    pub stops: Vec<(f64, String)>,
}

/// A gradient that Ink can draw over a box of the given size.
pub fn gradient(value: &str, width: f64, height: f64, colors: &Colors) -> Option<Gradient> {
    let (name, body) = value.strip_suffix(')')?.split_once('(')?;
    let mut parts = split(body, ',');
    let first = *parts.first()?;
    let configured = !is_color(split(first, ' ').first()?);
    let setup = if configured {
        parts.remove(0);
        // Ink always blends in sRGB.
        let setup = split(first, ' ');
        let end = setup.iter().position(|token| *token == "in");
        setup[..end.unwrap_or(setup.len())].to_vec()
    } else {
        Vec::new()
    };
    let (shape, full) = match name {
        "linear-gradient" => {
            let angle = direction(&setup, width, height)?;
            let (sin, cos) = angle.to_radians().sin_cos();
            let line = (width * cos).abs() + (height * sin).abs();
            (Shape::Linear(angle), line)
        }
        "radial-gradient" => {
            let (center, radii) = radial(&setup, width, height)?;
            (Shape::Radial { center, radii }, radii.0)
        }
        "conic-gradient" => {
            let (from, at) = around(&setup);
            let angle = match from {
                [] => 0.,
                ["from", angle] => degrees(angle)?,
                _ => return None,
            };
            let center = position(at, width, height)?;
            let angle = angle - 90.;
            (Shape::Conic { center, angle }, 360.)
        }
        _ => return None,
    };
    let turn = matches!(shape, Shape::Conic { .. });
    Some(Gradient {
        stops: stops(&parts, full, turn, colors)?,
        shape,
    })
}

fn degrees(text: &str) -> Option<f64> {
    text.strip_suffix("deg")?.parse().ok()
}

fn direction(setup: &[&str], width: f64, height: f64) -> Option<f64> {
    Some(match setup {
        [] => 90.,
        [angle] => degrees(angle)? - 90.,
        ["to", "right"] => 0.,
        ["to", "bottom"] => 90.,
        ["to", "left"] => 180.,
        ["to", "top"] => 270.,
        ["to", a, b] => {
            // The middle line runs through the two other corners.
            let right = [*a, *b].contains(&"right");
            let down = [*a, *b].contains(&"bottom");
            let x = if right { height } else { -height };
            let y = if down { width } else { -width };
            y.atan2(x).to_degrees()
        }
        _ => return None,
    })
}

/// Separates `... at X Y`.
fn around<'a, 'b>(setup: &'a [&'b str]) -> (&'a [&'b str], &'a [&'b str]) {
    match setup.iter().position(|token| *token == "at") {
        Some(at) => (&setup[..at], &setup[at + 1..]),
        None => (setup, &[]),
    }
}

fn position(at: &[&str], width: f64, height: f64) -> Option<(f64, f64)> {
    let one = |text: &str, whole: f64| match text {
        "center" => Some(whole / 2.),
        "left" | "top" => Some(0.),
        "right" | "bottom" => Some(whole),
        text => length(text, whole),
    };
    match at {
        [] => Some((width / 2., height / 2.)),
        [x, y] => Some((one(x, width)?, one(y, height)?)),
        _ => None,
    }
}

fn radial(setup: &[&str], width: f64, height: f64) -> Option<((f64, f64), (f64, f64))> {
    let (size, at) = around(setup);
    let center = position(at, width, height)?;
    let far = |c: f64, whole: f64| c.abs().max((whole - c).abs());
    let near = |c: f64, whole: f64| c.abs().min((whole - c).abs());
    let (far_x, far_y) = (far(center.0, width), far(center.1, height));
    let (near_x, near_y) = (near(center.0, width), near(center.1, height));
    let circle = size.contains(&"circle");
    let extent: Vec<_> = size
        .iter()
        .filter(|token| !matches!(**token, "circle" | "ellipse"))
        .copied()
        .collect();
    let root = std::f64::consts::SQRT_2;
    let radii = match (extent.as_slice(), circle) {
        ([] | ["farthest-corner"], true) => (far_x.hypot(far_y), far_x.hypot(far_y)),
        ([] | ["farthest-corner"], false) => (far_x * root, far_y * root),
        (["farthest-side"], true) => (far_x.max(far_y), far_x.max(far_y)),
        (["farthest-side"], false) => (far_x, far_y),
        (["closest-side"], true) => (near_x.min(near_y), near_x.min(near_y)),
        (["closest-side"], false) => (near_x, near_y),
        ([radius], _) => (px(radius)?, px(radius)?),
        ([x, y], false) => (length(x, width)?, length(y, height)?),
        _ => return None,
    };
    (radii.0 > 0. && radii.1 > 0.).then_some((center, radii))
}

fn stops(parts: &[&str], full: f64, turn: bool, colors: &Colors) -> Option<Vec<(f64, String)>> {
    let place = |text: &str| {
        if turn && let Some(angle) = degrees(text) {
            return Some(angle / 360.);
        }
        if full <= 0. {
            return None;
        }
        length(text, full).map(|at| at / full)
    };
    let mut stops: Vec<(Option<f64>, String)> = Vec::new();
    for part in parts {
        let tokens = split(part, ' ');
        // A position without a color moves the midpoint, which Ink has no equivalent for.
        let color = colors.get(*tokens.first()?)?;
        if tokens.len() == 1 {
            stops.push((None, color.clone()));
        }
        for at in &tokens[1..] {
            stops.push((Some(place(at)?), color.clone()));
        }
    }
    if stops.len() < 2 {
        return None;
    }
    let last = stops.len() - 1;
    stops[0].0.get_or_insert(0.);
    stops[last].0.get_or_insert(1.);
    let mut index = 1;
    while index < stops.len() {
        if stops[index].0.is_none() {
            let end = (index..stops.len()).find(|at| stops[*at].0.is_some())?;
            let (from, to) = (stops[index - 1].0?, stops[end].0?);
            let steps = (end - index + 1) as f64;
            for (step, stop) in stops[index..end].iter_mut().enumerate() {
                stop.0 = Some(from + (to - from) * (step + 1) as f64 / steps);
            }
            index = end;
        }
        index += 1;
    }
    let mut floor = f64::NEG_INFINITY;
    stops
        .into_iter()
        .map(|(at, color)| {
            floor = floor.max(at?);
            (0.0..=1.0).contains(&floor).then_some((floor, color))
        })
        .collect()
}

/// The two-dimensional part of a CSS transform, without its movement.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Matrix {
    pub a: f64,
    pub b: f64,
    pub c: f64,
    pub d: f64,
}

impl Matrix {
    pub const IDENTITY: Self = Self {
        a: 1.,
        b: 0.,
        c: 0.,
        d: 1.,
    };

    /// `self` applied after `inner`.
    pub fn over(self, inner: Self) -> Self {
        Self {
            a: self.a * inner.a + self.c * inner.b,
            b: self.b * inner.a + self.d * inner.b,
            c: self.a * inner.c + self.c * inner.d,
            d: self.b * inner.c + self.d * inner.d,
        }
    }

    /// Rotation in degrees and both scales, unless the matrix also skews or mirrors.
    pub fn parts(self) -> Option<(f64, f64, f64)> {
        let x = self.a.hypot(self.b);
        let area = self.a * self.d - self.b * self.c;
        if x < 1e-6 || area < 1e-9 {
            return None;
        }
        let y = area / x;
        let skew = (self.a * self.c + self.b * self.d) / (x * y);
        let angle = self.b.atan2(self.a).to_degrees();
        (skew.abs() < 0.01).then_some((if angle.abs() < 0.01 { 0. } else { angle }, x, y))
    }
}

/// Combines `rotate`, `scale` and `transform`. `None` for anything in three dimensions.
pub fn transform(rotate: &str, scale: &str, transform: &str) -> Option<Matrix> {
    let rotate = match rotate {
        "none" => Matrix::IDENTITY,
        angle => {
            let (sin, cos) = degrees(angle)?.to_radians().sin_cos();
            Matrix {
                a: cos,
                b: sin,
                c: -sin,
                d: cos,
            }
        }
    };
    let scale = match scale {
        "none" => Matrix::IDENTITY,
        values => {
            let values: Vec<f64> = values
                .split(' ')
                .map(|value| value.parse().ok())
                .collect::<Option<_>>()?;
            let (x, y) = match values[..] {
                [both] => (both, both),
                [x, y] => (x, y),
                [x, y, 1.] => (x, y),
                _ => return None,
            };
            Matrix {
                a: x,
                b: 0.,
                c: 0.,
                d: y,
            }
        }
    };
    let own = match transform {
        "none" => Matrix::IDENTITY,
        value => {
            let body = value.strip_prefix("matrix(")?.strip_suffix(')')?;
            let values: Vec<f64> = split(body, ',')
                .into_iter()
                .map(|value| value.parse().ok())
                .collect::<Option<_>>()?;
            let [a, b, c, d, _, _] = values[..] else {
                return None;
            };
            Matrix { a, b, c, d }
        }
    };
    Some(rotate.over(scale).over(own))
}

/// The blur radius in pixels of a filter that does nothing else.
pub fn blur(value: &str) -> Option<f64> {
    px(value.strip_prefix("blur(")?.strip_suffix(')')?)
}
