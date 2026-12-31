//! What an agent goes through to write a shader: the reason for a refusal, a draft and the edit.

use base64::{Engine as _, engine::general_purpose::STANDARD};
use ink_model::{Command, Document, Node, Patch, Shader, Source};
use ink_owner::Owner;
use serde_json::{Value, json};
use tear_pbt::prelude::*;

#[path = "support/budget.rs"]
mod budget;

#[derive(Clone, Copy, Debug, Arbitrary)]
struct Place {
    #[arbitrary(with = gens::u8_range(0..=40))]
    above: u8,
    #[arbitrary(with = gens::u8_range(0..=40))]
    below: u8,
    #[arbitrary(with = gens::u8_range(0..=8))]
    mistake: u8,
    comments: bool,
}

const MISTAKES: [(&str, &str); 9] = [
    ("float x = 1.0", "“;”"),
    ("float x = missing;", "“missing” isn’t defined"),
    ("vec3 x = vec2(1.0);", "Expected vec3, but this is vec2"),
    ("float x = blur(1.0);", "“blur(float)” isn’t available"),
    ("while (true) {}", "“while” isn’t supported"),
    ("float x[3];", "Arrays"),
    ("vec2 x = vec2(1.0) + vec3(1.0);", "vec2 and vec3"),
    ("for (int i = 0; i < 300; i++) {}", "256"),
    ("float x = texture(photo, vec2(0.5)).r;", "“photo”"),
];

/// The line is the one with the mistake, wherever it is.
#[tear_pbt::test]
fn a_refusal_names_the_line(place: Place) {
    let filler = if place.comments { "// note\n" } else { "\n" };
    let (mistake, reason) = MISTAKES[usize::from(place.mistake)];
    let above = filler.repeat(place.above.into());
    let below = filler.repeat(place.below.into());
    let code = format!("void main() {{\n{above}{mistake}\n{below}gl_FragColor = vec4(1.0);\n}}");
    let fault = ink_scene::check_shader(&Shader::from_glsl(&code)).unwrap_err();
    prop_assert!(
        fault.message.contains(reason),
        "{mistake}: {}",
        fault.message
    );
    prop_assert_eq!(fault.line, Some(2 + usize::from(place.above)));
}

/// Anything can be checked, and a reported line is always there.
#[tear_pbt::test]
fn a_check_agrees_with_the_preview(raw: Vec<u8>, cut: u16) {
    let whole = guide().remove(0);
    let cut = (0..=usize::from(cut) % (whole.len() + 1))
        .rev()
        .find(|at| whole.is_char_boundary(*at))
        .unwrap();
    for code in [
        String::from_utf8_lossy(&raw).into_owned(),
        whole[..cut].to_owned(),
        format!("{}\n{}", &whole[..cut], String::from_utf8_lossy(&raw)),
    ] {
        let shader = Shader::from_glsl(&code);
        let checked = ink_scene::check_shader(&shader);
        prop_assert_eq!(checked.is_ok(), ink_scene::can_preview_shader(&shader));
        if let Err(fault) = checked {
            prop_assert!(!fault.message.is_empty());
            let lines = code.matches('\n').count() + 1;
            prop_assert!(fault.line.is_none_or(|line| (1..=lines).contains(&line)));
        }
    }
}

/// The GLSL in the built-in guide.
fn guide() -> Vec<String> {
    let skill = ink_script::SKILLS
        .iter()
        .find(|skill| skill.name == "ink-shader")
        .unwrap();
    let blocks = skill.text.split("```glsl").skip(1);
    blocks
        .map(|block| block.split("```").next().unwrap().to_owned())
        .collect()
}

#[tear_pbt::test]
fn the_guide_only_teaches_what_runs(speed: u8) {
    let blocks = guide();
    prop_assert_eq!(blocks.len(), 2);
    for code in blocks {
        let mut shader = Shader::from_glsl(&code);
        prop_assert!(!shader.controls().is_empty());
        if code.contains("speed") {
            shader.set_uniform("speed", json!(f32::from(speed) / 128.));
        }
        let program = ink_scene::check_shader(&shader);
        prop_assert!(program.is_ok(), "{:?}", program.err());
        prop_assert_eq!(
            program.unwrap().animated(),
            speed != 0 || !code.contains("speed")
        );
    }
}

fn png(value: &Value) -> image::RgbaImage {
    let data = STANDARD.decode(value.as_str().unwrap()).unwrap();
    image::load_from_memory(&data).unwrap().to_rgba8()
}

#[derive(Clone, Copy, Debug, Arbitrary)]
struct Draft {
    #[arbitrary(with = gens::u8_range(1..=48))]
    width: u8,
    #[arbitrary(with = gens::u8_range(1..=48))]
    height: u8,
    red: u8,
}

/// A draft leaves the document alone. What it returns can go straight into a fill.
#[tear_pbt::test]
fn an_agent_drafts_then_applies() {
    budget::check(Draft::arbitrary(), check_draft);
}

fn check_draft(draft: Draft) {
    let Draft { width, height, red } = draft;
    let folder = tempfile::tempdir().unwrap();
    let name = folder.path().file_name().unwrap().to_string_lossy();
    let group = format!(
        "tear-shader-{}-{}",
        std::process::id(),
        name.trim_start_matches('.')
    );
    let mut document = Document::default();
    let id = document.id.clone();
    let node = Node {
        id: "art".into(),
        ..Node::default()
    };
    document.roots.push("art".into());
    document.nodes.insert("art".into(), node);
    let owner = Owner::new(document).unwrap();
    let server = ink_agent::serve(owner.clone(), &group).unwrap();
    let agent = ink_agent::Connection::open(&group, "Tear").unwrap();

    let code = "/** @default 0 */ uniform float red;
        void main() { gl_FragColor = vec4(red, min(iTime, 1.0), 0.0, 1.0); }";
    let before = owner.revision();
    let broken = agent
        .call(
            "check_shader",
            json!({ "document_id": id, "code": code.replace("min", "least") }),
        )
        .unwrap();
    prop_assert_eq!(&broken["ok"], &json!(false));
    prop_assert_eq!(&broken["error"]["line"], &json!(2));

    let made = agent
        .call(
            "check_shader",
            json!({
                "document_id": id, "code": code,
                "uniforms": { "red": f32::from(red) / 255. },
                "preview": { "width": width, "height": height, "at_ms": [0, 1000] },
            }),
        )
        .unwrap();
    prop_assert_eq!(&made["ok"], &json!(true));
    prop_assert_eq!(&made["animated"], &json!(true));
    prop_assert_eq!(&made["controls"][0]["name"], &json!("red"));
    for (index, green) in [0, 255].into_iter().enumerate() {
        let picture = png(&made["captures"][index]["png"]);
        prop_assert_eq!(picture.dimensions(), (width.into(), height.into()));
        let got = picture
            .get_pixel(u32::from(width) / 2, u32::from(height) / 2)
            .0;
        prop_assert!(got[0].abs_diff(red) <= 1 && got[1] == green && got[3] == 255);
    }
    prop_assert_eq!(owner.revision(), before);

    let paint = json!({ "source": { "type": "shader", "shader": made["shader"] } });
    let edit = Command::Update {
        id: "art".into(),
        patch: Patch::from_iter([("appearance".into(), json!({ "fills": [paint] }))]),
    };
    agent
        .call(
            "apply",
            json!({
                "document_id": id, "request_id": "shader", "base_revision": before,
                "label": "Add shader", "commands": [edit],
            }),
        )
        .unwrap();
    let after = owner.snapshot().document;
    let Source::Shader { shader } = &after.nodes["art"].appearance.fills[0].source else {
        panic!("the fill is not a shader");
    };
    prop_assert!(ink_scene::can_preview_shader(shader));
    prop_assert_eq!(&shader.pen_ref()["code"], &json!(code));
    drop(agent);
    drop(server);
}
