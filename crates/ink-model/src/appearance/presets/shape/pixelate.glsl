// Averages the layer into tiles that can round off into dots.
precision highp float;

uniform vec2 uResolution;
uniform float uTime;
uniform sampler2D uLayer;

/** @label Tile size
 * @default 16
 * @min 2
 * @max 96
 * @step 1
 */
uniform float tileSize;
/** @label Gap
 * @default 0
 * @min 0
 * @max 24
 * @step 0.5
 */
uniform float gap;
/** @label Roundness
 * @default 0
 * @min 0
 * @max 1
 * @step 0.01
 */
uniform float roundness;
/** @label Color steps
 * @default 0
 * @min 0
 * @max 16
 * @step 1
 */
uniform float colorSteps;
/** @label Relief
 * @default 0
 * @min 0
 * @max 1
 * @step 0.01
 */
uniform float relief;
/** @label Shimmer
 * @default 0
 * @min 0
 * @max 1
 * @step 0.01
 */
uniform float shimmer;
/** @label Speed
 * @default 1
 * @min 0
 * @max 4
 * @step 0.1
 */
uniform float speed;
/** @label Fill empty areas
 * @type switch
 * @default 1
 */
uniform float fillEmpty;
/** @label Fill start
 * @default #17324D
 */
uniform vec3 fillStart;
/** @label Fill end
 * @default #5AD7C4
 */
uniform vec3 fillEnd;

float scatter(vec2 cell) {
    float h = fract(dot(cell, vec2(0.7548777, 0.5698403)));
    return fract(h * (h + 37.31) * 91.7);
}

// Alpha is applied to the color so empty samples do not darken a tile.
vec4 weighed(vec2 p) {
    vec4 color = texture2D(uLayer, clamp(p, vec2(0.5), uResolution - 0.5) / uResolution);
    return vec4(color.rgb * color.a, color.a);
}

void main() {
    float tile = max(tileSize, 1.0);
    // The grid starts in the middle, so tiles cut by opposite edges match.
    vec2 middle = uResolution * 0.5;
    vec2 cell = floor((gl_FragCoord.xy - middle) / tile);
    vec2 center = middle + (cell + 0.5) * tile;
    vec2 local = gl_FragCoord.xy - center;

    float near = tile * 0.25;
    vec4 color = 0.25 * (
        weighed(center + vec2(-near, -near)) +
        weighed(center + vec2(near, -near)) +
        weighed(center + vec2(-near, near)) +
        weighed(center + vec2(near, near))
    );
    if (fillEmpty > 0.5) {
        vec2 place = clamp(center / uResolution, 0.0, 1.0);
        float blend = clamp(place.x * 0.35 + place.y * 0.65 + (scatter(cell) - 0.5) * 0.24, 0.0, 1.0);
        color += vec4(mix(fillStart, fillEnd, blend), 1.0) * (1.0 - color.a);
    }
    vec3 rgb = color.rgb / max(color.a, 0.0001);

    if (colorSteps > 1.0) {
        rgb = floor(rgb * (colorSteps - 1.0) + 0.5) / (colorSteps - 1.0);
    }
    if (shimmer > 0.0) {
        float phase = scatter(cell + 19.0) * 6.2831853;
        rgb += sin(uTime * speed * 2.0 + phase) * shimmer * 0.22;
    }
    if (relief > 0.0) {
        rgb += (local.y - local.x) / tile * relief * 0.3;
    }

    if (gap > 0.0 || roundness > 0.0) {
        float extent = max((tile - gap) * 0.5, 0.5);
        float corner = extent * roundness;
        vec2 q = abs(local) - (extent - corner);
        float edge = length(max(q, 0.0)) + min(max(q.x, q.y), 0.0) - corner;
        color.a *= 1.0 - smoothstep(-0.5, 0.5, edge);
    }
    gl_FragColor = vec4(clamp(rgb, 0.0, 1.0), color.a);
}
