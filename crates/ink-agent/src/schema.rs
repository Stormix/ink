//! JSON Schemas for document commands and the values in them.

use ink_model::{MODEL_LENSES, MODEL_LIGHT_PITCH, MODEL_PITCH};
use serde_json::{Map, Value, json};

mod gradient;
pub mod motion_styles;
mod stroke_art;

pub fn commands() -> Vec<Value> {
    let id = || json!({ "type": "string" });
    let new_id = || json!({ "type": "string", "description": "An unused id you choose. No slashes, 256 characters at most." });
    let parent = || json!({ "type": ["string", "null"], "description": "Leave out to place it directly on the page." });
    let index = || json!({ "type": ["integer", "null"], "minimum": 0, "description": "Position among siblings. Leave out to add it last. Later siblings paint on top." });
    let patch = || {
        json!({
            "type": "object",
            "description": "Properties to change, shaped as in create.node. In design, appearance, flow, shape and typography only the keys you give change, and in design also only the entries: null removes one. Lists such as appearance.fills, and other nested objects, are replaced whole. null clears fill, stroke, shadow, view_box or script. Cannot change id, page_id, kind, children, component, master or overrides.",
            "properties": { "layout": layout() },
            "additionalProperties": {},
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
            "Add or replace an image, video, 3D model or font file. Use an image or video with an image paint, and give a video a poster. Use a self-contained GLB with a model paint. A font also needs an entry in the document's fonts; see set_document.",
            json!({
                "id": id(),
                "asset": {
                    "type": "object",
                    "properties": {
                        "mime": { "enum": ["image/png", "image/jpeg", "image/webp", "video/mp4", "video/quicktime", "video/webm", "model/gltf-binary", "font/ttf", "font/otf", "font/collection"] },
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
            "boolean_group",
            "Put two or more shapes into a new group that draws their combined outline and looks like the first one. They stay editable inside it. Same rules as boolean. Change shape.boolean on the group to switch the operation.",
            json!({
                "ids": { "type": "array", "items": { "type": "string" }, "minItems": 2, "description": "From the back. subtract removes the later shapes from the first." },
                "operation": { "enum": ["union", "subtract", "intersect", "xor"] },
                "new_id": new_id(),
            }),
            &["ids", "operation", "new_id"],
        ),
        command(
            "flatten",
            "Replace a boolean group and the shapes in it with the path it draws. The path keeps the group's id.",
            json!({ "id": id() }),
            &["id"],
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

fn layout() -> Value {
    let tracks = json!({
        "type": "array",
        "minItems": 1,
        "maxItems": ink_model::MAX_TRACKS,
        "items": { "anyOf": [
            {
                "type": "object",
                "properties": { "px": { "type": "number", "minimum": 0, "maximum": ink_model::MAX_TRACK_VALUE } },
                "required": ["px"],
                "additionalProperties": false,
            },
            {
                "type": "object",
                "properties": { "fr": { "type": "number", "exclusiveMinimum": 0, "maximum": ink_model::MAX_TRACK_VALUE } },
                "required": ["fr"],
                "additionalProperties": false,
            },
        ] },
    });
    json!({
        "type": "object",
        "description": "How this node places its children. free uses each child's x and y. grid fills cells in layer order.",
        "properties": {
            "direction": { "enum": ["free", "row", "column", "grid"] },
            "gap": number(),
            "wrap": { "type": "boolean", "description": "On a row or column with a set or limited size: put what does not fit on another line. fill children only move to one if they have flow.min_width, or min_height in a column. Default false." },
            "line_gap": nullable(number(), "Space between wrapped lines or grid rows. null uses gap."),
            "columns": nullable(json!({ "type": "integer", "minimum": 1, "maximum": ink_model::MAX_TRACKS }), "Equal columns in a grid, or the most when min_column is set. null is one, or as many as fit."),
            "min_column": nullable(length(), "Makes a grid use as many columns as fit at this width or wider."),
            "tracks": nullable(tracks, "For direction grid, give 1 to 100 columns in order. px fixes a width. Positive fr weights share the remaining width. Omit columns and min_column or set both to null."),
            "padding": { "type": "array", "items": { "type": "number", "minimum": 0 }, "minItems": 4, "maxItems": 4, "description": "Top, right, bottom, left." },
            "justify": align("Along the row or column. In a grid, across each cell."),
            "align": align("Across the row or column, and where wrapped lines go. In a grid, down each cell."),
        },
        "if": { "required": ["tracks"], "properties": { "tracks": { "type": "array" } } },
        "then": {
            "required": ["direction"],
            "properties": {
                "direction": { "const": "grid" },
                "columns": { "type": "null" },
                "min_column": { "type": "null" },
            },
        },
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
            "layout": layout(),
            "width_mode": sizing,
            "height_mode": sizing,
            "path": {
                "type": "object",
                "description": "For path nodes, and for text nodes with shape.text_path. Without a view_box, coordinates start at the node's top left corner. Ink then fits the node's box to the path without moving the drawing, so leave out width and height.",
                "properties": { "contours": { "type": "array", "items": contour() } },
                "required": ["contours"],
            },
            "even_odd": { "type": "boolean", "description": "Fill a path by the even-odd rule instead of nonzero." },
            "view_box": { "anyOf": [rect(), { "type": "null" }], "description": "The part of the path's own coordinates that fills the node's box, as in SVG." },
            "design": node_design(),
            "appearance": appearance(),
            "flow": {
                "type": "object",
                "description": "How the node takes part in rows, columns and grids, and its size limits.",
                "properties": {
                    "absolute": { "type": "boolean", "description": "Leave the parent's row, column or grid and use x and y." },
                    "include_stroke": { "type": "boolean", "description": "On a row or column: count strokes when placing the children." },
                    "width_fallback": nullable(length(), "Width when fit has no content or fill has nothing to fill."),
                    "height_fallback": nullable(length(), "The same for height."),
                    "min_width": nullable(length(), "Smallest width in any sizing mode. Wins over max_width."),
                    "max_width": nullable(length(), "Largest width in any sizing mode. Text that fits its content wraps here."),
                    "min_height": nullable(length(), "Smallest height."),
                    "max_height": nullable(length(), "Largest height."),
                    "column_span": { "type": "integer", "minimum": 1, "maximum": ink_model::MAX_TRACKS, "description": "Columns the node covers in a grid. Default 1." },
                    "row_span": { "type": "integer", "minimum": 1, "maximum": ink_model::MAX_TRACKS, "description": "Rows the node covers in a grid. Default 1." },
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

fn shader_fields() -> Value {
    json!({
        "pen": {
            "type": "object",
            "properties": { "type": { "const": "shader" } },
            "required": ["type"],
            "description": "Pen shader object with the GLSL in code and its settings in uniforms. Keep all fields when editing a stack."
        },
        "fallback": { "type": ["string", "null"], "description": "Image asset ID for the still preview." },
        "images": { "type": "array", "maxItems": 4, "items": { "type": ["string", "null"] }, "description": "Image asset IDs in iChannel0 to iChannel3 order." },
        "image_uniforms": { "type": "array", "maxItems": 4, "items": { "type": "string" }, "description": "Original sampler names in image channel order, when present." },
        "linked_code": { "type": ["string", "null"], "description": "Source of the local GLSL file linked from the Pen object, up to 64 KiB." },
        "mask": { "type": ["string", "null"], "description": "Alpha mask image asset ID." },
        "opacity": share("Effect opacity. For fills use the enclosing paint's opacity."),
        "blend": blend(),
        "detail": { "enum": ["full", "balanced", "light"], "description": "How closely it is drawn, also in exports. balanced works out about 1/4 of the pixels and light 1/16, and Ink blends between them. Default full." },
    })
}

fn pattern() -> Value {
    let places = |what: &str| {
        let mut point = point();
        point["description"] = what.into();
        point
    };
    nullable(
        json!({
            "type": "object",
            "properties": {
                "layer": { "type": "string", "description": "ID of the node to repeat, on any page. It can be hidden. Not one that contains the painted node or repeats it." },
                "tiling": { "enum": ["grid", "brick", "hexagon"], "description": "brick moves every other row by half a step. hexagon also brings rows closer, so circles touch and hexagons with a point at the top interlock. Default grid." },
                "spacing": places("Room between copies across and down. Negative overlaps them. Default 0, 0."),
                "offset": places("Moves all copies from the top left of the painted node's box. Default 0, 0."),
                "scale": { "type": "number", "minimum": 0.01, "maximum": 100, "description": "Size of a copy, where 1 is the size of the node. Default 1." },
            },
            "required": ["layer"],
            "additionalProperties": false,
        }),
        "Fills the paint with live copies of a node instead of source, which shows only when that node is missing.",
    )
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
                "style": gradient::style(),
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
            variant("type", "shader", "GLSL, imported or written with check_shader, with an optional still preview.", json!({
                "shader": { "type": "object", "properties": shader_fields(), "required": ["pen"], "additionalProperties": false }
            }), &["shader"]),
            variant("type", "model", "A 3D model added with put_asset, drawn to fit the box without a background. Views of one asset share it, each with a camera and light of its own.", json!({
                "model": {
                    "type": "object",
                    "properties": { "asset": { "type": "string" }, "camera": model_camera(), "light": model_light(), "artwork": model_artwork(), "poses": model_poses() },
                    "required": ["asset"],
                    "additionalProperties": false,
                }
            }), &["model"]),
            variant("type", "image", "An image added with put_asset.", json!({
                "asset": { "type": "string" },
                "fit": { "enum": ["cover", "contain", "stretch"] },
                "crop": nullable(json!({ "anyOf": [
                    rect(),
                    { "type": "array", "minItems": 6, "maxItems": 6, "items": number() }
                ] }), "A fractional rectangle or an invertible image-to-crop transform [a,b,c,d,tx,ty] in normalized coordinates before fitting."),
                "link": nullable(json!({ "anyOf": [
                    variant("type", "file", "A path relative to the design file, with forward slashes.", json!({ "path": { "type": "string" } }), &["path"]),
                    variant("type", "web", "An http or https address.", json!({ "url": { "type": "string" } }), &["url"]),
                ] }), "A note of where the asset came from. Setting it loads nothing: send the pixels with put_asset. Only the user can refresh a link, in Ink."),
                "poster": { "type": ["string", "null"], "description": "For a video asset, the image asset to show while it is not playing. Captures and exports use it too." },
            }), &["asset"]),
        ],
    });
    json!({
        "type": "object",
        "properties": { "visible": { "type": "boolean" }, "opacity": share("Default 1."), "blend": blend(), "source": source, "pattern": pattern() },
        "description": "Needs a source, a pattern or both.",
        "additionalProperties": false,
    })
}

fn degrees(range: std::ops::RangeInclusive<f32>, description: &str) -> Value {
    json!({ "type": "number", "minimum": range.start(), "maximum": range.end(), "description": description })
}

fn model_camera() -> Value {
    json!({
        "type": "object",
        "description": "Circles target at distance. Leave both out to fit the whole model in. Lengths are in the units of the file, with y up. Default yaw 30, pitch 35, lens 70.",
        "properties": {
            "yaw": degrees(-360.0..=360., "Around the model, from its front to its right."),
            "pitch": degrees(-MODEL_PITCH..=MODEL_PITCH, "Above the horizon."),
            "lens": { "type": "number", "minimum": MODEL_LENSES.start(), "maximum": MODEL_LENSES.end(), "description": "Focal length in millimeters. A longer one flattens the perspective." },
            "target": nullable(json!({ "type": "array", "minItems": 3, "maxItems": 3, "items": number() }), "The point it looks at, as x, y, z. Default the middle of the model."),
            "blur": share("Depth of field. How soft things out of focus get. Default 0."),
            "focus": share("What is sharp, from the nearest point of the model at 0 to the farthest at 1. Default 0.5."),
            "distance": nullable(json!({ "type": "number", "exclusiveMinimum": 0 }), "How far it is from target. Default as close as fits everything."),
        },
        "additionalProperties": false,
    })
}

fn model_poses() -> Value {
    json!({
        "type": "array",
        "maxItems": ink_model::MODEL_POSES,
        "description": "Clips of the file, each held at a moment. A later one wins where two move the same part. Animate appearance.fills.<n>.source.model.poses.<clip>.at in design.motion to play one.",
        "items": {
            "type": "object",
            "properties": {
                "clip": { "type": "string", "description": "From Clips in a program. Each one once." },
                "at": share("How far into the clip it is. Default 0."),
            },
            "required": ["clip"],
            "additionalProperties": false,
        },
    })
}

fn model_artwork() -> Value {
    json!({
        "type": "array",
        "maxItems": 64,
        "description": "Layers that cover materials of the model. Each follows its layer and is stretched over the whole UV map. Clear parts show the material.",
        "items": {
            "type": "object",
            "properties": {
                "material": { "type": "string", "description": "From Materials in a program. Each one once." },
                "layer": { "type": "string", "description": "A frame or other layer on any page, not one that the model is in." },
            },
            "required": ["material", "layer"],
            "additionalProperties": false,
        },
    })
}

fn model_light() -> Value {
    let brightness = |description: &str| json!({ "type": "number", "minimum": 0, "maximum": 10, "description": description });
    json!({
        "type": "object",
        "description": "One key light in a studio that fills in the rest. Default yaw -38, pitch 52, strength 1, fill 1, shadow 0.75.",
        "properties": {
            "yaw": degrees(-360.0..=360., "Around the model, from its front to its right."),
            "pitch": degrees(MODEL_LIGHT_PITCH, "Above the horizon."),
            "color": color(),
            "strength": brightness("How bright the key light is."),
            "fill": brightness("How bright the studio is."),
            "shadow": share("How dark the shadow on the ground gets. 0 leaves it out."),
        },
        "additionalProperties": false,
    })
}

/// Changes to the finished picture of a layer.
fn finish() -> [(&'static str, Value); 3] {
    let signed = |description: &str| json!({ "type": "number", "minimum": -1, "maximum": 1, "description": description });
    let object = |properties: Value| json!({ "type": "object", "properties": properties, "additionalProperties": false });
    let adjust = object(json!({
        "visible": { "type": "boolean" },
        "exposure": signed("1 is two stops brighter."),
        "contrast": signed("-1 is flat gray."),
        "highlights": signed("Lifts or lowers light tones."),
        "shadows": signed("Lifts or lowers dark tones."),
        "warmth": signed("Towards orange, or towards blue below 0."),
        "saturation": signed("-1 is grayscale."),
    }));
    let fade = object(json!({
        "visible": { "type": "boolean" },
        "angle": { "type": "number", "description": "Where it fades to, in degrees clockwise from the right. Default 90, down." },
        "start": share("Where the fade begins along the node's box. Default 0.5."),
        "end": share("Where it ends, not before start. Default 1."),
        "opacity": share("What is left after the end. Default 0."),
    }));
    let dissolve = object(json!({
        "visible": { "type": "boolean" },
        "amount": share("The share of grains that is gone. Default 0.5."),
        "size": { "type": "number", "minimum": 0.25, "maximum": 512, "description": "Side of a grain in pixels. Default 2." },
        "seed": { "type": "integer", "minimum": 0, "maximum": u32::MAX, "description": "Another number takes out other grains." },
    }));
    [
        (
            "adjust",
            nullable(
                adjust,
                "Colour adjustments of the whole node with its children, from -1 to 1. 0 changes nothing.",
            ),
        ),
        (
            "fade",
            nullable(fade, "Fades the whole node out in one direction."),
        ),
        (
            "dissolve",
            nullable(dissolve, "Takes random grains out of the whole node."),
        ),
    ]
}

/// The glows, bevel and soft edge of `appearance`. An edit replaces each as a whole.
fn edges() -> [(&'static str, Value); 4] {
    let visible = || json!({ "type": "boolean" });
    let depth = |text: &str| json!({ "type": "number", "minimum": 0, "description": text });
    let part = |properties: Value, text: &str| {
        let object =
            json!({ "type": "object", "properties": properties, "additionalProperties": false });
        nullable(object, text)
    };
    let glow = |text: &str| {
        let fields = json!({
            "visible": visible(), "color": color(), "blur": length(), "spread": number(),
            "opacity": share("Default 0.8."), "blend": blend(),
        });
        part(fields, text)
    };
    let bevel = json!({
        "visible": visible(),
        "sunken": { "type": "boolean", "description": "Pressed in instead of raised. Default false." },
        "depth": depth("Width of the sloped edge. Default 8."),
        "light": share("Strength of both sides. Default 0.6."),
        "angle": { "type": "number", "description": "Where the light comes from, in degrees clockwise from the right. Default 225." },
        "highlight": color(),
        "shade": color(),
    });
    let soft = json!({
        "visible": visible(),
        "side": { "enum": ["top", "right", "bottom", "left"], "description": "Side of the node's own box. Default bottom." },
        "depth": depth("How far in from that side the node is whole again. Default 32."),
    });
    [
        (
            "outer_glow",
            glow("Light around the node, never behind it. null removes it."),
        ),
        (
            "inner_glow",
            glow("Light along the inside of the node's edge. null removes it."),
        ),
        (
            "bevel",
            part(
                bevel,
                "Lights and shades the edge of a node with an outline, under its stroke and children. null removes it.",
            ),
        ),
        (
            "soft_edge",
            part(
                soft,
                "Fades out one side of the finished node with its children. null removes it.",
            ),
        ),
    ]
}

fn follow_light() -> Value {
    let kind = |text: &str| json!({ "type": "boolean", "description": text });
    nullable(
        json!({
            "type": "object",
            "properties": {
                "drop_shadow": kind("Drop shadows, with shadow. They keep their length and turn away from the light."),
                "inner_shadow": kind("Rims made of inner shadows. One with y below 0, or with y 0 and x below 0, stays on the side away from the light."),
                "bevel": kind("The bevel. The light replaces its angle."),
                "glass": kind("The lit rim of glass. The light replaces its angle."),
            },
            "additionalProperties": false,
        }),
        "Which effects follow the document's light, design.light. Replaced whole, so send every one that follows. Does nothing until set_document adds the light. null keeps every direction as set here.",
    )
}

fn appearance() -> Value {
    let mut out = appearance_fields();
    for (name, schema) in edges() {
        out["properties"][name] = schema;
    }
    out["properties"]["light"] = follow_light();
    out["properties"]["mask"] = nullable(
        json!({ "enum": ["shape", "transparency", "brightness"] }),
        "Makes the node a mask for its later siblings in the same frame or group, up to the next mask. The mask itself is not drawn. shape uses its outline, transparency how opaque it is, and brightness how light it is. It does nothing while hidden, directly on a page or in a boolean group. null removes it.",
    );
    out
}

fn appearance_fields() -> Value {
    let shadow = || json!({ "x": number(), "y": number(), "blur": length(), "spread": number(), "color": color(), "opacity": share("Default 1."), "blend": blend() });
    let radius = || {
        json!({
            "radius": length(),
            "progressive": nullable(json!({
                "type": "object",
                "properties": {
                    "start": { "type": "number", "minimum": 0, "description": "Radius where the change begins. radius is where it ends. Default 0." },
                    "angle": { "type": "number", "description": "Which way it changes, in degrees clockwise from the right. Default 90, from top to bottom." },
                    "from": share("Where the change begins along that direction, as a fraction of the box. Default 0."),
                    "to": share("Where it ends, at or after from. Default 1."),
                },
                "additionalProperties": false,
            }), "Changes the radius across the node. null blurs it evenly."),
        })
    };
    let effect = json!({ "anyOf": [
        variant("type", "drop_shadow", "A shadow behind the node.", shadow(), &[]),
        variant("type", "inner_shadow", "A shadow inside the node.", shadow(), &[]),
        variant("type", "layer_blur", "Blurs the node.", radius(), &[]),
        variant("type", "backdrop_blur", "Blurs what is behind the node.", radius(), &[]),
        variant("type", "shader", "GLSL, imported or written with check_shader, with an optional still preview.", shader_fields(), &["pen"]),
        variant("type", "glass", "Bends and frosts what is behind the node.", json!({
            "tint": color(),
            "depth": { "type": "number", "minimum": 0, "description": "Width of the curved edge." },
            "refraction": share("How far the edge bends the backdrop."),
            "frost": { "type": "number", "minimum": 0, "description": "Blur radius of the backdrop." },
            "light": share("Strength of the lit rim."),
            "angle": { "type": "number", "description": "Where the light comes from, in degrees clockwise from the right." },
            "color_split": share("How far the edge pulls red and blue apart, like a prism. Needs refraction and depth. Default 0."),
            "light_spread": share("How far the lit rim reaches across the curved edge. 1 covers all of depth. Needs light. Default 0."),
        }), &[]),
    ] });
    let mut appearance = json!({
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
            "motion_blur": nullable(json!({
                "type": "object",
                "properties": {
                    "visible": { "type": "boolean" },
                    "length": { "type": "number", "minimum": 0, "description": "How far the node smears, half on each side. Default 24." },
                    "angle": { "type": "number", "description": "Degrees clockwise from the right. Default 0." },
                },
                "additionalProperties": false,
            }), "Smears the finished node and its children along a line. null removes it."),
            "blend": blend(),
            "headroom": nullable(json!({ "type": "number", "minimum": 0, "maximum": ink_model::MAX_HEADROOM }), "HDR: how many stops brighter than white the finished node and its children get. 1 doubles the light. Shows on an HDR screen with Wide colour on, and in JPEG exports. Captures stay SDR. null is none."),
            "color_space": nullable(json!({ "enum": ["display_p3"] }), "Reads this node's own color codes as Display P3. The codes stay the same, so colors get more vivid. Children are not affected. null is sRGB."),
            "noise": nullable(json!({
                "type": "object",
                "properties": {
                    "visible": { "type": "boolean" },
                    "colors": { "type": "array", "items": color(), "minItems": 1, "maxItems": ink_model::MAX_NOISE_COLORS, "description": "Each grain takes one of these. One, two or many." },
                    "size": { "type": "number", "minimum": 0.25, "maximum": 256, "description": "Side of a grain. Default 2." },
                    "density": share("Share of the node that has grains. Default 0.5."),
                    "opacity": share("Default 0.25."),
                    "seed": { "type": "integer", "minimum": 0, "maximum": ink_model::MAX_TEXTURE_SEED, "description": "Another number gives another pattern." },
                },
                "additionalProperties": false,
            }), "Grain over the node and its children, which keeps their transparency. {} uses the defaults. Replaced whole."),
            "rough_edge": nullable(json!({
                "type": "object",
                "properties": {
                    "visible": { "type": "boolean" },
                    "depth": { "type": "number", "minimum": 0, "maximum": ink_model::MAX_ROUGH_DEPTH, "description": "How far in the deepest notches reach. Default 6." },
                    "size": { "type": "number", "minimum": 0.25, "maximum": 256, "description": "Distance between notches. Default 12." },
                    "seed": { "type": "integer", "minimum": 0, "maximum": ink_model::MAX_TEXTURE_SEED, "description": "Another number gives another edge." },
                },
                "additionalProperties": false,
            }), "Eats into the edge of what the node and its children paint. {} uses the defaults. Replaced whole."),
        },
        "additionalProperties": false,
    });
    for (key, schema) in stroke_art::schema() {
        appearance["properties"]["stroke"]["properties"][key] = schema;
    }
    for (key, schema) in finish() {
        appearance["properties"][key] = schema;
    }
    appearance
}

fn shape() -> Value {
    json!({
        "type": "object",
        "properties": {
            "corners": nullable(json!({ "type": "array", "items": length(), "minItems": 4, "maxItems": 4 }), "Radii for the top left, top right, bottom right and bottom left corners, instead of radius."),
            "smoothing": share("How far rounded corners of a rectangle or frame ease into its sides, like those of a phone. 0 is a plain arc. Around 0.6 suits cards and app icons. Needs radius or corners, and has no effect on a pill or circle."),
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
            "boolean": nullable(json!({ "enum": ["union", "subtract", "intersect", "xor"] }), "Makes a group draw the combined outline of its shapes with its own fill, stroke and effects. It can hold rectangles, ellipses, paths, empty frames and other boolean groups. subtract removes the later ones from the first."),
            "text_path": nullable(json!({
                "type": "object",
                "properties": {
                    "offset": { "type": "number", "minimum": -1, "maximum": 1, "description": "Moves the text along the curve from where typography.align puts it, as a share of the curve's length. Default 0." },
                    "lift": { "type": "number", "description": "Distance from the curve to the baseline. Positive is towards the top of the letters. Default 0." },
                    "flip": { "type": "boolean", "description": "Run along the other side of the curve, such as inside a circle." },
                },
                "additionalProperties": false,
            }), "Sets a text node along the first contour of its own path. {} uses the defaults, and null sets it straight again."),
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
            "small_caps": { "type": "boolean" },
            "paragraph_spacing": { "type": "number", "minimum": 0, "maximum": 4096, "description": "Pixels between paragraphs, which line breaks separate." },
            "axes": font_axes(),
            "features": font_features(),
            "spans": {
                "type": "array",
                "maxItems": 1024,
                "description": "Styles for parts of the text. Replaces the whole list, so read it first to add to it. Later spans win. What a span leaves out comes from the layer. A new text keeps them on their words.",
                "items": {
                    "type": "object",
                    "properties": {
                        "start": { "type": "integer", "minimum": 0, "description": "Position in the text, as in JavaScript strings, so text.indexOf(word) works." },
                        "end": { "type": "integer", "minimum": 1, "description": "Position after the last character." },
                        "color": { "type": "string", "description": "Takes the place of all fills of the layer." },
                        "font_family": { "type": "string" },
                        "font_size": { "type": "number", "minimum": 0.1, "maximum": 4096 },
                        "font_weight": { "type": "integer", "minimum": 1, "maximum": 1000 },
                        "letter_spacing": { "type": "number", "minimum": -4096, "maximum": 4096 },
                        "italic": { "type": "boolean" },
                        "underline": { "type": "boolean" },
                        "strikethrough": { "type": "boolean" },
                        "small_caps": { "type": "boolean" },
                        "axes": font_axes(),
                        "features": font_features(),
                    },
                    "required": ["start", "end"],
                    "additionalProperties": false,
                },
            },
            "lists": {
                "type": "array",
                "maxItems": 1024,
                "description": "Makes list items of the paragraphs each entry touches. Replaces the whole list. Later entries win, and one inside another interrupts it without restarting its count. The marks are not part of text.",
                "items": {
                    "type": "object",
                    "properties": {
                        "start": { "type": "integer", "minimum": 0, "description": "Position in the text. Default 0." },
                        "end": nullable(json!({ "type": "integer", "minimum": 1 }), "null reaches the end of the text."),
                        "marker": { "enum": ["bullet", "number", "letter"] },
                        "level": { "type": "integer", "minimum": 0, "maximum": 8 },
                        "first": { "type": "integer", "minimum": 0, "maximum": 1000000, "description": "What the first item counts from. Default 1." },
                        "indent": nullable(json!({ "type": "number", "minimum": 0, "maximum": 4096 }), "Pixels from the edge of the box to the text. null follows the font size."),
                    },
                    "additionalProperties": false,
                },
            },
        },
        "additionalProperties": false,
    })
}

fn font_axes() -> Value {
    json!({
        "type": "object",
        "additionalProperties": { "type": "number", "minimum": -32768, "maximum": 32768 },
        "description": "Variable font settings by tag, such as { wdth: 85 }. Replaced as a whole.",
    })
}

fn font_features() -> Value {
    json!({
        "type": "object",
        "additionalProperties": { "type": "integer", "minimum": 0, "maximum": 65535 },
        "description": "OpenType features by tag, such as { tnum: 1 }. 0 turns one off. Replaced as a whole.",
    })
}

fn names(description: &str) -> Value {
    json!({ "type": "object", "additionalProperties": { "type": ["string", "null"] }, "description": description })
}

fn node_design() -> Value {
    json!({
        "type": "object",
        "properties": {
            "bindings": names("Variable names by property, such as fill, stroke.color, text, font_size, typography.line_height, width, opacity, visible, layout.gap, layout.padding.0, shadow.blur or fill.stops.0.color. A shader setting is appearance.fills.0.source.shader.pen.uniforms.NAME or appearance.effects.0.kind.pen.uniforms.NAME, with .0 or .1 after it for a coordinate."),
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
            "recipe": nullable(json!({
                "type": "object",
                "properties": {
                    "id": { "type": "string" },
                    "marks": { "type": "object", "additionalProperties": { "type": "string" } },
                },
                "additionalProperties": false,
            }), "The effect recipe this node used last, and what each part was then. The edit_design tool writes this."),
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
            "kind": { "enum": ["instant", "dissolve", "push", "slide", "morph", "ink"], "description": "Default dissolve. push moves both screens, slide moves the next one over this one. ink reveals the next screen behind a wave. morph moves layers that are in both to their new places and fades the rest, for go, change and states. Only go can use push or ink. change and states take instant, dissolve or morph." },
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
            "drop": does("After someone let go of this node, when it has prototype.drag. Its value is already the one it comes to rest at."),
            "delay": nullable(delay, "Once, some time after the node shows."),
        },
        "additionalProperties": does("A key as key:Enter, key:Escape, key:Space, key:ArrowDown or key:k."),
        "description": "What the node does in a prototype. Instances do what their component does unless they set their own.",
    })
}

/// The properties a track can have. They are paths into the node, as for variables.
const MOVES: &str = "x, y, rotation, opacity, width, height, or scale, a factor around the middle where 1 is the node's own size. path morphs a path node, along follows the animation's own path from 0 to 1, draw.start and draw.end draw part of the stroke from 0 to 1, tilt.x and tilt.y turn it out of the page in degrees with real perspective, and tilt.distance is how far the viewer is, 1000 by default. Otherwise a path into the node: fill (a color), fill.stops.0.color, fill.stops.0.offset, fill.angle, radius, shape.corners.0, shape.smoothing, stroke.color, stroke.width, shadow.x, shadow.y, shadow.blur, shadow.spread, shadow.color. Everything below goes after appearance., as in appearance.adjust.exposure: fills.0.opacity, fills.0.source.color, fills.0.source.stops.0.color, fills.0.source.from.x, stroke.dash_offset, stroke.dashes.0, stroke.sides.0, stroke.paints.0.opacity, effects.0.kind.radius, effects.0.kind.blur, effects.0.kind.color, effects.0.kind.tint, adjust.exposure, fade.end, dissolve.amount, motion_blur.length, noise.opacity, rough_edge.depth, outer_glow.blur, inner_glow.color, bevel.light, soft_edge.depth, headroom. Shader settings by name: appearance.fills.0.source.shader.pen.uniforms.speed or appearance.effects.0.kind.pen.uniforms.tint, with .0 or .1 for a point. A 3D model has appearance.fills.0.source.model.camera.yaw, .pitch, .lens, .blur and .focus, .light.yaw, .pitch, .color and .strength, and .poses.CLIP.at from 0 to 1 for a clip in its poses. Lists count from 0.";

/// One animation of a layer, or of a motion style.
fn animation() -> Value {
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
            "value": { "type": ["number", "string"], "description": "A number, a color for properties that are one, or SVG path data such as M0 0L40 0L20 30Z for path." },
            "easing": easing,
        },
        "required": ["at", "value"],
        "additionalProperties": false,
    });
    let track = json!({
        "type": "object",
        "properties": {
            "property": { "type": "string", "description": MOVES },
            "keys": { "type": "array", "items": key, "minItems": 2, "maxItems": ink_model::MOST_KEYS, "description": "In the order of at." },
            "relative": { "type": "boolean", "description": "Adds to the node's own value. Not for scale, colors or path." },
        },
        "required": ["property", "keys"],
        "additionalProperties": false,
    });
    json!({
        "type": "object",
        "properties": {
            "tracks": { "type": "array", "items": track, "minItems": 1, "maxItems": ink_model::MOST_TRACKS, "description": "One for each property." },
            "ms": { "type": "number", "minimum": 1, "maximum": longest, "description": "How long one round takes." },
            "delay_ms": { "type": "number", "minimum": -longest, "maximum": longest, "description": "The first key shows until then. A negative one starts partway through." },
            "repeat": { "anyOf": [{ "type": "integer", "minimum": 1 }, { "const": "forever" }], "description": "Default 1. The last key stays when it ends." },
            "direction": { "enum": ["normal", "reverse", "alternate"], "description": "alternate runs every second round backwards. Default normal." },
            "play": { "const": "load", "description": "What starts it. Default load." },
            "path": {
                "type": "object",
                "properties": {
                    "d": { "type": "string", "description": "SVG path data in the parent's units, measured from the middle of the node at rest. M0 0 starts at its own place. Only the first contour counts." },
                    "turn": { "type": "boolean", "description": "Turns the node with the path. It lies flat where the path runs right. Default false." },
                },
                "required": ["d"],
                "additionalProperties": false,
                "description": "What the along track follows. A closed path goes round past 1.",
            },
        },
        "required": ["tracks", "ms"],
        "additionalProperties": false,
    })
}

/// How a layer moves while the canvas plays, by name.
fn motion() -> Value {
    json!({
        "type": "object",
        "additionalProperties": motion_styles::entry(animation()),
        "description": "Keyframe animations that change only what is drawn. Layout, saved values and exported stills stay at rest. Everything on a page starts together. Check them with capture and at_ms. export plays them as mp4, webm, gif or lottie. Instances move like their component unless they set the same name.",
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
                        "do": { "enum": ["click", "hover", "press", "release", "drag", "leave", "outside", "fill", "key", "wait", "back"], "description": "outside clicks beside what is on top. It closes one frame, the top one that such a click closes, and fails when there is none." },
                        "to": { "type": "string", "description": "The node to click, hover, press, drag or fill, such as button/label inside an instance." },
                        "text": { "type": "string", "description": "What fill types." },
                        "key": { "type": "string", "description": "Such as Enter." },
                        "ms": { "type": "number", "description": "How long wait takes." },
                        "by": { "type": "array", "items": { "type": "number" }, "minItems": 2, "maxItems": 2, "description": "How far drag goes, as x and y." },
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

/// A spring that a layer follows.
fn follows() -> Value {
    json!({
        "type": "object",
        "properties": {
            "stiffness": { "type": "number", "minimum": 1, "maximum": 10_000 },
            "damping": { "type": "number", "minimum": 1, "maximum": 10_000 },
        },
        "required": ["stiffness", "damping"],
        "additionalProperties": false,
        "description": "Less damping swings more. 500 and 38 is snappy, 400 and 14 bounces.",
    })
}

fn reaction() -> Value {
    let pair =
        || json!({ "type": "array", "items": { "type": "number" }, "minItems": 2, "maxItems": 2 });
    let scroll = json!({
        "type": "object",
        "properties": {
            "axis": { "enum": ["x", "y"], "description": "Default y." },
            "from": { "type": "number", "description": "Default 0." },
            "to": { "type": "number" },
        },
        "required": ["to"],
        "additionalProperties": false,
    });
    let value = json!({
        "type": "object",
        "properties": {
            "value": { "type": "string", "description": "The name of a value. true counts as 1." },
            "from": { "type": "number", "description": "Default 0." },
            "to": { "type": "number", "description": "Default 1." },
        },
        "required": ["value"],
        "additionalProperties": false,
    });
    let moves =
        |what: &str| json!({ "anyOf": [{ "type": "number" }, pair()], "description": what });
    json!({
        "type": "object",
        "properties": {
            "by": {
                "anyOf": [
                    { "enum": ["hover", "press", "tap", "drag"] },
                    { "type": "object", "properties": { "scroll": scroll }, "required": ["scroll"], "additionalProperties": false },
                    { "type": "object", "properties": { "value": value }, "required": ["value"], "additionalProperties": false },
                ],
                "description": "What it follows. hover, press and drag last while they do. Each tap goes to the other end. scroll follows how far the nearest frame around the node is scrolled, in units.",
            },
            "moves": {
                "type": "object",
                "properties": {
                    "x": moves("Added to its place."),
                    "y": moves("Added to its place."),
                    "rotation": moves("Added, in degrees."),
                    "scale": moves("A factor around its middle, from 0 to 100."),
                    "opacity": moves("A factor from 0 to 1."),
                },
                "additionalProperties": false,
                "description": "[from, to], or only to when it starts as drawn.",
            },
            "spring": follows(),
        },
        "required": ["by", "moves"],
        "additionalProperties": false,
    })
}

/// How someone can drag a layer.
fn drag() -> Value {
    let pair =
        || json!({ "type": "array", "items": { "type": "number" }, "minItems": 2, "maxItems": 2 });
    let mut limits = pair();
    limits["description"] =
        json!("The least and the most. Has to include 0, where the node is drawn.");
    json!({
        "type": "object",
        "properties": {
            "axis": { "enum": ["x", "y", "both"] },
            "x": limits,
            "y": limits,
            "stops": { "type": "array", "items": { "anyOf": [{ "type": "number" }, pair()] }, "maxItems": ink_model::MOST_STOPS, "description": "Snap points as distances from the drawn place: numbers for x or y, pairs for both. The nearest one wins, counting how fast the node was let go." },
            "spring": follows(),
            "sets": {
                "type": "object",
                "properties": {
                    "value": { "type": "string" },
                    "at": { "type": "array", "items": { "type": "number" }, "minItems": 2, "maxItems": 2, "description": "What the value is at both limits. Without it, the distance." },
                },
                "required": ["value"],
                "additionalProperties": false,
                "description": "The value that says where the node is. Changing the value elsewhere moves the node. Only for x or y.",
            },
        },
        "required": ["axis"],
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
            "reactions": nullable(json!({ "type": "object", "additionalProperties": reaction() }), "Motion that follows hover, press, taps, dragging, scrolling or a value, by a name you choose. Written whole. It changes how the node is drawn and where it is clicked, and other nodes stay where they are. Only for the player."),
            "drag": nullable(drag(), "Someone can drag this node in the player, within limits and to snap points."),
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
                                "bindings": { "type": "object", "additionalProperties": { "type": "string" }, "description": "Variable names by property: font_size or typography.line_height for text, 0.color for the first effect, 0.pen.uniforms.NAME for a setting of a shader effect." },
                                "description": { "type": "string" },
                                "origin": nullable(json!({ "type": "string" }), "The first name of a renamed style. rename_style in edit_design keeps this."),
                            },
                            "required": ["kind"],
                            "additionalProperties": false,
                        },
                    },
                    "motion_styles": motion_styles::styles(animation()),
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
                    "recipes": { "type": "object", "additionalProperties": { "type": "null" }, "description": "null deletes an effect recipe by id. save_recipe and update_recipe in edit_design write them." },
                    "libraries": { "type": "object", "additionalProperties": { "type": "null" }, "description": "null unlinks a library. update_library links and refreshes one." },
                    "light": nullable(json!({
                        "type": "object",
                        "properties": {
                            "angle": { "type": "number", "description": "Where the light comes from on the screen, in degrees clockwise from the right. 270 is from the top. Default 225, the top left." },
                            "height": { "type": "number", "minimum": 10, "maximum": 80, "description": "Degrees above the design. Lower makes longer shadows. At 45, the default, they are as long as their nodes say." },
                            "strength": share("Dims every effect that follows it. Default 1."),
                        },
                        "additionalProperties": false,
                    }), "One light for the whole document. Only nodes with appearance.light follow it, also when they turn. null removes it."),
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
