precision highp float;

uniform vec2 uResolution;
/** @label Paper
 * @default #F3EDE1 */
uniform vec3 uPaper;
/** @label Fibres
 * @default #A98F6E */
uniform vec3 uFibre;
/** @label Tooth
 * @default 0.45
 * @min 0
 * @max 1 */
uniform float uTooth;
/** @label Fibre amount
 * @default 0.35
 * @min 0
 * @max 1 */
uniform float uFibres;
/** @label Mottle
 * @default 0.35
 * @min 0
 * @max 1 */
uniform float uMottle;
/** @label Scale
 * @default 1.5
 * @min 0.5
 * @max 6 */
uniform float uScale;
/** @label Light angle
 * @default 125
 * @min 0
 * @max 360
 * @step 1 */
uniform float uLight;

// One random value for each corner of a lattice cell.
vec4 corners(vec2 cell) {
    vec4 x = fract((cell.xxxx + vec4(0.0, 1.0, 0.0, 1.0)) * 0.61803399);
    vec4 y = fract((cell.yyyy + vec4(0.0, 0.0, 1.0, 1.0)) * 0.41421356);
    vec4 h = fract((x + 1.7) * (y + 2.3) * 91.73);
    return fract((h + x) * (h + y + 3.1) * 47.31);
}

float noise(vec2 p) {
    vec2 f = fract(p);
    f = f * f * (3.0 - 2.0 * f);
    vec4 h = corners(floor(p));
    vec2 row = mix(h.xy, h.zw, f.y);
    return mix(row.x, row.y, f.x);
}

// Contour lines of a slow noise wander like loose fibres.
float fibre(vec2 p) {
    float line = abs(noise(p * 0.045) - 0.5);
    return 1.0 - smoothstep(0.003, 0.016, line);
}

float surface(vec2 p) {
    return noise(p * 0.47) * 0.55 + noise(p.yx * 1.03 + 17.0) * 0.45;
}

void main() {
    vec2 p = (gl_FragCoord.xy - 0.5 * uResolution) / uScale;
    float angle = radians(uLight);
    vec2 light = vec2(cos(angle), sin(angle));

    float relief = surface(p) - surface(p + light * 0.8);
    float cloud = noise(p * 0.021 + 5.0);
    float strands = fibre(p + 91.0) * smoothstep(0.35, 0.75, cloud);
    strands += fibre(p.yx * 1.4 - 43.0) * smoothstep(0.4, 0.8, 1.0 - cloud);

    vec3 color = uPaper * (1.0 + (cloud - 0.5) * 0.12 * uMottle);
    color = mix(color, uFibre, min(strands, 1.0) * uFibres * 0.55);
    color *= 1.0 + relief * uTooth * 0.45;
    gl_FragColor = vec4(clamp(color, 0.0, 1.0), 1.0);
}
