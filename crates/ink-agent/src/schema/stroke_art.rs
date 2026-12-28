//! The width profile, brush, arrowheads and wiggle in `appearance.stroke`.

use super::{nullable, share};
use ink_model::{
    ARROW_SIZES, BRISTLES, DOT_SPACING, MAX_GAPS, MAX_STROKE_SEED, MAX_WIDTH_FACTOR,
    MAX_WIDTH_POINTS, MAX_WIGGLE, WIGGLE_LENGTHS,
};
use serde_json::{Value, json};

pub fn schema() -> [(&'static str, Value); 5] {
    let object = |properties: Value| json!({ "type": "object", "properties": properties, "additionalProperties": false });
    let seed = || json!({ "type": "integer", "minimum": 0, "maximum": MAX_STROKE_SEED, "description": "Another number gives another result." });
    let point = json!({
        "type": "object",
        "properties": {
            "at": share("Place along the path, from its start to its end."),
            "width": { "type": "number", "minimum": 0, "maximum": MAX_WIDTH_FACTOR, "description": "Multiplies the stroke's width there." },
        },
        "required": ["at", "width"],
        "additionalProperties": false,
    });
    let brush = object(json!({
        "kind": { "enum": ["nib", "bristle", "dots"], "description": "nib is a flat pen, whose line depends on its direction. bristle is a dry brush. Default nib." },
        "angle": { "type": "number", "description": "For nib and dots: direction of the long side, in degrees clockwise from the right. Default 45." },
        "roundness": share("For nib and dots: the short side as a share of the long one. Default 0.2, so set 1 for round dots."),
        "bristles": { "type": "integer", "minimum": BRISTLES.start(), "maximum": BRISTLES.end(), "description": "For bristle. Default 9." },
        "gaps": { "type": "number", "minimum": 0, "maximum": MAX_GAPS, "description": "For bristle: roughly the share of the line left out. Default 0.35." },
        "spacing": { "type": "number", "minimum": DOT_SPACING.start(), "maximum": DOT_SPACING.end(), "description": "For dots: distance between them, in stroke widths. Default 1.5." },
        "scatter": share("For dots: how far they stray, in stroke widths, and how much their sizes differ. Default 0.3."),
        "seed": seed(),
    }));
    let arrow = || {
        object(json!({
            "kind": { "enum": ["line", "triangle", "circle", "diamond", "bar"], "description": "Default triangle." },
            "size": { "type": "number", "minimum": ARROW_SIZES.start(), "maximum": ARROW_SIZES.end(), "description": "In stroke widths. Default 4." },
        }))
    };
    let wiggle = object(json!({
        "visible": { "type": "boolean" },
        "size": { "type": "number", "minimum": 0, "maximum": MAX_WIGGLE, "description": "How far the line strays to either side. Default 3." },
        "length": { "type": "number", "minimum": WIGGLE_LENGTHS.start(), "maximum": WIGGLE_LENGTHS.end(), "description": "Distance from one wave to the next. Default 24." },
        "uneven": share("0 is an even wave and 1 an unsteady hand. Default 1."),
        "seed": seed(),
    }));
    [
        (
            "width_profile",
            nullable(
                json!({ "type": "array", "items": point, "minItems": 2, "maxItems": MAX_WIDTH_POINTS }),
                "Changes the width along each contour, smoothly between points in rising order of at. [{at:0,width:0},{at:0.5,width:1},{at:1,width:0}] tapers both ends. null is even.",
            ),
        ),
        (
            "brush",
            nullable(
                brush,
                "Draws the stroke with a brush. null is a plain line.",
            ),
        ),
        (
            "start_arrow",
            nullable(
                arrow(),
                "What open paths and arcs start with. Closed shapes have no arrowheads. An open path with one always centers its stroke.",
            ),
        ),
        (
            "end_arrow",
            nullable(arrow(), "What open paths and arcs end with."),
        ),
        (
            "wiggle",
            nullable(
                wiggle,
                "Bends the line from side to side of its path, which stays as it is.",
            ),
        ),
    ]
}
