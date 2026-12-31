@fragment
fn fs_main(in: RuneShaderIn) -> @location(0) vec4<f32> {
    let p = u_rune.params[0];
    let wave = 0.6 * sin(7.0 * in.uv.y + 15.0 * p.z) + 0.4 * sin(13.0 * in.uv.y - 21.0 * p.z);
    let x = (in.uv.x - clamp(p.x, 0.0, 1.0)) * u_rune.size.x;
    let alpha = select(1.0 - smoothstep(-0.5, 0.5, x - p.y * wave), 1.0, p.x >= 1.0);
    let shade = (in.uv.x + in.uv.y) * 0.5;
    let deep = rune_linear_to_srgb(u_rune.params[1].rgb);
    let blue = rune_linear_to_srgb(u_rune.params[2].rgb);
    let edge = rune_linear_to_srgb(u_rune.params[3].rgb);
    let ink = select(mix(blue, edge, (shade - 0.62) / 0.38), mix(deep, blue, shade / 0.62), shade < 0.62);
    return rune_from_srgb(vec4<f32>(ink, alpha));
}
