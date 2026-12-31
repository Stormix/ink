@fragment
fn fs_main(in: RuneShaderIn) -> @location(0) vec4<f32> {
    let t = clamp(rune_param(0u), 0.0, 1.0);
    let radius = 1.0 - pow(1.0 - t, 3.0);
    let distance = 2.0 * length(in.uv - vec2<f32>(0.5));
    let inside = 1.0 - smoothstep(radius - 0.05, radius, distance);
    let ring = smoothstep(radius - 0.14, radius - 0.08, distance);
    return rune_sample(in.uv) * inside * (1.0 - t) * (0.32 + ring * 0.68);
}
