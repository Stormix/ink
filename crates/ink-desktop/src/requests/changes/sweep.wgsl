@fragment
fn fs_main(in: RuneShaderIn) -> @location(0) vec4<f32> {
    let front = u_rune.params[0];
    let t = front.y;
    let y = in.uv.y * u_rune.size.y;
    let away = (y - u_rune.size.y * 0.5) / 60.0;
    let amplitude = min(30.0, front.z * u_rune.size.x * 0.022) + 2.4;
    let wave = amplitude * (1.0 - 0.85 * exp(-away * away)) * (0.62 * sin(y * 0.011 + t * 1.976) + 0.38 * sin(y * 0.026 - t * 3.116));
    let distance = (in.uv.x - front.x) * u_rune.size.x - wave;
    let glow = 0.35 * exp(-0.5 * distance * distance / 64.0);
    let line = 1.0 - smoothstep(1.5, 2.5, abs(distance));
    let alpha = min(1.0, glow + line) * (1.0 - smoothstep(0.75, 1.0, t));
    let color = mix(rune_linear_to_srgb(u_rune.params[1].rgb), rune_linear_to_srgb(u_rune.params[2].rgb), in.uv.y);
    return rune_from_srgb(vec4<f32>(color, alpha));
}
