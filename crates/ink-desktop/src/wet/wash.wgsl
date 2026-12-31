// The way out of a screen: ink runs down over it, and behind the ink is what comes next.
// params: 0 the front of the ink, its end, and how high their waves are, in points; 4 phase; 8, 12 and 16
// the ink.
@fragment
fn fs_main(in: RuneShaderIn) -> @location(0) vec4<f32> {
    let p = u_rune.params[0];
    let phase = u_rune.params[1].x;
    let y = in.uv.y * u_rune.size.y;
    let v = in.uv.x * 6.2832;
    let front = p.x + (sin(v * 1.3 + phase * 5.0) * 0.62 + sin(v * 2.9 - phase * 7.0) * 0.38) * p.z;
    let end = p.y + (sin(v * 1.1 + phase * 4.0 + 2.0) * 0.62 + sin(v * 2.4 - phase * 6.0) * 0.38) * p.w;
    let there = smoothstep(-0.75, 0.75, y - end);
    let dry = smoothstep(-0.75, 0.75, y - front);
    let src = rune_sample_srgb(in.uv);
    let t = (in.uv.x + in.uv.y) * 0.5;
    let deep = rune_linear_to_srgb(u_rune.params[2].rgb);
    let blue = rune_linear_to_srgb(u_rune.params[3].rgb);
    let edge = rune_linear_to_srgb(u_rune.params[4].rgb);
    let ink = select(mix(blue, edge, (t - 0.62) / 0.38), mix(deep, blue, t / 0.62), t < 0.62);
    return rune_from_srgb(vec4<f32>(mix(ink, src.rgb, dry), there));
}
