precision highp float;

uniform vec2 uResolution;
uniform float uTime;

/** @label Deep water
 * @default #05628F
 */
uniform vec3 deepColor;
/** @label Shallow water
 * @default #27B5C4
 */
uniform vec3 shallowColor;
/** @label Light
 * @default #F2FFE9
 */
uniform vec3 lightColor;
/** @label Scale
 * @default 13
 * @min 2
 * @max 30
 * @step 0.5
 */
uniform float scale;
/** @label Ripple
 * @default 0.7
 * @min 0
 * @max 1
 * @step 0.01
 */
uniform float ripple;
/** @label Focus
 * @default 0.7
 * @min 0
 * @max 1
 * @step 0.01
 */
uniform float focus;
/** @label Brightness
 * @default 0.7
 * @min 0
 * @max 2
 * @step 0.01
 */
uniform float brightness;
/** @label Speed
 * @default 0.8
 * @min 0
 * @max 3
 * @step 0.01
 */
uniform float speed;

void main() {
    vec2 p = (gl_FragCoord.xy - 0.5 * uResolution) / min(uResolution.x, uResolution.y);
    p *= scale;
    float t = uTime * speed;
    float depth = 0.55 * ripple;

    // Trace this spot on the floor back to where its light entered the surface.
    vec2 tilt = vec2(0.0);
    for (int i = 0; i < 6; i++) {
        float n = float(i);
        float k = 0.55 + 0.23 * n;
        vec2 dir = vec2(cos(n * 1.93), sin(n * 1.93));
        tilt += dir * cos(dot(p, dir) * k + t * sqrt(k) + n * 1.7);
    }
    vec2 q = p - depth * tilt;

    // The surface curvature there says how tightly the light gathers.
    vec3 curve = vec3(0.0);
    for (int i = 0; i < 6; i++) {
        float n = float(i);
        float k = 0.55 + 0.23 * n;
        vec2 dir = vec2(cos(n * 1.93), sin(n * 1.93));
        float bend = k * sin(dot(q, dir) * k + t * sqrt(k) + n * 1.7);
        curve += bend * vec3(dir.x * dir.x, dir.y * dir.y, dir.x * dir.y);
    }
    curve *= depth;
    float area = abs((1.0 - curve.x) * (1.0 - curve.y) - curve.z * curve.z);

    float blur = mix(0.7, 0.12, focus);
    float light = blur / (blur + area);
    float shimmer = clamp(0.5 + 0.12 * (tilt.x + tilt.y), 0.0, 1.0);

    vec3 color = mix(deepColor, shallowColor, shimmer);
    color += lightColor * brightness * light * light;
    gl_FragColor = vec4(clamp(color, 0.0, 1.0), 1.0);
}
