// The three permission drawings share an 84-point grid and one moving ink front.
fn box_distance(p: vec2<f32>, center: vec2<f32>, half_size: vec2<f32>) -> f32 {
    let q = abs(p - center) - half_size;
    return max(q.x, q.y);
}

fn stroke(distance: f32, radius: f32, scale: f32) -> f32 {
    return clamp((radius - abs(distance)) * scale + 0.5, 0., 1.);
}

fn segment(p: vec2<f32>, a: vec2<f32>, b: vec2<f32>) -> f32 {
    let line = b - a;
    let u = clamp(dot(p - a, line) / max(dot(line, line), 0.001), 0., 1.);
    return length(p - a - line * u);
}

@fragment
fn fs_main(in: RuneShaderIn) -> @location(0) vec4<f32> {
    let motion = u_rune.params[0];
    let low = rune_linear_to_srgb(u_rune.params[1].rgb);
    let high = rune_linear_to_srgb(u_rune.params[2].rgb);
    let base = rune_linear_to_srgb(u_rune.params[3].rgb);
    let fg = rune_linear_to_srgb(u_rune.params[4].rgb);
    let y = in.uv.y;
    let scale = min(u_rune.size.y / 84., u_rune.size.x / 94.);
    let p = (in.uv - vec2<f32>(0.5)) * u_rune.size / scale;
    let wave = 0.6 * sin(y * 7. + motion.z * 15.) + 0.4 * sin(y * 13. - motion.z * 21.) + 0.9 * sin(y * 3.141593);
    let d = in.uv.x * u_rune.size.x - motion.x - wave * motion.y;
    let pigment = mix(high, low, min(y * 2., 1.));
    let opacity = select(0.1 + 0.32 * y, 0.26 + 1.08 * (y - 0.5), y > 0.5);
    var color = mix(base, pigment, opacity * clamp(0.5 - d, 0., 1.));
    if motion.y > 0.14 {
        color = mix(color, mix(low, high, y), stroke(d, 1.5, 1.));
    }
    let lit = motion.x > u_rune.size.x * 0.6;
    let line = select(mix(base, fg, 0.35), fg, lit);
    let accent = select(line, high, lit);
    let time = motion.z * 1.3;
    let sheet = vec2<f32>(18., 27.);
    let block = vec2<f32>(11., 9.);
    if motion.w < 1.5 {
        var outline = abs(box_distance(p, vec2<f32>(0.), sheet));
        outline = min(outline, abs(box_distance(p, vec2<f32>(0., 10.), block)));
        outline = min(outline, segment(p, vec2<f32>(-11., -15.), vec2<f32>(11., -15.)));
        outline = min(outline, segment(p, vec2<f32>(-11., -7.), vec2<f32>(3., -7.)));
        color = mix(color, line, stroke(outline, 0.5, scale));
        if lit && sin(time * 0.8) > -0.2 {
            let note = box_distance(p, vec2<f32>(18.5, -26.5), vec2<f32>(6.5));
            color = mix(color, high, clamp(0.5 - note * scale, 0., 1.));
        }
        let gaze = select(vec2<f32>(0.), vec2<f32>(cos(time) * 18., sin(time * 1.6) * 14.), lit);
        let q = abs(p - gaze);
        let eye = max(q.x - 7., q.y + q.x * q.x / 14. - 3.5);
        color = mix(color, base, clamp(0.5 - eye * scale, 0., 1.));
        color = mix(color, line, max(stroke(eye, 0.5, scale), clamp(0.5 + (1.5 - max(q.x, q.y)) * scale, 0., 1.)));
    } else if motion.w < 2.5 {
        var outline = abs(box_distance(p, vec2<f32>(-20., 0.), sheet));
        outline = min(outline, abs(box_distance(p, vec2<f32>(-20., 10.), block)));
        let q = p - vec2<f32>(24., 0.);
        let edge = abs(q) - sheet;
        let along = select(q.x, q.y, edge.x > edge.y);
        if !lit || fract((along + 27.) / 6.) < 0.5 {
            outline = min(outline, abs(max(edge.x, edge.y)));
        }
        color = mix(color, line, stroke(outline, 0.5, scale));
        color = mix(color, accent, stroke(box_distance(q, vec2<f32>(0., -8.), block), 0.5, scale));
        if lit {
            let progress = clamp(0.25 + 2. * sin(time), 0., 1.);
            let a = vec2<f32>(-6., 15.);
            let b = vec2<f32>(-2., 19.);
            let c = vec2<f32>(6., 10.);
            var check = segment(q, a, mix(a, b, min(progress * 3., 1.)));
            if progress > 0.33333 {
                check = min(check, segment(q, b, mix(b, c, progress * 1.5 - 0.5)));
            }
            color = mix(color, high, stroke(check, 1.1, scale) * min(1., progress * 20.));
        }
    } else {
        let page = abs(box_distance(p, vec2<f32>(0.), sheet));
        let header = segment(p, vec2<f32>(-11., -19.), vec2<f32>(11., -19.));
        color = mix(color, line, stroke(min(page, header), 0.5, scale));
        let q = p - vec2<f32>(0., select(10., 1. - 7. * cos(time), lit));
        let tile = box_distance(q, vec2<f32>(0.), block);
        let fill = select(stroke(tile, 0.5, scale), clamp(0.5 - tile * scale, 0., 1.), lit);
        color = mix(color, accent, fill);
        let corners = abs(q) - block - vec2<f32>(3.);
        let brackets = max(abs(max(corners.x, corners.y)) - 0.8, -5. - min(corners.x, corners.y));
        color = mix(color, line, clamp(0.5 - brackets * scale, 0., 1.));
    }
    return rune_from_srgb(vec4<f32>(color, 1.));
}
