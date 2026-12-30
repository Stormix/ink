precision highp float;

uniform vec2 uResolution;
/** @label Color 1 @default #EBF5F7 */
uniform vec3 colorA;
/** @label Color 2 @default #21C1ED */
uniform vec3 colorB;
/** @label Color 3 @default #0A60C5 */
uniform vec3 colorC;
/** @label Color 4 @default #060910 */
uniform vec3 colorD;
/** @label Color 5 @default #E93470 */
uniform vec3 colorE;
/** @label Center @default 0.5,0.5 */
uniform vec2 center;
/** @label Gradient angle @default 18 @min -180 @max 180 @step 1 */
uniform float gradientAngle;
/** @label Spread @default 0.94 @min 0.1 @max 2 @step 0.01 */
uniform float spread;

vec2 slope() {
    float a = radians(gradientAngle);
    vec2 axis = vec2(sin(a), -cos(a));
    return axis / max(1.0, spread * dot(abs(axis), uResolution));
}

float positionAt(vec2 p) {
    return 0.5 + dot(p - center * uResolution, slope());
}

// The band returns to its ground color at both ends.
vec3 ramp(float t, vec3 ground, vec3 first, vec3 second, vec3 third) {
    vec3 c = mix(ground, first, smoothstep(0.0, 0.2, t));
    c = mix(c, second, smoothstep(0.2, 0.4, t));
    c = mix(c, third, smoothstep(0.4, 0.6, t));
    c = mix(c, colorE, smoothstep(0.6, 0.8, t));
    return mix(c, ground, smoothstep(0.8, 1.0, t));
}

vec3 lightBand(float t) {
    return ramp(t, colorA, colorB, colorC, colorD);
}

vec3 darkBand(float t) {
    return ramp(t, colorD, colorC, colorB, colorA);
}

float speck(vec2 cell) {
    vec2 v = fract(cell * vec2(0.7548777, 0.5698403));
    v += dot(v, v.yx + 13.31);
    return fract((v.x + v.y) * v.y);
}

float drift(vec2 p) {
    vec2 cell = floor(p);
    vec2 f = fract(p);
    f = f * f * (3.0 - 2.0 * f);
    float low = mix(speck(cell), speck(cell + vec2(1.0, 0.0)), f.x);
    float high = mix(speck(cell + vec2(0.0, 1.0)), speck(cell + 1.0), f.x);
    return mix(low, high, f.y) - 0.5;
}
