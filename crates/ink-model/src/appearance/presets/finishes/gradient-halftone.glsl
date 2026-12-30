/** @label Pitch @default 22 @min 3 @max 80 @step 1 */
uniform float pitch;
/** @label Screen angle @default 45 @min 0 @max 180 @step 1 */
uniform float screenAngle;

void main() {
    float a = radians(screenAngle);
    vec2 axis = vec2(cos(a), sin(a));
    vec2 p = gl_FragCoord.xy - uResolution * 0.5;
    vec2 grid = vec2(dot(p, axis), dot(p, vec2(-axis.y, axis.x))) / pitch;
    vec2 local = (fract(grid) - 0.5) * pitch;
    float t = positionAt(gl_FragCoord.xy);
    float tone = smoothstep(0.0, 0.56, min(t, 1.0 - t));
    float radius = pitch * mix(0.71, 0.075, sqrt(tone));
    float ink = 1.0 - smoothstep(radius - 0.6, radius + 0.6, length(local));
    gl_FragColor = vec4(mix(darkBand(t), colorD, ink), 1.0);
}
