//! Lighter versions of a shader do less work without changing the full one, and what they cost is
//! told apart as an estimate and a measurement.

use ink_model::{
    Command, Document, Effect, EffectKind, Kind, Node, Paint, Patch, Rect, SHADER_PRESETS, Shader,
    ShaderDetail, Source,
};
use ink_owner::Owner;
use ink_scene::{Scene, raster, resolve, tile};
use serde_json::{Value, json};
use tear_pbt::prelude::*;

#[path = "support/budget.rs"]
mod budget;

const RAMP: &str = "void main() {
    vec2 at = gl_FragCoord.xy / uResolution;
    gl_FragColor = vec4(0.25 + 0.5 * at, 0.4, 1.0);
}";

#[derive(Clone, Copy, Debug, Arbitrary)]
struct Case {
    #[arbitrary(with = gens::u8_range(32..=120))]
    width: u8,
    #[arbitrary(with = gens::u8_range(32..=120))]
    height: u8,
    #[arbitrary(with = gens::u8_range(0..=(SHADER_PRESETS.len() - 1) as u8))]
    preset: u8,
    effect: bool,
    lightest: bool,
}

impl Case {
    fn detail(self) -> ShaderDetail {
        if self.lightest {
            ShaderDetail::Light
        } else {
            ShaderDetail::Balanced
        }
    }

    fn size(self) -> [u32; 2] {
        [self.width, self.height].map(u32::from)
    }

    fn preset(self) -> Shader {
        SHADER_PRESETS[usize::from(self.preset)].shader()
    }

    fn page(self, mut shader: Shader, detail: ShaderDetail) -> Document {
        shader.detail = detail;
        let mut node = Node {
            id: "art".into(),
            kind: Kind::Rectangle,
            width: self.width.into(),
            height: self.height.into(),
            ..Node::default()
        };
        if self.effect {
            node.fill = serde_json::from_value(json!({
                "type": "linear",
                "angle": 30,
                "stops": [
                    { "offset": 0, "color": "#E4572E" },
                    { "offset": 1, "color": "#17BEBB" },
                ],
            }))
            .unwrap();
            node.appearance.effects = vec![Effect {
                visible: true,
                kind: EffectKind::Shader(shader),
            }];
        } else {
            node.appearance.fills = vec![Paint {
                source: Source::Shader { shader },
                ..Paint::default()
            }];
        }
        let mut document = Document::default();
        node.page_id = document.pages[0].id.clone();
        document.roots.push(node.id.clone());
        document.nodes.insert(node.id.clone(), node);
        document
    }
}

fn shader(scene: &Scene) -> Shader {
    let look = &scene.get("art").unwrap().node.appearance;
    let paint = look.fills.iter().find_map(|paint| match &paint.source {
        Source::Shader { shader } => Some(shader),
        _ => None,
    });
    let effect = || {
        look.effects.iter().find_map(|effect| match &effect.kind {
            EffectKind::Shader(shader) => Some(shader),
            _ => None,
        })
    };
    paint.or_else(effect).unwrap().clone()
}

fn draw(document: &Document, scene: &Scene, [width, height]: [u32; 2], scale: f32) -> Vec<u8> {
    let view = Rect {
        x: 0.,
        y: 0.,
        width: width as f32,
        height: height as f32,
    };
    raster(document, scene, view, scale).unwrap()
}

#[test]
fn one_shader_can_use_the_whole_capture_budget() {
    let shader = Shader::from_glsl(
        "void main() {
            float x = gl_FragCoord.x;
            for (int i = 0; i < 80; i++) { x = sin(x) + x; }
            gl_FragColor = vec4(fract(gl_FragCoord.x * 0.5), 0.5 + 0.1 * x, 0.0, 1.0);
        }",
    );
    let case = Case {
        width: 100,
        height: 100,
        preset: 0,
        effect: false,
        lightest: false,
    };
    let cost = ink_scene::check_shader(&shader).unwrap();
    let mut document = case.page(shader, ShaderDetail::Full);
    let per_pixel = cost
        .cost_on(ShaderDetail::Full, [100.; 2])
        .estimate
        .work_per_sample;
    let side = (400_000_000. / per_pixel as f32).sqrt().floor() as u32;
    let node = document.nodes.get_mut("art").unwrap();
    node.width = side as f32;
    node.height = side as f32;
    let scene = resolve(&document);
    let pixels = draw(&document, &scene, [side; 2], 1.);
    assert!(pixels[0].abs_diff(64) <= 1);
    assert!(pixels[4].abs_diff(191) <= 1);
}

/// Counts what the renderer ran rather than trusting the setting.
#[tear_pbt::test]
fn lighter_versions_run_fewer_samples(case: Case) {
    let size = case.size();
    let samples = |detail: ShaderDetail| {
        let document = case.page(case.preset(), detail);
        let scene = resolve(&document);
        let shader = shader(&scene);
        let before = scene.shader_cost("art", &shader).unwrap();
        prop_assert!(before.measured.is_none());
        draw(&document, &scene, size, 1.);
        let after = scene.shader_cost("art", &shader).unwrap();
        prop_assert_eq!(before.estimate, after.estimate);
        let timing = after.measured.unwrap();
        prop_assert!(timing.layer_ms.is_finite() && timing.layer_ms >= 0.);
        timing.samples
    };
    let full = samples(ShaderDetail::Full);
    let light = samples(case.detail());
    prop_assert_eq!(full, u64::from(size[0]) * u64::from(size[1]));
    // One more result past each edge, to blend up to it.
    let step = case.detail().step();
    let most: u64 = size
        .iter()
        .map(|side| u64::from(side.div_ceil(step) + 2))
        .product();
    prop_assert!(light <= most && light < full, "{light} of {full}");
}

/// Files from before the setting keep their pixels and their bytes.
#[tear_pbt::test]
fn full_detail_changes_nothing(case: Case) {
    let old = case.page(case.preset(), ShaderDetail::Full);
    let text = serde_json::to_string(&old).unwrap();
    // A GLSL uniform can also be named detail.
    let stored = serde_json::to_value(shader(&resolve(&old))).unwrap();
    prop_assert!(stored.get("detail").is_none());
    let again: Document = serde_json::from_str(&text).unwrap();
    prop_assert_eq!(shader(&resolve(&again)).detail, ShaderDetail::Full);
    let pixels = |document: &Document| draw(document, &resolve(document), case.size(), 1.);
    prop_assert_eq!(pixels(&old), pixels(&again));

    let light = case.page(case.preset(), case.detail());
    let saved: Document = serde_json::from_str(&serde_json::to_string(&light).unwrap()).unwrap();
    prop_assert_eq!(shader(&resolve(&saved)).detail, case.detail());
}

/// Blending between results is exact where the color changes evenly, up to every edge.
#[tear_pbt::test]
fn an_even_ramp_survives_lighter_versions(case: Case) {
    let pixels = |detail| {
        let document = case.page(Shader::from_glsl(RAMP), detail);
        draw(&document, &resolve(&document), case.size(), 1.)
    };
    let (full, light) = (pixels(ShaderDetail::Full), pixels(case.detail()));
    let most = full.iter().zip(&light).map(|(a, b)| a.abs_diff(*b)).max();
    prop_assert!(most.unwrap() <= 2, "{most:?}");
}

/// The estimate follows the setting, whatever the computer or the preset.
#[tear_pbt::test]
fn estimates_scale_with_the_setting(case: Case) {
    let program = ink_scene::check_shader(&case.preset()).unwrap();
    let size = case.size().map(|side| side as f32);
    let [full, light] =
        [ShaderDetail::Full, case.detail()].map(|detail| program.cost_on(detail, size).estimate);
    let step = case.detail().step();
    prop_assert_eq!(full.work_per_sample, light.work_per_sample);
    prop_assert_eq!(full.canvas_step * step, light.canvas_step);
    let shared = light.work_per_pixel * (step * step) as f32;
    prop_assert!((shared - full.work_per_pixel).abs() < 0.01);
}

#[derive(Clone, Copy, Debug, Arbitrary)]
struct Offset {
    #[arbitrary(with = gens::u8_range(0..=60))]
    x: u8,
    #[arbitrary(with = gens::u8_range(0..=60))]
    y: u8,
    #[arbitrary(with = gens::u8_range(1..=2))]
    zoom: u8,
    #[arbitrary(with = gens::u8_range(1..=127))]
    cut: u8,
}

/// Results belong to the page, so tiles and patches of any size meet without a seam.
#[tear_pbt::test]
fn lighter_tiles_meet(case: Case, by: Offset) {
    let code = format!(
        "uniform sampler2D uLayer;
void main() {{
    vec2 p = gl_FragCoord.xy;
    vec2 at = p + vec2({:.1}, {:.1}) * sin(p.yx * 0.07);
    vec4 wave = vec4(0.5 + 0.5 * sin(p.x * 0.2), 0.5 + 0.5 * cos(p.y * 0.15), 0.3, 1.0);
    gl_FragColor = mix(texture2D(uLayer, at / uResolution), wave, 0.5);
}}",
        f32::from(by.x) - 30.,
        f32::from(by.y) - 30.,
    );
    let case = Case {
        effect: true,
        ..case
    };
    let document = case.page(Shader::from_glsl(&code), case.detail());
    let scene = resolve(&document);
    let scale = f32::from(by.zoom);
    let [width, height] = case.size().map(|side| side * u32::from(by.zoom));
    let whole = draw(&document, &scene, case.size(), scale);
    let cut = u32::from(by.cut).min(width - 1);
    let mut most = 0;
    for (left, part) in [(0, cut), (cut, width - cut)] {
        let row = part as usize * 4;
        let pixels = tile(&scene, scale, [left as i32, 0], [part, height])
            .unwrap()
            .unwrap();
        for (y, line) in pixels.chunks_exact(row).enumerate() {
            let start = (y * width as usize + left as usize) * 4;
            for (a, b) in line.iter().zip(&whole[start..start + row]) {
                most = most.max(a.abs_diff(*b));
            }
        }
    }
    prop_assert!(most <= 3, "{most}");
}

/// Reading costs leaves the document alone, and only a real draw gives a time.
#[tear_pbt::test]
fn an_agent_reads_costs_and_picks_a_version() {
    budget::check(Case::arbitrary(), check_costs);
}

fn check_costs(case: Case) {
    let folder = tempfile::tempdir().unwrap();
    let name = folder.path().file_name().unwrap().to_string_lossy();
    let group = format!(
        "tear-costs-{}-{}",
        std::process::id(),
        name.trim_start_matches('.')
    );
    let document = case.page(case.preset(), ShaderDetail::Full);
    let id = document.id.clone();
    let owner = Owner::new(document).unwrap();
    let server = ink_agent::serve(owner.clone(), &group).unwrap();
    let agent = ink_agent::Connection::open(&group, "Tear").unwrap();
    let before = owner.revision();
    let list = |measure: bool| -> Value {
        let params = json!({ "document_id": id, "node_id": "art", "measure": measure });
        agent.call("list_shader_costs", params).unwrap()
    };

    let quiet = list(false);
    let entry = &quiet["shaders"][0];
    prop_assert_eq!(quiet["shaders"].as_array().unwrap().len(), 1);
    prop_assert!(entry["cost"]["measured"].is_null());
    prop_assert!(
        entry["cost"]["estimate"]["work_per_pixel"]
            .as_f64()
            .unwrap()
            > 0.
    );
    prop_assert_eq!(entry["details"].as_array().unwrap().len(), 3);
    let drawn = list(true);
    let measured = &drawn["shaders"][0]["cost"]["measured"];
    prop_assert!(measured["samples"].as_u64().unwrap() > 0);
    prop_assert_eq!(
        &drawn["shaders"][0]["cost"]["estimate"],
        &entry["cost"]["estimate"]
    );
    prop_assert_eq!(owner.revision(), before);

    let wanted = case.detail().name();
    let code = SHADER_PRESETS[usize::from(case.preset)].code;
    let checked = agent
        .call(
            "check_shader",
            json!({ "document_id": id, "code": code, "detail": wanted }),
        )
        .unwrap();
    prop_assert_eq!(&checked["shader"]["detail"], &json!(wanted));
    prop_assert!(checked["cost"]["measured"].is_null());

    let mut look = json!(owner.snapshot().document.nodes["art"].appearance);
    let (list_name, place) = if case.effect {
        ("effects", "/effects/0/kind")
    } else {
        ("fills", "/fills/0/source/shader")
    };
    prop_assert_eq!(
        entry["path"].as_str().unwrap(),
        format!("appearance{}", place.replace('/', "."))
    );
    look.pointer_mut(place).unwrap()["detail"] = json!(wanted);
    let edit = Command::Update {
        id: "art".into(),
        patch: Patch::from_iter([("appearance".into(), json!({ list_name: look[list_name] }))]),
    };
    agent
        .call(
            "apply",
            json!({
                "document_id": id, "request_id": "lighter", "base_revision": before,
                "label": "Use a lighter shader", "commands": [edit],
            }),
        )
        .unwrap();
    let after = list(false);
    prop_assert_eq!(&after["shaders"][0]["detail"], &json!(wanted));
    prop_assert!(after["shaders"][0]["cost"]["measured"].is_null());
    drop(agent);
    drop(server);
}
