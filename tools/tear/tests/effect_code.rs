//! Shaders as code for other platforms: what can be exported, what stays adjustable, and text
//! that can't break out of its place in a file.

use base64::{Engine as _, engine::general_purpose::STANDARD};
use ink_model::{
    Document, Effect, EffectKind, Mix, Node, Paint, SHADER_PRESETS, Shader, ShaderValue, Source,
};
use ink_owner::Owner;
use ink_scene::{EffectCode, EffectSource, EffectTarget, effect_code, effect_problems};
use serde_json::json;
use tear_pbt::prelude::*;

fn code(name: &str, shader: Shader) -> Result<EffectCode, Vec<String>> {
    effect_code(
        &EffectSource::new(name, shader, [320., 180.]),
        &EffectTarget::ALL,
    )
}

fn file<'a>(code: &'a EffectCode, end: &str) -> &'a str {
    let file = code.files.iter().find(|file| file.path.ends_with(end));
    &file.unwrap_or_else(|| panic!("no {end}")).text
}

/// The program of the web version, without the settings around it.
fn fragment(code: &EffectCode) -> &str {
    let module = file(code, "web/effect.js");
    let start = module.find("const FRAGMENT").unwrap();
    let end = module.find("export const controls").unwrap();
    &module[start..end]
}

#[derive(Clone, Copy, Debug, Arbitrary)]
struct Pick {
    #[arbitrary(with = gens::u8_range(0..=(SHADER_PRESETS.len() - 1) as u8))]
    preset: u8,
    #[arbitrary(with = gens::u8_range(0..=100))]
    along: u8,
    targets: u8,
}

/// Every preset either has code for all platforms or names what is in the way.
#[tear_pbt::test]
fn presets_export_or_explain(pick: Pick) {
    let preset = &SHADER_PRESETS[usize::from(pick.preset) % SHADER_PRESETS.len()];
    let shader = preset.shader();
    let problems = effect_problems(&shader);
    let made = code(preset.name, shader.clone());
    prop_assert_eq!(made.is_ok(), problems.is_empty());
    let made = made.unwrap();
    prop_assert_eq!(&made.slug, preset.id);
    for file in &made.files {
        prop_assert!(!file.text.contains("@@"), "{}", file.path);
        prop_assert!(!file.text.contains("//#"), "{}", file.path);
        let pairs = [('{', '}'), ('(', ')'), ('[', ']')];
        let count = |c: char| file.text.matches(c).count();
        // Prose can hold a lone bracket, code can't.
        if !file.path.ends_with(".md") {
            prop_assert!(
                pairs
                    .iter()
                    .all(|(open, close)| count(*open) == count(*close)),
                "{}",
                file.path
            );
        }
    }

    // Fewer platforms only leave files out.
    let chosen: Vec<_> = EffectTarget::ALL
        .into_iter()
        .enumerate()
        .filter_map(|(bit, target)| (pick.targets & (1 << bit) != 0).then_some(target))
        .collect();
    let source = EffectSource::new(preset.name, shader, [320., 180.]);
    let some = effect_code(&source, &chosen).unwrap();
    for file in some.files.iter().filter(|file| file.path != "README.md") {
        prop_assert!(made.files.contains(file), "{}", file.path);
    }
}

/// A setting is a parameter: its value moves to the defaults and never into the program.
#[tear_pbt::test]
fn settings_stay_adjustable(pick: Pick) {
    let preset = &SHADER_PRESETS[usize::from(pick.preset) % SHADER_PRESETS.len()];
    let shader = preset.shader();
    let Ok(before) = code(preset.name, shader.clone()) else {
        return;
    };
    prop_assert!(!before.settings.is_empty());
    for control in shader.controls() {
        let ShaderValue::Number { min, max, .. } = control.value else {
            continue;
        };
        let Some(at) = before.settings.iter().position(|s| s.name == control.name) else {
            continue;
        };
        let value = min + (max - min) * f32::from(pick.along) / 100.;
        let mut changed = shader.clone();
        changed.set_uniform(&control.name, json!(value));
        let after = code(preset.name, changed).unwrap();
        prop_assert_eq!(fragment(&before), fragment(&after));
        prop_assert!((after.settings[at].value[0] - value).abs() <= f32::EPSILON * value.abs());
    }
}

/// Glass needs the foreground and the backdrop as separate inputs on every platform.
#[test]
fn backgrounds_are_separate_from_content() {
    for preset in SHADER_PRESETS {
        let made = code(preset.name, preset.shader()).unwrap();
        let data: serde_json::Value = serde_json::from_str(file(&made, "effect.json")).unwrap();
        if data["needs_backdrop"] == true {
            assert!(fragment(&made).contains("texture(ink_background,"));
            assert!(file(&made, ".tsx").contains("props.backdrop"));
            assert!(file(&made, ".metal").contains("ink_backdrop(ink_background,"));
            assert!(file(&made, "Effect.kt").contains("setInputShader(\"ink_background\""));
            assert!(file(&made, ".swift").contains(".image(backdrop)"));
        } else {
            assert!(!fragment(&made).contains("ink_background"));
        }
    }
    let preset = SHADER_PRESETS
        .iter()
        .find(|p| p.id == "displacement")
        .unwrap();
    let mut shader = preset.shader();
    let made = code(preset.name, shader.clone()).unwrap();
    assert!(fragment(&made).contains("ink_background"));
    shader.set_uniform("showBackdrop", json!(0));
    let made = code(preset.name, shader).unwrap();
    assert!(!fragment(&made).contains("ink_background"));
    assert!(
        made.settings
            .iter()
            .all(|setting| setting.name != "showBackdrop")
    );
}

/// A number that sets the turns of a loop can't change later, so it keeps its value.
#[tear_pbt::test]
fn loop_counts_are_fixed(turns: u8) {
    let turns = 1 + turns % 12;
    let shader = Shader::from_glsl(&format!(
        "/** @label Layers @default {turns} @min 1 @max 12 */ uniform int layers;
        /** @label Light @default 0.1 */ uniform float light;
        void main() {{
            float sum = 0.0;
            for (int i = 0; i < layers; i++) {{ sum += light * float(i); }}
            gl_FragColor = vec4(sum, light, 0.0, 1.0);
        }}"
    ));
    let made = code("Loop", shader).unwrap();
    let names: Vec<_> = made.settings.iter().map(|s| s.name.as_str()).collect();
    prop_assert_eq!(names, vec!["light"]);
    prop_assert!(made.warnings[0].starts_with("Layers keeps its value"));
}

#[test]
fn what_only_ink_has_is_refused() {
    let refused = |body: &str| {
        let shader = Shader::from_glsl(&format!("void main() {{ {body} }}"));
        effect_problems(&shader).join(" ")
    };
    let background = Shader::from_glsl("void main(){ gl_FragColor = texture(uBackdrop, vUv); }");
    let made = code("Backdrop", background).unwrap();
    assert!(fragment(&made).contains("ink_background"));
    assert!(!fragment(&made).contains("ink_content"));
    let broken = refused("gl_FragColor = missing;");
    assert!(
        broken.contains("Line 1") && broken.contains("missing"),
        "{broken}"
    );
    let zero = refused("gl_FragColor = vec4(iTime / 0.0);");
    assert!(zero.contains("divides by zero"), "{zero}");

    let mut masked = Shader::from_glsl("void main() { gl_FragColor = vec4(1.0); }");
    masked.set_mask(Some("asset".into()));
    assert!(effect_problems(&masked)[0].contains("mask"));
}

/// Names come from people, so they can hold anything.
#[tear_pbt::test]
fn names_cannot_break_the_files(name: String, label: String) {
    let label = label.replace(['@', '*', '/', ';'], " ");
    let shader = Shader::from_glsl(&format!(
        "/** @label {label}</script>$x\"'\\ @default 0.5 */ uniform float repeat;
        /** @default 0.5 */ uniform float repeat_;
        /** @default 1 */ uniform float a__b;
        void main() {{ gl_FragColor = vec4(repeat, repeat_, a__b, 1.0); }}"
    ));
    let name = format!("{name}</script>*/ /* \u{2028}");
    let made = code(&name, shader).unwrap();
    let mut keys: Vec<_> = made.settings.iter().map(|s| s.key.clone()).collect();
    prop_assert_eq!(keys.len(), 3);
    prop_assert!(!keys.contains(&"repeat".into()), "a keyword in Swift");
    keys.sort();
    keys.dedup();
    prop_assert_eq!(keys.len(), 3);
    for key in &keys {
        prop_assert!(key.starts_with(|c: char| c.is_ascii_lowercase()));
        prop_assert!(key.chars().all(|c| c.is_ascii_alphanumeric()));
    }
    prop_assert_eq!(file(&made, "index.html").matches("</script>").count(), 1);
    prop_assert!(!fragment(&made).contains("a__b"));
    prop_assert!(!file(&made, "MainActivity.kt").contains("t>$x"));
    prop_assert!(made.files.iter().all(|file| {
        file.path.is_ascii() && !file.path.contains("..") && !file.path.starts_with('/')
    }));
    prop_assert!(
        made.slug
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-')
    );
}

fn number(bytes: &[u8], at: usize, size: usize) -> usize {
    let digits = bytes[at..at + size].iter().rev();
    digits.fold(0, |sum, byte| sum << 8 | usize::from(*byte))
}

/// Follows the directory at the end of a zip, the way other programs do.
fn unzip(zip: &[u8]) -> Vec<(String, Vec<u8>)> {
    let end = zip.len() - 22;
    assert_eq!(&zip[end..end + 4], b"PK\x05\x06");
    let mut at = number(zip, end + 16, 4);
    assert_eq!(at + number(zip, end + 12, 4), end);
    let mut out = Vec::new();
    for _ in 0..number(zip, end + 10, 2) {
        assert_eq!(&zip[at..at + 4], b"PK\x01\x02");
        let (size, name) = (number(zip, at + 24, 4), number(zip, at + 28, 2));
        let path = String::from_utf8(zip[at + 46..at + 46 + name].to_vec()).unwrap();
        let start = number(zip, at + 42, 4);
        assert_eq!(&zip[start..start + 4], b"PK\x03\x04");
        assert_eq!(zip[start + 14..start + 26], zip[at + 16..at + 28]);
        let data = start + 30 + number(zip, start + 26, 2);
        out.push((path, zip[data..data + size].to_vec()));
        at += 46 + name;
    }
    assert_eq!(at, end);
    out
}

#[test]
fn the_zip_holds_every_file() {
    let made = code("Aurora", SHADER_PRESETS[1].shader()).unwrap();
    let found = unzip(&made.zip());
    assert_eq!(found.len(), made.files.len());
    for ((path, text), file) in found.iter().zip(&made.files) {
        assert_eq!(path, &format!("aurora/{}", file.path));
        assert_eq!(text, file.text.as_bytes());
    }
}

/// An agent chooses a place and gets the files, all without an edit.
#[test]
fn an_agent_exports_a_layer() {
    let folder = tempfile::tempdir().unwrap();
    let name = folder.path().file_name().unwrap().to_string_lossy();
    let name = name.trim_start_matches('.');
    let group = format!("tear-effect-{}-{name}", std::process::id());
    let preset = |id: &str| SHADER_PRESETS.iter().find(|p| p.id == id).unwrap().shader();
    let mut document = Document::default();
    let id = document.id.clone();
    let mut node = Node {
        id: "art".into(),
        name: "Hero".into(),
        width: 300.,
        height: 200.,
        ..Node::default()
    };
    let source = Source::Shader {
        shader: preset("aurora"),
    };
    node.appearance.fills = vec![Paint::new(source, Mix::default())];
    node.appearance.effects = vec![Effect {
        visible: true,
        kind: EffectKind::Shader(preset("lens")),
    }];
    let number = 1 + usize::from(node.fill.is_some());
    document.roots.push("art".into());
    document.nodes.insert("art".into(), node);
    let owner = Owner::new(document).unwrap();
    let server = ink_agent::serve(owner.clone(), &group).unwrap();
    let agent = ink_agent::Connection::open(&group, "Tear").unwrap();
    let before = owner.revision();
    let call = |params: serde_json::Value| {
        let mut params = params;
        params["document_id"] = json!(id);
        agent.call("export_effect", params)
    };

    let unsure = call(json!({ "node_id": "art" })).unwrap_err();
    assert!(unsure["message"].as_str().unwrap().contains("effect 1"));

    let effect = json!({ "list": "effect", "number": 1 });
    let lens = call(json!({ "node_id": "art", "place": effect, "output": "files" })).unwrap();
    assert_eq!(lens["ok"], json!(true));
    let manifest = lens["files"]
        .as_array()
        .unwrap()
        .iter()
        .find(|f| f["path"] == "effect.json")
        .unwrap();
    let meta: serde_json::Value = serde_json::from_str(manifest["text"].as_str().unwrap()).unwrap();
    assert_eq!(meta["needs_backdrop"], json!(true));

    let fill = json!({ "list": "fill", "number": number });
    let made = call(json!({
        "node_id": "art", "place": fill, "output": "files",
        "targets": ["android"], "uniforms": { "speed": 0.75 },
    }))
    .unwrap();
    assert_eq!(made["ok"], json!(true));
    let files = made["files"].as_array().unwrap();
    let text = |end: &str| {
        let file = files
            .iter()
            .find(|f| f["path"].as_str().unwrap().ends_with(end));
        file.unwrap()["text"].as_str().unwrap().to_owned()
    };
    assert!(text("AuroraEffect.kt").contains("var speed = 0.75f"));
    assert!(text("MainActivity.kt").contains("dp(300f), dp(200f)"));
    assert!(
        files
            .iter()
            .all(|f| !f["path"].as_str().unwrap().starts_with("web/"))
    );

    let zip = call(json!({ "preset": "silk" })).unwrap();
    let bytes = STANDARD.decode(zip["data"].as_str().unwrap()).unwrap();
    assert_eq!(unzip(&bytes).len(), zip["files"].as_array().unwrap().len());
    let checked = call(json!({ "preset": "silk", "output": "check" })).unwrap();
    assert!(checked["data"].is_null());
    assert_eq!(owner.revision(), before);
    drop(agent);
    drop(server);
}
