precision highp float;

uniform vec2 uResolution;
/** @label Metal
 * @default #A9AFB8 */
uniform vec3 uMetal;
/** @label Highlight
 * @default #FFFFFF */
uniform vec3 uHighlight;
/** @label Brush angle
 * @default 0
 * @min 0
 * @max 180
 * @step 1 */
uniform float uAngle;
/** @label Grain
 * @default 0.5
 * @min 0
 * @max 1 */
uniform float uGrain;
/** @label Stroke length
 * @default 90
 * @min 10
 * @max 300
 * @step 1 */
uniform float uLength;
/** @label Shine
 * @default 0.65
 * @min 0
 * @max 1 */
uniform float uShine;
/** @label Light position
 * @default 0.36
 * @min 0
 * @max 1 */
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

// A soft band of reflected light, 1 at the centre.
float band(float x, float width) {
    float d = x / width;
    return 1.0 / (1.0 + d * d * d * d);
}

void main() {
    vec2 p = gl_FragCoord.xy - 0.5 * uResolution;
    float angle = radians(uAngle);
    vec2 along = vec2(cos(angle), sin(angle));
    vec2 across = vec2(-along.y, along.x);
    vec2 q = vec2(dot(p, along), dot(p, across));

    float fine = noise(vec2(q.x / uLength, q.y * 0.9));
    float mid = noise(vec2(q.x / uLength * 0.6 + 40.0, q.y * 0.37));
    float broad = noise(vec2(q.x / uLength * 0.25 + 9.0, q.y * 0.06));
    float streak = fine * 0.5 + mid * 0.35 + broad * 0.15 - 0.5;

    // Brushing smears highlights at right angles to the strokes.
    float reach = dot(abs(along), uResolution);
    float t = q.x / reach + 0.5 + streak * 0.16 * uGrain;
    float key = band(t - uLight, 0.17);
    float fill = band(t - uLight - 0.52, 0.1) + band(t - uLight + 0.52, 0.1);

    float shade = mix(1.0, 0.62 + 0.25 * q.y / uResolution.y, uShine);
    vec3 color = uMetal * (shade + streak * 0.75 * uGrain);
    color = mix(color, uHighlight, clamp(key * 0.72 + fill * 0.28, 0.0, 1.0) * uShine);
    color *= 1.0 + streak * 0.22 * uGrain;
    gl_FragColor = vec4(clamp(color, 0.0, 1.0), 1.0);
}
