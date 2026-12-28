precision highp float;

uniform vec2 uResolution;
uniform vec2 uPointer;
uniform float uTime;
/** @label Film
 * @default #C9CEDD */
uniform vec3 uFilm;
/** @label Rainbow
 * @default 0.65
 * @min 0
 * @max 1 */
uniform float uRainbow;
/** @label Bands
 * @default 1.6
 * @min 0.3
 * @max 6 */
uniform float uBands;
/** @label Tile size
 * @default 26
 * @min 8
 * @max 96
 * @step 1 */
uniform float uTile;
/** @label Pattern
 * @default 0.5
 * @min 0
 * @max 1 */
uniform float uPattern;
/** @label Sparkle
 * @default 0.5
 * @min 0
 * @max 1 */
uniform float uSparkle;
/** @label Pointer tilt
 * @default 0.4
 * @min 0
 * @max 1 */
uniform float uTilt;
/** @label Speed
 * @default 0.25
 * @min 0
 * @max 2 */
uniform float uSpeed;

const float TAU = 6.2831853;

float random(vec2 cell) {
    vec2 q = fract(cell * vec2(0.61803399, 0.41421356));
    float h = fract((q.x + 1.7) * (q.y + 2.3) * 91.73);
    return fract((h + q.x) * (h + q.y + 3.1) * 47.31);
}

vec3 spectrum(float phase) {
    return 0.5 + 0.5 * cos(TAU * (phase - vec3(0.0, 0.34, 0.68)));
}

void main() {
    float size = min(uResolution.x, uResolution.y);
    vec2 centred = gl_FragCoord.xy - 0.5 * uResolution;
    vec2 uv = centred / size;
    vec2 pointer = clamp(uPointer / uResolution, 0.0, 1.0) - 0.5;
    float time = uTime * uSpeed;
    float view = time * 0.35 + dot(pointer, vec2(1.3, 0.9)) * uTilt;

    float bend = sin(uv.x * 3.1 + time * 0.6) * 0.1 + sin(uv.y * 4.3 - time * 0.4) * 0.08;
    float sweep = dot(uv, vec2(0.76, 0.65)) + bend;

    // Pressed diamonds split into two faces, and each face shifts the colours its own way.
    vec2 grid = vec2(centred.x + centred.y, centred.x - centred.y) / uTile;
    vec2 cell = floor(grid);
    vec2 q = fract(grid) - 0.5;
    float seed = random(cell);
    float face = step(0.0, q.x + q.y) - 0.5;
    float shift = (face * 0.3 + (seed - 0.5) * 0.22) * uPattern;

    float phase = sweep * uBands + view + shift;
    vec3 rainbow = spectrum(phase);
    float glare = 0.5 + 0.5 * cos(TAU * (sweep * uBands * 0.5 - view * 0.7 + shift * 0.5));
    glare *= glare;

    vec3 color = uFilm * (0.72 + 0.3 * glare + face * 0.1 * uPattern);
    color = mix(color, rainbow * 0.62 + uFilm * 0.42, uRainbow * (0.5 + 0.4 * glare));

    float edge = max(abs(q.x), abs(q.y));
    color += smoothstep(0.44, 0.5, edge) * 0.12 * uPattern;

    // A few tiles catch the light as the view turns.
    float blink = abs(fract(seed * 7.0 + view * 1.5 + sweep) - 0.5) * 2.0;
    float star = 1.0 - smoothstep(0.0, 0.03, abs(q.x * q.y));
    star *= 1.0 - smoothstep(0.1, 0.45, length(q));
    color += star * smoothstep(0.8, 1.0, blink) * step(0.6, seed) * uSparkle;
    gl_FragColor = vec4(clamp(color, 0.0, 1.0), 1.0);
}
