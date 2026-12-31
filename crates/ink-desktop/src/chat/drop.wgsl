// Each provider is drawn in a transparent 70-unit square.
fn pigment_hash(p: vec2<f32>) -> f32 {
    let v = fract(p.xyx * 0.1031);
    let q = v + vec3<f32>(dot(v, v.yzx + vec3<f32>(33.33)));
    return fract((q.x + q.y) * q.z);
}

fn pigment(p: vec2<f32>) -> f32 {
    let c = floor(p);
    let u = fract(p);
    let w = u * u * (vec2<f32>(3.) - 2. * u);
    let top = mix(pigment_hash(c), pigment_hash(c + vec2<f32>(1., 0.)), w.x);
    let bottom = mix(pigment_hash(c + vec2<f32>(0., 1.)), pigment_hash(c + vec2<f32>(1.)), w.x);
    return mix(top, bottom, w.y);
}

fn outline(q: vec2<f32>, phase: f32, radius: f32, wobble: f32, satellites: f32) -> f32 {
    let a = atan2(q.y, q.x + 0.00001);
    let w = 0.5 * sin(a * 2. + phase * 1.3) + 0.35 * sin(a * 3. - phase * 1.9 + 1.)
        + 0.15 * sin(a * 5. + phase * 2.7);
    var d = length(q) - radius * (1. + wobble * w);
    if satellites > 0. {
        for (var i = 0; i < 4; i = i + 1) {
            let f = f32(i);
            let angle = phase * (1.1 + f * 0.37) * select(-1., 1., i % 2 == 0) + f * 1.7;
            let reach = radius * satellites * (1.5 + 0.6 * sin(phase * 0.9 + f * 2.1));
            let center = vec2<f32>(cos(angle), 0.8 * sin(angle)) * reach;
            let side = length(q - center) - radius * (0.4 - 0.05 * f) * smoothstep(0., 0.35, satellites);
            let neck = radius * 0.62;
            let h = max(neck - abs(d - side), 0.) / neck;
            d = min(d, side) - h * h * neck * 0.25;
        }
    }
    return d;
}

@fragment
fn fs_main(in: RuneShaderIn) -> @location(0) vec4<f32> {
    let shape = u_rune.params[3];
    let detail = u_rune.params[4];
    let first = rune_linear_to_srgb(u_rune.params[1].rgb);
    let last = rune_linear_to_srgb(u_rune.params[2].rgb);
    let time = mix(u_rune.params[0].x, u_rune.params[0].z, u_rune.params[5].x);
    let phase = select((time + 3.1) * shape.w, 2.2, shape.w == 0. || detail.w > 0.);
    let radius = shape.x * 1.25;
    let p = (in.uv - vec2<f32>(0.5)) * 70.;
    let q = p - vec2<f32>(detail.z * sin(time * 3.4), 0.);
    let d = outline(q, phase, radius, shape.y, detail.x);
    let dx = outline(q + vec2<f32>(0.7, 0.), phase, radius, shape.y, detail.x) - d;
    let dy = outline(q + vec2<f32>(0., 0.7), phase, radius, shape.y, detail.x) - d;
    let grad = vec2<f32>(dx, dy) / max(length(vec2<f32>(dx, dy)), 0.001);
    let u = q / radius;
    let angle = (phase * 0.35 + min(length(u), 1.15) * 1.7) * shape.z;
    let k = u * cos(angle) + vec2<f32>(u.y, -u.x) * sin(angle);
    let warp = vec2<f32>(pigment(k * 1.5 + vec2<f32>(phase * 0.3)), pigment(k * 1.5 + vec2<f32>(7. - phase * 0.24)));
    let veins = pigment(k * 1.25 + 2.4 * warp + vec2<f32>(phase * 0.12));
    let ratio = 0.5 + 0.55 * dot(u, vec2<f32>(0.75, 0.35)) * (1. - shape.z * 0.4) + (veins - 0.5) * 1.5 * shape.z;
    let dye = mix(first, last, smoothstep(0.02, 1., ratio) * 0.84);
    let depth = clamp(-d / (radius * 0.95), 0., 1.);
    let z = sqrt(max(1. - (1. - depth) * (1. - depth), 0.));
    let n = normalize(vec3<f32>(grad * (1. - depth), z + 0.02));
    let rim = pow(max(1. - n.z, 0.), 1.7);
    let low = mix(first * 0.42, dye * 0.5, 0.35);
    let under = max(dot(n, normalize(vec3<f32>(0.35, 0.8, 0.35))), 0.);
    let glint = pow(max(dot(n, normalize(vec3<f32>(-0.42, -0.62, 0.72))), 0.), 46.);
    let body = mix(low * (0.35 + 0.65 * depth), dye * 1.02, smoothstep(0.18, 0.8, veins) * (0.55 + 0.45 * shape.z))
        + dye * (rim * 0.75 + pow(under, 3.) * 0.55) + vec3<f32>(glint);
    let progress = fract(time / 0.95);
    let ring = length(q) - radius * (1. + progress * 1.9);
    let halo = mix(first, last, 0.36) * exp(-max(d, 0.) / (radius * 0.42)) * 0.24 * detail.y
        + dye * exp(-ring * ring / (2. + progress * 16.)) * (1. - progress) * 0.9 * detail.w;
    let aa = 1.05 * 70. / max(u_rune.size.x, 1.);
    let cover = 1. - smoothstep(-aa, aa, d);
    let color = mix(halo, body, cover);
    let alpha = max(cover, max(color.x, max(color.y, color.z))) * clamp((35. - length(p)) / 14., 0., 1.);
    return rune_from_srgb(vec4<f32>(color, alpha));
}
