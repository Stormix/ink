// The progress edge spans a 200 × 36 button. Format levels are in 34 × 62 cells.
@fragment
fn fs_main(in: RuneShaderIn) -> @location(0) vec4<f32> {
    let p = u_rune.params[0];
    let deep = rune_linear_to_srgb(u_rune.params[1].rgb);
    let blue = rune_linear_to_srgb(u_rune.params[2].rgb);
    let edge = rune_linear_to_srgb(u_rune.params[3].rgb);
    if (p.w < 0.0) {
        let front = p.x + sin(in.uv.y * 36.0 * 0.26 + 9.0 * p.z) * p.y;
        let alpha = 1.0 - smoothstep(-0.5, 0.5, in.uv.x * 200.0 - front);
        return rune_from_srgb(vec4<f32>(blue, alpha));
    }
    let level = p.x - sin(in.uv.x * 34.0 * 0.24 + 7.0 * p.z) * p.y;
    let alpha = 1.0 - smoothstep(-0.5, 0.5, (1.0 - in.uv.y) * 62.0 - level);
    let t = (in.uv.x + in.uv.y) * 0.5;
    let color = select(mix(blue, edge, (t - 0.62) / 0.38), mix(deep, blue, t / 0.62), t < 0.62);
    return rune_from_srgb(vec4<f32>(color, alpha));
}
