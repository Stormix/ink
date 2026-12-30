/** @label Cell size @default 12 @min 1 @max 48 @step 1 */
uniform float cellSize;

float bayerPair(vec2 p) {
    vec2 bits = mod(p, 2.0);
    return 2.0 * abs(bits.x - bits.y) + bits.y;
}

void main() {
    vec2 cell = floor(gl_FragCoord.xy / cellSize);
    float rank = 4.0 * bayerPair(cell) + bayerPair(floor(cell * 0.5));
    float t = positionAt((cell + 0.5) * cellSize);
    float stop = floor(5.0 * t + (rank + 0.5) / 16.0);
    gl_FragColor = vec4(lightBand(stop / 5.0), 1.0);
}
