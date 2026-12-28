precision highp float;

uniform vec2 uResolution;
uniform float uTime;

/** @label Sky
 * @default #060B1F
 */
uniform vec3 skyColor;
/** @label Lower glow
 * @default #3DF5A6
 */
uniform vec3 lowerColor;
/** @label Upper glow
 * @default #7A4DFF
 */
uniform vec3 upperColor;
/** @label Brightness
 * @default 0.8
 * @min 0
 * @max 2
 * @step 0.01
 */
uniform float brightness;
/** @label Height
 * @default 0.5
 * @min 0.1
 * @max 1
 * @step 0.01
 */
uniform float curtainHeight;
/** @label Sway
 * @default 0.6
 * @min 0
 * @max 1
 * @step 0.01
 */
uniform float sway;
/** @label Rays
 * @default 0.6
 * @min 0
 * @max 1
 * @step 0.01
 */
uniform float rays;
/** @label Scale
 * @default 1.4
 * @min 0.4
 * @max 4
 * @step 0.05
 */
uniform float scale;
/** @label Speed
 * @default 0.3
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
    float x = (gl_FragCoord.x - 0.5 * uResolution.x) / uResolution.y * scale;
    float y = gl_FragCoord.y / uResolution.y;
    float t = uTime * speed;

    vec3 color = skyColor * (1.25 - 0.5 * y);
    for (int i = 0; i < 3; i++) {
        float layer = float(i);
        float drift = t * (1.0 - 0.2 * layer) + layer * 2.4;
        float along = x * (1.0 + 0.3 * layer) + layer * 5.3;
        float bend = 0.13 * sin(along * 1.7 + drift) + 0.05 * sin(along * 4.1 - drift * 1.3);
        float up = y - 0.24 - 0.15 * layer - sway * bend;

        float streak = noise(vec2(along * 9.0 + bend * 14.0, drift * 1.5));
        float reach = curtainHeight * (0.45 + 0.75 * streak);
        float fade = max(up, 0.0) / reach;
        float glow = smoothstep(-0.07, 0.05, up) / (1.0 + 5.0 * fade * fade);
        glow *= mix(0.65, 0.2 + 1.1 * streak, rays) * (1.0 - 0.2 * layer);

        color += brightness * glow * mix(lowerColor, upperColor, smoothstep(0.05, 1.1, fade));
    }
    gl_FragColor = vec4(clamp(color, 0.0, 1.0), 1.0);
}
