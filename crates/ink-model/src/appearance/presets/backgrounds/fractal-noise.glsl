precision highp float;

uniform vec2 uResolution;
uniform float uTime;

/** @label Low
 * @default #0B1D2A
 */
uniform vec3 lowColor;
/** @label Middle
 * @default #1F8A8C
 */
uniform vec3 middleColor;
/** @label High
 * @default #F6E7C1
 */
uniform vec3 highColor;
/** @label Scale
 * @default 3
 * @min 0.5
 * @max 12
 * @step 0.1
 */
uniform float scale;
/** @label Detail
 * @default 0.5
 * @min 0
 * @max 0.8
 * @step 0.01
 */
uniform float detail;
/** @label Warp
 * @default 0.6
 * @min 0
 * @max 2
 * @step 0.01
 */
uniform float warp;
/** @label Contrast
 * @default 0.4
 * @min 0
 * @max 1
 * @step 0.01
 */
uniform float contrast;
/** @label Speed
 * @default 0.2
 * @min 0
 * @max 2
 * @step 0.01
 */
uniform float speed;

float noise(vec2 p) {
    vec2 cell = floor(p);
    vec2 f = p - cell;
    f = f * f * (3.0 - 2.0 * f);
    vec4 a = fract(vec2(cell.x, cell.x + 1.0) * 0.1031).xyxy;
    vec4 b = fract(vec2(cell.y, cell.y + 1.0) * 0.1137).xxyy;
    vec4 h = fract((a + 17.13) * (b + 31.71) * (a + b + 3.17));
    vec2 row = mix(h.xz, h.yw, f.x);
    return mix(row.x, row.y, f.y);
}

void main() {
    vec2 p = (gl_FragCoord.xy - 0.5 * uResolution) / min(uResolution.x, uResolution.y);
    p = p * scale + vec2(5.2, 8.6);
    float t = uTime * speed;

    vec2 bend = vec2(noise(p + vec2(t, 1.7)), noise(p + vec2(9.4, 3.1 - t)));
    p += warp * 2.0 * (bend - 0.5);

    // Turning each octave hides the grid that value noise is built on.
    mat2 turn = mat2(1.6, 1.2, -1.2, 1.6);
    float sum = 0.0;
    float total = 0.0;
    float weight = 1.0;
    for (int i = 0; i < 5; i++) {
        sum += weight * noise(p);
        total += weight;
        weight *= detail;
        p = turn * p + vec2(3.7 + t * 0.4, 1.9);
    }

    float edge = 0.12 + 0.28 * contrast;
    float value = smoothstep(edge, 1.0 - edge, sum / total);
    vec3 color = mix(lowColor, middleColor, smoothstep(0.0, 0.6, value));
    color = mix(color, highColor, smoothstep(0.55, 1.0, value));
    gl_FragColor = vec4(color, 1.0);
}
