precision highp float;

uniform vec2 uResolution;
uniform float uTime;

/** @label Upper sky
 * @default #2F74C9
 */
uniform vec3 upperSky;
/** @label Lower sky
 * @default #A9D6F2
 */
uniform vec3 lowerSky;
/** @label Cloud
 * @default #FFFFFF
 */
uniform vec3 cloudColor;
/** @label Shade
 * @default #8FA3C4
 */
uniform vec3 shadeColor;
/** @label Cover
 * @default 0.6
 * @min 0
 * @max 1
 * @step 0.01
 */
uniform float cover;
/** @label Softness
 * @default 0.45
 * @min 0.05
 * @max 1
 * @step 0.01
 */
uniform float softness;
/** @label Scale
 * @default 2.4
 * @min 0.5
 * @max 8
 * @step 0.1
 */
uniform float scale;
/** @label Wind angle
 * @default 0
 * @min 0
 * @max 360
 * @step 1
 */
uniform float windAngle;
/** @label Speed
 * @default 0.15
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
    p *= scale * vec2(1.0, 1.35);
    vec2 wind = vec2(cos(radians(windAngle)), sin(radians(windAngle))) * uTime * speed;
    p += vec2(11.3, 4.7) - wind;

    // Turning each octave hides the grid that value noise is built on.
    mat2 turn = mat2(1.6, 1.2, -1.2, 1.6);
    vec2 q = p;
    float density = 0.0;
    float weight = 0.5;
    for (int i = 0; i < 5; i++) {
        density += weight * noise(q);
        q = turn * q + wind * 0.35 + 7.1;
        weight *= 0.5;
    }

    // A second, coarser look toward the light tells lit tops from shaded bases.
    vec2 toward = p + vec2(-0.16, 0.26);
    float above = 0.55 * noise(toward) + 0.27 * noise(turn * toward + wind * 0.35 + 7.1);

    float low = 0.72 - 0.5 * cover;
    float amount = smoothstep(low, low + 0.06 + 0.35 * softness, density);
    float light = smoothstep(-0.08, 0.26, density - above);

    vec3 sky = mix(lowerSky, upperSky, gl_FragCoord.y / uResolution.y);
    vec3 cloud = mix(shadeColor, cloudColor, light);
    gl_FragColor = vec4(mix(sky, cloud, amount), 1.0);
}
