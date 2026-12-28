//! JSON Schemas for document commands and the values in them.

use serde_json::{Map, Value, json};

pub fn commands() -> Vec<Value> {
    let id = || json!({ "type": "string" });
    let new_id = || json!({ "type": "string", "description": "An unused id you choose. No slashes, 256 characters at most." });
    let parent = || json!({ "type": ["string", "null"], "description": "Leave out to place it directly on the page." });
    let index = || json!({ "type": ["integer", "null"], "minimum": 0, "description": "Position among siblings. Leave out to add it last. Later siblings paint on top." });
    let patch = || {
        json!({
            "type": "object",
            "description": "Properties to change, shaped as in create.node. In design, appearance, flow, shape and typography only the keys you give change, and in design also only the entries: null removes one. Lists such as appearance.fills, and other nested objects, are replaced whole. null clears fill, stroke, shadow, view_box or script. Cannot change id, page_id, kind, children, component, master or overrides.",
        })
    };
    let target = "The master's id for the instance's own root, a child id inside the master, or ids joined with slashes for nested instances.";
    vec![
        command(
            "create",
            "Create a node. Choose its id. Add children with later commands, not in children. Create a component copy with instantiate instead.",
            json!({ "node": node(true), "parent": parent(), "index": index() }),
            &["node"],
        ),
        command(
            "update",
            "Change properties of a node. On an instance, or a node inside one such as instance/child, this adds an override.",
            json!({ "id": id(), "patch": patch() }),
            &["id", "patch"],
        ),
        command(
            "reparent",
            "Move a node under another parent. Give the parent when it should not end up directly on the page.",
            json!({ "id": id(), "parent": parent(), "index": index() }),
            &["id"],
        ),
        command(
            "reorder",
            "Move a node among its siblings.",
            json!({ "id": id(), "index": { "type": "integer", "minimum": 0 } }),
            &["id", "index"],
        ),
        command(
            "delete",
            "Delete a node and everything inside it.",
            json!({ "id": id() }),
            &["id"],
        ),
        command(
            "duplicate",
            "Copy a node and everything inside it next to the original.",
            json!({ "id": id(), "new_id": new_id(), "offset": point() }),
            &["id", "new_id"],
        ),
        command(
            "put_asset",
            "Add or replace an image or font file. Use an image with an image fill or paint. A font also needs an entry in the document's fonts; see set_document.",
            json!({
                "id": id(),
                "asset": {
                    "type": "object",
                    "properties": {
                        "mime": { "enum": ["image/png", "image/jpeg", "image/webp", "font/ttf", "font/otf", "font/collection"] },
                        "data": { "type": "string", "description": "The file as base64." },
                    },
                    "required": ["mime", "data"],
                },
            }),
            &["id", "asset"],
        ),
        command(
            "edit_path",
            "Edit the anchors of a path node.",
            json!({ "id": id(), "edit": { "anyOf": path_edits() } }),
            &["id", "edit"],
        ),
        command(
            "boolean",
            "Replace two or more shapes with one combined path. They must have the same parent, and it must not be a row or column.",
            json!({
                "ids": { "type": "array", "items": { "type": "string" }, "minItems": 2, "description": "subtract removes the later shapes from the first." },
                "operation": { "enum": ["union", "subtract", "intersect", "xor"] },
                "new_id": new_id(),
            }),
            &["ids", "operation", "new_id"],
        ),
        command(
            "make_component",
            "Turn a node into a reusable component. It becomes the master.",
            json!({ "id": id() }),
            &["id"],
        ),
        command(
            "instantiate",
            "Place an instance of a component. It follows the master except where overridden.",
            json!({ "master": id(), "id": new_id(), "parent": parent(), "x": number(), "y": number() }),
            &["master", "id", "x", "y"],
        ),
        command(
            "override",
            "Change properties in one instance without changing the master.",
            json!({ "id": { "type": "string", "description": "The instance." }, "target": { "type": "string", "description": target }, "patch": patch() }),
            &["id", "target", "patch"],
        ),
        command(
            "reset",
            "Remove an instance's overrides so it follows the master again.",
            json!({ "id": { "type": "string", "description": "The instance." }, "target": { "type": ["string", "null"], "description": format!("{target} Leave out to reset everything.") } }),
            &["id"],
        ),
        command(
            "detach",
            "Turn an instance into ordinary nodes that no longer follow the master.",
            json!({ "id": id() }),
            &["id"],
        ),
        command(
            "unmake_component",
            "Turn a master without instances back into an ordinary node. The edit_design tool also detaches its instances.",
            json!({ "id": id() }),
            &["id"],
        ),
        command(
            "swap_component",
            "Make an instance follow another component. Overrides stay on layers that both components have.",
            json!({ "id": { "type": "string", "description": "The instance." }, "master": id() }),
            &["id", "master"],
        ),
        command(
            "create_page",
            "Add a page after the others. The same batch can fill it when its page_id is the new id.",
            json!({ "id": new_id(), "name": { "type": "string" } }),
            &["id", "name"],
        ),
        command(
            "duplicate_page",
            "Copy a page with everything on it. The copied nodes get new ids.",
            json!({ "id": id(), "new_id": new_id(), "name": { "type": "string" } }),
            &["id", "new_id", "name"],
        ),
        command(
            "rename_page",
            "Rename a page.",
            json!({ "id": id(), "name": { "type": "string" } }),
            &["id", "name"],
        ),
        command(
            "reorder_page",
            "Move a page among the pages.",
            json!({ "id": id(), "index": { "type": "integer", "minimum": 0 } }),
            &["id", "index"],
        ),
        command(
            "delete_page",
            "Delete a page with every node and comment on it. The last page cannot be deleted.",
            json!({ "id": id() }),
            &["id"],
        ),
        command(
            "set_document",
            "Change properties of the document itself.",
            json!({ "patch": document_patch() }),
            &["patch"],
        ),
        command(
            "document_scope",
            "Let this batch name nodes on every page, not only page_id. Add it only when an edit is meant to span pages, never to get past an error.",
            json!({}),
            &[],
        ),
    ]
}

fn command(op: &str, description: &str, properties: Value, required: &[&str]) -> Value {
    variant("op", op, description, properties, required)
}

fn path_edits() -> Vec<Value> {
    let at = |description: &str, extra: Value, required: &[&str], action: &str| {
        let mut properties = json!({
            "contour": { "type": "integer", "minimum": 0 },
            "index": { "type": "integer", "minimum": 0 },
        });
        for (key, value) in extra.as_object().into_iter().flatten() {
            properties[key] = value.clone();
        }
        let mut names = vec!["contour", "index"];
        names.extend(required);
        variant("action", action, description, properties, &names)
    };
    let contour_index = json!({ "type": "integer", "minimum": 0 });
    vec![
        variant(
            "action",
            "add_contour",
            "Add a contour.",
            json!({ "contour": contour() }),
            &["contour"],
        ),
        variant(
            "action",
            "delete_contour",
            "Delete a contour.",
            json!({ "contour": contour_index }),
            &["contour"],
        ),
        at(
            "Insert an anchor before index. Use the anchor count to add it last.",
            json!({ "anchor": anchor() }),
            &["anchor"],
            "insert",
        ),
        at("Delete an anchor.", json!({}), &[], "delete"),
        at(
            "Move an anchor and its handles.",
            json!({ "position": point() }),
            &["position"],
            "move",
        ),
        at(
            "Set or remove one Bezier handle. On a smooth anchor the opposite handle turns to match.",
            json!({
                "incoming": { "type": "boolean", "description": "true for the handle on the previous segment, false for the next." },
                "position": { "anyOf": [point(), { "type": "null" }], "description": "null removes the handle." },
            }),
            &["incoming", "position"],
            "handle",
        ),
        at(
            "Make an anchor smooth, or a corner.",
            json!({ "smooth": { "type": "boolean" } }),
            &["smooth"],
            "smooth",
        ),
        variant(
            "action",
            "close",
            "Close or open a contour.",
            json!({ "contour": contour_index, "closed": { "type": "boolean" } }),
            &["contour", "closed"],
        ),
    ]
}

pub fn variant(
    tag: &str,
    name: &str,
    description: &str,
    mut properties: Value,
    required: &[&str],
) -> Value {
    properties[tag] = json!({ "const": name });
    let mut names = vec![tag];
    names.extend(required);
    json!({
        "type": "object",
        "description": description,
        "properties": properties,
        "required": names,
        "additionalProperties": false,
    })
}

fn node(detailed: bool) -> Value {
    let sizing = json!({ "enum": ["fixed", "fit", "fill"], "description": "fit hugs the content. fill takes the space left in a row or column, or reaches the far edge of any other parent. Default fixed." });
    if !detailed {
        return json!({ "type": "object", "description": "Shaped as in create.node.", "required": ["id", "kind"] });
    }
    json!({
        "type": "object",
        "properties": {
            "id": { "type": "string", "description": "An unused id you choose. No slashes, 256 characters at most." },
            "name": { "type": "string" },
            "kind": kind(),
            "x": number(),
            "y": number(),
            "width": { "type": "number", "minimum": 0, "description": "Default 100." },
            "height": { "type": "number", "minimum": 0, "description": "Default 100." },
            "flip_x": { "type": "boolean", "description": "Mirror left to right." },
            "flip_y": { "type": "boolean", "description": "Mirror top to bottom." },
            "rotation": { "type": "number", "description": "Degrees clockwise around the center." },
            "opacity": { "type": "number", "minimum": 0, "maximum": 1 },
            "visible": { "type": "boolean" },
            "locked": { "type": "boolean" },
            "clip": { "type": "boolean", "description": "Hide children outside this node." },
            "radius": { "type": "number", "minimum": 0, "description": "Corner radius for all corners. See shape.corners." },
            "fill": { "anyOf": [fill(), { "type": "null" }], "description": "Also the text color. Default none, so set it on anything that should be visible." },
            "stroke": {
                "type": ["object", "null"],
                "properties": { "color": color(), "width": { "type": "number", "minimum": 0 } },
                "required": ["color", "width"],
            },
            "shadow": {
                "type": ["object", "null"],
                "properties": { "x": number(), "y": number(), "blur": { "type": "number", "minimum": 0 }, "spread": number(), "color": color() },
                "required": ["x", "y", "blur", "spread", "color"],
            },
            "text": { "type": "string" },
            "font_size": { "type": "number", "minimum": 0.1, "maximum": 4096, "description": "Default 16." },
            "font_family": { "type": "string", "description": "Default Segoe UI." },
            "font_weight": { "type": "integer", "minimum": 1, "maximum": 1000, "description": "Default 400." },
            "layout": {
                "type": "object",
                "description": "How this node places its children. free uses each child's x and y.",
                "properties": {
                    "direction": { "enum": ["free", "row", "column"] },
                    "gap": number(),
                    "padding": { "type": "array", "items": { "type": "number", "minimum": 0 }, "minItems": 4, "maxItems": 4, "description": "Top, right, bottom, left." },
                    "justify": align("Along the row or column."),
                    "align": align("Across the row or column."),
                },
                "additionalProperties": false,
            },
            "width_mode": sizing,
            "height_mode": sizing,
            "path": {
                "type": "object",
                "description": "For path nodes. Without a view_box, coordinates start at the node's top left corner. Ink then fits the node's box to the path without moving the drawing, so leave out width and height.",
                "properties": { "contours": { "type": "array", "items": contour() } },
                "required": ["contours"],
            },
            "even_odd": { "type": "boolean", "description": "Fill a path by the even-odd rule instead of nonzero." },
            "view_box": { "anyOf": [rect(), { "type": "null" }], "description": "The part of the path's own coordinates that fills the node's box, as in SVG." },
            "design": node_design(),
            "appearance": appearance(),
            "flow": {
                "type": "object",
                "description": "How the node takes part in rows and columns.",
                "properties": {
                    "absolute": { "type": "boolean", "description": "Leave the parent's row or column and use x and y." },
                    "include_stroke": { "type": "boolean", "description": "On a row or column: count strokes when placing the children." },
                    "width_fallback": nullable(length(), "Width when fit has no content or fill has nothing to fill."),
                    "height_fallback": nullable(length(), "The same for height."),
                },
                "additionalProperties": false,
            },
            "shape": shape(),
            "typography": typography(),
            "script": {
                "type": ["object", "null"],
                "description": "The script behind this frame's children, kept so the user can run it again. Setting it does not run it; use run_script.",
                "properties": {
                    "name": { "type": "string" },
                    "source": { "type": "string" },
                    "inputs": { "type": "object" },
                },
                "additionalProperties": false,
            },
        },
        "required": ["id", "name", "kind"],
        "additionalProperties": false,
    })
}

pub fn kind() -> Value {
    json!({ "enum": ["frame", "group", "rectangle", "ellipse", "text", "path", "instance"] })
}

fn align(description: &str) -> Value {
    json!({ "enum": ["start", "center", "end", "space_between", "space_around"], "description": description })
}

fn fill() -> Value {
    let stops = json!({
        "type": "array",
        "minItems": 2,
        "description": "In order of offset.",
        "items": {
            "type": "object",
            "properties": { "offset": { "type": "number", "minimum": 0, "maximum": 1 }, "color": color() },
            "required": ["offset", "color"],
        },
    });
    json!({
        "anyOf": [
            variant("type", "solid", "One color.", json!({ "color": color() }), &["color"]),
            variant("type", "linear", "Linear gradient.", json!({ "angle": { "type": "number", "description": "Degrees clockwise. 0 runs left to right, 90 top to bottom." }, "stops": stops }), &["angle", "stops"]),
            variant("type", "radial", "Radial gradient. Center and radius are fractions of the node's size, so 0.5, 0.5 is the middle.", json!({ "center": point(), "radius": { "type": "number", "exclusiveMinimum": 0 }, "stops": stops }), &["center", "radius", "stops"]),
            variant("type", "image", "An image added with put_asset.", json!({ "asset": { "type": "string" }, "fit": { "enum": ["cover", "contain", "stretch"] } }), &["asset"]),
        ],
    })
}

fn contour() -> Value {
    json!({
        "type": "object",
        "properties": {
            "anchors": { "type": "array", "items": anchor() },
            "closed": { "type": "boolean" },
        },
        "required": ["anchors", "closed"],
    })
}

fn anchor() -> Value {
    let handle = json!({ "anyOf": [point(), { "type": "null" }] });
    json!({
        "type": "object",
        "description": "Handles use the same coordinates as position, not offsets from it.",
        "properties": { "position": point(), "incoming": handle, "outgoing": handle, "smooth": { "type": "boolean" } },
        "required": ["position"],
    })
}

pub fn request_id() -> Value {
    json!({ "type": "string", "minLength": 1, "maxLength": 128, "description": "A new unique id for each new request. Reuse it only to retry exactly the same request." })
}

/// What an edit that starts a new design keeps to. See [`crate::direction`].
pub fn direction() -> Value {
    let text = |description: &str| json!({ "type": "string", "description": description });
    json!({
        "type": "object",
        "description": "Only for an edit that adds a top-level frame, which starts a new design. Ink refuses that edit with direction_needed without it, and pins the direction to the frame as a comment for later agents. Give audience, idea and outline, or follows alone. Edits inside existing frames need none.",
        "properties": {
            "audience": text("Who looks at this, and the one thing they should remember."),
            "idea": text("The composition you chose and what ties it to this subject, in a sentence."),
            "outline": {
                "type": "array",
                "minItems": 1,
                "maxItems": 24,
                "items": { "type": "string" },
                "description": "One line for each section or screen, naming what the viewer sees there.",
            },
            "system": text("Optional. Frame size, typefaces and the colors with the job of each."),
            "follows": text("The id of a recorded direction, from directions in the document summary. Use it for another frame of that design."),
        },
        "additionalProperties": false,
    })
}

pub fn color() -> Value {
    json!({ "type": "string", "description": "#RRGGBB or #RRGGBBAA. CSS names, rgb() and hsl() also work and are stored as hex." })
}

pub fn point() -> Value {
    json!({ "type": "object", "properties": { "x": number(), "y": number() }, "required": ["x", "y"] })
}

pub fn number() -> Value {
    json!({ "type": "number" })
}

fn length() -> Value {
    json!({ "type": "number", "minimum": 0 })
}

fn share(description: &str) -> Value {
    json!({ "type": "number", "minimum": 0, "maximum": 1, "description": description })
}

fn nullable(schema: Value, description: &str) -> Value {
    json!({ "anyOf": [schema, { "type": "null" }], "description": description })
}

fn rect() -> Value {
    json!({
        "type": "object",
        "properties": { "x": number(), "y": number(), "width": number(), "height": number() },
        "required": ["x", "y", "width", "height"],
    })
}

fn blend() -> Value {
    json!({ "enum": ink_model::Blend::ALL.map(|blend| json!(blend)) })
}

/// Visibility, opacity and blend mode, which every paint has.
fn mix(description: &str) -> Value {
    json!({
        "type": "object",
        "description": description,
        "properties": { "visible": { "type": "boolean" }, "opacity": share("Default 1."), "blend": blend() },
        "additionalProperties": false,
    })
}

fn paint() -> Value {
    let stops = json!({
        "type": "array",
        "minItems": 2,
        "items": {
            "type": "object",
            "properties": { "offset": share("In ascending order."), "color": color() },
            "required": ["offset", "color"],
        },
    });
    let handle = json!({ "anyOf": [point(), { "type": "null" }] });
    let source = json!({
        "description": "Points are fractions of the node's box: 0, 0 is its top left and 1, 1 its bottom right corner.",
        "anyOf": [
            variant("type", "solid", "One color.", json!({ "color": color() }), &["color"]),
            variant("type", "gradient", "linear runs from from to to, with bands along side. radial is an ellipse around from that reaches to and side. angular turns clockwise around from, starting towards to and passing side at a quarter turn.", json!({
                "shape": { "enum": ["linear", "radial", "angular"] },
                "from": point(), "to": point(), "side": point(), "stops": stops,
            }), &["shape", "from", "to", "side", "stops"]),
            variant("type", "mesh", "A grid of colored vertices joined by curves.", json!({
                "mesh": {
                    "type": "object",
                    "properties": {
                        "columns": { "type": "integer", "minimum": 1, "maximum": 24 },
                        "rows": { "type": "integer", "minimum": 1, "maximum": 24 },
                        "points": {
                            "type": "array",
                            "description": "Vertices in rows from the top left, (columns + 1) x (rows + 1) of them.",
                            "items": {
                                "type": "object",
                                "properties": { "position": point(), "color": color(), "left": handle, "right": handle, "up": handle, "down": handle },
                                "required": ["position", "color"],
                                "additionalProperties": false,
                            },
                        },
                    },
                    "required": ["columns", "rows", "points"],
                    "additionalProperties": false,
                },
            }), &["mesh"]),
            variant("type", "image", "An image added with put_asset.", json!({
                "asset": { "type": "string" },
                "fit": { "enum": ["cover", "contain", "stretch"] },
                "crop": nullable(rect(), "The part of the picture to show, in fractions of it."),
                "link": nullable(json!({ "anyOf": [
                    variant("type", "file", "A path relative to the design file, with forward slashes.", json!({ "path": { "type": "string" } }), &["path"]),
                    variant("type", "web", "An http or https address.", json!({ "url": { "type": "string" } }), &["url"]),
                ] }), "A note of where the asset came from. Setting it loads nothing: send the pixels with put_asset. Only the user can refresh a link, in Ink."),
            }), &["asset"]),
        ],
    });
    json!({
        "type": "object",
        "properties": { "visible": { "type": "boolean" }, "opacity": share("Default 1."), "blend": blend(), "source": source },
        "required": ["source"],
        "additionalProperties": false,
    })
}

fn appearance() -> Value {
    let shadow = || json!({ "x": number(), "y": number(), "blur": length(), "spread": number(), "color": color(), "opacity": share("Default 1."), "blend": blend() });
    let radius = || json!({ "radius": length() });
    let effect = json!({ "anyOf": [
        variant("type", "drop_shadow", "A shadow behind the node.", shadow(), &[]),
        variant("type", "inner_shadow", "A shadow inside the node.", shadow(), &[]),
        variant("type", "layer_blur", "Blurs the node.", radius(), &[]),
        variant("type", "backdrop_blur", "Blurs what is behind the node.", radius(), &[]),
        variant("type", "glass", "Bends and frosts what is behind the node.", json!({
            "tint": color(),
            "depth": { "type": "number", "minimum": 0, "description": "Width of the curved edge." },
            "refraction": share("How far the edge bends the backdrop."),
            "frost": { "type": "number", "minimum": 0, "description": "Blur radius of the backdrop." },
            "light": share("Strength of the lit rim."),
            "angle": { "type": "number", "description": "Where the light comes from, in degrees clockwise from the right." },
        }), &[]),
    ] });
    json!({
        "type": "object",
        "description": "Paints and effects on top of fill, stroke and shadow, which stay the first entry of each stack. Lists here are replaced whole, so send every entry you want to keep.",
        "properties": {
            "fill": mix("How the node's fill, the bottom one, is mixed in."),
            "fills": { "type": "array", "items": paint(), "description": "More fills over it, bottom first." },
            "stroke": {
                "type": "object",
                "description": "Style of the node's stroke, which has to be set too and holds the width and bottom color.",
                "properties": {
                    "base": mix("How the bottom color is mixed in."),
                    "paints": { "type": "array", "items": paint(), "description": "More paints over it, bottom first." },
                    "align": nullable(json!({ "enum": ["inside", "center", "outside"] }), "Default inside, or center for paths and text."),
                    "sides": nullable(json!({ "type": "array", "items": length(), "minItems": 4, "maxItems": 4 }), "Top, right, bottom and left widths, for frames and rectangles."),
                    "cap": { "enum": ["butt", "round", "square"] },
                    "join": { "enum": ["miter", "round", "bevel"] },
                    "miter": number(),
                    "dashes": { "type": "array", "items": length(), "description": "Alternating dash and gap lengths." },
                    "dash_offset": number(),
                },
                "additionalProperties": false,
            },
            "shadow": mix("How the node's shadow, the first effect, is mixed in."),
            "effects": {
                "type": "array",
                "description": "Effects after shadow.",
                "items": {
                    "type": "object",
                    "properties": { "visible": { "type": "boolean" }, "kind": effect },
                    "required": ["kind"],
                    "additionalProperties": false,
                },
            },
            "blend": blend(),
        },
        "additionalProperties": false,
    })
}

fn shape() -> Value {
    json!({
        "type": "object",
        "properties": {
            "corners": nullable(json!({ "type": "array", "items": length(), "minItems": 4, "maxItems": 4 }), "Radii for the top left, top right, bottom right and bottom left corners, instead of radius."),
            "polygon": nullable(json!({ "type": "object", "properties": { "sides": { "type": "integer", "minimum": 3, "maximum": 128 } }, "required": ["sides"], "additionalProperties": false }), "Draws a rectangle as a regular polygon."),
            "arc": nullable(json!({
                "type": "object",
                "properties": {
                    "start": { "type": "number", "description": "Degrees clockwise from the right." },
                    "sweep": { "type": "number", "minimum": -360, "maximum": 360 },
                    "inner": share("Size of the hole. 0 is a slice."),
                },
                "additionalProperties": false,
            }), "Draws an ellipse as an arc, slice or ring."),
            "icon": nullable(json!({
                "type": "object",
                "properties": { "library": { "type": "string" }, "name": { "type": "string" }, "license": { "type": "string" } },
                "required": ["library", "name", "license"],
                "additionalProperties": false,
            }), "Where an icon came from. insert_icon sets it."),
            "note": nullable(json!({
                "type": "object",
                "properties": {
                    "status": { "enum": ["open", "sent", "done"] },
                    "to": { "type": "string", "description": "The session it is for, or empty for any." },
                },
                "additionalProperties": false,
            }), "Marks a frame as a sticky note. Its text child holds the message."),
        },
        "additionalProperties": false,
    })
}

fn typography() -> Value {
    json!({
        "type": "object",
        "properties": {
            "line_height": nullable(json!({ "type": "number", "minimum": 0.1, "maximum": 100 }), "A multiple of the font size. null uses the font's own."),
            "letter_spacing": { "type": "number", "minimum": -4096, "maximum": 4096, "description": "Pixels after each character." },
            "align": { "enum": ["start", "left", "center", "right", "justify"] },
            "vertical_align": { "enum": ["top", "middle", "bottom"] },
            "italic": { "type": "boolean" },
            "underline": { "type": "boolean" },
            "strikethrough": { "type": "boolean" },
            "link": nullable(json!({ "type": "string" }), "An http, https or mailto address."),
        },
        "additionalProperties": false,
    })
}

fn names(description: &str) -> Value {
    json!({ "type": "object", "additionalProperties": { "type": ["string", "null"] }, "description": description })
}

fn node_design() -> Value {
    json!({
        "type": "object",
        "properties": {
            "bindings": names("Variable names by property, such as fill, stroke.color, text, font_size, typography.line_height, width, opacity, visible, layout.gap, layout.padding.0, shadow.blur or fill.stops.0.color."),
            "theme": names("Theme choices by axis, for this node and everything inside it."),
            "styles": {
                "type": "object",
                "properties": {
                    "text": { "type": ["string", "null"] },
                    "effects": { "type": ["string", "null"] },
                },
                "additionalProperties": false,
                "description": "Names of the shared styles this node follows. Setting a property by hand keeps the style and records the property in local.",
            },
            "local": {
                "type": "object",
                "additionalProperties": { "type": ["boolean", "null"] },
                "description": "Properties this node sets itself although its style has them, such as font_size, typography.line_height or effects. null gives one back to the style.",
            },
            "properties": {
                "type": "object",
                "description": "On a component: what its instances can set by name. The edit_design tool writes this.",
                "additionalProperties": {
                    "type": ["object", "null"],
                    "properties": {
                        "kind": { "enum": ["text", "visible", "swap"] },
                        "target": { "type": "string", "description": "The node it changes." },
                        "suggestions": { "type": "array", "items": { "type": "string" }, "description": "Component ids to offer first for a swap." },
                    },
                    "required": ["kind", "target"],
                    "additionalProperties": false,
                },
            },
            "interactions": interactions(),
            "prototype": prototype(),
            "motion": motion(),
            "slot": nullable(json!({
                "type": "object",
                "properties": {
                    "name": { "type": "string" },
                    "suggestions": { "type": "array", "items": { "type": "string" }, "description": "Component ids to offer first." },
                },
                "additionalProperties": false,
            }), "Marks a frame inside a component as a slot that instances can fill."),
            "replacements": {
                "type": "object",
                "description": "Content an instance uses instead of its component's, by path. The edit_design tool writes this.",
                "additionalProperties": {
                    "type": ["object", "null"],
                    "properties": {
                        "whole": { "type": "boolean" },
                        "roots": { "type": "array", "items": { "type": "string" } },
                        "nodes": { "type": "object", "additionalProperties": node(false) },
                    },
                },
            },
        },
        "additionalProperties": false,
    })
}

/// How one screen or frame gives way to another.
fn transition() -> Value {
    json!({
        "type": "object",
        "properties": {
            "kind": { "enum": ["instant", "dissolve", "push", "slide", "morph"], "description": "Default dissolve. push moves both screens, slide moves the next one over this one. morph moves layers that are in both to their new places and fades the rest, for go, change and states. Only go can push. change and states take instant, dissolve or morph." },
            "from": { "enum": ["left", "right", "top", "bottom"], "description": "The side it comes from. Default right." },
            "ms": { "type": "number", "minimum": 0, "maximum": ink_model::LONGEST_TRANSITION, "description": "Default 200." },
            "easing": { "enum": ["linear", "ease_in", "ease_out", "ease_in_out"], "description": "Default ease_out." },
        },
        "additionalProperties": false,
    })
}

/// A plain value, or another one by name.
fn operand() -> Value {
    json!({ "anyOf": [
        { "type": "string" },
        { "type": "number" },
        { "type": "boolean" },
        { "type": "object", "properties": { "value": { "type": "string" } }, "required": ["value"], "additionalProperties": false, "description": "Another value, by name." },
    ] })
}

fn test() -> Value {
    json!({
        "type": "object",
        "properties": {
            "value": { "type": "string", "description": "The name of a value." },
            "is": { "enum": ["equal", "not_equal", "more", "less", "at_least", "at_most", "contains", "empty", "filled"] },
            "than": operand(),
            "length": { "type": "boolean", "description": "Compares the number of characters." },
        },
        "required": ["value", "is"],
        "additionalProperties": false,
    })
}

fn tests() -> Value {
    json!({ "type": "array", "items": test(), "minItems": 1, "maxItems": 20 })
}

fn change() -> Value {
    json!({
        "type": "object",
        "properties": {
            "type": { "const": "change" },
            "to": { "type": "string", "description": "The component id of another variant in the same set." },
            "transition": transition(),
        },
        "required": ["type", "to"],
        "additionalProperties": false,
        "description": "Shows another variant of the nearest component around the node, for toggles, checkboxes and tabs. Overrides stay, each instance changes on its own, and on click it lasts until the prototype restarts. Put it on the component.",
    })
}

fn overlay(kind: &str, what: &str) -> Value {
    json!({
        "type": "object",
        "properties": {
            "type": { "const": kind },
            "to": { "type": "string", "description": "The frame to show on top. It keeps its size, and a side that fills takes the size of the screen." },
            "place": {
                "anyOf": [
                    { "enum": ["center", "top", "bottom", "left", "right", "top_left", "top_right", "bottom_left", "bottom_right"] },
                    {
                        "type": "object",
                        "properties": { "beside": {
                            "type": "object",
                            "properties": {
                                "side": { "enum": ["left", "right", "top", "bottom"], "description": "Default bottom." },
                                "align": { "enum": ["start", "center", "end"], "description": "Default start." },
                                "gap": { "type": "number", "description": "Default 4." },
                            },
                            "additionalProperties": false,
                        } },
                        "required": ["beside"],
                        "additionalProperties": false,
                    },
                ],
                "description": "Default center. beside puts it next to this node, for menus and tooltips.",
            },
            "dismiss": { "enum": ["outside", "never"], "description": "Default outside: a click outside closes it and does nothing else." },
            "dim": { "type": "boolean", "description": "Darkens the screen behind." },
            "transition": transition(),
        },
        "required": ["type", "to"],
        "additionalProperties": false,
        "description": what,
    })
}

fn action() -> Value {
    let plain = |kind: &str, what: &str| {
        json!({
            "type": "object",
            "properties": { "type": { "const": kind } },
            "required": ["type"],
            "additionalProperties": false,
            "description": what,
        })
    };
    let steps =
        json!({ "type": "array", "items": { "type": "object", "description": "Another action." } });
    json!({ "anyOf": [
        {
            "type": "object",
            "properties": {
                "type": { "const": "go" },
                "to": { "type": "string", "description": "The frame to show. It can be on another page." },
                "transition": transition(),
            },
            "required": ["type", "to"],
            "additionalProperties": false,
        },
        plain("back", "Returns to the screen before, with its transition reversed."),
        change(),
        overlay("open", "Shows a frame on top of the screen, for dialogs, menus and sheets."),
        overlay("toggle", "Opens the frame, or closes it when it is open."),
        plain("close", "Closes the frame this node is in when that is on top, or else the top one."),
        {
            "type": "object",
            "properties": {
                "type": { "const": "set" },
                "value": { "type": "string", "description": "The name of a value on this node, on something around it or on another screen." },
                "be": operand(),
                "add": { "type": "number" },
                "flip": { "type": "boolean" },
            },
            "required": ["type", "value"],
            "additionalProperties": false,
            "description": "Changes a value. Give one of be, add and flip.",
        },
        {
            "type": "object",
            "properties": {
                "type": { "const": "when" },
                "tests": tests(),
                "any": { "type": "boolean", "description": "One passing test is enough." },
                "then": steps,
                "otherwise": steps,
            },
            "required": ["type", "tests", "then"],
            "additionalProperties": false,
            "description": "Does one thing or another, going by values.",
        },
    ] })
}

fn interactions() -> Value {
    let most = ink_model::MOST_ACTIONS;
    let list =
        |items: Value| json!({ "type": "array", "items": items, "minItems": 1, "maxItems": most });
    let does = |what: &str| {
        let interaction = json!({
            "type": "object",
            "properties": { "actions": list(action()) },
            "required": ["actions"],
            "additionalProperties": false,
        });
        nullable(interaction, what)
    };
    let held = |what: &str| {
        let brief =
            json!({ "anyOf": [change(), overlay("open", "Shows a frame on top while it lasts.")] });
        let interaction = json!({
            "type": "object",
            "properties": { "actions": list(brief) },
            "required": ["actions"],
            "additionalProperties": false,
        });
        nullable(interaction, what)
    };
    let delay = json!({
        "type": "object",
        "properties": {
            "actions": list(action()),
            "after_ms": { "type": "number", "minimum": 0, "maximum": ink_model::LONGEST_DELAY },
        },
        "required": ["actions", "after_ms"],
        "additionalProperties": false,
    });
    json!({
        "type": "object",
        "properties": {
            "click": does("What a click does, in order. null removes it."),
            "hover": held("Lasts while the pointer is over the node. A variant changes how it looks, and it keeps doing what it does otherwise."),
            "press": held("Lasts while the node is held down. Letting go then clicks it."),
            "enter": does("Once when the pointer comes onto the node."),
            "leave": does("Once when the pointer goes."),
            "type": does("After each change to the value that typing into this node changes."),
            "delay": nullable(delay, "Once, some time after the node shows."),
        },
        "additionalProperties": does("A key as key:Enter, key:Escape, key:Space, key:ArrowDown or key:k."),
        "description": "What the node does in a prototype. Instances do what their component does unless they set their own.",
    })
}

/// How a layer moves while the canvas plays, by name.
fn motion() -> Value {
    let longest = ink_model::LONGEST_ANIMATION;
    let easing = json!({ "anyOf": [
        { "enum": ["linear", "ease_in", "ease_out", "ease_in_out"] },
        {
            "type": "object",
            "properties": { "bezier": { "type": "array", "items": { "type": "number" }, "minItems": 4, "maxItems": 4 } },
            "required": ["bezier"],
            "additionalProperties": false,
        },
        {
            "type": "object",
            "properties": { "spring": {
                "type": "object",
                "properties": {
                    "stiffness": { "type": "number", "minimum": 1, "maximum": 10_000 },
                    "damping": { "type": "number", "minimum": 1, "maximum": 10_000 },
                },
                "required": ["stiffness", "damping"],
                "additionalProperties": false,
            } },
            "required": ["spring"],
            "additionalProperties": false,
        },
    ], "description": "How the value moves on to the next key. Default linear." });
    let key = json!({
        "type": "object",
        "properties": {
            "at": { "type": "number", "minimum": 0, "maximum": 1, "description": "The part of a round that has passed." },
            "value": { "type": "number" },
            "easing": easing,
        },
        "required": ["at", "value"],
        "additionalProperties": false,
    });
    let track = json!({
        "type": "object",
        "properties": {
            "property": { "enum": ink_model::Animated::ALL, "description": "scale is a factor around the middle of the node, where 1 is its own size." },
            "keys": { "type": "array", "items": key, "minItems": 2, "maxItems": ink_model::MOST_KEYS, "description": "In the order of at." },
            "relative": { "type": "boolean", "description": "Adds to the node's own value. Not for scale." },
        },
        "required": ["property", "keys"],
        "additionalProperties": false,
    });
    let animation = json!({
        "type": "object",
        "properties": {
            "tracks": { "type": "array", "items": track, "minItems": 1, "maxItems": ink_model::Animated::ALL.len(), "description": "One for each property." },
            "ms": { "type": "number", "minimum": 1, "maximum": longest, "description": "How long one round takes." },
            "delay_ms": { "type": "number", "minimum": -longest, "maximum": longest, "description": "The first key shows until then. A negative one starts partway through." },
            "repeat": { "anyOf": [{ "type": "integer", "minimum": 1 }, { "const": "forever" }], "description": "Default 1. The last key stays when it ends." },
            "direction": { "enum": ["normal", "reverse", "alternate"], "description": "alternate runs every second round backwards. Default normal." },
            "play": { "const": "load", "description": "What starts it. Default load." },
        },
        "required": ["tracks", "ms"],
        "additionalProperties": false,
    });
    json!({
        "type": "object",
        "additionalProperties": nullable(animation, "An animation by a name you choose. null removes it."),
        "description": "Keyframe animations that change only what is drawn. Layout, saved values and exports stay at rest. Everything on a page starts together. Check them with capture and at_ms. Instances move like their component unless they set the same name.",
    })
}

/// What a layer looks like in a state. Its values are those of the layer, so only names are listed.
fn look() -> Value {
    let fields = ink_model::STATE_FIELDS.iter();
    let fields: Map<_, _> = fields.map(|name| ((*name).into(), json!({}))).collect();
    json!({ "type": "object", "properties": fields, "additionalProperties": false })
}

fn state() -> Value {
    json!({
        "type": "object",
        "properties": {
            "on": { "enum": ["hover", "press"], "description": "Shows while the pointer is over this node, or while it is held down." },
            "tests": tests(),
            "any": { "type": "boolean", "description": "One passing test is enough." },
            "transition": transition(),
        },
        "additionalProperties": false,
    })
}

/// A click-through that has to keep working.
fn recording() -> Value {
    json!({
        "type": "object",
        "properties": {
            "steps": {
                "type": "array",
                "minItems": 1,
                "maxItems": 500,
                "items": {
                    "type": "object",
                    "properties": {
                        "do": { "enum": ["click", "hover", "press", "release", "leave", "outside", "fill", "key", "wait", "back"], "description": "outside clicks beside what is on top. It closes one frame, the top one that such a click closes, and fails when there is none." },
                        "to": { "type": "string", "description": "The node to click, hover, press or fill, such as button/label inside an instance." },
                        "text": { "type": "string", "description": "What fill types." },
                        "key": { "type": "string", "description": "Such as Enter." },
                        "ms": { "type": "number", "description": "How long wait takes." },
                    },
                    "required": ["do"],
                    "additionalProperties": false,
                },
            },
            "ends": {
                "type": "object",
                "properties": {
                    "to": { "type": "string", "description": "The frame it ends on." },
                    "values": { "type": "object", "additionalProperties": { "type": ["string", "number", "boolean"] }, "description": "What values have to be then, by name." },
                },
                "required": ["to"],
                "additionalProperties": false,
            },
        },
        "required": ["steps", "ends"],
        "additionalProperties": false,
    })
}

/// How a layer takes part in a prototype, apart from what it does.
fn prototype() -> Value {
    let named = || json!({ "type": "object", "properties": { "value": { "type": "string" } }, "required": ["value"], "additionalProperties": false });
    let any = json!({ "type": "boolean", "description": "One passing test is enough." });
    json!({
        "type": "object",
        "properties": {
            "values": nullable(json!({
                "type": "object",
                "additionalProperties": { "type": ["string", "number", "boolean"] },
            }), "Values that belong to this screen or component, with what they are at first. Each instance has its own."),
            "input": nullable(named(), "Someone can type into this text layer or field, which changes the value. The drawn text is the placeholder."),
            "shows": nullable(named(), "This text layer shows a value."),
            "visible": nullable(json!({
                "type": "object",
                "properties": { "tests": tests(), "any": any },
                "required": ["tests"],
                "additionalProperties": false,
            }), "Shows the node only when the tests pass, also when it is hidden on the canvas."),
            "tie": nullable(json!({
                "type": "object",
                "properties": {
                    "tests": tests(),
                    "any": any,
                    "property": { "type": "string", "description": "A variant property, such as State." },
                    "on": { "type": "string", "description": "Its value when the tests pass, such as Checked." },
                    "off": { "type": "string" },
                },
                "required": ["tests", "property", "on", "off"],
                "additionalProperties": false,
            }), "The variant this instance shows follows values. With one equal test, a click that changes the variant sets the value too, which makes checkboxes and choices."),
            "scroll": nullable(json!({ "enum": ["vertical", "horizontal", "both"] }), "This frame scrolls when its content is larger. On a screen, the part that doesn't fit the player scrolls."),
            "pin": nullable(json!({ "enum": ["fixed", "sticky"] }), "For a direct child of a frame that scrolls: stays in place, or stops at the edge."),
            "start": nullable(json!({
                "type": "object",
                "properties": { "name": { "type": "string" } },
                "required": ["name"],
                "additionalProperties": false,
            }), "Names a top-level frame as a place to start from."),
            "states": nullable(json!({ "type": "object", "additionalProperties": state() }), "Other looks of this node and what is inside it, by name, such as Hover or Error. Give each either on or tests. The nodes say how they look there in in:NAME. Copies and instances keep them. When several show, press wins over hover and hover over tests."),
            "pair": nullable(json!({ "type": "string" }), "Nodes with the same word are one node to a morph. Without it, morph pairs the same node, then instances of one component, then equal names. \"-\" pairs the node with nothing, so it fades."),
            "tests": nullable(json!({ "type": "object", "additionalProperties": recording() }), "Click-throughs from this top-level frame that have to keep working, by name. Replay() runs them, and execute reports those that an edit breaks."),
        },
        "additionalProperties": nullable(look(), "in:NAME, such as in:Hover: what this node looks like in a state that it or the nearest node around it declares. Only what differs, with values as on the node."),
        "description": "How the node takes part in a prototype. What it does is interactions.",
    })
}

fn document_patch() -> Value {
    let theme = || names("Values by theme axis.");
    json!({
        "type": "object",
        "properties": {
            "name": { "type": "string" },
            "slides": { "type": "array", "items": { "type": "string" }, "description": "Frame ids in presentation order. Replaces the list." },
            "fonts": {
                "type": "array",
                "description": "One entry for each face of the attached font files. Replaces the list.",
                "items": {
                    "type": "object",
                    "properties": {
                        "asset": { "type": "string", "description": "The font file, added with put_asset." },
                        "index": { "type": "integer", "minimum": 0, "description": "Position in a font collection." },
                        "family": { "type": "string" },
                        "style": { "type": "string" },
                        "weight": { "type": "integer", "minimum": 1, "maximum": 1000 },
                        "italic": { "type": "boolean" },
                        "file": { "type": "string", "description": "The file's name." },
                    },
                    "required": ["asset", "family", "weight"],
                    "additionalProperties": false,
                },
            },
            "design": {
                "type": "object",
                "description": "Only the entries you give change. null removes one.",
                "properties": {
                    "themes": { "type": "object", "additionalProperties": { "type": ["array", "null"], "items": { "type": "string" } }, "description": "Values by theme axis, such as mode: [light, dark]. The first is the default." },
                    "theme": theme(),
                    "variables": {
                        "type": "object",
                        "additionalProperties": {
                            "type": ["object", "null"],
                            "properties": {
                                "kind": { "enum": ["color", "number", "text", "boolean"] },
                                "values": {
                                    "type": "array",
                                    "minItems": 1,
                                    "description": "The last entry whose theme matches applies. The first needs an empty theme.",
                                    "items": {
                                        "type": "object",
                                        "properties": {
                                            "value": { "description": "A color, number, text or Boolean to suit kind, or {\"alias\": \"other variable\"}." },
                                            "theme": theme(),
                                        },
                                        "required": ["value"],
                                        "additionalProperties": false,
                                    },
                                },
                                "description": { "type": "string" },
                                "unitless": { "type": "boolean", "description": "Write a number without px in CSS." },
                                "origin": nullable(json!({ "type": "string" }), "The first name of a renamed variable. rename_variable in edit_design keeps this."),
                            },
                            "required": ["kind", "values"],
                            "additionalProperties": false,
                        },
                    },
                    "styles": {
                        "type": "object",
                        "description": "Shared text and effect styles by name. create_style in edit_design makes one from a node.",
                        "additionalProperties": {
                            "type": ["object", "null"],
                            "properties": {
                                "kind": { "enum": ["text", "effects"] },
                                "text": {
                                    "type": "object",
                                    "properties": {
                                        "font_family": { "type": "string" },
                                        "font_size": { "type": "number" },
                                        "font_weight": { "type": "integer", "minimum": 1, "maximum": 1000 },
                                        "line_height": { "type": ["number", "null"] },
                                        "letter_spacing": { "type": "number" },
                                        "italic": { "type": "boolean" },
                                        "underline": { "type": "boolean" },
                                        "strikethrough": { "type": "boolean" },
                                    },
                                    "additionalProperties": false,
                                },
                                "effects": { "type": "array", "items": { "type": "object" }, "description": "Shaped as appearance.effects." },
                                "bindings": { "type": "object", "additionalProperties": { "type": "string" }, "description": "Variable names by property: font_size or typography.line_height for text, 0.color for the first effect." },
                                "description": { "type": "string" },
                                "origin": nullable(json!({ "type": "string" }), "The first name of a renamed style. rename_style in edit_design keeps this."),
                            },
                            "required": ["kind"],
                            "additionalProperties": false,
                        },
                    },
                    "families": {
                        "type": "object",
                        "description": "Components that are variants of one another.",
                        "additionalProperties": {
                            "type": ["object", "null"],
                            "properties": {
                                "name": { "type": "string" },
                                "properties": {
                                    "type": "array",
                                    "items": {
                                        "type": "object",
                                        "properties": { "name": { "type": "string" }, "values": { "type": "array", "items": { "type": "string" } } },
                                        "required": ["name", "values"],
                                        "additionalProperties": false,
                                    },
                                },
                                "variants": { "type": "object", "description": "Property values by component id.", "additionalProperties": { "type": "object", "additionalProperties": { "type": "string" } } },
                            },
                            "required": ["name", "properties", "variants"],
                            "additionalProperties": false,
                        },
                    },
                    "libraries": { "type": "object", "additionalProperties": { "type": "null" }, "description": "null unlinks a library. update_library links and refreshes one." },
                },
                "additionalProperties": false,
            },
        },
        "additionalProperties": false,
    })
}

/// Edits to several anchors or whole segments of a path.
pub fn path_operations() -> Vec<Value> {
    let index = || json!({ "type": "integer", "minimum": 0 });
    let points = || {
        json!({
            "type": "array",
            "minItems": 1,
            "items": {
                "type": "object",
                "properties": { "contour": index(), "index": index() },
                "required": ["contour", "index"],
                "additionalProperties": false,
            },
        })
    };
    let action = |name: &str, description: &str, properties: Value, required: &[&str]| {
        variant("action", name, description, properties, required)
    };
    let segment = |mut more: Value| {
        more["contour"] = index();
        more["segment"] = json!({ "type": "integer", "minimum": 0, "description": "Index of the anchor the segment starts at." });
        more
    };
    let along = || share("Position along the segment.");
    vec![
        action(
            "move",
            "Move anchors with their handles.",
            json!({ "points": points(), "by": point() }),
            &["points", "by"],
        ),
        action(
            "duplicate",
            "Copy connected anchors into a new contour.",
            json!({ "points": points(), "by": point() }),
            &["points", "by"],
        ),
        action(
            "delete",
            "Delete anchors.",
            json!({ "points": points() }),
            &["points"],
        ),
        action(
            "smooth",
            "Make anchors smooth, or corners.",
            json!({ "points": points(), "smooth": { "type": "boolean" } }),
            &["points", "smooth"],
        ),
        action(
            "cut",
            "Open the path at one place.",
            segment(json!({ "t": along() })),
            &["contour", "segment", "t"],
        ),
        action(
            "slice",
            "Cut every segment that a straight line crosses.",
            json!({ "from": point(), "to": point() }),
            &["from", "to"],
        ),
        action(
            "join",
            "Connect endpoints of open contours, nearest pairs first.",
            json!({ "points": points() }),
            &["points"],
        ),
        action(
            "bend",
            "Drag a place on a segment.",
            segment(
                json!({ "t": along(), "by": point(), "keep_neighbors": { "type": "boolean", "description": "Leave the neighboring curves alone." } }),
            ),
            &["contour", "segment", "t", "by"],
        ),
        action(
            "straighten",
            "Make a segment straight.",
            segment(json!({})),
            &["contour", "segment"],
        ),
        action(
            "pull",
            "Give an anchor two mirrored handles.",
            json!({ "contour": index(), "index": index(), "to": point() }),
            &["contour", "index", "to"],
        ),
        action(
            "delete_handle",
            "Remove one handle and keep the other.",
            json!({ "contour": index(), "index": index(), "incoming": { "type": "boolean" } }),
            &["contour", "index", "incoming"],
        ),
        action(
            "delete_segment",
            "Remove a segment.",
            segment(json!({})),
            &["contour", "segment"],
        ),
    ]
}
