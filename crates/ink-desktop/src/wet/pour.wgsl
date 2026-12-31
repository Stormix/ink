// Pairs of distances from the trigger edge form the two sides of the band.
fn pour_edges(i: u32) -> vec2<f32> {
    return vec2<f32>(rune_param(i * 2u), rune_param(i * 2u + 1u));
}

@fragment
fn fs_main(in: RuneShaderIn) -> @location(0) vec4<f32> {
    let side = u_rune.params[15].x;
    let horizontal = side > 1.5;
    let flip = side == 1.0 || side == 3.0;
    let along = select(in.uv.y, in.uv.x, horizontal);
    let across = select(in.uv.x, in.uv.y, horizontal);
    let reach = select(u_rune.size.y, u_rune.size.x, horizontal);
    let bounds = u_rune.params[11].zw;
    if (bounds.x >= reach - 0.001) {
        return rune_sample(in.uv);
    }
    if (bounds.y <= 0.0) {
        return vec4<f32>(0.0);
    }
    let pos = clamp(across, 0.0, 1.0) * 22.0;
    let i = min(u32(pos), 21u);
    let edges = mix(pour_edges(i), pour_edges(i + 1u), pos - f32(i));
    let at = select(along, 1.0 - along, flip) * reach;
    let coverage = clamp((edges - vec2<f32>(at)) * u_rune.scale + vec2<f32>(0.5), vec2<f32>(0.0), vec2<f32>(1.0));
    let src = rune_sample(in.uv);
    if (coverage.x <= coverage.y || across < 0.0 || across > 1.0 || along < 0.0 || along > 1.0) {
        return src * coverage.x;
    }
    let v = clamp((at - bounds.x) / max(0.001, bounds.y - bounds.x), 0.0, 1.0);
    let t = (across + select(v, 1.0 - v, flip)) * 0.5;
    let deep = rune_linear_to_srgb(u_rune.params[12].rgb);
    let blue = rune_linear_to_srgb(u_rune.params[13].rgb);
    let edge = rune_linear_to_srgb(u_rune.params[14].rgb);
    let ink = select(mix(blue, edge, (t - 0.62) / 0.38), mix(deep, blue, t / 0.62), t < 0.62);
    return src * coverage.y + rune_from_srgb(vec4<f32>(ink, src.a * (coverage.x - coverage.y)));
}
