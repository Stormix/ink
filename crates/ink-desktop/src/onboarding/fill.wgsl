// The sheet and the agent tiles share a 17-point moving edge.
fn height_at(x: f32, wave: vec4<f32>) -> f32 {
    let dy = sin(x * 7.0 + wave.z * 6.0) * 0.6 + sin(x * 13.0 - wave.z * 9.0) * 0.4;
    return clamp(wave.x + wave.y * dy, 0.0, u_rune.size.y);
}

@fragment
fn fs_main(in: RuneShaderIn) -> @location(0) vec4<f32> {
    let wave = u_rune.params[0];
    let first = rune_linear_to_srgb(u_rune.params[1].rgb);
    let second = rune_linear_to_srgb(u_rune.params[2].rgb);
    let base = rune_linear_to_srgb(u_rune.params[3].rgb);
    let x = in.uv.x * 16.0;
    let height = mix(height_at(floor(x) / 16.0, wave), height_at(ceil(x) / 16.0, wave), fract(x));
    let d = height - (1.0 - in.uv.y) * u_rune.size.y;
    let cover = smoothstep(-0.5, 0.5, d);
    if (wave.w < 0.0) {
        let depth = (1.0 - in.uv.y) * u_rune.size.y;
        let y = clamp(1.0 - depth / -wave.w, 0.0, 1.0);
        let t = (in.uv.x + y) * 0.5;
        let ink = select(mix(second, base, (t - 0.62) / 0.38), mix(first, second, t / 0.62), t < 0.62);
        return rune_from_srgb(vec4<f32>(ink, cover));
    }

    let t = 1.0 - (1.0 - in.uv.y) * u_rune.size.y / max(1.0, min(wave.x, u_rune.size.y));
    let wash = mix(second, base, clamp(t * 2.0, 0.0, 1.0));
    let opacity = mix(0.10, 0.26, clamp(t * 2.0, 0.0, 1.0)) + 0.54 * max(0.0, t * 2.0 - 1.0);
    let rim = (1.0 - smoothstep(1.0, 2.0, abs(d))) * wave.w;
    let ground = rune_linear_to_srgb(u_rune.params[4].rgb);
    let tint = mix(ground, wash, opacity);
    return rune_from_srgb(vec4<f32>(mix(tint, mix(first, second, in.uv.x), rim), max(cover, rim)));
}
