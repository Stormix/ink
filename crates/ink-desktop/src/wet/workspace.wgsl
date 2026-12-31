fn crest(y: f32, t: f32) -> f32 {
    return 0.6 * sin(y * 7.0 + t * 6.0) + 0.4 * sin(y * 13.0 - t * 9.0);
}

@fragment
fn fs_main(in: RuneShaderIn) -> @location(0) vec4<f32> {
    let p = u_rune.params[0];
    let x = select(in.uv.x, 1.0 - in.uv.x, p.w > 0.5) * u_rune.size.x;
    let reach = u_rune.size.x + 40.0;
    let height = min(34.0, max(0.0, p.x - p.y) * reach * 0.2);
    let front = p.x * reach + height * crest(in.uv.y, p.z);
    let back = p.y * reach + height * crest(in.uv.y, p.z + 1.0);
    let mask = smoothstep(-0.75, 0.75, min(front - x, x - back));
    let t = (in.uv.x + in.uv.y) * 0.5;
    let deep = rune_linear_to_srgb(u_rune.params[1].rgb);
    let blue = rune_linear_to_srgb(u_rune.params[2].rgb);
    let edge = rune_linear_to_srgb(u_rune.params[3].rgb);
    let color = select(mix(blue, edge, (t - 0.62) / 0.38), mix(deep, blue, t / 0.62), t < 0.62);
    return rune_from_srgb(vec4<f32>(color, mask));
}
