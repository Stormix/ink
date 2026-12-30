use ink_model::{Shader, ShaderValue};
use serde_json::json;
use tear_pbt::prelude::*;

#[tear_pbt::test]
fn presets_survive_editing_and_draw_at_any_time(tick: u16, x: u8, y: u8) {
    use ink_model::SHADER_PRESETS;
    use ink_scene::shader::{Frame, TEXTURES, compile};
    let mut ids = std::collections::HashSet::new();
    prop_assert_eq!(SHADER_PRESETS.len(), 51);
    for preset in SHADER_PRESETS {
        prop_assert!(ids.insert(preset.id));
        let shader = preset.shader();
        let controls = shader.controls();
        prop_assert!(!controls.is_empty(), "{}", preset.id);
        prop_assert!(controls.iter().all(|c| !c.label.contains(['*', '@'])), "{}", preset.id);
        let saved = serde_json::to_vec(&shader).unwrap();
        let restored: Shader = serde_json::from_slice(&saved).unwrap();
        prop_assert_eq!(restored.preset().map(|p| p.id), Some(preset.id));
        let program = compile(&restored).unwrap_or_else(|| panic!("Cannot draw {}", preset.id));
        let mut run = program.start(Frame {
            size: [256., 256.],
            textures: [[256., 256.]; TEXTURES],
            pointer: [x as f32, y as f32],
            time: tick as f32 / 60.,
        });
        let sample = |slot: u8, uv: [f32; 2]| {
            [uv[0].clamp(0., 1.), uv[1].clamp(0., 1.), slot as f32 * 0.1, 1.]
        };
        let color = run.pixel([x as f32 + 0.5, y as f32 + 0.5], 5., &sample);
        prop_assert!(color.iter().all(|c| c.is_finite()), "{}", preset.id);
    }
}

#[tear_pbt::test]
fn switching_finishes_keeps_the_gradient(x: u8, y: u8, angle: i8) {
    let mut finishes = ink_model::SHADER_PRESETS
        .iter()
        .filter(|p| p.category == "Gradient finishes");
    let mut shader = finishes.next().unwrap().shader();
    shader.set_uniform("colorB", json!("#592EAD"));
    shader.set_uniform("center", json!([x as f32 / 255., y as f32 / 255.]));
    shader.set_uniform("gradientAngle", json!(angle));
    shader.set_uniform("spread", json!(0.7));
    let gradient = shader.pen_ref()["uniforms"].as_object().unwrap().clone();
    prop_assert_eq!(finishes.clone().count(), 9);
    for finish in finishes {
        prop_assert!(finish.apply_to(&mut shader));
        prop_assert_eq!(shader.preset().unwrap().id, finish.id);
        for (name, value) in &gradient {
            prop_assert_eq!(&shader.pen_ref()["uniforms"][name], value);
        }
        prop_assert!(ink_scene::can_preview_shader(&shader), "{}", finish.id);
        prop_assert!(!finish.apply_to(&mut shader));
    }
}

#[tear_pbt::test]
fn pasted_controls_keep_their_types(amount: u8, flag: bool, x: u8, y: u8) {
    let code = r#"
    precision highp float;
    /** @resolution */ uniform vec2 res;
    /** @time */ uniform float clock;
    float unit(float x) { return clamp(x, 0.0, 1.0); }
    /** @label Weight @min -1 @max 2 @step 0.1 @default 0.25 */
    uniform float amount;
    // uniform float hidden;
    /** @default #4488FF */ uniform vec3 tint;
    /** @type switch @default 1 */ uniform float invert;
    /** @default 0.2,0.7 */ uniform highp vec2 center;
    void mainImage(out vec4 c,in vec2 p){
        vec2 uv=p/res;
        float v=unit(length(uv-center)) * amount;
        c=vec4(mix(tint,vec3(v),invert),1.0);
    }
    "#;
    let mut shader = Shader::from_glsl(code);
    let controls = shader.controls();
    prop_assert_eq!(controls.len(), 4);
    prop_assert_eq!(&controls[0].label, "Weight");
    prop_assert!(matches!(
        controls[0].value,
        ShaderValue::Number {
            value: 0.25,
            min: -1.,
            max: 2.,
            step: 0.1
        }
    ));
    prop_assert!(
        matches!(&controls[1].value,ShaderValue::Color(v) if v.eq_ignore_ascii_case("#4488FF"))
    );
    prop_assert!(matches!(controls[2].value, ShaderValue::Switch(true)));
    prop_assert!(matches!(controls[3].value, ShaderValue::Point([0.2, 0.7])));
    prop_assert!(ink_scene::can_preview_shader(&shader));
    let before = shader.clone();
    let at = [x as f32 / 255., y as f32 / 255.];
    shader.set_uniform("center", json!(at));
    shader.set_uniform("amount", json!(amount as f32 / 255.));
    shader.set_uniform("invert", json!(u8::from(flag)));
    prop_assert!(ink_scene::can_preview_shader(&shader));
    prop_assert_eq!(&shader.pen_ref()["uniforms"]["center"], &json!(at));
    prop_assert_eq!(&before.pen_ref()["uniforms"]["amount"], &json!(0.25));
    prop_assert_eq!(&shader.pen_ref()["code"], code);
}

#[tear_pbt::test]
fn editing_imported_uniforms_retains_their_metadata(r: u8, g: u8, b: u8) {
    let mut shader = Shader::from_pen(
        json!({"type":"shader","uniforms":{"tint":{"value":[0.,0.,0.],"label":"Ink"},"unknown":123}}),
    );
    shader.set_uniform("tint", json!(format!("#{r:02X}{g:02X}{b:02X}")));
    let uniforms = &shader.pen_ref()["uniforms"];
    prop_assert_eq!(
        &uniforms["tint"]["value"],
        &json!([r as f64 / 255., g as f64 / 255., b as f64 / 255.])
    );
    prop_assert_eq!(&uniforms["tint"]["label"], "Ink");
    prop_assert_eq!(&uniforms["unknown"], 123);
}
