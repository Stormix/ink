// Ink that runs around a picture from where the pointer came in, both ways at once.
// params: 0 how far it is (0..1), and where it began along the edge (0..1 from the top left corner);
// 4 deep; 8 blue; 12 edge.
@fragment
fn fs_main(in: RuneShaderIn) -> @location(0) vec4<f32> {
    let p = u_rune.params[0];
    let size = u_rune.size;
    let at = in.uv * size;
    let near = vec4<f32>(at.y, size.x - at.x, size.y - at.y, at.x);
    let d = min(min(near.x, near.y), min(near.z, near.w));
    let whole = 2.0 * (size.x + size.y);
    var along = 2.0 * size.x + size.y + size.y - at.y;
    if (d == near.x) {
        along = at.x;
    } else if (d == near.y) {
        along = size.x + at.y;
    } else if (d == near.z) {
        along = size.x + size.y + size.x - at.x;
    }
    var gap = abs(along - p.y * whole);
    gap = min(gap, whole - gap);
    let on = smoothstep(1.0, -1.0, gap - p.x * whole * 0.5) * step(0.001, p.x) * smoothstep(3.4, 2.6, d);
    let t = (in.uv.x + in.uv.y) * 0.5;
    let deep = rune_linear_to_srgb(u_rune.params[1].rgb);
    let blue = rune_linear_to_srgb(u_rune.params[2].rgb);
    let edge = rune_linear_to_srgb(u_rune.params[3].rgb);
    let ink = select(mix(blue, edge, (t - 0.62) / 0.38), mix(deep, blue, t / 0.62), t < 0.62);
    return rune_from_srgb(vec4<f32>(ink, on));
}
