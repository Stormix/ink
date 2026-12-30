/** @label Cell size @default 114 @min 8 @max 240 @step 1 */
uniform float cellSize;
/** @label Seam @default 1 @min 0 @max 6 @step 0.25 */
uniform float seam;
/** @label Light @default 0.65 @min 0 @max 1 */
uniform float light;

void main() {
    vec2 p = gl_FragCoord.xy / cellSize;
    float nearest = 10.0;
    float nextDist = 10.0;
    vec2 site = vec2(0.0);
    vec2 neighbor = vec2(0.0);
    for (int i = 0; i < 9; i++) {
        vec2 cell = floor(p) + vec2(mod(float(i), 3.0), floor(float(i) / 3.0)) - 1.0;
        vec2 candidate = cell + 0.15 + 0.7 * vec2(speck(cell), speck(cell.yx + 5.0));
        vec2 delta = candidate - p;
        float d = dot(delta, delta);
        if (d < nearest) {
            nextDist = nearest;
            neighbor = site;
            nearest = d;
            site = candidate;
        } else if (d < nextDist) {
            nextDist = d;
            neighbor = candidate;
        }
    }
    // Project the pixel onto the bisector so the seam stays one width.
    float edge = cellSize * (nextDist - nearest) / (2.0 * max(0.01, length(site - neighbor)));
    float border = 1.0 - smoothstep(0.5 * seam - 0.5, 0.5 * seam + 0.5, edge);
    vec2 tilt = vec2(speck(site), speck(site.yx + 8.0)) * 2.0 - 1.0;
    vec3 color = darkBand(positionAt(site * cellSize));
    color *= 1.0 + light * dot(tilt, p - site);
    color = mix(color, colorD, 0.72 * min(seam, 1.0) * border);
    gl_FragColor = vec4(clamp(color, 0.0, 1.0), 1.0);
}
