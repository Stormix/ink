// A box with ink in it that ends in a waving front.
// params: 0 the front in points, the wave in points, phase, and 1 when it fills from the left (0 from the
// foot); 4, 8 and 12 the ink; 16 the light at the front; 20 the track's start in the lane.
@fragment
fn fs_main(in: RuneShaderIn) -> @location(0) vec4<f32> {
    let p = u_rune.params[0];
    let flat = p.w > 0.5;
    let across = select(in.uv.x * u_rune.size.x, in.uv.y * u_rune.size.y, flat);
    let along = select((1.0 - in.uv.y) * u_rune.size.y, in.uv.x * u_rune.size.x + u_rune.params[5].x, flat);
    // Three waves across a box, whatever its width. The day is always as high.
    let turns = select(in.uv.x * 7.0, across * 0.13, flat);
    let wave = (sin(turns + p.z * 5.0) * 0.7 + sin(turns * 1.85 - p.z * 8.0) * 0.3) * p.y;
    var d = along - (p.x + wave);
    let toggle = p.w > 2.5;
    if (toggle) {
        let pos = clamp(in.uv.y, 0.0, 1.0) * 6.0;
        let u = (vec2<f32>(floor(pos)) + vec2<f32>(0.0, 1.0)) / 6.0;
        let offset = 0.6 * sin(7.0 * u + vec2<f32>(6.0 * p.z)) + 0.4 * sin(13.0 * u - vec2<f32>(9.0 * p.z));
        d = along - p.x - p.y * mix(offset.x, offset.y, fract(pos));
    }
    let wet = 1.0 - smoothstep(-0.75, 0.75, d);
    let t = (in.uv.x + in.uv.y) * 0.5;
    let deep = rune_linear_to_srgb(u_rune.params[1].rgb);
    let blue = rune_linear_to_srgb(u_rune.params[2].rgb);
    let edge = rune_linear_to_srgb(u_rune.params[3].rgb);
    var ink = select(mix(blue, edge, (t - 0.62) / 0.38), mix(deep, blue, t / 0.62), t < 0.62);
    if (flat && !toggle) {
        // Calm under the hours that stand on it: only the end is bright.
        ink = mix(deep * 0.45, deep, clamp(along / max(p.x, 1.0), 0.0, 1.0));
        let front = smoothstep(2.0, 1.0, abs(d + 1.0));
        ink = mix(ink, rune_linear_to_srgb(u_rune.params[4].rgb), front);
    }
    return rune_from_srgb(vec4<f32>(ink, wet));
}
