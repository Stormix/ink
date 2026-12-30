// Everything is lit in linear sRGB and leaves with premultiplied alpha.

const PI = 3.14159265;
const SKY = 64u;

struct Scene {
    // First, since drawing the shadow of the key light reads only this.
    key: mat4x4f,
    camera: mat4x4f,
    // The last value turns the shadow samples, so averaged pictures smooth each other out.
    eye: vec4f,
    // Towards the key light. The last value is the radius of the model.
    towards: vec4f,
    // The last value is how bright the studio is.
    color: vec4f,
    // The middle of the model on the ground, and how dark its shadow gets.
    ground: vec4f,
}

struct Sky {
    // From the world to the depth map drawn from each direction.
    maps: array<mat4x4f, SKY>,
    towards: array<vec4f, SKY>,
}

struct Surface {
    color: vec4f,
    emissive: vec3f,
    metallic: f32,
    roughness: f32,
    cutoff: f32,
}

@group(0) @binding(0) var<uniform> scene: Scene;
@group(0) @binding(1) var<uniform> sky: Sky;
@group(0) @binding(2) var sky_maps: texture_depth_2d_array;
@group(0) @binding(3) var key_map: texture_depth_2d;
@group(0) @binding(4) var closer: sampler_comparison;

@group(1) @binding(0) var<uniform> surface: Surface;
@group(1) @binding(1) var color_map: texture_2d<f32>;
@group(1) @binding(2) var surface_map: texture_2d<f32>;
@group(1) @binding(3) var emissive_map: texture_2d<f32>;
@group(1) @binding(4) var smoothly: sampler;
@group(1) @binding(5) var artwork: texture_2d<f32>;

struct In {
    @location(0) at: vec3f,
    @location(1) normal: vec3f,
    @location(2) uv: vec2f,
    @location(3) x: vec4f,
    @location(4) y: vec4f,
    @location(5) z: vec4f,
    @location(6) normal_x: vec3f,
    @location(7) normal_y: vec3f,
    @location(8) normal_z: vec3f,
}

struct Out {
    @builtin(position) clip: vec4f,
    @location(0) at: vec3f,
    @location(1) normal: vec3f,
    @location(2) uv: vec2f,
}

fn placed(in: In) -> vec3f {
    let at = vec4f(in.at, 1.);
    return vec3f(dot(in.x, at), dot(in.y, at), dot(in.z, at));
}

@vertex
fn model(in: In) -> Out {
    let at = placed(in);
    let normal = in.normal_x * in.normal.x + in.normal_y * in.normal.y + in.normal_z * in.normal.z;
    return Out(scene.camera * vec4f(at, 1.), at, normal, in.uv);
}

@group(0) @binding(0) var<uniform> cast_from: mat4x4f;

@vertex
fn cast_shadow(in: In) -> @builtin(position) vec4f {
    return cast_from * vec4f(placed(in), 1.);
}

fn on_map(clip: vec3f) -> vec2f {
    return clip.xy * vec2f(0.5, -0.5) + 0.5;
}

// How much deeper a flat surface gets on a map, that far from the point it is lit at. Without this
// a tilted surface shades itself wherever its shadow is looked up beside it.
fn slope(map: mat4x4f, normal: vec3f, by: vec2f) -> f32 {
    let turned = (map * vec4f(normal, 0.)).xyz;
    let deeper = dot(turned.xy, by) / max(-4. * turned.z, 0.0001);
    return clamp(deeper, -2. * length(by), 2. * length(by));
}

// How much of the studio reaches a point, from 0 to 1.
fn openness(at: vec3f, normal: vec3f) -> f32 {
    let lifted = at + normal * scene.towards.w * 0.008;
    var open = 0.;
    var most = 0.;
    for (var i = 0u; i < SKY; i++) {
        let weight = max(dot(normal, sky.towards[i].xyz), 0.);
        if weight <= 0. {
            continue;
        }
        var spot = (sky.maps[i] * vec4f(lifted, 1.)).xyz;
        let turn = scene.eye.w + f32(i) * 2.3999632;
        let by = vec2f(cos(turn), sin(turn)) * 0.035;
        spot += vec3f(by, slope(sky.maps[i], normal, by));
        let inside = all(abs(spot.xy) < vec2f(1.)) && spot.z < 1.;
        var lit = 1.;
        if inside {
            lit = textureSampleCompareLevel(sky_maps, closer, on_map(spot), i, spot.z);
        }
        open += weight * lit;
        most += weight;
    }
    // Undersides only see the floor, which passes some light on.
    return (open + 0.35) / (most + 0.35);
}

// The part of the key light that reaches a point, with a soft edge.
fn sunlit(at: vec3f, normal: vec3f) -> f32 {
    let spot = (scene.key * vec4f(at + normal * scene.towards.w * 0.006, 1.)).xyz;
    if any(abs(spot.xy) > vec2f(0.98)) || spot.z > 1. {
        return 1.;
    }
    var lit = 0.;
    for (var i = 0; i < 24; i++) {
        let angle = f32(i) * 2.3999632 + scene.eye.w;
        let by = sqrt((f32(i) + 0.5) / 24.) * 0.022 * vec2f(cos(angle), sin(angle));
        let beside = spot + vec3f(by, slope(scene.key, normal, by));
        lit += textureSampleCompareLevel(key_map, closer, on_map(beside), beside.z);
    }
    return lit / 24.;
}

// A lamp with straight sides. Rough surfaces see it wider and dimmer.
fn softbox(at: vec2f, half: vec2f, rough: f32) -> f32 {
    let blur = 0.06 + rough * 1.3;
    let inside = smoothstep(-half - blur, -half + blur, at) - smoothstep(half - blur, half + blur, at);
    return inside.x * inside.y;
}

// What the studio looks like in a direction.
fn studio(to: vec3f, rough: f32) -> vec3f {
    let height = to.y * (1. - 0.45 * rough);
    var light = mix(0.3, 0.52, smoothstep(-0.7, 0.25, height));
    light = mix(light, 0.78, smoothstep(0.1, 1., height));
    if to.y > 0.02 {
        light += 1.7 * softbox(to.xz / to.y - vec2f(-0.15, -0.35), vec2f(1.15, 0.5), rough);
    }
    let side = abs(to.x);
    if side > 0.02 {
        let strip = softbox(to.yz / side - vec2f(0.35, 0.1), vec2f(0.28, 0.9), rough);
        light += strip * select(1.5, 0.8, to.x > 0.);
    }
    return vec3f(light);
}

// Keeps colors as they were chosen, and rolls off only what is brighter than white.
// From Khronos PBR Neutral, see THIRD-PARTY-NOTICES.md.
fn toned(spot: vec3f) -> vec3f {
    let low = min(spot.r, min(spot.g, spot.b));
    let offset = select(0.04, low - 6.25 * low * low, low < 0.08);
    let color = spot - offset;
    let peak = max(color.r, max(color.g, color.b));
    const START = 0.76;
    if peak < START {
        return color;
    }
    const D = 1. - START;
    let top = 1. - D * D / (peak + D - START);
    let gray = 1. - 1. / (0.15 * (peak - top) + 1.);
    return mix(color * top / peak, vec3f(top), gray);
}

@fragment
fn shade(in: Out) -> @location(0) vec4f {
    // Artwork lies on the surface like ink, so it hides what the material glows with or mirrors.
    let art = textureSample(artwork, smoothly, in.uv);
    let bare = surface.color * textureSample(color_map, smoothly, in.uv);
    let base = vec4f(art.rgb + bare.rgb * (1. - art.a), art.a + bare.a * (1. - art.a));
    let finish = textureSample(surface_map, smoothly, in.uv);
    let glow = surface.emissive * textureSample(emissive_map, smoothly, in.uv).rgb * (1. - art.a);
    if base.a < surface.cutoff {
        discard;
    }
    let view = normalize(scene.eye.xyz - in.at);
    // A side seen from behind is lit as a side of its own.
    var facing = cross(dpdy(in.at), dpdx(in.at));
    facing *= select(-1., 1., dot(facing, view) > 0.);
    var normal = normalize(in.normal);
    normal *= select(-1., 1., dot(normal, facing) > 0.);

    let metallic = saturate(surface.metallic * finish.b) * (1. - art.a);
    let rough = clamp(surface.roughness * finish.g, 0.06, 1.);
    let diffuse = base.rgb * (1. - metallic);
    let mirror = mix(vec3f(0.04), base.rgb, metallic);
    let across = max(dot(normal, view), 0.001);

    // The split sum of image based lighting, with the fit from Brian Karis's
    // "Physically Based Shading on Mobile" for its second half.
    let r = rough * vec4f(-1., -0.0275, -0.572, 0.022) + vec4f(1., 0.0425, 1.04, -0.04);
    let a = min(r.x * r.x, exp2(-9.28 * across)) * r.x + r.y;
    let fit = vec2f(-1.04, 1.04) * a + r.zw;
    let open = openness(in.at, normal);
    let seen = studio(reflect(-view, normal), rough) * (mirror * fit.x + fit.y);
    // A smooth surface in a gap still mirrors what it faces.
    let shine = seen * mix(1., open, 0.5 + 0.5 * rough);
    var light = (diffuse * studio(normal, 1.) * open * 0.8 + shine) * scene.color.w;

    let to = scene.towards.xyz;
    let toward = max(dot(normal, to), 0.);
    if toward > 0. {
        let middle = normalize(to + view);
        let alpha = rough * rough;
        let spread = alpha * alpha;
        let near = saturate(dot(normal, middle));
        let d = near * near * (spread - 1.) + 1.;
        let k = alpha / 2.;
        let visible = 1. / (4. * (across * (1. - k) + k) * (toward * (1. - k) + k));
        let fresnel = mirror + (1. - mirror) * pow(1. - saturate(dot(view, middle)), 5.);
        let gloss = min(spread / (PI * d * d) * visible, 12.) * fresnel;
        let lit = sunlit(in.at, normal);
        light += (diffuse / PI + gloss) * scene.color.rgb * toward * lit;
    }
    return vec4f(toned(light + glow), 1.);
}

struct Floor {
    @builtin(position) clip: vec4f,
    @location(0) at: vec3f,
    @location(1) seen: vec4f,
}

const REACH = 6.;

@vertex
fn floor_plane(@builtin(vertex_index) index: u32) -> Floor {
    let corner = vec2f(f32(index & 1u), f32(index >> 1u)) * 2. - 1.;
    let by = corner * scene.towards.w * REACH;
    let at = scene.ground.xyz + vec3f(by.x, 0., by.y);
    let clip = scene.camera * vec4f(at, 1.);
    return Floor(clip, at, clip);
}

// The light the model takes from the ground it stands on.
@fragment
fn floor_shadow(in: Floor) -> @location(0) vec4f {
    let away = distance(in.at.xz, scene.ground.xz) / (scene.towards.w * REACH);
    if away >= 0.95 {
        return vec4f(0.);
    }
    let up = vec3f(0., 1., 0.);
    let fill = scene.color.w * 0.55;
    let sun = max(scene.towards.y, 0.) * dot(scene.color.rgb, vec3f(0.2126, 0.7152, 0.0722)) / PI;
    let light = fill * openness(in.at, up) + sun * sunlit(in.at, up);
    let dark = (1. - light / max(fill + sun, 0.001)) * (1. - smoothstep(0.35, 0.95, away));
    // It reaches past the picture, whose edge would show as a line without this.
    let edge = max(abs(in.seen.x), abs(in.seen.y)) / in.seen.w;
    let inside = 1. - smoothstep(0.8, 1., edge);
    return vec4f(0., 0., 0., saturate(dark * scene.ground.w * inside));
}

@group(0) @binding(0) var drawn: texture_2d<f32>;

@vertex
fn cover(@builtin(vertex_index) index: u32) -> @builtin(position) vec4f {
    return vec4f(f32(index & 1u) * 4. - 1., f32(index >> 1u) * 4. - 1., 0., 1.);
}

@fragment
fn add(@builtin(position) at: vec4f) -> @location(0) vec4f {
    return textureLoad(drawn, vec2u(at.xy), 0);
}

// Straight colors, the way image files hold them.
@fragment
fn finish(@builtin(position) at: vec4f) -> @location(0) vec4f {
    let sum = textureLoad(drawn, vec2u(at.xy), 0);
    let color = saturate(sum.rgb / max(sum.a, 0.0001));
    return vec4f(color, sum.a);
}
