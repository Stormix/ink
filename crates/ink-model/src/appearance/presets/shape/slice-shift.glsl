// Cuts the layer into strips and slides some of them along the cut.
precision highp float;

uniform vec2 uResolution;
uniform float uTime;
uniform sampler2D uLayer;

/** @label Slice size
 * @default 26
 * @min 4
 * @max 200
 * @step 1
 */
uniform float sliceSize;
/** @label Shift
 * @default 32
 * @min 0
 * @max 120
 * @step 1
 */
uniform float shift;
/** @label Angle
 * @default 0
 * @min -90
 * @max 90
 * @step 1
 */
uniform float angle;
/** @label Coverage
 * @default 0.85
 * @min 0
 * @max 1
 * @step 0.01
 */
uniform float coverage;
/** @label Variation
 * @default 0.8
 * @min 0
 * @max 1
 * @step 0.01
 */
uniform float variation;
/** @label Color split
 * @default 3
 * @min 0
 * @max 24
 * @step 0.5
 */
uniform float colorSplit;
/** @label Changes per second
 * @default 0
 * @min 0
 * @max 6
 * @step 0.1
 */
uniform float rate;
/** @label Seed
 * @default 35
 * @min 0
 * @max 50
 * @step 1
 */
uniform float seed;
/** @label Fill empty areas
 * @type switch
 * @default 1
 */
uniform float fillEmpty;
/** @label Fill start
 * @default #14121F
 */
uniform vec3 fillStart;
/** @label Fill end
 * @default #F2546B
 */
uniform vec3 fillEnd;

float scatter(vec2 cell) {
    float h = fract(dot(cell, vec2(0.7548777, 0.5698403)));
    return fract(h * (h + 37.31) * 91.7);
}

// Reflects positions past an edge back into the layer.
vec4 layerAt(vec2 p) {
    vec2 q = uResolution - abs(uResolution - abs(p));
    return texture2D(uLayer, clamp(q, vec2(0.5), uResolution - 0.5) / uResolution);
}

// How far a strip moves on one beat, from -1 to 1.
float slide(float strip, float beat) {
    vec2 key = vec2(strip, beat + seed * 7.0);
    float chosen = step(scatter(key + 3.0), coverage);
    float even = mod(strip, 2.0) * 2.0 - 1.0;
    return chosen * mix(even, scatter(key + 11.0) * 2.0 - 1.0, variation);
}

void main() {
    vec2 p = gl_FragCoord.xy;
    vec2 centered = p - uResolution * 0.5;
    float turn = radians(angle);
    vec2 along = vec2(cos(turn), sin(turn));
    float strip = floor(dot(centered, vec2(-along.y, along.x)) / max(sliceSize, 1.0));

    float moved = slide(strip, 0.0);
    if (rate > 0.0) {
        float clock = uTime * rate;
        float beat = mod(floor(clock), 512.0);
        moved = mix(slide(strip, beat), slide(strip, beat + 1.0), smoothstep(0.65, 1.0, fract(clock)));
    }
    vec2 from = p - along * moved * shift;

    vec4 color = layerAt(from);
    if (colorSplit > 0.0) {
        vec2 apart = along * colorSplit * abs(moved);
        vec4 ahead = layerAt(from + apart);
        vec4 after = layerAt(from - apart);
        color.r = mix(color.r, ahead.r, ahead.a);
        color.b = mix(color.b, after.b, after.a);
    }

    if (fillEmpty > 0.5) {
        // A strip that slid off a rounded corner leaves the original there.
        vec4 still = texture2D(uLayer, p / uResolution);
        float blend = clamp(dot(from / uResolution, vec2(0.7, 0.3)) + moved * 0.25, 0.0, 1.0);
        vec3 under = mix(mix(fillStart, fillEnd, blend), still.rgb, still.a);
        color = vec4(mix(under, color.rgb, color.a), 1.0);
    }
    gl_FragColor = color;
}
