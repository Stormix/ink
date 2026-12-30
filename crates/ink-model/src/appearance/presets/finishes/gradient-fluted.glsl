/** @label Ribs @default 8 @min 1 @max 64 @step 1 */
uniform float ribs;
/** @label Refraction @default 0.24 @min 0 @max 0.6 */
uniform float refraction;
/** @label Highlight @default 0.38 @min 0 @max 1 */
uniform float highlight;

void main() {
    vec2 p = gl_FragCoord.xy;
    float x = fract(p.x * ribs / uResolution.x);
    float t = positionAt(p) + refraction * (x - 0.5);
    vec3 color = darkBand(t);
    float rim = smoothstep(0.94, 1.0, x);
    float lit = smoothstep(0.0, 0.24, min(t, 1.0 - t));
    color *= 1.0 - 0.28 * (1.0 - x) * lit;
    color = mix(color, colorA, highlight * rim * (0.08 + 0.92 * lit));
    gl_FragColor = vec4(color, 1.0);
}
