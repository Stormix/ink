// Ink inside a box: it stands behind a waving front, and whatever is written on the box turns white
// where the ink is. params: 0 front 0..1, wave in points, phase, side; 4 base; 8 words; 12 deep; 16 blue; 20 edge.
fn color(i: u32) -> vec3<f32> {
    return rune_linear_to_srgb(u_rune.params[i].rgb);
}

@fragment
fn fs_main(in: RuneShaderIn) -> @location(0) vec4<f32> {
    // The picture of a control can be larger than the control.
    if (any(in.uv < vec2<f32>(0.0)) || any(in.uv > vec2<f32>(1.0))) {
        return rune_sample(in.uv);
    }
    let src = rune_sample_srgb(in.uv);
    let p = u_rune.params[0];
    let flat = p.w > 0.5;
    let reach = select(u_rune.size.y, u_rune.size.x, flat);
    let across = select(in.uv.x, in.uv.y, flat);
    let along = select((1.0 - in.uv.y) * reach, in.uv.x * reach, flat);
    let wave = (sin(across * 7.0 + p.z * 6.0) * 0.6 + sin(across * 13.0 - p.z * 9.0) * 0.4) * p.y;
    let front = p.x * (reach + p.y * 2.0) - p.y + wave;
    var wet = 1.0 - smoothstep(front - 0.75, front + 0.75, along);
    // How much of this pixel is words or an icon, from the box (0) to the words (1).
    let base = color(1u);
    let span = color(2u) - base;
    // A box without a fill of its own shows what is under it, which is `base`.
    let seen = mix(base, src.rgb, src.a);
    let words = clamp(dot(seen - base, span) / max(dot(span, span), 0.0001), 0.0, 1.0);
    let t = (in.uv.x * u_rune.size.x + in.uv.y * u_rune.size.y) / max(u_rune.size.x + u_rune.size.y, 1.0);
    var ink = select(mix(color(4u), color(5u), (t - 0.62) / 0.38), mix(color(3u), color(4u), t / 0.62), t < 0.62);
    if (p.w > 1.5) {
        let height = u_rune.size.y + 10.0;
        let y = in.uv.y * u_rune.size.y + 10.0 - (1.0 - p.x) * height * 1.12;
        let u = fract(in.uv.x * u_rune.size.x / 48.0 - p.y);
        let q = fract(u * 2.0);
        let lip = 5.0 + select(-16.0, 16.0, u >= 0.5) * q * (1.0 - q);
        wet = smoothstep(lip - 0.5, lip + 0.5, y);
        ink = mix(color(4u), color(3u), clamp((y - 9.5) / height, 0.0, 1.0));
    }
    let filled = mix(ink, vec3<f32>(1.0), words);
    return rune_from_srgb(vec4<f32>(mix(src.rgb, filled, wet), max(src.a, wet)));
}
