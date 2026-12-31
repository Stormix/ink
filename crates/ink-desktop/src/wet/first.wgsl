// The first screen: a nib lets a drop fall into the ink. All of it is drawn here.
// 0 surface, bow, phase, splash. 1 nib tip, height, lean. 2 drop, radius, splash x.
// 3–6 ink colours. 7 pointer x, proximity and fall speed. Distances are in points.
fn c(i: u32) -> vec3<f32> {
    return rune_linear_to_srgb(u_rune.params[i].rgb);
}

fn sq(x: f32) -> f32 {
    return x * x;
}

// Half the width of the nib, from its tip (0) to where it leaves the window (1), for a height of 1.
fn half_width(t: f32) -> f32 {
    let at = array<f32, 13>(0.0, 0.08, 0.18, 0.30, 0.42, 0.54, 0.64, 0.73, 0.78, 0.84, 0.89, 0.95, 1.0);
    let wide = array<f32, 13>(0.007, 0.017, 0.035, 0.057, 0.086, 0.126, 0.171, 0.211, 0.213, 0.188, 0.166, 0.158, 0.157);
    // A smooth curve through all of them.
    var out = wide[12];
    for (var i = 0; i < 12; i++) {
        if (t >= at[i] && t < at[i + 1]) {
            let before = max(i - 1, 0);
            let after = min(i + 2, 12);
            let gap = at[i + 1] - at[i];
            let m0 = (wide[i + 1] - wide[before]) / (at[i + 1] - at[before]) * gap;
            let m1 = (wide[after] - wide[i]) / (at[after] - at[i]) * gap;
            let k = (t - at[i]) / gap;
            let k2 = k * k;
            let k3 = k2 * k;
            out = (2.0 * k3 - 3.0 * k2 + 1.0) * wide[i] + (k3 - 2.0 * k2 + k) * m0
                + (3.0 * k2 - 2.0 * k3) * wide[i + 1] + (k3 - k2) * m1;
        }
    }
    return out;
}

// What a polished side that looks to n sees: dark, with two soft lamps, a white one and a blue one.
fn steel(n: f32, t: f32, up: f32) -> vec3<f32> {
    let angle = 0.70 + max(up, 0.0) * 0.15;
    let soft = 0.13 + 0.065 * smoothstep(0.15, 0.50, t);
    let white = exp(-sq(sq((n + angle) / soft)));
    let blue = exp(-sq(sq((n - angle) / soft)));
    let thin = exp(-sq((n + 0.14) / 0.065));
    let rim = smoothstep(0.95, 1.0, abs(n));
    let collar = smoothstep(0.87, 0.90, t);
    let barrel = smoothstep(0.69, 0.75, t) * (1.0 - smoothstep(0.79, 0.82, t));
    let lamps = (1.0 - 0.82 * exp(-sq(sq((t - 0.847) / 0.029))))
        * (1.0 - 0.47 * exp(-sq((t - 0.641) / 0.069)));
    var out = vec3<f32>(0.043, 0.049, 0.057);
    out += vec3<f32>(0.73, 0.79, 0.87) * white * lamps;
    out += vec3<f32>(0.22, 0.42, 0.92) * blue * lamps;
    let slit_light = 0.57 * exp(-sq((t - 0.39) / 0.12));
    out += vec3<f32>(0.86, 0.91, 0.94) * thin * (slit_light + 0.8 * collar);
    out += vec3<f32>(0.37, 0.39, 0.41) * exp(-sq((n - 0.27) / 0.055)) * (barrel + collar);
    out += vec3<f32>(0.24, 0.26, 0.27) * barrel * exp(-sq(sq(n / 0.25)));
    out += mix(vec3<f32>(0.45, 0.54, 0.68), vec3<f32>(0.20, 0.36, 0.95), step(0.0, n)) * rim;
    return out;
}

@fragment
fn fs_main(in: RuneShaderIn) -> @location(0) vec4<f32> {
    let s = u_rune.params[0];
    let nib = u_rune.params[1];
    let drop = u_rune.params[2];
    let size = u_rune.size;
    let at = in.uv * size;
    let unit = size.x / 1000.0;

    let ripple = u_rune.params[7];
    let u = at.x / unit;
    let across = in.uv.x - 0.5;
    let dx = sqrt(sq(u - drop.w / unit) + 260.0);
    let waves = (sin(u * 0.019 + s.z * 0.8) * 1.5 + sin(u * 0.041 - s.z * 1.1) * 0.9) * 1.3;
    let landing = s.w * sin(dx * 0.055 - s.z * 9.0) * exp(-dx * 0.011) * 13.0;
    let finger = ripple.y * 13.0 * exp(-sq((u - ripple.x / unit) / 34.0));
    let height = s.x / unit + s.y * sq(across * 2.0) + waves - landing - finger;
    let gap = height - at.y / unit;
    let depth = max(-gap, 0.0);
    let blue = c(4u);
    let edge = c(5u);
    let line = c(6u);
    let beam = exp(-sq(across) * 2.6);
    let far = mix(blue, line, 0.34 + 0.12 * across) * beam;
    let sky = vec3<f32>(0.012) + far * exp(-max(gap, 0.0) / 65.0) * 0.55 * exp(-sq(across) * 2.0);
    let surface = mix(blue, line, smoothstep(-0.4, 0.4, across + 0.12 * sin(s.z * 0.7))) * beam;
    let pool = vec3<f32>(0.012)
        + mix(surface, vec3<f32>(1.0), 0.154 * beam) * exp(-depth / 2.2) * 1.15
        + far * exp(-depth / 143.0) * 0.888
        + vec3<f32>(0.5) * exp(-depth / 7.0) * beam * beam * beam;
    let aa = 1.05 / unit;
    var color = mix(pool, sky, smoothstep(-aa, aa, gap));

    // The drop: it hangs on the tip, then falls. Glass that holds blue.
    let r = drop.z;
    if (r > 0.6) {
        let p = at - drop.xy;
        let reach = length(p);
        // While it hangs it is drawn out towards the tip.
        let hang = clamp(1.0 - (drop.y - nib.y) / max(r * 1.6, 1.0), 0.0, 1.0);
        let neck = select(1.0, 1.0 + hang * 0.35 * smoothstep(0.0, r, -p.y), p.y < 0.0);
        let q = vec2<f32>(p.x * neck * (1.0 + ripple.z * 0.55), p.y / (1.0 + ripple.z)) / r;
        let l = length(q);
        color += mix(blue, line, 0.36) * exp(-max(reach - r, 0.0) / (r * 0.42)) * 0.24 * step(1.0, l);
        let inside = smoothstep(1.0 + 0.9 / r, 1.0 - 0.9 / r, l);
        let z = sqrt(max(1.0 - l * l, 0.0));
        let light = min(max(dot(vec3<f32>(q, z), normalize(vec3<f32>(-0.45, -0.60, 0.66))), 0.0), 1.0);
        var glass = mix(c(3u), line, 0.12 + 0.68 * smoothstep(-0.6, 0.9, q.y + q.x * 0.4));
        glass += edge * sq(1.0 - z) * 0.75;
        glass += vec3<f32>(1.0) * pow(light, 34.0) * 0.95;
        glass += line * smoothstep(0.45, 0.95, q.y) * 0.35;
        color = mix(color, glass, inside);
    }

    // The nib, turned around its axis on a lathe.
    let up = nib.y - at.y;
    let t = up / nib.z;
    if (t > -0.01 && t < 1.6) {
        let lean = nib.w * up;
        let wide = half_width(clamp(t, 0.0, 1.0)) * nib.z;
        let x = at.x - nib.x - lean;
        let n = x / wide;
        let cover = smoothstep(wide + 0.7, wide - 0.7, abs(x)) * smoothstep(-1.0, 1.0, up);
        if (cover > 0.0) {
            let step_ = 0.004;
            let grows = (half_width(min(t + step_, 1.0)) - half_width(max(t - step_, 0.0))) / (2.0 * step_);
            var metal = steel(clamp(n, -1.0, 1.0), t, grows);
            metal += blue * 0.12 * exp(-t * 7.0) * abs(n);
            // A shoulder catches the light where the nib turns in.
            metal += vec3<f32>(0.16, 0.18, 0.21) * exp(-sq((t - 0.80) / 0.006)) * sq(n);
            // Rings of the collar.
            for (var i = 0; i < 2; i++) {
                let ring = (t - 0.955 - f32(i) * 0.028) * nib.z;
                metal *= 1.0 - 0.75 * smoothstep(1.6, 0.4, abs(ring));
                metal += vec3<f32>(0.20, 0.25, 0.36) * smoothstep(1.4, 0.3, abs(ring - 2.0)) * (1.0 - n * n);
            }
            // The slit and the hole it ends in.
            let hole_at = vec2<f32>(x, (t - 0.642) * nib.z) / (nib.z * 0.0265);
            let hole = length(hole_at);
            let slit = smoothstep(1.15, 0.45, abs(x)) * step(0.03, t) * step(t, 0.655);
            metal = mix(metal, vec3<f32>(0.0, 0.002, 0.012), slit * 0.95);
            metal += vec3<f32>(0.34, 0.46, 0.80) * smoothstep(1.2, 0.4, abs(x - 1.7)) * step(0.05, t) * step(t, 0.64) * 0.35;
            metal = mix(metal, vec3<f32>(0.004, 0.006, 0.018), smoothstep(1.0 + 0.08, 1.0 - 0.08, hole));
            metal += vec3<f32>(0.45, 0.58, 0.95) * smoothstep(0.16, 0.0, abs(hole - 1.08)) * smoothstep(0.2, -0.9, hole_at.y) * 0.08;
            color = mix(color, clamp(metal, vec3<f32>(0.0), vec3<f32>(1.0)), cover);
        }
    }
    let grain = (fract(sin(dot(at, vec2<f32>(12.9898, 78.233))) * 43758.547) - 0.5) / 255.0;
    return rune_from_srgb(vec4<f32>(clamp(color + grain, vec3<f32>(0.0), vec3<f32>(1.0)), 1.0));
}
