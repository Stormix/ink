// Theirs over yours. The proposed picture shows on the right of a front of the agent's ink, and what
// is under this layer shows on the left. params: 0 where the front is (0..1), its wave, phase; 4 and 8
// the agent's colours, 12 the canvas revealed by deleted content, 16 the outgoing selection.
@fragment
fn fs_main(in: RuneShaderIn) -> @location(0) vec4<f32> {
    let s = u_rune.params[0];
    let x = in.uv.x * u_rune.size.x;
    let y = in.uv.y * u_rune.size.y;
    // The wave is flat beside the handle, in the middle.
    let away = (y - u_rune.size.y * 0.5) / 60.0;
    let free = 1.0 - exp(-away * away) * 0.85;
    let wave = (sin(y * 0.011 + s.z * 2.6) * 0.62 + sin(y * 0.026 - s.z * 4.1) * 0.38) * s.y * free;
    let d = x - (s.x * u_rune.size.x + wave);
    let theirs = rune_sample_srgb(in.uv);
    var color = mix(rune_linear_to_srgb(u_rune.params[3].rgb), theirs.rgb, theirs.a);
    let swap = u_rune.params[4];
    if (abs(swap.w) > 0.5) {
        let ripple = 0.6 * sin(7.0 * in.uv.y + 15.0 * swap.z) + 0.4 * sin(13.0 * in.uv.y - 21.0 * swap.z);
        let edge = (u_rune.size.x + 20.0) * swap.x - 6.0 + ripple * swap.y;
        let along = select(x, u_rune.size.x - x, swap.w > 0.0);
        let keep = smoothstep(-0.5, 0.5, along - edge) * smoothstep(1.5, 2.5, d);
        return rune_from_srgb(vec4<f32>(color, keep));
    }
    var a = smoothstep(-0.5, 0.5, d);
    let ink = mix(rune_linear_to_srgb(u_rune.params[1].rgb), rune_linear_to_srgb(u_rune.params[2].rgb), in.uv.y);
    // At either end there is only one picture, and no line.
    let there = smoothstep(0.0, 6.0, x - d) * smoothstep(0.0, 6.0, u_rune.size.x - (x - d));
    let glow = exp(-0.5 * d * d / 64.0) * 0.35 * there;
    let line = smoothstep(2.5, 1.5, abs(d)) * there;
    let add = clamp(glow + line, 0.0, 1.0);
    let blue = rune_linear_to_srgb(u_rune.params[5].rgb);
    let light = mix(blue, ink, line);
    color = mix(color, light, add / max(add + a * (1.0 - add), 0.0001));
    a = add + a * (1.0 - add);
    return rune_from_srgb(vec4<f32>(color, a));
}
