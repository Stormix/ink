use ink_model::{Blend, GradientShape, Point, Stop};
use serde_json::Value;

pub fn has_shader(value: &Value) -> bool {
    let shader = |entry: &Value| entry.get("type").and_then(Value::as_str) == Some("shader");
    match value.as_array() {
        Some(list) => list.iter().any(shader),
        None => shader(value),
    }
}

pub fn shader_image_url(image: &Value) -> Option<&str> {
    image.get("url").unwrap_or(image).as_str()
}

pub fn alpha_mask(shader: &Value) -> bool {
    let mask = &shader["mask"];
    let modes = [
        mask.get("mode"),
        mask.get("maskType"),
        mask.get("maskMode"),
        shader.get("maskType"),
        shader.get("maskMode"),
    ];
    mask.get("type")
        .is_none_or(|kind| kind == "image" || kind == "alpha")
        && modes.into_iter().flatten().all(|mode| mode == "alpha")
}

/// Accepts #RGB, #RRGGBB and #RRGGBBAA, and returns one of the last two.
pub fn color(text: &str) -> Option<String> {
    let hex = text.strip_prefix('#')?;
    if !hex.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return None;
    }
    match hex.len() {
        3 | 4 => Some(hex.chars().fold("#".into(), |mut out, digit| {
            out.push(digit);
            out.push(digit);
            out
        })),
        6 | 8 => Some(text.to_owned()),
        _ => None,
    }
}

pub fn channels(color: &str) -> [f32; 4] {
    let at = |index: usize| {
        color
            .get(index..index + 2)
            .and_then(|hex| u8::from_str_radix(hex, 16).ok())
            .unwrap_or(255)
    };
    [at(1), at(3), at(5), at(7)].map(f32::from)
}

pub fn hex(channels: [f32; 4]) -> String {
    let [r, g, b, a] = channels.map(|value| value.round().clamp(0., 255.) as u8);
    if a == 255 {
        format!("#{r:02X}{g:02X}{b:02X}")
    } else {
        format!("#{r:02X}{g:02X}{b:02X}{a:02X}")
    }
}

pub fn faded(color: &str, opacity: f32) -> String {
    if opacity >= 1. {
        return color.to_owned();
    }
    let mut channels = channels(color);
    channels[3] *= opacity.max(0.);
    hex(channels)
}

fn sample(stops: &[Stop], at: f32) -> String {
    let after = stops.partition_point(|stop| stop.offset <= at);
    if after == 0 {
        return stops[0].color.clone();
    }
    let Some(next) = stops.get(after) else {
        return stops[stops.len() - 1].color.clone();
    };
    let previous = &stops[after - 1];
    let ratio = (at - previous.offset) / (next.offset - previous.offset);
    let (a, b) = (channels(&previous.color), channels(&next.color));
    hex(std::array::from_fn(|index| {
        a[index] + (b[index] - a[index]) * ratio
    }))
}

/// Sorts stops and trims them to 0..1, sampling the color at each cut edge.
pub fn normalize(mut stops: Vec<Stop>) -> Vec<Stop> {
    stops.sort_by(|a, b| a.offset.total_cmp(&b.offset));
    if stops.is_empty() {
        return stops;
    }
    let inside = |stop: &&Stop| (0. ..=1.).contains(&stop.offset);
    let mut out: Vec<Stop> = stops.iter().filter(inside).cloned().collect();
    if stops[0].offset < 0. || out.is_empty() {
        out.insert(
            0,
            Stop {
                offset: 0.,
                color: sample(&stops, 0.),
            },
        );
    }
    if stops[stops.len() - 1].offset > 1. || out.len() < 2 {
        out.push(Stop {
            offset: 1.,
            color: sample(&stops, 1.),
        });
    }
    out
}

const PEN_BLENDS: [(&str, Blend); 18] = [
    ("normal", Blend::Normal),
    ("darken", Blend::Darken),
    ("multiply", Blend::Multiply),
    ("colorBurn", Blend::ColorBurn),
    ("linearBurn", Blend::LinearBurn),
    ("light", Blend::Lighten),
    ("screen", Blend::Screen),
    ("colorDodge", Blend::ColorDodge),
    ("linearDodge", Blend::LinearDodge),
    ("overlay", Blend::Overlay),
    ("softLight", Blend::SoftLight),
    ("hardLight", Blend::HardLight),
    ("difference", Blend::Difference),
    ("exclusion", Blend::Exclusion),
    ("hue", Blend::Hue),
    ("saturation", Blend::Saturation),
    ("color", Blend::Color),
    ("luminosity", Blend::Luminosity),
];

pub fn blend_from_pen(name: &str) -> Option<Blend> {
    let found = PEN_BLENDS.iter().find(|(known, _)| *known == name);
    found.map(|(_, blend)| *blend)
}

pub fn blend_to_pen(blend: Blend) -> &'static str {
    let found = PEN_BLENDS.iter().find(|(_, known)| *known == blend);
    found.map_or("normal", |(name, _)| name)
}

/// Unit vectors towards a gradient's top and its right, turned counterclockwise.
fn axes(rotation: f32) -> [Point; 2] {
    let (sin, cos) = rotation.to_radians().sin_cos();
    [Point { x: -sin, y: -cos }, Point { x: cos, y: -sin }]
}

fn along(from: Point, axis: Point, distance: f32) -> Point {
    Point {
        x: from.x + axis.x * distance,
        y: from.y + axis.y * distance,
    }
}

/// Pen's center, size and turn as the three points of an Ink gradient.
pub fn handles(shape: GradientShape, center: Point, size: [f32; 2], rotation: f32) -> [Point; 3] {
    let [up, right] = axes(rotation);
    let [width, height] = size.map(|side| side / 2.);
    match shape {
        GradientShape::Linear => {
            let from = along(center, up, -height);
            [from, along(center, up, height), along(from, right, width)]
        }
        GradientShape::Radial => [
            center,
            along(center, right, width),
            along(center, up, -height),
        ],
        GradientShape::Angular => [
            center,
            along(center, up, height),
            along(center, right, width),
        ],
    }
}

/// The reverse of `handles`: center, size, turn, and whether that describes the points exactly.
pub fn from_handles(shape: GradientShape, points: [Point; 3]) -> (Point, [f32; 2], f32, bool) {
    let [from, to, side] = points;
    let vector = |a: Point, b: Point| Point {
        x: b.x - a.x,
        y: b.y - a.y,
    };
    let length = |v: Point| v.x.hypot(v.y);
    let (main, other) = (vector(from, to), vector(from, side));
    let turn = |up: Point| (-up.x).atan2(-up.y).to_degrees().rem_euclid(360.);
    let square = (main.x * other.x + main.y * other.y).abs()
        <= 0.01 * (length(main) * length(other)).max(1e-6);
    match shape {
        GradientShape::Linear => {
            let center = along(from, main, 0.5);
            (center, [1., length(main)], turn(main), square)
        }
        GradientShape::Radial => {
            let up = Point {
                x: main.y,
                y: -main.x,
            };
            let size = [2. * length(main), 2. * length(other)];
            (from, size, turn(up), square)
        }
        GradientShape::Angular => {
            let size = [2. * length(other), 2. * length(main)];
            let clockwise = main.x * other.y - main.y * other.x > 0.;
            (from, size, turn(main), square && clockwise)
        }
    }
}
