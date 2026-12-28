precision highp float;

uniform vec2 uResolution;
uniform float uTime;

/** @label Color 1
 * @default #14122B
 */
uniform vec3 colorA;
/** @label Color 2
 * @default #F2542D
 */
uniform vec3 colorB;
/** @label Color 3
 * @default #3A4FD6
 */
uniform vec3 colorC;
/** @label Color 4
 * @default #FFD39A
 */
uniform vec3 colorD;
/** @label Scale
 * @default 1
 * @min 0.3
 * @max 4
 * @step 0.05
 */
uniform float scale;
/** @label Blend
 * @default 0.7
 * @min 0.05
 * @max 1
 * @step 0.01
 */
uniform float blend;
/** @label Swirl
 * @default 0.6
 * @min 0
 * @max 1
 * @step 0.01
 */
uniform float swirl;
/** @label Grain
 * @default 0.35
 * @min 0
 * @max 1
 * @step 0.01
 */
uniform float grain;
/** @label Grain size
 * @default 1
 * @min 0.5
 * @max 6
 * @step 0.1
 */
uniform float grainSize;
/** @label Speed
 * @default 0.25
 * @min 0
 * @max 2
 * @step 0.01
 */
uniform float speed;

float speck(vec2 cell) {
    vec2 a = fract(cell * vec2(0.1031, 0.1137));
    a += dot(a, a.yx + 33.33);
    return fract((a.x + a.y) * a.x);
}

void main() {
    vec2 p = (gl_FragCoord.xy - 0.5 * uResolution) / min(uResolution.x, uResolution.y);
    p *= scale * 2.2;
    float t = uTime * speed;
    p += swirl * vec2(sin(p.y * 1.3 + t + 0.6), sin(p.x * 1.1 - t * 0.8 + 2.0));
    p += swirl * 0.5 * vec2(sin(p.y * 2.1 - t * 0.6), sin(p.x * 1.9 + t * 0.5 + 1.0));

    float dust = speck(floor(gl_FragCoord.xy / grainSize)) - 0.5;
    float across = 0.5 + 0.5 * sin(p.x * 1.2 + p.y * 0.5 + 0.4);
    float upward = 0.5 + 0.5 * sin(p.y * 1.3 - p.x * 0.4 - 0.5);

    // Grain moves the place where colors meet, which gives stippled edges.
    vec2 place = vec2(across, upward) + dust * grain * 0.6;
    float soft = 0.5 * blend;
    place = smoothstep(0.5 - soft, 0.5 + soft, place);

    vec3 color = mix(mix(colorA, colorB, place.x), mix(colorC, colorD, place.x), place.y);
    color += dust * grain * 0.12;
    gl_FragColor = vec4(clamp(color, 0.0, 1.0), 1.0);
}
