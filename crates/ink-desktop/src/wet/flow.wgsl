fn tint(i: u32) -> vec3<f32> {
    return rune_linear_to_srgb(u_rune.params[i].rgb);
}

@fragment
fn fs_main(in: RuneShaderIn) -> @location(0) vec4<f32> {
    let src = rune_sample_srgb(in.uv);
    let mark = u_rune.params[0];
    let cells = u_rune.params[1];
    let vertical = cells.y > 0.5;
    let size = select(u_rune.size, u_rune.size.yx, vertical);
    let p = select(in.uv, in.uv.yx, vertical) * size;
    let gap = select(2.0, 0.0, vertical);
    let pitch = (size.x - gap) / cells.x;
    let belly = 1.0 - pow(abs(p.y / max(1.0, size.y) * 2.0 - 1.0), 2.0);
    // A quadratic edge travels halfway to the displaced control point at its midpoint.
    let curve = clamp(u_rune.params[7].xy * pitch * 0.016, vec2<f32>(-9.0), vec2<f32>(9.0)) * (0.5 * belly);
    let left = pitch * mark.x + 2.0 + curve.x;
    let right = pitch * mark.y + gap - 2.0 + curve.y;
    let distance = min(min(p.x - left, right - p.x), min(p.y, size.y - p.y) - 2.0);
    let coverage = smoothstep(-0.65, 0.65, distance);
    let t = (clamp((p.x - left) / max(1.0, right - left), 0.0, 1.0) + p.y / max(1.0, size.y)) * 0.5;
    let ink = select(mix(tint(5u), tint(6u), (t - 0.62) / 0.38), mix(tint(4u), tint(5u), t / 0.62), t < 0.62);
    let base = tint(2u);
    let strength = max(mark.z, cells.z);
    let fill = mix(tint(3u), ink, mark.z);
    let words = clamp((src.r - tint(3u).r) / 0.57, 0.0, 1.0);
    let face = mix(fill, vec3<f32>(1.0), words);
    let dry = mix(base, src.rgb, smoothstep(0.16, 0.32, src.r));
    return rune_from_srgb(vec4<f32>(mix(dry, face, coverage * strength), src.a));
}
