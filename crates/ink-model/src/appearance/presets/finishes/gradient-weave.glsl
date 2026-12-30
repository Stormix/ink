/** @label Thread size @default 16 @min 2 @max 64 @step 1 */
uniform float threadSize;
/** @label Depth @default 0.55 @min 0 @max 1 */
uniform float depth;

void main() {
    vec2 p = gl_FragCoord.xy;
    vec2 cell = floor(p / threadSize);
    vec2 local = fract(p / threadSize) * 2.0 - 1.0;
    float over = mod(cell.x + cell.y, 2.0);
    vec2 thread = mix(local, local.yx, over);
    float t = positionAt(p);
    vec3 yarn = lightBand(t + (over - 0.5) * 0.15);
    float crown = 1.0 - thread.x * thread.x;
    float shade = 0.6 * crown - 0.43 * thread.y * thread.y - 0.34;
    float fibers = 0.055 * sin(thread.x * threadSize * 2.8);
    float relief = smoothstep(0.0, 0.18, min(t, 1.0 - t));
    yarn *= 1.0 + depth * (shade + fibers) * (0.12 + 0.88 * relief);
    gl_FragColor = vec4(clamp(yarn, 0.0, 1.0), 1.0);
}
