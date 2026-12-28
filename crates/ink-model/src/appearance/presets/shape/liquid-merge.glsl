// Drifting drops that pull together, tint and refract what they cover.
precision highp float;

uniform vec2 uResolution;
uniform float uTime;
uniform vec2 uPointer;
uniform float uEdge;
uniform sampler2D uLayer;
uniform sampler2D uBackdrop;

/** @label Drops
 * @default 6
 * @min 1
 * @max 8
 * @step 1
 */
uniform float drops;
/** @label Size
 * @default 0.17
 * @min 0.04
 * @max 0.4
 * @step 0.01
 */
uniform float size;
/** @label Spread
 * @default 0.8
 * @min 0
 * @max 1
 * @step 0.01
 */
uniform float spread;
/** @label Merge
 * @default 0.5
 * @min 0
 * @max 1
 * @step 0.01
 */
uniform float merge;
/** @label Edge pool
 * @default 0
 * @min 0
 * @max 60
 * @step 1
 */
uniform float edgePool;
/** @label Speed
 * @default 0.4
 * @min 0
 * @max 2
 * @step 0.05
 */
uniform float speed;
/** @label Clarity
 * @default 0.35
 * @min 0
 * @max 1
 * @step 0.01
 */
uniform float clarity;
/** @label Refraction
 * @default 24
 * @min 0
 * @max 80
 * @step 1
 */
uniform float refraction;
/** @label Shine
 * @default 0.6
 * @min 0
 * @max 1
 * @step 0.01
 */
uniform float shine;
/** @label Color low
 * @default #2F5BFF
 */
uniform vec3 colorLow;
/** @label Color high
 * @default #7DF0D2
 */
uniform vec3 colorHigh;
/** @label Follow pointer
 * @type switch
 * @default 0
 */
uniform float followPointer;

const float GOLDEN = 2.3999632;

// Joins two shapes. Each holds the outward direction in xy and the distance in z.
vec3 join(vec3 a, vec3 b, float soft) {
    float near = max(soft - abs(a.z - b.z), 0.0) / soft;
    float share = a.z < b.z ? near * 0.5 : 1.0 - near * 0.5;
    return vec3(mix(a.xy, b.xy, share), min(a.z, b.z) - near * near * soft * 0.25);
}

vec3 drop(vec2 p, vec2 center, float radius) {
    vec2 away = p - center;
    float far = length(away);
    return vec3(away / max(far, 0.001), far - radius);
}

void main() {
    vec2 p = gl_FragCoord.xy;
    vec2 uv = p / uResolution;
    float side = min(uResolution.x, uResolution.y);
    float radius = side * size;
    float soft = max(side * merge * 0.45, 0.5);
    float time = uTime * speed;
    vec2 range = max(uResolution * 0.5 - radius * 0.5, vec2(0.0)) * spread;

    vec3 liquid = vec3(0.0, 0.0, 100000.0);
    for (int i = 0; i < 8; i++) {
        float n = float(i);
        if (n >= drops) break;
        float start = n * GOLDEN;
        float pace = 0.6 + 0.13 * n;
        vec2 home = vec2(cos(start), sin(start)) * sqrt((n + 0.5) / drops);
        vec2 orbit = home + 0.3 * vec2(cos(start + time * pace), sin(start * 1.7 + time * (1.35 - pace * 0.5)));
        float swell = 0.8 + 0.28 * sin(start * 2.3 + time * 0.8);
        liquid = join(liquid, drop(p, uResolution * 0.5 + orbit * range, radius * swell), soft);
    }
    if (followPointer > 0.5) {
        // The host reports the origin until the pointer arrives.
        float reached = uPointer.x + uPointer.y > 0.5 ? radius : -100000.0;
        liquid = join(liquid, drop(p, uPointer, reached), soft);
    }
    if (edgePool > 0.0) {
        liquid = join(liquid, vec3(0.0, 0.0, uEdge - edgePool), soft);
    }

    float cover = 1.0 - smoothstep(-0.75, 0.75, liquid.z);
    float depth = clamp(-liquid.z / max(radius * 0.8, 1.0), 0.0, 1.0);
    float slope = (1.0 - depth) * (1.0 - depth);

    vec2 at = clamp(p - liquid.xy * slope * refraction, vec2(0.5), uResolution - 0.5) / uResolution;
    vec4 bent = texture2D(uLayer, at);
    vec4 behind = texture2D(uBackdrop, at);
    vec3 tint = mix(colorLow, colorHigh, clamp(uv.y * 0.7 + depth * 0.3, 0.0, 1.0));
    vec3 seen = bent.rgb * bent.a + mix(tint, behind.rgb, behind.a) * (1.0 - bent.a);
    vec3 body = mix(tint, seen, clarity);

    float facing = dot(liquid.xy, vec2(-0.6, 0.8)) * slope;
    float glint = max(facing, 0.0);
    body += shine * (glint * glint * 0.75 + min(facing, 0.0) * 0.22);
    body = clamp(body, 0.0, 1.0);

    vec4 base = texture2D(uLayer, uv);
    float alpha = base.a + cover * (1.0 - base.a);
    vec3 color = mix(base.rgb * base.a, body, cover) / max(alpha, 0.0001);
    gl_FragColor = vec4(color, alpha);
}
