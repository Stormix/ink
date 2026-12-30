/** @label Grain size @default 1 @min 0.5 @max 8 @step 0.5 */
uniform float grainSize;
/** @label Grain @default 0.45 @min 0 @max 1 */
uniform float grain;

void main() {
    vec2 p = gl_FragCoord.xy;
    vec2 cell = floor(p / grainSize);
    float dust = speck(cell) - 0.5;
    float t = positionAt(p) + grain * 0.25 * dust;
    float light = (speck(cell.yx + 19.0) - 0.5) * grain;
    vec3 color = darkBand(t) + light * smoothstep(0.0, 0.16, min(t, 1.0 - t));
    gl_FragColor = vec4(clamp(color, 0.0, 1.0), 1.0);
}
