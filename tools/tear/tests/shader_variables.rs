//! Shader settings follow variables through themes, edits, moves and saves.

use ink_engine::Engine;
use ink_model::{
    Batch, Command, Document, Kind, Node, Paint, Shader, Source, Style, StyleKind, Term, Theme,
    ThemedValue, Variable, VariableKind, bindable, is_unitless, property_kind, shader_setting,
    shader_setting_kind,
};
use ink_owner::Owner;
use serde_json::{Value, json};
use tear_pbt::prelude::*;

#[path = "shader_variables/pen.rs"]
mod pen;

const CODE: &str = r"
/** @default 0.5 @min 0 @max 1 */ uniform float light;
/** @default #687CF1 */ uniform vec3 tint;
/** @type switch @default 0 */ uniform float invert;
/** @default 0.5,0.5 */ uniform vec2 center;
void mainImage(out vec4 c, in vec2 p) {
    c = vec4(mix(tint * light, vec3(center, 0.0), invert), 1.0);
}";
const FILL: &str = "appearance.fills.0.source.shader";
const EFFECT: &str = "appearance.effects.0.kind";
/// Each setting and the variable it follows.
const LINKS: [(&str, &str); 5] = [
    ("light", "glow"),
    ("tint", "accent"),
    ("invert", "inverted"),
    ("center.0", "focus/x"),
    ("center.1", "focus/y"),
];

fn at(owner: &str, setting: &str) -> String {
    format!("{owner}.pen.uniforms.{setting}")
}

fn hex([r, g, b]: [u8; 3]) -> String {
    format!("#{r:02X}{g:02X}{b:02X}")
}

fn share(value: u8) -> f32 {
    f32::from(value) / 255.
}

/// The value of every setting, in the order of `LINKS`.
type Look = [Term; 5];

fn look(light: u8, tint: [u8; 3], invert: bool, center: [u8; 2]) -> Look {
    [
        Term::Number(share(light)),
        Term::Text(hex(tint)),
        Term::Boolean(invert),
        Term::Number(share(center[0])),
        Term::Number(share(center[1])),
    ]
}

fn paint(shader: Shader) -> Value {
    json!({ "source": { "type": "shader", "shader": shader } })
}

fn effect(shader: Shader) -> Value {
    let mut kind = json!(shader);
    kind["type"] = json!("shader");
    json!({ "kind": kind })
}

fn board(shader: Shader, light: &Look, dark: &Look) -> Document {
    let mut doc = Document::default();
    let mode = vec!["light".to_owned(), "dark".to_owned()];
    doc.design.themes.insert("mode".into(), mode);
    for (index, (_, name)) in LINKS.iter().enumerate() {
        let kind = match light[index] {
            Term::Number(_) => VariableKind::Number,
            Term::Boolean(_) => VariableKind::Boolean,
            _ => VariableKind::Color,
        };
        let mut variable = Variable::new(kind, light[index].clone());
        variable.values.push(ThemedValue {
            value: dark[index].clone(),
            theme: Theme::from([("mode".into(), "dark".into())]),
        });
        doc.design.variables.insert((*name).into(), variable);
    }
    let node = Node {
        id: "box".into(),
        name: "Box".into(),
        kind: Kind::Rectangle,
        page_id: doc.pages[0].id.clone(),
        width: 80.,
        height: 80.,
        ..Node::default()
    };
    let shape = json!({ "appearance": {
        "fills": [paint(shader.clone())], "effects": [effect(shader)],
    } });
    let node = node.patched(shape.as_object().unwrap()).unwrap();
    doc.roots.push(node.id.clone());
    doc.nodes.insert(node.id.clone(), node);
    doc
}

fn apply(engine: &mut Engine, commands: Vec<Command>) -> Result<(), String> {
    let revision = engine.document().revision;
    let batch = Batch {
        author: "designer".into(),
        request_id: format!("edit-{revision}"),
        base_revision: revision,
        label: "Edit".into(),
        commands,
    };
    engine.apply(batch).map(|_| ()).map_err(|e| e.to_string())
}

fn update(engine: &mut Engine, patch: Value) {
    let patch = patch.as_object().unwrap().clone();
    let id = "box".into();
    apply(engine, vec![Command::Update { id, patch }]).unwrap();
}

fn linked(doc: Document, owners: &[&str]) -> Engine {
    let mut engine = Engine::new(doc).unwrap();
    for owner in owners {
        for (setting, name) in LINKS {
            let commands = engine
                .document()
                .bind("box", &at(owner, setting), Some(name));
            apply(&mut engine, commands.unwrap()).unwrap();
        }
    }
    engine
}

fn shown(doc: &Document) -> Node {
    doc.expanded().unwrap().nodes["box"].clone()
}

fn follows(doc: &Document, owner: &str, want: &Look) -> bool {
    let node = shown(doc);
    LINKS.iter().zip(want).all(|((setting, _), want)| {
        shader_setting(&node, &at(owner, setting)).as_ref() == Some(want)
    })
}

fn bindings(doc: &Document) -> usize {
    doc.nodes["box"].design.bindings.len()
}

/// Shaders pasted into Ink store every setting. Imported ones can leave defaults out, or keep
/// labels and separate colour channels.
fn source(imported: bool) -> Shader {
    if imported {
        Shader::from_pen(json!({ "type": "shader", "code": CODE, "uniforms": {
            "tint": { "value": [0., 0.5, 1.], "label": "Ink" }, "other": 7,
        } }))
    } else {
        Shader::from_glsl(CODE)
    }
}

#[tear_pbt::test]
fn every_setting_follows_its_theme_and_survives_a_save(
    a: (u8, [u8; 3], bool, [u8; 2]),
    b: (u8, [u8; 3], bool, [u8; 2]),
    imported: bool,
) {
    let (light, dark) = (look(a.0, a.1, a.2, a.3), look(b.0, b.1, b.2, b.3));
    let mut engine = linked(board(source(imported), &light, &dark), &[FILL, EFFECT]);
    prop_assert!(follows(engine.document(), FILL, &light));
    prop_assert!(follows(engine.document(), EFFECT, &light));

    let commands = engine
        .document()
        .rename_variable("accent", "brand/accent")
        .unwrap();
    apply(&mut engine, commands).unwrap();
    update(
        &mut engine,
        json!({ "design": { "theme": { "mode": "dark" } } }),
    );
    prop_assert!(follows(engine.document(), FILL, &dark));
    prop_assert!(follows(engine.document(), EFFECT, &dark));

    let folder = tempfile::tempdir().unwrap();
    let file = folder.path().join("Shaders.ink");
    let owner = Owner::new(engine.document().clone()).unwrap();
    owner.save_as(&file).unwrap();
    drop(owner);
    let owner = Owner::open(&file).unwrap();
    let doc = &owner.snapshot().document;
    prop_assert_eq!(bindings(doc), 10);
    prop_assert!(follows(doc, FILL, &dark));
    prop_assert!(doc.design_issues().is_empty());
    if imported {
        let node = shown(doc);
        let Source::Shader { shader } = &node.appearance.fills[0].source else {
            panic!("the paint is a shader");
        };
        prop_assert_eq!(&shader.pen_ref()["uniforms"]["tint"]["label"], "Ink");
        prop_assert_eq!(&shader.pen_ref()["uniforms"]["other"], 7);
        prop_assert_eq!(&shader.pen_ref()["code"], CODE);
    }
}

#[tear_pbt::test]
fn a_setting_changed_by_hand_lets_go_alone(value: [u8; 2], choice: u8, tint: [u8; 3]) {
    let look = look(value[0], tint, true, value);
    let mut engine = linked(board(source(false), &look, &look), &[FILL]);
    let mut paints = shown(engine.document()).appearance.fills;
    let Source::Shader { shader } = &mut paints[0].source else {
        panic!("the paint is a shader");
    };
    let [x, y] = value.map(share);
    let (changed, setting) = match choice % 4 {
        0 => (shader.set_uniform("light", json!(2.)), "light"),
        1 => (
            shader.set_uniform("tint", json!(hex([!tint[0], tint[1], tint[2]]))),
            "tint",
        ),
        2 => (shader.set_uniform("invert", json!(0)), "invert"),
        _ => (shader.set_uniform("center", json!([x, y + 2.])), "center.1"),
    };
    prop_assert!(changed);
    update(&mut engine, json!({ "appearance": { "fills": paints } }));
    let own = &engine.document().nodes["box"].design.bindings;
    prop_assert_eq!(own.len(), 4);
    prop_assert!(!own.contains_key(&at(FILL, setting)));

    // An edit elsewhere in the paint leaves the rest linked.
    let mut paints = shown(engine.document()).appearance.fills;
    paints[0].opacity = 0.5;
    update(&mut engine, json!({ "appearance": { "fills": paints } }));
    prop_assert_eq!(bindings(engine.document()), 4);
}

#[tear_pbt::test]
fn bindings_move_with_a_shader(light: u8, tint: [u8; 3], center: [u8; 2]) {
    let look = look(light, tint, true, center);
    let mut engine = linked(board(source(false), &look, &look), &[FILL]);
    let mut paints = shown(engine.document()).appearance.fills;
    let color = "#123456".to_owned();
    paints.insert(0, Paint::new(Source::Solid { color }, Default::default()));
    let next = "appearance.fills.1.source.shader";
    let mut moved = serde_json::Map::new();
    for (setting, name) in LINKS {
        moved.insert(at(FILL, setting), Value::Null);
        moved.insert(at(next, setting), json!(name));
    }
    let patch = json!({ "appearance": { "fills": paints }, "design": { "bindings": moved } });
    update(&mut engine, patch);
    prop_assert_eq!(bindings(engine.document()), 5);
    prop_assert!(follows(engine.document(), next, &look));

    // Without a link the setting keeps the value it showed.
    let path = at(next, "tint");
    let commands = engine.document().bind("box", &path, None).unwrap();
    apply(&mut engine, commands).unwrap();
    prop_assert_eq!(bindings(engine.document()), 4);
    prop_assert!(follows(engine.document(), next, &look));
}

#[tear_pbt::test]
fn new_source_never_breaks_the_document(light: u8, gone: bool) {
    let look = look(light, [1, 2, 3], false, [4, 5]);
    let mut doc = linked(board(source(false), &look, &look), &[FILL])
        .document()
        .clone();
    prop_assert!(doc.design_issues().is_empty());
    let code = if gone {
        CODE.replace("light", "other")
    } else {
        CODE.replace("uniform float light", "uniform vec3 light")
    };
    // A refreshed component can change its shader under bindings that stay.
    let node = doc.nodes.get_mut("box").unwrap();
    let Source::Shader { shader } = &mut node.appearance.fills[0].source else {
        panic!("the paint is a shader");
    };
    *shader = Shader::from_glsl(&code);
    prop_assert!(doc.validate().is_ok());
    let node = shown(&doc);
    prop_assert_eq!(
        shader_setting(&node, &at(FILL, "tint")).as_ref(),
        Some(&look[1])
    );
    prop_assert_ne!(
        shader_setting_kind(&node, &at(FILL, "light")),
        Some(VariableKind::Number)
    );
    let issues = doc.design_issues();
    prop_assert_eq!(issues.len(), 1);
    prop_assert!(issues[0].message.contains("light"));
}

#[tear_pbt::test]
fn only_a_variable_of_the_right_type_fits(first: u8, second: u8) {
    let look = look(first, [second; 3], true, [first, second]);
    let doc = board(source(first % 2 == 0), &look, &look);
    let node = shown(&doc);
    let offered = bindable(&node);
    for (setting, own) in LINKS {
        let path = at(FILL, setting);
        let kind = doc.design.variables[own].kind;
        prop_assert_eq!(shader_setting_kind(&node, &path), Some(kind));
        prop_assert!(offered.iter().any(|p| p.path == path && p.kind == kind));
        // A setting called light is not the light of a glass effect.
        prop_assert_eq!(property_kind(&path), None);
        prop_assert!(is_unitless(&path));
        for (_, name) in LINKS {
            let fits = doc.design.variables[name].kind == kind;
            prop_assert_eq!(doc.bind("box", &path, Some(name)).is_ok(), fits);
        }
    }
    prop_assert!(doc.bind("box", &at(FILL, "missing"), Some("glow")).is_err());
}

#[tear_pbt::test]
fn an_effect_style_keeps_shader_variables(a: u8, b: u8, tint: [u8; 3]) {
    let (light, dark) = (look(a, tint, false, [a, b]), look(b, tint, true, [b, a]));
    let mut engine = linked(board(source(false), &light, &dark), &[EFFECT]);
    let style = Style::of(
        &shown(engine.document()),
        StyleKind::Effects,
        &engine.document().design,
    );
    prop_assert_eq!(style.bindings.len(), 5);
    let commands = engine
        .document()
        .create_style("box", StyleKind::Effects, "Glow");
    apply(&mut engine, commands.unwrap()).unwrap();
    prop_assert_eq!(bindings(engine.document()), 0);
    // The layer's own effects no longer matter.
    update(
        &mut engine,
        json!({ "design": { "theme": { "mode": "dark" } } }),
    );
    prop_assert!(follows(engine.document(), EFFECT, &dark));
    let commands = engine.document().detach_style("box", StyleKind::Effects);
    apply(&mut engine, commands.unwrap()).unwrap();
    prop_assert_eq!(bindings(engine.document()), 5);
    prop_assert!(follows(engine.document(), EFFECT, &dark));
}
