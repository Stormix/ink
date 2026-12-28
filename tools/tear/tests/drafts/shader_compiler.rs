//! Checks the GLSL interpreter through rendered pixels and its public preview check.

use super::{embedded, pen_picture};
use image::RgbImage;
use ink_model::Shader;
use serde_json::{Value, json};
use tear_pbt::prelude::*;

fn previews(code: &str) -> bool {
    ink_scene::can_preview_shader(&Shader::from_pen(json!({"type":"shader", "code":code})))
}

fn draw(shader: Value) -> image::RgbaImage {
    pen_picture(shader, json!([])).0
}

fn near(got: [u8; 4], want: [u8; 4]) -> bool {
    got.iter().zip(want).all(|(a, b)| a.abs_diff(b) <= 1)
}

/// Each column takes its own path through the calls, loop exits and early returns.
#[tear_pbt::test]
fn control_flow_matches_running_each_pixel(skip: u8, stop: u8, leave: u8, edge: u8) {
    let (skip, stop, leave, edge) = (skip % 14, stop % 30, leave % 190, edge % 18);
    let code = "
        #define TURNS 12
        #ifdef GL_ES
        precision highp float;
        #else
        this branch is never read
        #endif
        uniform float skip;
        const float unit = 1. / 255.;
        float tally(float x, inout float seen) {
            float sum = 0.;
            for (int i = 0; i < TURNS; i++) {
                if (float(i) == skip) continue;
                if (x + float(i) > stop && i != 0) break;
                if (sum > leave) return 200.;
                sum += x;
                ++seen;
            }
            return sum;
        }
        void main() {
            float x = floor(gl_FragCoord.x), seen = 0.;
            float sum = tally(x, seen);
            gl_FragColor = vec4(sum * unit, seen * unit, 0., 1.);
            if (x < edge) return;
            gl_FragColor.b = x < 8. ? 1. : .5;
        }";
    let image = draw(json!({"type":"shader", "code":code, "uniforms":{
        "skip":skip, "stop":stop, "leave":leave, "edge":edge
    }}));
    for x in 0..16u8 {
        let (mut sum, mut seen, mut early) = (0, 0, false);
        for i in 0..12 {
            if i == skip {
                continue;
            }
            if x + i > stop && i != 0 {
                break;
            }
            if sum > leave {
                early = true;
                break;
            }
            sum += x;
            seen += 1;
        }
        let red = if early { 200 } else { sum };
        let blue = match (x < edge, x < 8) {
            (true, _) => 0,
            (_, true) => 255,
            _ => 128,
        };
        let got = image.get_pixel(x.into(), 8).0;
        prop_assert!(
            near(got, [red, seen, blue, 255]),
            "column {x}: {got:?} != {:?}",
            [red, seen, blue, 255]
        );
    }
}

/// Loops may end at a different turn for each pixel when a constant bound still ends them.
#[tear_pbt::test]
fn loops_accept_a_changing_condition_with_a_fixed_bound(bound: u8) {
    let bound = 1 + bound % 20;
    let image = draw(json!({"type":"shader", "uniforms":{"bound":bound}, "code":"
        void main() {
            float turns = 0.;
            for (int i = 0; float(i) < bound && float(i) < gl_FragCoord.x; i++) turns++;
            gl_FragColor = vec4(vec3(turns / 255.), 1.);
        }"}));
    for x in 0..16u8 {
        let want = (x + 1).min(bound);
        prop_assert!(near(
            image.get_pixel(x.into(), 8).0,
            [want, want, want, 255]
        ));
    }
}

#[tear_pbt::test]
fn swizzles_matrices_and_texture_size_keep_their_lanes(a: u8, b: u8, w: u8, h: u8) {
    let (w, h) = (1 + w % 16, 1 + h % 16);
    let (url, _) = embedded(RgbImage::new(w.into(), h.into()));
    let image = draw(json!({"type":"shader", "images":[url],
        "uniforms":{"pair":[f32::from(a) / 255., f32::from(b) / 255.]},
        "code":"
        uniform vec2 pair;
        uniform sampler2D iChannel0;
        void main() {
            mat2 turn = mat2(0., 1., -1., 0.);
            vec2 side = turn * pair;
            vec4 c = vec4(1.);
            c.yx = vec2(textureSize(iChannel0, 0)) / 255.;
            c.b = side.y;
            if (gl_FragCoord.x > 8.) c.zy = vec2(-side.x, (turn * turn * -pair).x);
            gl_FragColor = c;
        }"}));
    prop_assert!(near(image.get_pixel(2, 8).0, [h, w, a, 255]));
    prop_assert!(near(image.get_pixel(13, 8).0, [h, a, b, 255]));
}

/// Broken source is refused or drawn. It never panics or hangs.
#[tear_pbt::test]
fn malformed_source_is_safe(picks: Vec<u8>, raw: Vec<u8>, whole: bool) {
    const WORDS: [&str; 48] = [
        "float",
        "vec2",
        "vec4",
        "mat2",
        "int",
        "bool",
        "const",
        "if",
        "else",
        "for",
        "return",
        "continue",
        "break",
        "x",
        "y",
        "f",
        "gl_FragColor",
        "gl_FragCoord",
        "iTime",
        "(",
        ")",
        "{",
        "}",
        "[",
        "]",
        ";",
        ",",
        ".",
        ".xy",
        ".rgb",
        "=",
        "+=",
        "++",
        "+",
        "-",
        "*",
        "/",
        "<",
        "==",
        "&&",
        "||",
        "!",
        "?",
        ":",
        "0",
        "1.5",
        "texture(iChannel0,",
        "\n#define x ",
    ];
    let soup: Vec<_> = picks
        .iter()
        .map(|i| WORDS[usize::from(*i) % WORDS.len()])
        .collect();
    let soup = soup.join(" ");
    let code = if whole {
        soup
    } else {
        format!(
            "float f(float y) {{ return y; }}
            void main() {{ float x = gl_FragCoord.x; gl_FragColor = vec4(x); {soup} }}"
        )
    };
    draw(json!({"type":"shader", "code":code}));
    previews(&String::from_utf8_lossy(&raw));
}

#[tear_pbt::test]
fn runaway_source_is_refused(extra: u8) {
    let many = 300 + usize::from(extra);
    let main = |body: &str| format!("void main() {{ gl_FragColor = vec4(1.); {body} }}");
    prop_assert!(previews(&main("")));
    let fan: String = (1..12)
        .map(|i| {
            let call = format!("f{}(x)", i - 1);
            let calls = vec![call; 8].join("+");
            format!("float f{i}(float x) {{ return {calls}; }}")
        })
        .collect();
    let doubling: String = (1..20)
        .map(|i| format!("#define M{i} M{0} M{0}\n", i - 1))
        .collect();
    for code in [
        format!("float f(float x) {{ return f(x); }} {}", main("f(1.);")),
        main("for (;;) {}"),
        main("for (int i = 0; i < 1;) {}"),
        main("for (float x = gl_FragCoord.x; x > 0.; x -= 1.) {}"),
        main(&format!("for (int i = 0; i < {many}; i++) {{}}")),
        main(
            "for (int i = 0; i < 250; i++) for (int j = 0; j < 250; j++)
                for (int k = 0; k < 250; k++) gl_FragColor.r += .1;",
        ),
        main(
            "float x = gl_FragCoord.x;
            for (int i = 0; i < 200; i++) for (int j = 0; j < 50; j++) x = sin(x);
            gl_FragColor.r = x;",
        ),
        main(&"if (iTime > 0.) ".repeat(many)),
        main(&"{".repeat(many)),
        format!(
            "float f0(float x) {{ return x; }} {fan} {}",
            main("gl_FragColor.r = f11(iTime);")
        ),
        format!(
            "#define M0 1. +\n{doubling} {}",
            main("gl_FragColor.r = M19 1.;")
        ),
        format!("#define F(x) x\n{}", main("")),
        format!("#ifdef GL_ES\n{}", main("")),
        main("float x = 1.; x.y = 1.;"),
        main("const float x = 1.; x = 2.;"),
        main("vec2 x = vec3(1.);"),
        main("break;"),
        main("discard;"),
        "void main() {}".into(),
    ] {
        prop_assert!(!previews(&code), "accepted {code}");
    }
}
