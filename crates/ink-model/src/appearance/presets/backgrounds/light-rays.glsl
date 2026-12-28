precision highp float;

uniform vec2 uResolution;
uniform float uTime;

/** @label Background
 * @default #0B1433
 */
uniform vec3 backColor;
/** @label Light
 * @default #FFC67A
 */
uniform vec3 lightColor;
/** @label Source
 * @default 0.25,1
 */
uniform vec2 source;
/** @label Intensity
 * @default 0.9
 * @min 0
 * @max 2
 * @step 0.01
 */
uniform float intensity;
/** @label Density
 * @default 6
 * @min 1
 * @max 20
 * @step 0.1
 */
uniform float density;
/** @label Contrast
 * @default 0.6
 * @min 0
 * @max 1
 * @step 0.01
 */
uniform float contrast;
/** @label Length
 * @default 1
 * @min 0.1
 * @max 3
 * @step 0.01
 */
uniform float rayLength;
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
    vec2 d = (gl_FragCoord.xy - source * uResolution) / min(uResolution.x, uResolution.y);
    float away = length(d);
    // Noise read around a circle has no seam, unlike noise read from an angle.
    vec2 around = d / max(away, 0.0001) * density;
    float t = uTime * speed;

    float wide = noise(around + vec2(t * 0.5, 9.2));
    float fine = noise(around * 2.7 + vec2(3.7, -t * 0.8));
    float beam = 0.6 * wide + 0.4 * fine;
    float edge = 0.42 * contrast;
    beam = smoothstep(edge, 1.0 - 0.6 * edge, beam);

    float reach = away / rayLength;
    float fall = 1.0 / (1.0 + 1.8 * reach * reach);
    float core = 0.35 / (1.0 + 30.0 * reach * reach);
    float haze = 0.16 * fall;

    // Beams merge into an even glow at the source.
    beam = mix(0.6, beam, smoothstep(0.0, 0.3, away));
    float light = intensity * (beam * fall + core + haze);
    // Dim light keeps its hue and bright light washes toward white.
    vec3 glow = light * mix(lightColor * lightColor, lightColor, clamp(light, 0.0, 1.0));
    vec3 color = backColor + glow * (1.0 - backColor);
    gl_FragColor = vec4(clamp(color, 0.0, 1.0), 1.0);
}
