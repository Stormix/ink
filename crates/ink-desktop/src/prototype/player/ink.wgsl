fn wave(u: f32, t: f32, phase: f32, depth: f32) -> f32 {
    let ripple = 0.6 * sin(7.0 * u + 6.0 * phase) + 0.4 * sin(13.0 * u - 9.0 * phase);
    let reach = min(38.0, depth * 0.05);
    let amplitude = reach * sin(t * 3.14159265);
    return smoothstep(0.0, 1.0, t) * (depth + 2.0 * reach) - reach + ripple * amplitude;
}

@fragment
fn fs_main(in: RuneShaderIn) -> @location(0) vec4<f32> {
    let t = clamp(rune_param(0u), 0.0, 1.0);
    let vertical = rune_param(1u) > 0.5;
    let reverse = rune_param(2u) > 0.5;
    let depth = select(u_rune.size.x, u_rune.size.y, vertical);
    let uv = select(in.uv, in.uv.yx, vertical);
    let at = select(uv.x, 1.0 - uv.x, reverse) * depth;
    let phase = t * rune_param(3u);
    let lead = wave(uv.y, min(t * 1.28, 1.0), phase, depth);
    let tail = wave(uv.y, max((t - 0.19) / 0.81, 0.0), phase + 2.0, depth);
    let mask = 1.0 - smoothstep(lead - 0.7, lead + 0.7, at);
    let show = 1.0 - smoothstep(tail - 0.7, tail + 0.7, at);
    let d = dot(in.uv, u_rune.size) / max(1.0, u_rune.size.x + u_rune.size.y);
    let blue = vec3<f32>(10.0, 43.0, 255.0);
    let ink = select(mix(blue, vec3<f32>(47.0, 107.0, 255.0), (d - 0.62) / 0.38),
                     mix(vec3<f32>(0.0, 22.0, 160.0), blue, d / 0.62), d < 0.62);
    return mix(rune_from_srgb(vec4<f32>(ink / 255.0, 1.0)), rune_sample(in.uv), show) * mask;
}
