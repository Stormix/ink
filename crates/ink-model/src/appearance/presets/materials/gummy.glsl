precision highp float;

uniform vec2 uResolution;
uniform float uTime;
uniform float uEdge;
/** @label Candy
 * @default #F0405E */
uniform vec3 uCandy;
/** @label Glow
 * @default #FFB07A */
uniform vec3 uGlow;
/** @label Roundness
 * @default 0.7
 * @min 0.1
 * @max 1 */
uniform float uRound;
/** @label Gloss
 * @default 0.75
 * @min 0
 * @max 1 */
uniform float uGloss;
/** @label Bubbles
 * @default 0.4
 * @min 0
 * @max 1 */
uniform float uBubbles;
/** @label Wobble
 * @default 0.35
 * @min 0
 * @max 1 */
uniform float uWobble;
/** @label Speed
 * @default 0.5
 * @min 0
 * @max 2 */
uniform float uSpeed;

vec3 random(vec2 cell) {
    vec2 q = fract(cell * vec2(0.61803399, 0.41421356));
    vec3 h = fract((q.x + vec3(1.7, 2.9, 4.3)) * (q.y + 2.3) * 91.73);
    return fract((h + q.x) * (h.zxy + q.y + 3.1) * 47.31);
}

// Light caught by one trapped bubble in each cell: a rim and a small glint.
float bubble(vec2 p) {
    vec3 h = random(floor(p));
    float radius = 0.07 + 0.17 * h.z * h.z;
    vec2 q = fract(p) - 0.3 - 0.4 * h.xy;
    float d = length(q) / radius;
    float rim = smoothstep(0.55, 0.95, d) * (1.0 - smoothstep(0.95, 1.12, d));
    float glint = 1.0 - smoothstep(0.1, 0.35, length(q / radius - vec2(-0.35, 0.4)));
    return (rim * 0.45 + glint) * step(0.45, h.x);
}

void main() {
    float size = min(uResolution.x, uResolution.y);
    vec2 p = gl_FragCoord.xy - 0.5 * uResolution;
    vec2 c = 2.0 * p / uResolution;

    float bevel = max(size * 0.5 * uRound, 1.0);
    float rise = 1.0 - clamp(uEdge / bevel, 0.0, 1.0);
    // Cubing favours the nearest side, so long shapes round over evenly.
    vec2 away = c * c * c;
    away /= max(length(away), 0.0001);

    vec2 w = p / size * 7.0;
    float time = uTime * uSpeed;
    vec2 ripple = vec2(sin(w.y + time * 2.1), cos(w.x * 0.9 - time * 1.7));
    vec2 tilt = away * rise * 0.96 + ripple * 0.09 * uWobble;
    vec3 normal = normalize(vec3(tilt, sqrt(max(1.0 - rise * rise, 0.02))));

    // Light enters at the top left and gathers at the opposite side.
    vec2 light = vec2(-0.5, 0.78);
    float facing = dot(normal.xy, light);
    float gather = smoothstep(-0.15, 0.95, -facing);
    float thickness = normal.z;
    vec3 color = uCandy * mix(0.62, 1.0, thickness);
    color = mix(color, uGlow, gather * 0.75 + 0.16 * thickness);

    float spots = bubble(w * 0.75 + 13.0) + bubble(w * 1.4 - 5.0) * 0.6;
    color += uGlow * spots * uBubbles * 0.5 * thickness;

    float shine = max(dot(normal, vec3(-0.42, 0.62, 0.663)), 0.0);
    float gloss = smoothstep(0.93, 0.985, shine) * 0.85 + shine * shine * shine * 0.14;
    float rim = smoothstep(0.8, 1.0, rise) * max(facing, 0.0) * 0.4;
    color = mix(color, vec3(1.0), clamp(gloss + rim, 0.0, 1.0) * uGloss);
    gl_FragColor = vec4(clamp(color, 0.0, 1.0), 1.0);
}
