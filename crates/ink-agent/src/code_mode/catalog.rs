//! What `search` finds: script functions, the types they take and the tools they can call.

use ink_script::api::{FUNCTIONS, TYPES};
use serde::Deserialize;
use serde_json::{Map, Value, json};

use super::typescript::Types;
use crate::schema;
use crate::tools;

/// About 3,000 tokens.
const BUDGET: usize = 12_000;

#[derive(Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Search {
    query: String,
    limit: Option<usize>,
}

struct Entry {
    name: String,
    kind: &'static str,
    summary: String,
    words: String,
    /// Markdown.
    detail: String,
}

/// Finds entries in the functions, types and `tools`, and returns Markdown.
pub fn search(params: &Search, tools: &[Value]) -> String {
    let entries = entries(tools);
    let query = params.query.trim();
    if query.is_empty() {
        return index(&entries);
    }
    // Functions, commands and tools share some names, such as Delete and delete.
    let exact: Vec<_> = entries
        .iter()
        .filter(|entry| entry.name.eq_ignore_ascii_case(query))
        .map(|entry| entry.detail.as_str())
        .collect();
    if !exact.is_empty() {
        return exact.join("\n");
    }
    let words: Vec<String> = split(query);
    let mut found: Vec<_> = entries
        .iter()
        .filter_map(|entry| Some((score(entry, &words)?, entry)))
        .collect();
    found.sort_by(|(a, _), (b, _)| b.cmp(a));
    if found.is_empty() {
        return format!("Nothing matches “{query}”.\n\n{}", index(&entries));
    }
    let limit = params.limit.unwrap_or(5).clamp(1, 30);
    let more = found.len().saturating_sub(limit);
    let mut text = String::new();
    let mut brief = Vec::new();
    for (index, (_, entry)) in found.iter().take(limit).enumerate() {
        if index == 0 || text.len() + entry.detail.len() < BUDGET {
            text += &entry.detail;
            text.push('\n');
        } else {
            brief.push(format!("- `{}`: {}", entry.name, entry.summary));
        }
    }
    if !brief.is_empty() {
        text += &format!("\nAlso, by exact name:\n{}\n", brief.join("\n"));
    }
    if more > 0 {
        text += &format!("\n{more} more match. Raise limit or use other words.\n");
    }
    text
}

/// The function or tool whose name is closest to one that does not exist.
pub fn closest(name: &str, tools: &[Value]) -> Option<String> {
    let wanted = name.to_lowercase();
    let functions = FUNCTIONS.iter().map(|function| function.name.to_owned());
    let tools = tools.iter().filter_map(|tool| tool["name"].as_str());
    let tools = tools.map(|tool| format!("Call(\"{tool}\")"));
    functions
        .chain(tools)
        .map(|known| {
            let plain = known.trim_start_matches("Call(\"").trim_end_matches("\")");
            (distance(&wanted, &plain.to_lowercase()), known)
        })
        .min_by_key(|(distance, _)| *distance)
        .filter(|(distance, _)| *distance * 3 <= wanted.len())
        .map(|(_, known)| known)
}

/// Whether a program can use a tool with `Call`, which must not change designs or files.
pub fn callable(tool: &Value) -> bool {
    tool["annotations"]["readOnlyHint"] == true
        // Browser operations take effect immediately, even in a dry run.
        || matches!(tool["name"].as_str(), Some("web_open" | "web_act" | "web_close"))
        // A program has to know that a frame is free before it edits there.
        || matches!(
            tool["name"].as_str(),
            Some("reserve_frame" | "renew_reservation" | "release_reservation")
        )
}

fn entries(tools: &[Value]) -> Vec<Entry> {
    let mut commands = schema::commands();
    let action = prototype_action(&commands);
    commands.iter_mut().for_each(name_parts);
    let types = types(&commands, action);
    let mut entries: Vec<_> = FUNCTIONS
        .iter()
        .map(|function| Entry {
            name: function.name.into(),
            kind: "function",
            summary: first_sentence(function.summary),
            words: function.words.into(),
            detail: format!(
                "### {}\n{}\n```ts\n{}\n```\n```js\n{}\n```\n",
                function.name, function.summary, function.signature, function.example
            ),
        })
        .collect();
    entries.push(Entry {
        name: "Node".into(),
        kind: "type",
        summary: "What reading a layer returns, and the ink object.".into(),
        words: "ref id box issue ink page selection input globals basics".into(),
        detail: format!("### Node, Ref, Box, Issue and ink\n```ts\n{TYPES}\n```\n"),
    });
    for name in types.names() {
        let (summary, words) = about(name);
        let declared = types.declare(name).unwrap_or_default();
        entries.push(Entry {
            name: name.into(),
            kind: "type",
            summary: summary.into(),
            words: words.into(),
            detail: format!("### {name}\n{summary}\n```ts\n{declared}\n```\n"),
        });
    }
    let variants = [
        ("command", "op", "Command", commands),
        ("operation", "action", "Design", tools::design_operations()),
        (
            "operation",
            "action",
            "EditPoints",
            schema::path_operations(),
        ),
    ];
    for (kind, tag, function, variants) in variants {
        for variant in variants {
            let name = variant["properties"][tag]["const"]
                .as_str()
                .unwrap_or_default();
            let summary = variant["description"].as_str().unwrap_or_default();
            let target = if function == "EditPoints" {
                "target, ["
            } else {
                ""
            };
            let close = if function == "EditPoints" { "]" } else { "" };
            entries.push(Entry {
                name: name.into(),
                kind,
                summary: first_sentence(summary),
                words: function.to_lowercase(),
                detail: format!(
                    "### {name}, for {function}\n{summary}\n```ts\n{function}({target}{}{close})\n```\n",
                    types.of(&variant)
                ),
            });
        }
    }
    for tool in tools {
        let name = tool["name"].as_str().unwrap_or_default();
        let summary = tool["description"].as_str().unwrap_or_default();
        let way = if callable(tool) { "Call" } else { "After" };
        let instead = instead(name).map_or_else(String::new, |other| {
            format!("Inside a program, {other} instead.\n")
        });
        entries.push(Entry {
            name: name.into(),
            kind: "tool",
            summary: first_sentence(summary),
            words: format!("tool {}", tool["title"].as_str().unwrap_or_default()),
            detail: format!(
                "### {name}, a tool for {way}\n{instead}{summary}\n```ts\n{way}(\"{name}\", {})\n```\n",
                types.of(&tool["inputSchema"])
            ),
        });
    }
    entries
}

/// Functions that do a tool's work within the program's own undo step.
fn instead(tool: &str) -> Option<&'static str> {
    Some(match tool {
        "apply" => "use Insert, Update and the other functions, or Command,",
        "edit_design" => "use Design",
        "edit_path_points" => "use EditPoints",
        "search_icons" => "use Icons",
        "insert_icon" => "use Insert with Icon",
        "inspect" | "find_nodes" => {
            "Get, Children and Find also see the program's own edits, so use them"
        }
        "run_script" => "write the code directly",
        _ => return None,
    })
}

fn about(name: &str) -> (&'static str, &'static str) {
    match name {
        "Layer" => (
            "Properties of a layer, for Insert and Update. In a program id and name are optional, fill and stroke also take a color, path also takes SVG path data, and text without a size fits its content.",
            "properties node style size position text font radius opacity width height",
        ),
        "Layout" => (
            "Rows, columns, wrapping and grids.",
            "auto layout flex gap padding align justify stack wrap grid columns tracks px fr responsive",
        ),
        "Fill" => (
            "The first paint, and the color of text.",
            "color gradient image background",
        ),
        "Paint" => (
            "More paints for appearance.fills and stroke.paints.",
            "pattern repeat tile brick hexagon gradient mesh image 3d model glb gltf blender camera artwork material color blend oklch oklab repeating diamond freeform points dither",
        ),
        "Appearance" => (
            "Stacked paints, stroke style, effects, colour adjustments, fades, layer masks and blending.",
            "stroke taper variable width profile brush calligraphy nib bristle dots arrow arrowhead wiggle shadow blur progressive motion glass prism dispersion chromatic effect dash blend glow bevel emboss soft edge feather adjust exposure contrast highlights warmth saturation fade mask clip alpha luminance brightness transparency dissolve light lighting follow",
        ),
        "Shape" => (
            "Corners and their smoothing, polygons, arcs, sticky notes and text on a path.",
            "corner radius smoothing squircle continuous polygon arc ring note text path curve circle textpath",
        ),
        "Typography" => (
            "Line height, spacing, alignment and decoration.",
            "text font line letter align italic underline link",
        ),
        "NodeDesign" => (
            "Variable bindings, shared styles, theme choices, component properties, slots and motion.",
            "variable token theme slot binding style recipe property motion",
        ),
        "Interactions" => (
            "What a layer does in a prototype, set as design.interactions.",
            "prototype click hover press key delay link navigate screen flow interaction trigger back variant checkbox tab state",
        ),
        "Motion" => (
            "Looping and one-off keyframe animations of a layer, or the motion styles it follows, set as design.motion.",
            "motion animation animate keyframe loop repeat timeline drift float pulse spin fade wave easing spring bezier color gradient blur shadow corner size stroke dash shader uniform adjust morph shape path follow along route orbit draw line trim handwriting tilt perspective 3d flip card",
        ),
        "Animation" => (
            "Keyframe tracks and their timing, in design.motion of a layer and in a motion style of the document.",
            "motion style shared reusable reduced accessibility keyframe track easing",
        ),
        "PrototypeAction" => (
            "One thing that happens in a prototype.",
            "prototype go back open overlay dialog menu tooltip sheet toggle close change set value when condition",
        ),
        "PrototypeSettings" => (
            "States, reactions, dragging, values, typing, conditions, scrolling, starting points and recorded tests, set as design.prototype.",
            "prototype value variable input form type field checkbox validation visible scroll sticky fixed start state hover press focus error pair morph test record replay reaction drag gesture tap swipe slider snap spring parallax",
        ),
        "ValueTest" => (
            "Compares a value of a prototype.",
            "prototype condition when compare equal empty length",
        ),
        "Transition" => (
            "How a screen, frame, variant or state comes.",
            "prototype animation push slide dissolve morph smart animate matched motion",
        ),
        "PathData" => ("Contours made of anchors.", "vector path contour anchor"),
        "Anchor" => ("A point on a path and its handles.", "bezier handle vector"),
        "Point" => ("A place or a distance.", "x y offset"),
        "DocumentPatch" => (
            "Settings for set_document: name, slides, fonts, variables, styles, motion styles, themes, variants and the screen light.",
            "document settings variables tokens styles motion reduced theme slides fonts families light lighting sun direction",
        ),
        "PathEdit" => ("One change for EditPath.", "vector anchor handle contour"),
        _ => ("", ""),
    }
}

/// One action of a prototype, whose conditions have actions again. A schema can only say that by
/// name.
fn prototype_action(commands: &[Value]) -> Value {
    let create = commands
        .iter()
        .find(|command| command["properties"]["op"]["const"] == "create");
    let design = create.map(|create| &create["properties"]["node"]["properties"]["design"]);
    let click = design.map(|design| &design["properties"]["interactions"]["properties"]["click"]);
    let mut action = click.map_or(Value::Null, |click| {
        click["anyOf"][0]["properties"]["actions"]["items"].clone()
    });
    for option in action["anyOf"].as_array_mut().into_iter().flatten() {
        for branch in ["then", "otherwise"] {
            if let Some(steps) = option["properties"].get_mut(branch) {
                steps["items"] = json!({ "ts": "PrototypeAction" });
            }
        }
    }
    action
}

fn types(commands: &[Value], action: Value) -> Types {
    let command = |op: &str| {
        let found = commands
            .iter()
            .find(|command| command["properties"]["op"]["const"] == op);
        found
            .map(|command| &command["properties"])
            .unwrap_or(&Value::Null)
    };
    let node = &command("create")["node"];
    let of = |name: &str| node["properties"][name].clone();
    let path = of("path");
    let anchor = path["properties"]["contours"]["items"]["properties"]["anchors"]["items"].clone();
    let paint = of("appearance")["properties"]["fills"]["items"].clone();

    let mut layer = node.clone();
    layer["required"] = json!(["kind"]);
    if let Some(fields) = layer["properties"].as_object_mut() {
        fields.remove("script");
        fields.insert(
            "children".into(),
            json!({ "type": "array", "items": { "ts": "Layer" }, "description": "Only for Insert." }),
        );
    }
    let design = of("design");
    let transition = action["anyOf"][0]["properties"]["transition"].clone();
    let test = design["properties"]["prototype"]["properties"]["visible"]["anyOf"][0]["properties"]
        ["tests"]["items"]
        .clone();
    let interactions = design["properties"]["interactions"].clone();
    let settings = design["properties"]["prototype"].clone();
    let motion = design["properties"]["motion"].clone();
    Types::new(vec![
        ("Transition", transition),
        ("ValueTest", test),
        ("PrototypeAction", action),
        ("PrototypeSettings", settings),
        ("Point", anchor["properties"]["position"].clone()),
        ("Anchor", anchor),
        ("PathData", path),
        ("Fill", of("fill")["anyOf"][0].clone()),
        ("Paint", paint),
        ("Layout", of("layout")),
        ("Appearance", of("appearance")),
        ("Shape", of("shape")),
        ("Typography", of("typography")),
        ("Interactions", interactions),
        (
            "Animation",
            motion["additionalProperties"]["anyOf"][0].clone(),
        ),
        ("Motion", motion),
        ("NodeDesign", design),
        ("Layer", layer),
        ("DocumentPatch", command("set_document")["patch"].clone()),
        ("PathEdit", command("edit_path")["edit"].clone()),
    ])
}

/// Writes the long list of actions once, and its name wherever else it turns up. What a layer
/// looks like in a state is a part of `Layer`.
fn name_parts(schema: &mut Value) {
    match schema {
        Value::Object(fields) => {
            let is_action = fields.get("anyOf").is_some_and(|options| {
                let mut options = options.as_array().into_iter().flatten();
                options.any(|option| option["properties"]["type"]["const"] == "when")
            });
            if is_action {
                *schema = json!({ "ts": "PrototypeAction" });
            } else if is_look(fields) {
                let names = ink_model::STATE_FIELDS.iter();
                let names: Vec<_> = names.map(|name| format!("\"{name}\"")).collect();
                let look = format!("Partial<Pick<Layer, {}>>", names.join(" | "));
                *schema = json!({ "ts": look });
            } else {
                fields.values_mut().for_each(name_parts);
            }
        }
        Value::Array(items) => items.iter_mut().for_each(name_parts),
        _ => {}
    }
}

fn is_look(schema: &Map<String, Value>) -> bool {
    let fields = schema.get("properties").and_then(Value::as_object);
    fields.is_some_and(|fields| {
        let names = ink_model::STATE_FIELDS;
        fields.len() == names.len() && names.iter().all(|name| fields.contains_key(*name))
    })
}

fn index(entries: &[Entry]) -> String {
    let mut text = String::from(
        "Search for one of these names to get its TypeScript and an example, or describe what you want to do.\n",
    );
    for (kind, title) in [
        ("function", "Functions in a program"),
        ("type", "Types"),
        ("command", "For Command({ op })"),
        ("operation", "For Design({ action }) and EditPoints"),
        ("tool", "Tools, for Call and After"),
    ] {
        let names: Vec<_> = entries
            .iter()
            .filter(|entry| entry.kind == kind)
            .map(|entry| entry.name.as_str())
            .collect();
        text += &format!("\n{title}: {}\n", names.join(", "));
    }
    text
}

/// Higher is better. `None` when no word matches.
fn score(entry: &Entry, words: &[String]) -> Option<(usize, usize)> {
    let name = split(&entry.name);
    let extra = split(&entry.words);
    let summary = split(&entry.summary);
    let (mut matched, mut points) = (0, 0);
    for word in words {
        let best = [(&name, 8), (&extra, 4), (&summary, 2)]
            .into_iter()
            .filter_map(|(list, weight)| {
                let whole = list.iter().any(|other| other == word);
                let part = word.len() > 2 && list.iter().any(|other| other.starts_with(word));
                match (whole, part) {
                    (true, _) => Some(weight * 2),
                    (_, true) => Some(weight),
                    _ => None,
                }
            })
            .max();
        if let Some(best) = best {
            matched += 1;
            points += best;
        }
    }
    if entry.kind == "function" {
        points += 1;
    }
    (matched > 0).then_some((matched, points))
}

/// Lowercase words, also from names such as `EditPoints` and `edit_design`. A plural s is dropped.
fn split(text: &str) -> Vec<String> {
    let mut words = vec![String::new()];
    let mut before = ' ';
    for c in text.chars() {
        if !c.is_alphanumeric() || c.is_uppercase() && before.is_lowercase() {
            words.push(String::new());
        }
        if c.is_alphanumeric() {
            words
                .last_mut()
                .expect("never empty")
                .extend(c.to_lowercase());
        }
        before = c;
    }
    words.retain(|word| !word.is_empty());
    for word in &mut words {
        if word.len() > 3 && word.ends_with('s') && !word.ends_with("ss") {
            word.pop();
        }
    }
    words
}

fn first_sentence(text: &str) -> String {
    let end = text.find(". ").map_or(text.len(), |end| end + 1);
    text[..end].into()
}

fn distance(a: &str, b: &str) -> usize {
    let b: Vec<char> = b.chars().collect();
    let mut row: Vec<usize> = (0..=b.len()).collect();
    for (i, from) in a.chars().enumerate() {
        let mut corner = row[0];
        row[0] = i + 1;
        for (j, to) in b.iter().enumerate() {
            let cost = corner + usize::from(from != *to);
            corner = row[j + 1];
            row[j + 1] = cost.min(corner + 1).min(row[j] + 1);
        }
    }
    row[b.len()]
}
