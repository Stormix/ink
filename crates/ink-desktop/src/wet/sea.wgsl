// The wave, typed ripples and the microphone share a 400-unit coordinate space.
fn ink(i: u32) -> vec3<f32> {
    return rune_linear_to_srgb(u_rune.params[i].rgb);
}

@fragment
fn fs_main(in: RuneShaderIn) -> @location(0) vec4<f32> {
    let state = u_rune.params[0];
    let params = u_rune.params[5];
    let t = state.x;
    let activity = state.y;
    let x = in.uv.x * 400.;
    let dx = x - u_rune.params[6].y;
    let distance = sqrt(dx * dx + 260.);
    let splash = state.w * sin(distance * 0.055 - t * 9.) * exp(-distance * 0.011) * 13.;
    let tide = (sin(x * 0.019 + t * 0.8) * 1.5 + sin(x * 0.041 - t * 1.1) * 0.9) * (0.6 + activity);
    let angle = in.uv.x * 6.2832;
    let sound = u_rune.params[6].x * (sin(angle * 5. + t * 11.) * 0.5
        + sin(angle * 9. - t * 17.) * 0.35 + sin(angle * 14. + t * 23.) * 0.25);
    let center = (x - 200.) / 120.;
    let mic = sound * (8. + 7. * sin(t * 5.3) * sin(t * 3.1)) * exp(-center * center);
    let scale = 0.66;
    let y = (in.uv.y * u_rune.size.y - params.x) / scale;
    let d = (tide - splash - mic) * params.y - y;
    let wide = in.uv.x - 0.5;
    let beam = exp(-wide * wide * (4. - activity * 2.));
    let first = mix(ink(1u), ink(3u), activity);
    let last = mix(ink(2u), ink(4u), activity);
    let dye = mix(first, last, smoothstep(-0.4, 0.4, wide + 0.12 * sin(t * 0.7))) * beam;
    let far = mix(first, last, 0.34 + 0.12 * wide) * beam;
    let air = exp(-max(d, 0.) / 15.) * (0.34 + 0.3 * activity) * exp(-wide * wide * 2.);
    let depth = max(-d, 0.);
    let body = mix(dye, vec3<f32>(1.), 0.22 * beam * activity) * exp(-depth / 2.2) * 1.15
        + far * exp(-depth / 38.) * (0.3 + 0.24 * activity);
    let cover = 1. - smoothstep(-1.05 / scale, 1.05 / scale, d);
    let light = mix(far * air, body, cover);
    let alpha = max(max(light.r, light.g), light.b);
    return rune_from_srgb(vec4<f32>(light / max(alpha, 0.001), clamp(alpha * state.z, 0., 1.)));
}
