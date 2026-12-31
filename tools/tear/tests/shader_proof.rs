//! A shader drawn on its layer before the edit: the pictures, the measurements and the patch.

use base64::{Engine as _, engine::general_purpose::STANDARD};
use ink_agent::{Connection, Finding, ShaderProof};
use ink_model::{Command, Document, Fill, Node, Patch, Rect, Shader, Source};
use ink_owner::Owner;
use serde_json::{Value, json};
use tear_pbt::prelude::*;

#[path = "support/budget.rs"]
mod budget;

const PAGE: &str = "page-1";

#[derive(Clone, Copy, Debug, Arbitrary)]
struct Scene {
    #[arbitrary(with = gens::u8_range(20..=64))]
    width: u8,
    #[arbitrary(with = gens::u8_range(20..=64))]
    height: u8,
    #[arbitrary(with = gens::u8_range(0..=60))]
    x: u8,
    back: [u8; 3],
    /// The layer has a fill of its own.
    filled: bool,
    /// Shaders that are there already.
    #[arbitrary(with = gens::u8_range(0..=2))]
    more: u8,
}

fn solid([r, g, b]: [u8; 3]) -> Option<Fill> {
    let color = format!("#{r:02X}{g:02X}{b:02X}");
    Some(Fill::Solid { color })
}

/// A layer called art over a larger one.
fn document(scene: Scene) -> Document {
    let mut document = Document::default();
    let back = Node {
        id: "back".into(),
        x: -200.,
        y: -200.,
        width: 700.,
        height: 700.,
        fill: solid(scene.back),
        ..Node::default()
    };
    let mut art = Node {
        id: "art".into(),
        x: scene.x.into(),
        width: scene.width.into(),
        height: scene.height.into(),
        fill: solid([40, 90, 160]).filter(|_| scene.filled),
        ..Node::default()
    };
    for _ in 0..scene.more {
        let shader = Shader::from_glsl("void main() { gl_FragColor = vec4(0.1, 0.4, 0.2, 0.5); }");
        let source = Source::Shader { shader };
        art.appearance
            .fills
            .push(ink_model::Paint::new(source, Default::default()));
    }
    for node in [back, art] {
        document.roots.push(node.id.clone());
        document.nodes.insert(node.id.clone(), node);
    }
    document
}

fn group(folder: &tempfile::TempDir) -> String {
    let name = folder.path().file_name().unwrap().to_string_lossy();
    let name = name.trim_start_matches('.');
    format!("tear-proof-{}-{name}", std::process::id())
}

fn page(document: &Document) -> ink_scene::Scene {
    ink_scene::resolve(&document.page_view(PAGE).unwrap())
}

const RIPPLE: &str = "void mainImage(out vec4 color, in vec2 point) {
    vec2 uv = point / iResolution.xy;
    vec3 seen = texture(uLayer, uv).rgb;
    color = vec4(mix(seen, vec3(uv, fract(0.2 + iTime * 0.37)), 0.7), 1.0);
}";

/// The sheet has the pixels the design has after the patch, and asking changes nothing.
#[tear_pbt::test]
fn the_sheet_shows_what_the_patch_makes() {
    let inputs = (Scene::arbitrary(), bool::arbitrary(), bool::arbitrary());
    budget::check(inputs, check_sheet);
}

fn check_sheet((scene, effect, last): (Scene, bool, bool)) {
    let before = document(scene);
    let entries = usize::from(scene.filled) + usize::from(scene.more);
    let (stack, number) = match (effect, last) {
        (true, _) => ("effect", 1),
        (false, true) => ("fill", entries + 1),
        (false, false) => ("fill", 1),
    };
    let folder = tempfile::tempdir().unwrap();
    let group = group(&folder);
    let owner = Owner::new(before.clone()).unwrap();
    let server = ink_agent::serve(owner.clone(), &group).unwrap();
    let agent = Connection::open(&group, "Tear").unwrap();
    let revision = owner.revision();
    let moments = [0., 700., 1600.];
    let made = agent
        .call(
            "check_shader",
            json!({
                "document_id": before.id, "code": RIPPLE,
                "layer": { "node_id": "art", stack: number, "at_ms": moments },
            }),
        )
        .unwrap();
    prop_assert_eq!(owner.revision(), revision);
    prop_assert_eq!(&made["ok"], &json!(true));
    prop_assert!(made["shader"].is_null());

    let patch: Patch = serde_json::from_value(made["patch"].clone()).unwrap();
    let edit = Command::Update {
        id: "art".into(),
        patch,
    };
    agent
        .call(
            "apply",
            json!({
                "document_id": before.id, "request_id": "shader", "base_revision": revision,
                "label": "Add shader", "commands": [edit],
            }),
        )
        .unwrap();
    let after = owner.snapshot().document;
    if !effect {
        let kept = entries.max(number);
        let art = &after.nodes["art"];
        prop_assert_eq!(
            usize::from(art.fill.is_some()) + art.appearance.fills.len(),
            kept
        );
    }

    let sheet = &made["captures"][0];
    let png = STANDARD.decode(sheet["png"].as_str().unwrap()).unwrap();
    let picture = image::load_from_memory(&png).unwrap().to_rgba8();
    let area: Rect = serde_json::from_value(made["proof"]["bounds"].clone()).unwrap();
    let scale = made["proof"]["scale"].as_f64().unwrap() as f32;
    let shown = page(&after);
    prop_assert_eq!(sheet["cells"].as_array().unwrap().len(), 4);
    for (index, ms) in moments.into_iter().enumerate() {
        let cell: [u32; 4] = serde_json::from_value(sheet["cells"][index + 1].clone()).unwrap();
        let [x, y, width, height] = cell;
        let expected = ink_scene::raster(&after, &shown.at(ms), area, scale).unwrap();
        prop_assert_eq!(expected.len(), (width * height * 4) as usize);
        let cut = image::imageops::crop_imm(&picture, x, y, width, height).to_image();
        prop_assert!(cut.into_raw() == expected, "{ms} ms differs");
    }
    drop(agent);
    drop(server);
}

#[derive(Clone, Copy, Debug, Arbitrary)]
enum Fault {
    None,
    Clear,
    Late,
    Still,
    Flat,
    White,
    Broken,
}

impl Fault {
    fn code(self) -> &'static str {
        match self {
            Self::None => RIPPLE,
            Self::Clear => "void main() { gl_FragColor = vec4(0.0); }",
            Self::Late => {
                "void main() { vec2 uv = gl_FragCoord.xy / iResolution.xy;
                gl_FragColor = vec4(uv, 0.5 + 0.1 * sin(iTime), step(0.2, iTime)); }"
            }
            Self::Still => {
                "void main() { vec2 uv = gl_FragCoord.xy / iResolution.xy;
                gl_FragColor = vec4(uv, 0.5 + 0.0001 * sin(iTime), 1.0); }"
            }
            Self::Flat => "void main() { gl_FragColor = vec4(0.5, 0.2, 0.7, 1.0); }",
            Self::White => {
                "void main() { float across = gl_FragCoord.x / iResolution.x;
                gl_FragColor = vec4(vec3(step(0.5, across)), 1.0); }"
            }
            Self::Broken => "void main() { gl_FragColor = missing; }",
        }
    }
}

fn with_fill(document: &Document, code: &str) -> Document {
    let mut after = document.clone();
    let source = Source::Shader {
        shader: Shader::from_glsl(code),
    };
    let art = after.nodes.get_mut("art").unwrap();
    art.appearance
        .fills
        .push(ink_model::Paint::new(source, Default::default()));
    after
}

/// Each planted fault is named, and a healthy shader has none.
#[tear_pbt::test]
fn a_proposal_reports_its_faults(scene: Scene, fault: Fault) {
    // Colors that none of the shaders draws.
    let scene = Scene {
        back: [90, 30, 20],
        ..scene
    };
    let before = document(scene);
    let after = with_fill(&before, fault.code());
    let proof = ShaderProof::of_change(&before, &after, PAGE)
        .unwrap()
        .unwrap();
    let kinds: Vec<_> = proof.findings.iter().map(Finding::kind).collect();
    let expected = match fault {
        Fault::None => vec![],
        Fault::Clear => vec!["unseen"],
        Fault::Late => vec!["blank"],
        Fault::Still => vec!["still"],
        Fault::Flat => vec!["flat"],
        Fault::White => vec!["clipped"],
        Fault::Broken => vec!["broken", "unseen"],
    };
    prop_assert_eq!(kinds, expected);
    if matches!(fault, Fault::Late) {
        prop_assert_eq!(&proof.findings, &vec![Finding::Blank(vec![0.])]);
    }
    let moves = matches!(fault, Fault::None | Fault::Late | Fault::Still);
    prop_assert_eq!(proof.frames.len(), if moves { 4 } else { 1 });
    prop_assert!(proof.frames.iter().all(|f| (0. ..=1.).contains(&f.changed)));
}

/// Edits that leave shaders alone need no frames.
#[tear_pbt::test]
fn other_edits_have_no_frames(scene: Scene, color: [u8; 3]) {
    let before = with_fill(&document(scene), RIPPLE);
    let mut after = before.clone();
    after.nodes.get_mut("back").unwrap().fill = solid(color);
    after.nodes.get_mut("art").unwrap().x += 5.;
    prop_assert!(
        ShaderProof::of_change(&before, &after, PAGE)
            .unwrap()
            .is_none()
    );
}

/// A number past the end, none or several are refused before anything is drawn.
#[tear_pbt::test]
fn a_wrong_place_is_refused() {
    budget::check((Scene::arbitrary(), u8::arbitrary()), check_wrong_place);
}

fn check_wrong_place((scene, past): (Scene, u8)) {
    let before = document(scene);
    let folder = tempfile::tempdir().unwrap();
    let group = group(&folder);
    let owner = Owner::new(before.clone()).unwrap();
    let server = ink_agent::serve(owner.clone(), &group).unwrap();
    let agent = Connection::open(&group, "Tear").unwrap();
    let entries = usize::from(scene.filled) + usize::from(scene.more);
    for layer in [
        json!({ "node_id": "art" }),
        json!({ "node_id": "art", "fill": 1, "effect": 1 }),
        json!({ "node_id": "art", "fill": 0 }),
        json!({ "node_id": "art", "fill": entries + 2 + usize::from(past) }),
        json!({ "node_id": "art", "stroke": 1 }),
        json!({ "node_id": "art", "fill": 1, "at_ms": [] }),
        json!({ "node_id": "gone", "fill": 1 }),
    ] {
        let answer: Result<Value, Value> = agent.call(
            "check_shader",
            json!({ "document_id": before.id, "code": RIPPLE, "layer": layer }),
        );
        prop_assert!(answer.is_err(), "{layer} was accepted");
    }
    prop_assert_eq!(owner.revision(), before.revision);
    drop(agent);
    drop(server);
}
