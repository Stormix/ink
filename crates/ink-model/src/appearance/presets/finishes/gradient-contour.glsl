/** @label Steps @default 12 @min 2 @max 36 @step 1 */
uniform float steps;
/** @label Line width @default 1 @min 0 @max 5 @step 0.25 */
uniform float lineWidth;
/** @label Wobble @default 0.45 @min 0 @max 1 */
uniform float wobble;

void main() {
    vec2 p = gl_FragCoord.xy;
    vec2 uv = p / uResolution;
    float offset = 0.18 * drift(uv * 3.0) + 0.03 * drift(uv * 14.0) + 0.009 * drift(uv * 47.0);
    float level = (positionAt(p) + wobble * offset) * (steps - 1.0) + 0.5;
    float d = min(fract(level), 1.0 - fract(level)) / (length(slope()) * (steps - 1.0));
    vec3 fill = lightBand(floor(level) / (steps - 1.0));
    float line = 1.0 - smoothstep(0.5 * lineWidth - 0.5, 0.5 * lineWidth + 0.5, d);
    float inside = step(0.0, level) * step(level, steps);
    gl_FragColor = vec4(mix(fill, colorA, 0.78 * min(lineWidth, 1.0) * line * inside), 1.0);
}
