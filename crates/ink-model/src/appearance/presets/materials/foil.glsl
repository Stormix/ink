precision highp float;

uniform vec2 uResolution;
uniform vec2 uPointer;
uniform float uTime;
/** @label Foil
 * @default #D9A441 */
uniform vec3 uFoil;
/** @label Shadow
 * @default #4A2A0C */
uniform vec3 uShadow;
/** @label Highlight
 * @default #FFF6D8 */
uniform vec3 uHighlight;
/** @label Folds
 * @default 4
 * @min 2
 * @max 16
 * @step 0.5 */
uniform float uFolds;
/** @label Crumple
 * @default 0.6
 * @min 0
 * @max 1 */
uniform float uCrumple;
/** @label Creases
 * @default 0.5
 * @min 0
 * @max 1 */
uniform float uCreases;
/** @label Pointer tilt
 * @default 0.3
 * @min 0
 * @max 1 */
uniform float uTilt;
/** @label Speed
 * @default 0.3
 * @min 0
 * @max 2 */
uniform float uSpeed;

void main() {
    float size = min(uResolution.x, uResolution.y);
    vec2 uv = (gl_FragCoord.xy - 0.5 * uResolution) / size;

    // Each pass folds the sheet along parallel lines. Earlier folds shift later ones, so
    // the lines break where they meet and leave flat, uneven facets.
    vec2 p = uv * uFolds * 0.32 + vec2(3.7, 1.9);
    vec2 slope = vec2(0.0);
    vec2 direction = vec2(0.94, 0.342);
    float crease = 0.0;
    float amount = 0.5;
    for (int i = 0; i < 6; i++) {
        float t = fract(dot(p, direction));
        float side = step(0.5, t) * 2.0 - 1.0;
        float gap = min(abs(t - 0.5), min(t, 1.0 - t));
        crease = max(crease, (1.0 - smoothstep(0.0, 0.022, gap)) * amount * 2.0);
        slope += direction * side * amount;
        p = p * 1.17 + direction.yx * side * 0.19 + 0.37;
        direction = mat2(-0.602, 0.799, -0.799, -0.602) * direction;
        amount *= 0.86;
    }

    vec2 pointer = clamp(uPointer / uResolution, 0.0, 1.0) - 0.5;
    float time = uTime * uSpeed;
    vec2 sway = vec2(sin(time), cos(time * 0.83)) * 0.22 * min(uSpeed * 4.0, 1.0);
    vec2 tilt = slope * uCrumple * 0.42;
    tilt += uv * 0.55 + sway + pointer * uTilt;

    // Reflected light depends only on which way each facet leans.
    float lean = dot(tilt, vec2(-0.55, 0.835));
    float level = 0.5 + 0.5 * sin(lean * 5.0 - 0.1);
    float flash = smoothstep(0.86, 1.0, level);
    vec3 color = mix(uShadow, uFoil, smoothstep(-0.25, 0.6, level));
    color = mix(color, uHighlight, smoothstep(0.55, 1.0, level) * 0.5 + flash * 0.4);

    color = mix(color, uHighlight, crease * uCreases * uCrumple * 0.6);
    gl_FragColor = vec4(clamp(color, 0.0, 1.0), 1.0);
}
