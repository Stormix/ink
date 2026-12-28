//! Drawing a block of shader pixels must give exactly what drawing each one gives.

use ink_model::Shader;
use ink_scene::shader::{Frame, Program, TEXTURES, compile};
use serde_json::json;
use tear_pbt::prelude::*;

/// Repeatable choices from the generated input.
struct Dice(u64);

impl Dice {
    fn new(a: u16, b: u16) -> Self {
        Self((u64::from(a) << 16) | u64::from(b))
    }

    fn roll(&mut self) -> u32 {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        ((z ^ (z >> 31)) >> 32) as u32
    }

    fn within(&mut self, limit: f32) -> f32 {
        (self.roll() as f32 / u32::MAX as f32 * 2. - 1.) * limit
    }

    /// Ordinary pixels, zeros, values far away and any bits at all, including NaN.
    fn number(&mut self) -> f32 {
        match self.roll() % 12 {
            0 => 0.,
            1 => -0.,
            2 => f32::from_bits(self.roll()),
            3 => self.within(1e9),
            4 => self.within(1.),
            5 => (self.roll() % 9) as f32 - 4.,
            _ => (self.roll() % 400) as f32 + 0.5,
        }
    }

    fn pixels(&mut self, count: usize) -> (Vec<[f32; 2]>, Vec<f32>) {
        let coords = (0..count).map(|_| [self.number(), self.number()]).collect();
        (coords, (0..count).map(|_| self.number()).collect())
    }
}

const STEPS: [&str; 34] = [
    "x = sin(x * K) + cos(y);",
    "y = tan(x) - K;",
    "x = fract(sin(dot(p, vec2(127.1, 311.7))) * 43758.5453);",
    "x = atan(y, x);",
    "y = atan(x * K);",
    "v = asin(v) + acos(v.zxy * K);",
    "x = exp(-x * x) + exp2(y);",
    "y = log(x) + log2(abs(y));",
    "x = pow(abs(x), K);",
    "v = pow(v, vec3(K, 2., 3.));",
    "p = mod(p, K);",
    "p = floor(p) + ceil(p * K) - trunc(p.yx);",
    "v = round(v * K) + fract(v);",
    "x = min(x, y) * sign(y);",
    "v = max(v, K) - min(v.yzx, x);",
    "c = clamp(c, -1., K);",
    "c = mix(c, c.wzyx, x);",
    "v = smoothstep(K, 1., v);",
    "x = smoothstep(x, y, K);",
    "c *= step(K, c);",
    "x = length(p) + distance(v, vec3(K));",
    "v = normalize(v) + cross(v, vec3(x, y, K));",
    "v = reflect(v, vec3(0., 1., 0.)) * inversesqrt(abs(x));",
    "p = mat2(cos(x), sin(x), -sin(x), cos(x)) * p;",
    "c = texture(uLayer, p * K);",
    "c.yx += texture(uBackdrop, vUv).zw;",
    "n = int(x * K) % 7; x += float(n / 2);",
    "if (x < y && p.x != K) { x = y / K; } else { v.zx = p; }",
    "for (int i = 0; i < 4; i++) { if (float(i) > x) continue; y += K; if (y > 9.) break; }",
    "x = y >= K || !(x == y) ? v.x : c.w;",
    "y = bend(p, x);",
    "x = uEdge * K + iTime;",
    "c = vec4(p, x, y) / K;",
    "x = sqrt(abs(y)) + p.x / p.y;",
];

fn program(code: &str) -> Program {
    compile(&Shader::from_pen(json!({"type":"shader", "code":code})))
        .unwrap_or_else(|| panic!("refused {code}"))
}

fn any_program(dice: &mut Dice) -> String {
    let count = 1 + dice.roll() % 14;
    let body: String = (0..count)
        .map(|_| {
            let step = STEPS[dice.roll() as usize % STEPS.len()];
            step.replace('K', &format!("({:.3})", dice.within(4.)))
        })
        .collect();
    format!(
        "float bend(vec2 at, inout float seen) {{
            seen += at.x;
            if (at.x > at.y) return seen;
            return at.y * .5;
        }}
        void main() {{
            vec2 p = gl_FragCoord.xy;
            float x = p.x, y = p.y;
            vec3 v = vec3(vUv, .25);
            vec4 c = gl_FragCoord;
            int n = 0;
            {body}
            gl_FragColor = vec4(
                fract(x), fract(y * .37) + p.x, fract(v.x + v.y * 3. + v.z), c.x - c.y * c.z + c.w
            );
        }}"
    )
}

fn frame(time: f32) -> Frame {
    Frame {
        size: [400., 300.],
        pointer: [120., 80.],
        time,
        textures: [[64., 32.]; TEXTURES],
    }
}

fn texel(slot: u8, [u, v]: [f32; 2]) -> [f32; 4] {
    [u.fract(), v.fract(), (u * 0.3 + v).fract(), f32::from(slot)]
}

fn bits(colors: &[[f32; 4]]) -> Vec<[u32; 4]> {
    colors.iter().map(|c| c.map(f32::to_bits)).collect()
}

fn one_by_one(program: &Program, time: f32, coords: &[[f32; 2]], edges: &[f32]) -> Vec<[f32; 4]> {
    let mut run = program.start(frame(time));
    coords
        .iter()
        .zip(edges)
        .map(|(coord, edge)| run.pixel(*coord, *edge, &texel))
        .collect()
}

#[tear_pbt::test]
fn blocks_match_single_pixels(a: u16, b: u16, count: u8) {
    let mut dice = Dice::new(a, b);
    let code = any_program(&mut dice);
    let program = program(&code);
    prop_assert!(program.batch_cost().is_some(), "not batched: {code}");
    let (coords, edges) = dice.pixels(count.into());
    let time = dice.within(60.);
    let want = bits(&one_by_one(&program, time, &coords, &edges));
    let mut got = vec![[0.; 4]; coords.len()];
    program
        .start(frame(time))
        .pixels(&coords, &edges, &mut got, &texel);
    for (i, (got, want)) in bits(&got).iter().zip(&want).enumerate() {
        prop_assert!(
            got == want,
            "pixel {:?}, edge {}: {got:x?} != {want:x?} in {code}",
            coords[i],
            edges[i]
        );
    }
}

/// Tiles and threads may cut a picture anywhere.
#[tear_pbt::test]
fn spans_can_start_anywhere(a: u16, b: u16, cut: u8) {
    let mut dice = Dice::new(a, b);
    let program = program(&any_program(&mut dice));
    let (coords, edges) = dice.pixels(200);
    let cut = usize::from(cut) % 201;
    let mut whole = vec![[0.; 4]; 200];
    let mut parts = whole.clone();
    program
        .start(frame(1.))
        .pixels(&coords, &edges, &mut whole, &texel);
    let mut run = program.start(frame(1.));
    let (left, right) = parts.split_at_mut(cut);
    run.pixels(&coords[cut..], &edges[cut..], right, &texel);
    run.pixels(&coords[..cut], &edges[..cut], left, &texel);
    prop_assert!(bits(&whole) == bits(&parts), "cut at {cut}");
}

/// Too many values alive at once would need more memory than a block may use.
#[tear_pbt::test]
fn large_programs_fall_back_to_single_pixels(a: u16, b: u16) {
    let mut dice = Dice::new(a, b);
    let values: String = (0..150)
        .map(|i| format!("vec4 a{i} = sin(gl_FragCoord * {i}.5);"))
        .collect();
    let sum: Vec<_> = (0..150).map(|i| format!("a{i}")).collect();
    let sum = sum.join("+");
    let program = program(&format!(
        "void main() {{ {values} gl_FragColor = fract({sum}); }}"
    ));
    prop_assert!(program.batch_cost().is_none());
    let (coords, edges) = dice.pixels(70);
    let want = one_by_one(&program, 0., &coords, &edges);
    let mut got = vec![[0.; 4]; 70];
    program
        .start(frame(0.))
        .pixels(&coords, &[], &mut got, &texel);
    prop_assert!(bits(&got) == bits(&want));
}

/// Both paths share their math, so it is checked against the standard library too.
#[tear_pbt::test]
fn functions_stay_close_to_the_standard_library(a: u16, b: u16) {
    type Exact = fn(f64, f64) -> f64;
    let mut dice = Dice::new(a, b);
    let coords: Vec<_> = (0..100)
        .map(|_| [dice.within(1e4), dice.within(1e4)])
        .collect();
    let cases: [(&str, Exact); 11] = [
        ("sin(p.x) * .5 + .5", |x, _| x.sin() * 0.5 + 0.5),
        ("cos(p.x) * .5 + .5", |x, _| x.cos() * 0.5 + 0.5),
        ("atan(p.y, p.x) / 7. + .5", |x, y| y.atan2(x) / 7. + 0.5),
        ("atan(p.x) / 7. + .5", |x, _| x.atan() / 7. + 0.5),
        ("asin(p.x / 2e4) / 4. + .5", |x, _| {
            (x / 2e4).asin() / 4. + 0.5
        }),
        ("acos(p.x / 2e4) / 4.", |x, _| (x / 2e4).acos() / 4.),
        ("tan(p.x / 2e4) / 4. + .5", |x, _| {
            (x / 2e4).tan() / 4. + 0.5
        }),
        ("exp(-abs(p.x) / 1e3)", |x, _| (-x.abs() / 1e3).exp()),
        ("log(1. + abs(p.x)) / 10.", |x, _| (1. + x.abs()).ln() / 10.),
        ("log2(1. + abs(p.x)) / 15.", |x, _| {
            (1. + x.abs()).log2() / 15.
        }),
        ("pow(abs(p.x) / 1e4, abs(p.y) / 1e3)", |x, y| {
            (x.abs() / 1e4).powf(y.abs() / 1e3)
        }),
    ];
    for (code, exact) in cases {
        let program = program(&format!(
            "void main() {{ vec2 p = gl_FragCoord.xy; gl_FragColor = vec4({code}); }}"
        ));
        let mut got = vec![[0.; 4]; coords.len()];
        program
            .start(frame(0.))
            .pixels(&coords, &[], &mut got, &texel);
        for ([x, y], [got, ..]) in coords.iter().zip(got) {
            let want = exact(f64::from(*x), f64::from(*y)).clamp(0., 1.);
            prop_assert!(
                (f64::from(got) - want).abs() < 2e-6,
                "{code} at {x}, {y}: {got} != {want}"
            );
        }
    }
}

/// The second coordinate carries the right answer.
#[tear_pbt::test]
fn rounding_is_exact(a: u16, b: u16) {
    let mut dice = Dice::new(a, b);
    let cases: [(&str, fn(f32) -> f32); 4] = [
        ("floor", f32::floor),
        ("ceil", f32::ceil),
        ("trunc", f32::trunc),
        ("round", f32::round),
    ];
    for (name, exact) in cases {
        let program = program(&format!(
            "void main() {{
                vec2 p = gl_FragCoord.xy;
                gl_FragColor = vec4({name}(p.x) == p.y ? 1. : 0.);
            }}"
        ));
        let coords: Vec<_> = (0..100)
            .map(|_| {
                let x = match dice.roll() % 3 {
                    0 => dice.within(20.),
                    1 => (dice.roll() % 40) as f32 / 2. - 10.,
                    _ => dice.within(2e7),
                };
                [x, exact(x)]
            })
            .collect();
        let mut got = vec![[0.; 4]; coords.len()];
        program
            .start(frame(0.))
            .pixels(&coords, &[], &mut got, &texel);
        for (coord, got) in coords.iter().zip(got) {
            prop_assert!(got == [1.; 4], "{name}: {coord:?}");
        }
    }
}
