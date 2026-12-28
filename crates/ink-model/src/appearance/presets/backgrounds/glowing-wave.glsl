precision highp float;

uniform vec2 uResolution;
uniform float uTime;

/** @label Background
 * @default #070816
 */
uniform vec3 backColor;
/** @label First wave
 * @default #FF4D8D
 */
uniform vec3 firstColor;
/** @label Last wave
 * @default #35C8FF
 */
uniform vec3 lastColor;
/** @label Amplitude
 * @default 0.22
 * @min 0
 * @max 0.5
 * @step 0.01
 */
uniform float amplitude;
/** @label Frequency
 * @default 2.4
 * @min 0.5
 * @max 10
 * @step 0.1
 */
uniform float frequency;
/** @label Spread
 * @default 0.6
 * @min 0
 * @max 1
 * @step 0.01
 */
uniform float spread;
/** @label Line width
 * @default 0.006
 * @min 0.001
 * @max 0.03
 * @step 0.001
 */
uniform float lineWidth;
/** @label Glow
 * @default 0.5
 * @min 0
 * @max 1
 * @step 0.01
 */
uniform float glow;
/** @label Speed
 * @default 0.6
 * @min 0
 * @max 3
 * @step 0.01
 */
uniform float speed;

void main() {
    vec2 p = (gl_FragCoord.xy - 0.5 * uResolution) / uResolution.y;
    float t = uTime * speed;

    vec3 color = backColor;
    for (int i = 0; i < 5; i++) {
        float order = float(i) / 4.0;
        float shift = float(i) * spread;
        float wave = 0.65 * sin(p.x * frequency + t + shift);
        wave += 0.35 * sin(p.x * frequency * 1.8 - t * 0.7 + shift * 2.3 + 1.0);

        float away = abs(p.y - amplitude * wave);
        float core = 1.0 - smoothstep(0.35 * lineWidth, lineWidth + 0.002, away);
        float reach = away / (0.02 + 0.07 * glow);
        float halo = glow * 0.55 / (1.0 + reach * reach * 2.5);

        vec3 tint = mix(firstColor, lastColor, order);
        color += tint * halo + (0.45 + 0.55 * tint) * core * 0.8;
    }
    gl_FragColor = vec4(clamp(color, 0.0, 1.0), 1.0);
}
