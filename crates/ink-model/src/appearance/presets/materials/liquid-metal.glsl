precision highp float;

uniform vec2 uResolution;
uniform float uTime;
/** @label Metal
 * @default #C9CFDA */
uniform vec3 uMetal;
/** @label Shadow
 * @default #10131C */
uniform vec3 uShadow;
/** @label Highlight
 * @default #FFFFFF */
uniform vec3 uHighlight;
/** @label Scale
 * @default 1
 * @min 0.4
 * @max 3 */
uniform float uScale;
/** @label Flow
 * @default 0.6
 * @min 0
 * @max 1 */
uniform float uFlow;
/** @label Contrast
 * @default 0.65
 * @min 0
 * @max 1 */
uniform float uContrast;
/** @label Speed
 * @default 0.35
 * @min 0
 * @max 2 */
uniform float uSpeed;

void main() {
    vec2 p = (gl_FragCoord.xy - 0.5 * uResolution) / min(uResolution.x, uResolution.y);
    p *= 3.2 / uScale;
    float time = uTime * uSpeed;

    // Each wave rides on the slope of the waves before it, which folds them into swirls.
    vec2 slope = vec2(0.0);
    vec2 direction = vec2(0.8, 0.6);
    float frequency = 1.1;
    float amount = 0.62;
    for (int i = 0; i < 5; i++) {
        float turn = float(i);
        float phase = dot(p + slope * uFlow * 0.9, direction) * frequency;
        slope += direction * cos(phase + time * (1.0 + turn * 0.23) + turn * 1.9) * amount;
        direction = mat2(-0.36, 0.933, -0.933, -0.36) * direction;
        frequency *= 1.38;
        amount *= 0.8;
    }

    vec3 normal = normalize(vec3(-slope, 0.95));
    vec3 ray = reflect(vec3(0.0, 0.0, -1.0), normal);

    // A studio with a dark floor, a sharp horizon and one tall soft box.
    float sky = smoothstep(-0.12, 0.1, ray.y);
    float floorLight = smoothstep(0.1, 1.0, -ray.y) * 0.55;
    float dome = mix(1.0, 0.38, smoothstep(0.05, 0.95, ray.y));
    float level = mix(floorLight, dome, sky);
    level = mix(0.55, level, 0.35 + 0.65 * uContrast);
    float box = smoothstep(0.25, 0.5, ray.x) * (1.0 - smoothstep(0.62, 0.86, ray.x));

    vec3 color = mix(uShadow, uMetal, level);
    color = mix(color, uHighlight, smoothstep(0.78, 1.0, level) * 0.7);
    color = mix(color, uHighlight, box * (0.25 + 0.5 * sky));
    gl_FragColor = vec4(clamp(color, 0.0, 1.0), 1.0);
}
