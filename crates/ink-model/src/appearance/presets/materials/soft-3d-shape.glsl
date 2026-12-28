precision highp float;

uniform vec2 uResolution;
uniform float uTime;
/** @label Shape
 * @default #7C6CF6 */
uniform vec3 uShape;
/** @label Rim light
 * @default #FFB4D2 */
uniform vec3 uRim;
/** @label Background
 * @default #ECE9FB */
uniform vec3 uBackground;
/** @label Petals
 * @default 5
 * @min 2
 * @max 12
 * @step 1 */
uniform float uPetals;
/** @label Petal depth
 * @default 0.45
 * @min 0
 * @max 1 */
uniform float uDepth;
/** @label Puff
 * @default 0.6
 * @min 0.1
 * @max 1 */
uniform float uPuff;
/** @label Size
 * @default 0.72
 * @min 0.2
 * @max 1 */
uniform float uSize;
/** @label Gloss
 * @default 0.45
 * @min 0
 * @max 1 */
uniform float uGloss;
/** @label Speed
 * @default 0.3
 * @min 0
 * @max 2 */
uniform float uSpeed;

void main() {
    float unit = 0.5 * min(uResolution.x, uResolution.y) * uSize;
    vec2 p = (gl_FragCoord.xy - 0.5 * uResolution) / unit;
    float petals = floor(uPetals + 0.5);
    float wave = 0.3 * uDepth;

    float r = max(length(p), 0.0001);
    vec2 radial = p / r;
    vec2 around = vec2(-radial.y, radial.x);
    float turn = petals * (atan(p.y, p.x) + uTime * uSpeed * 0.5);

    // The outline is a wavy circle that fits inside radius 1. Waves fade in from the
    // centre, which keeps the middle smooth.
    float fade = r * r / (r * r + 0.35);
    float edge = (1.0 + wave * fade * cos(turn)) / (1.0 + wave);
    float bend = -petals * wave * fade * sin(turn) / (1.0 + wave);
    float s = r / edge;
    vec2 slope = radial / edge - around * bend / (edge * edge);

    float inside = max(1.0 - s * s, 0.0);
    vec3 normal = normalize(vec3(slope * s * uPuff * 1.5, sqrt(inside) + 0.02));

    vec3 key = vec3(-0.45, 0.62, 0.643);
    float light = dot(normal, key);
    float wrap = clamp(light * 0.6 + 0.4, 0.0, 1.0);
    float grazing = 1.0 - normal.z;
    vec3 color = uShape * mix(0.42, 1.12, wrap);
    color = mix(color, uRim, grazing * grazing * smoothstep(-0.2, 0.9, -light + 0.35) * 0.9);
    color = mix(color, uRim, wrap * wrap * 0.22);

    vec3 halfway = normalize(key + vec3(0.0, 0.0, 1.0));
    float shine = smoothstep(0.9, 1.0, dot(normal, halfway));
    color = mix(color, vec3(1.0), shine * shine * uGloss);

    float shadow = 1.0 - smoothstep(0.35, 1.25, length(p - vec2(0.12, -0.2)));
    vec3 ground = mix(uBackground, uBackground * uShape, shadow * 0.55);
    float cover = 1.0 - smoothstep(1.0 - 1.5 / unit, 1.0, s);
    gl_FragColor = vec4(clamp(mix(ground, color, cover), 0.0, 1.0), 1.0);
}
