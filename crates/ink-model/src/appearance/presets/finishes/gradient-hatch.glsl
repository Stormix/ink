/** @label Pitch @default 16 @min 2 @max 64 @step 1 */
uniform float pitch;
/** @label Line angle @default 60 @min 0 @max 180 @step 1 */
uniform float lineAngle;
/** @label Weight @default 0.9 @min 0.1 @max 1 */
uniform float weight;

void main() {
    vec2 p = gl_FragCoord.xy;
    float a = radians(lineAngle);
    float across = dot(p, vec2(-sin(a), cos(a)));
    float distanceToLine = abs(fract(across / pitch) - 0.5) * pitch;
    float t = positionAt(p);
    vec3 color = lightBand(t);
    float depth = 1.0 - dot(color, vec3(0.21, 0.72, 0.07));
    float halfWidth = 0.5 * pitch * weight * sqrt(clamp(depth, 0.0, 1.0));
    float ink = 1.0 - smoothstep(halfWidth - 0.5, halfWidth + 0.5, distanceToLine);
    gl_FragColor = vec4(mix(colorA, color, ink), 1.0);
}
