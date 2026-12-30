// Blue ink / bl-welcome. The design shader measures y from the bottom.
fn blue_ink(v: f32) -> vec3<f32> {
    var c = mix(vec3<f32>(0., 2., 8.), vec3<f32>(0., 11., 74.), smoothstep(0., 0.17, v));
    c = mix(c, vec3<f32>(0., 22., 160.), smoothstep(0.13, 0.34, v));
    c = mix(c, vec3<f32>(10., 43., 255.), smoothstep(0.28, 0.52, v));
    c = mix(c, vec3<f32>(79., 151., 255.), smoothstep(0.50, 0.74, v));
    c = mix(c, vec3<f32>(194., 220., 255.), smoothstep(0.70, 0.90, v));
    return mix(c, vec3<f32>(244., 248., 255.), smoothstep(0.88, 1., v)) / 255.;
}

@fragment
fn fs_main(in: RuneShaderIn) -> @location(0) vec4<f32> {
    let uv = vec2<f32>(in.uv.x, 1. - in.uv.y);
    let t = u_rune.time * 0.6;
    let x = uv.x - 0.5;
    let s = x / 0.46;
    let current = sin(x * 5. + t) * 0.5 + sin(x * 9. - t * 0.7 + 1.3) * 0.3
        + sin(x * 3. + t * 0.4 + 2.1) * 0.4;
    let rim = 0.588 - 0.52 * x * x + 0.003 * current;
    let d = (uv.y - rim) / 0.135;
    let above = max(d, 0.);
    let below = max(-d, 0.);
    let air = 0.62 * exp(-above * 1.35) + 0.38 * exp(-above * 0.38);
    let deep = exp(-below * below * 1.5) * 0.72 + 0.28 * exp(-below * 1.1);
    let side = exp(-s * s * (1.25 + 0.06 * sin(t * 0.9 + s)));
    let core = exp(-d * d * 60.) * exp(-s * s * 2.4);
    let v = clamp(select(deep, air, d > 0.) * side * 0.72 + core * 0.42, 0., 1.);
    let grain = fract(52.9829189 * fract(dot(uv * u_rune.size, vec2<f32>(0.06711056, 0.00583715)))) - 0.5;
    let wet = blue_ink(v) + vec3<f32>(grain / 200.);
    let paper = vec3<f32>(244., 248., 255.) / 255.;
    let clear = rune_param(0u) * (1. - smoothstep(0., 0.42, v));
    return rune_from_srgb(vec4<f32>(mix(wet, paper, clear), 1.));
}
