//! `style` of a gradient paint.

use super::{nullable, point};
use ink_model::MAX_GRADIENT_POINTS;
use serde_json::{Value, json};

pub fn style() -> Value {
    let style = json!({
        "type": "object",
        "properties": {
            "interpolation": { "enum": ["srgb", "oklab", "oklch"], "description": "The space colors mix in. Default srgb. oklab keeps the middle from getting dark or grey, oklch also keeps it saturated by turning through the hues between." },
            "hue": { "enum": ["shorter", "longer", "increasing", "decreasing"], "description": "The way around the hue circle for oklch, as in CSS. Default shorter." },
            "spread": { "enum": ["pad", "repeat", "mirror"], "description": "What comes past the first and last stop. repeat starts the stretch between them over, mirror also turns every other one around. Default pad." },
            "diamond": { "type": "boolean", "description": "Turns shape radial into a diamond with corners at to and side." },
            "dither": { "type": "boolean", "description": "Hides banding in captures and image exports." },
            "points": {
                "type": "array",
                "maxItems": MAX_GRADIENT_POINTS,
                "items": point(),
                "description": "Free points: a place for the color of each stop, in the order of stops and as many. Colors spread from them in all directions, and shape, from, to, side and offsets have no effect.",
            },
        },
        "additionalProperties": false,
    });
    nullable(
        style,
        "More about how the gradient looks. Without it colors mix in sRGB, once.",
    )
}
