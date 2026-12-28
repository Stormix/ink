precision highp float;

uniform vec2 uResolution;
uniform float uTime;

/** @label Shadow
 * @default #1B1036
 */
uniform vec3 shadowColor;
/** @label Fabric
 * @default #6B4BD8
 */
uniform vec3 fabricColor;
/** @label Sheen
 * @default #F3DDFF
 */
uniform vec3 sheenColor;
/** @label Scale
 * @default 2
 * @min 0.5
 * @max 5
 * @step 0.05
 */
uniform float scale;
/** @label Folds
 * @default 0.6
 * @min 0
 * @max 1
 * @step 0.01
 */
uniform float folds;
/** @label Shine
 * @default 0.75
 * @min 0
 * @max 1
 * @step 0.01
 */
uniform float shine;
/** @label Angle
 * @default 35
 * @min 0
 * @max 360
 * @step 1
 */
uniform float angle;
/** @label Speed
 * @default 0.25
 * @min 0
 * @max 2
 * @step 0.01
 */
uniform float speed;

void main() {
    vec2 p = (gl_FragCoord.xy - 0.5 * uResolution) / min(uResolution.x, uResolution.y);
    float c = cos(radians(angle));
    float s = sin(radians(angle));
    p = mat2(c, -s, s, c) * p * scale;

    float t = uTime * speed;
    for (int i = 0; i < 3; i++) {
        float k = 1.0 + 0.75 * float(i);
        p.x += folds * 0.75 / k * sin(p.y * k * 1.5 + t + k * 2.1);
        p.y += folds * 0.55 / k * sin(p.x * k * 1.2 - t * 0.7 + k);
    }

    // Bending the phase with its own overtone gives folds one crisp edge and one soft one.
    float phase = p.x * 2.6 + p.y * 1.1;
    phase += 0.9 * sin(phase * 1.9 + p.y * 1.7 + 1.0);
    float height = 0.5 + 0.5 * sin(phase);
    float slope = 0.5 + 0.5 * cos(phase);

    // Light falls from one side, so each fold has a lit face and a shaded one.
    float body = smoothstep(0.0, 1.1, 0.5 * height + 0.5 * slope);
    float glint = height * (0.55 + 0.45 * slope);
    glint *= glint;
    glint *= glint;

    vec3 color = mix(shadowColor, fabricColor, body);
    color = mix(color, sheenColor, shine * clamp(1.6 * glint, 0.0, 1.0));
    gl_FragColor = vec4(color, 1.0);
}
