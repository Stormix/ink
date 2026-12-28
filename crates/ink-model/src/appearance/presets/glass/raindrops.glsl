precision highp float;

uniform vec2 uResolution;
uniform float uTime;
uniform sampler2D uLayer;
uniform sampler2D uBackdrop;

/**
 * @label Drop size
 * @default 44
 * @min 12
 * @max 160
 * @step 1
 */
uniform float dropSize;
/**
 * @label Amount
 * @default 0.65
 * @min 0
 * @max 1
 */
uniform float amount;
/**
 * @label Speed
 * @default 0.35
 * @min 0
 * @max 2
 */
uniform float speed;
/**
 * @label Refraction
 * @default 0.6
 * @min 0
 * @max 1
 */
uniform float refraction;
/**
 * @label Highlight
 * @default 0.6
 * @min 0
 * @max 1
 */
uniform float highlight;
/**
 * @label Mist
 * @default #DCE6EE
 */
uniform vec3 mist;
/**
 * @label Mist amount
 * @default 0.18
 * @min 0
 * @max 1
 */
uniform float mistAmount;

// Layer over backdrop, premultiplied.
vec4 scene(vec2 p) {
    vec2 uv = p / uResolution;
    vec4 top = texture2D(uLayer, uv);
    vec4 back = texture2D(uBackdrop, uv);
    return vec4(top.rgb * top.a, top.a) + vec4(back.rgb * back.a, back.a) * (1.0 - top.a);
}

vec2 scatter(vec2 cell) {
    vec2 a = fract(cell * vec2(0.7391, 0.5813) + cell.yx * vec2(0.2137, 0.3571));
    vec2 b = fract((a + 0.37) * (a.yx + 5.19) * 41.3);
    return fract((b + 0.71) * (b.yx + 3.43) * 67.9);
}

// One drop per cell: offset from its centre in radii, then radius and wet trail.
vec4 drop(vec2 p, float size, float fall) {
    float column = floor(p.x / size);
    float pace = 0.5 + fract(column * 0.618 + 0.17);
    vec2 grid = vec2(p.x, p.y + column * size * 0.73 + fall * pace) / vec2(size, size * 2.0);
    vec2 pick = scatter(floor(grid) + size);
    float radius = size * (0.16 + 0.16 * pick.y) * step(pick.x, amount);
    vec2 local = (fract(grid) - 0.5) * vec2(size, size * 2.0);
    local += vec2((pick.y - 0.5) * size * 0.3, size * 0.55);
    float width = max(1.0 - abs(local.x) / max(radius * 0.6, 0.001), 0.0);
    float trail = width * step(0.0, local.y) * max(1.0 - local.y / (size * 1.4), 0.0);
    return vec4(local / max(radius, 0.001), radius, trail);
}

void main() {
    vec2 p = gl_FragCoord.xy;
    float fall = uTime * speed * dropSize;
    vec4 large = drop(p, dropSize, fall);
    vec4 small = drop(p + dropSize * 0.37, dropSize * 0.43, 0.0);

    float inLarge = 1.0 - smoothstep(0.8, 1.0, dot(large.xy, large.xy));
    float inSmall = 1.0 - smoothstep(0.7, 1.0, dot(small.xy, small.xy));
    vec3 bead = mix(small.xyz, large.xyz, step(dot(large.xy, large.xy), 1.0));
    float wet = max(inLarge, inSmall);
    float round = dot(bead.xy, bead.xy);

    // A drop is a strong lens, so it shows the scene upside down.
    vec2 bend = -bead.xy * bead.z * (0.6 + round) * refraction * 2.4 * step(0.5, wet);
    vec4 color = scene(p + bend);

    vec2 spot = bead.xy - vec2(-0.35, 0.4);
    float glint = 1.0 - smoothstep(0.02, 0.14, dot(spot, spot));
    float glow = max(-bead.y, 0.0) * round * 0.35;
    float dry = 1.0 - max(wet, large.w);
    color = mix(color, vec4(mist, 1.0), mistAmount * dry);
    color = mix(color, vec4(0.0, 0.0, 0.0, 1.0), wet * round * max(bead.y + 0.4, 0.0) * 0.3);
    color = mix(color, vec4(1.0), wet * min(glint + glow, 1.0) * highlight);
    gl_FragColor = vec4(color.rgb / max(color.a, 0.0001), color.a);
}
