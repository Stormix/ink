precision highp float;

uniform vec2 uResolution;
/** @label Warp
 * @default #D9CDB8 */
uniform vec3 uWarp;
/** @label Weft
 * @default #CDBFA7 */
uniform vec3 uWeft;
/** @label Thread size
 * @default 5
 * @min 2
 * @max 24
 * @step 0.5 */
uniform float uThread;
/** @label Depth
 * @default 0.5
 * @min 0
 * @max 1 */
uniform float uDepth;
/** @label Slubs
 * @default 0.5
 * @min 0
 * @max 1 */
uniform float uSlubs;
/** @label Twist
 * @default 0.4
 * @min 0
 * @max 1 */
uniform float uTwist;

const float PI = 3.14159265;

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

void main() {
    vec2 p = (gl_FragCoord.xy - 0.5 * uResolution) / uThread;
    // Threads drift a little, so the weave never looks ruled.
    p += (vec2(noise(p * 0.11), noise(p.yx * 0.11 + 31.0)) - 0.5) * uSlubs;
    vec2 cell = floor(p);
    vec2 q = fract(p) - 0.5;

    // Noise stretched along each thread makes thick and thin stretches.
    float warpSlub = noise(vec2(cell.x * 7.3, p.y * 0.13)) - 0.5;
    float weftSlub = noise(vec2(p.x * 0.13, cell.y * 7.3 + 50.0)) - 0.5;
    float warpSide = q.x / (0.47 + warpSlub * 0.2 * uSlubs);
    float weftSide = q.y / (0.47 + weftSlub * 0.2 * uSlubs);

    // Threads rise and dip in turn. The higher one shows, so its ends taper under the next.
    float warpWave = cos(PI * (p.y - 0.5 + cell.x));
    float weftWave = -cos(PI * (p.x - 0.5 + cell.y));
    float warpHeight = 0.5 * warpWave - warpSide * warpSide;
    float weftHeight = 0.5 * weftWave - weftSide * weftSide;
    float weft = step(warpHeight, weftHeight);
    float height = max(warpHeight, weftHeight);
    float side = mix(warpSide, weftSide, weft);
    float along = mix(p.y, p.x, weft);
    float slub = mix(warpSlub, weftSlub, weft);

    float strand = abs(fract(along * 1.5 + side * 0.6) - 0.5) * 2.0;
    float light = 1.0 - uDepth * 0.62 * smoothstep(-0.5, 1.1, 0.5 - height);
    light += (strand - 0.5) * 0.16 * uTwist;
    light += slub * 0.36 * uSlubs - side * 0.08 * uDepth;

    vec3 color = mix(uWarp, uWeft, weft) * light * 1.1;
    gl_FragColor = vec4(clamp(color, 0.0, 1.0), 1.0);
}
