/** @label Folds @default 3 @min 1 @max 8 @step 1 */
uniform float folds;
/** @label Warp @default 0.55 @min 0 @max 1 */
uniform float warp;

void main() {
    vec2 p = gl_FragCoord.xy;
    vec2 uv = p / uResolution;
    float waves = drift(uv * 3.0) + 0.35 * drift(uv * 7.0) + 0.1 * drift(uv * 22.0);
    float t = positionAt(p) + 0.32 * warp * waves;
    float folded = 1.0 - abs(2.0 * fract(t * folds * 0.5) - 1.0);
    float shine = smoothstep(0.0, 0.14, min(t, 1.0 - t));
    gl_FragColor = vec4(mix(colorD, darkBand(folded), shine), 1.0);
}
