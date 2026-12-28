//! Animations that layers share by name.

use serde_json::{Value, json};

/// An entry of `design.motion`: an animation of its own, or the style it follows.
pub fn entry(animation: Value) -> Value {
    let longest = ink_model::LONGEST_ANIMATION;
    json!({
        "anyOf": [
            animation,
            {
                "type": "object",
                "description": "Follows a motion style of the document, by name.",
                "properties": {
                    "style": { "type": "string" },
                    "delay_ms": { "type": "number", "minimum": -longest, "maximum": longest, "description": "Instead of the style's own, for a stagger." },
                },
                "required": ["style"],
                "additionalProperties": false,
            },
            { "type": "null" },
        ],
        "description": "An animation by a name you choose. null removes it.",
    })
}

/// `design.motion_styles` of the document.
pub fn styles(animation: Value) -> Value {
    json!({
        "type": "object",
        "description": "Animations that nodes share by name. create_motion_style in edit_design makes one from a node, and apply_motion_style uses it.",
        "additionalProperties": {
            "type": ["object", "null"],
            "properties": {
                "animation": animation,
                "reduced": reduced(animation),
                "description": { "type": "string" },
                "origin": { "anyOf": [{ "type": "string" }, { "type": "null" }], "description": "The first name of a renamed style. rename_motion_style in edit_design keeps this." },
            },
            "required": ["animation"],
            "additionalProperties": false,
        },
    })
}

fn reduced(animation: Value) -> Value {
    json!({
        "anyOf": [{ "const": "still" }, animation],
        "description": "What plays instead for people who ask for less motion: still keeps the node at rest. Leave it out to play the same animation for everyone.",
    })
}

/// `reduced` as edit_design takes it.
pub fn reduction() -> Value {
    json!({
        "anyOf": [
            { "enum": ["same", "still", "no_movement"] },
            { "type": "object", "description": "Another Animation, shaped as in design.motion." },
        ],
        "description": "same plays the style for everyone, still keeps the node at rest, no_movement keeps only fades and color changes.",
    })
}
