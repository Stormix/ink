// The line of the history. It rises where the hand is, and it is ink up to there.
// params: 0 the hand, the line's height and how far it rises, in points; 4 the dry line; 8 and 12 the ink.
@fragment
fn fs_main(in: RuneShaderIn) -> @location(0) vec4<f32> {
    let p = u_rune.params[0];
    let x = in.uv.x * u_rune.size.x;
    let y = in.uv.y * u_rune.size.y;
    let away = (x - p.x) / 22.0;
    let rise = exp(-away * away) * p.z;
    let slope = rise * 2.0 * away / 22.0;
    let d = abs(y - (p.y - rise)) / sqrt(1.0 + slope * slope);
    let wet = smoothstep(0.75, -0.75, x - (p.x + 14.0));
    let radius = mix(0.75, 1.0, wet);
    let line = smoothstep(radius + 0.5, radius - 0.5, d);
    let ink = mix(rune_linear_to_srgb(u_rune.params[2].rgb), rune_linear_to_srgb(u_rune.params[3].rgb), in.uv.x);
    let color = mix(rune_linear_to_srgb(u_rune.params[1].rgb), ink, wet);
    return rune_from_srgb(vec4<f32>(color, line));
}
