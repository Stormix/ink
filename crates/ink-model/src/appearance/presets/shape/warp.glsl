// Bends the layer with two slow, crossing currents.
precision highp float;

uniform vec2 uResolution;
uniform float uTime;
uniform float uEdge;
uniform sampler2D uLayer;

/** @label Amount
 * @default 22
 * @min 0
 * @max 80
 * @step 1
 */
uniform float amount;
/** @label Wavelength
 * @default 220
 * @min 40
 * @max 800
 * @step 5
 */
uniform float wavelength;
/** @label Detail
 * @default 0.45
 * @min 0
 * @max 1
 * @step 0.01
 */
uniform float detail;
/** @label Angle
 * @default 20
 * @min -180
 * @max 180
 * @step 1
 */
uniform float angle;
/** @label Speed
 * @default 0.35
 * @min 0
 * @max 2
 * @step 0.05
 */
uniform float speed;
/** @label Relief
 * @default 0.25
 * @min 0
 * @max 1
 * @step 0.01
 */
uniform float relief;
/** @label Hold edges
 * @type switch
 * @default 1
 */
uniform float holdEdges;
/** @label Fill empty areas
 * @type switch
 * @default 1
 */
uniform float fillEmpty;
/** @label Fill start
 * @default #3B2BD9
 */
uniform vec3 fillStart;
/** @label Fill end
 * @default #FF9A6B
 */
uniform vec3 fillEnd;

const float TAU = 6.2831853;

// Reflects positions past an edge back into the layer.
vec4 layerAt(vec2 p) {
    vec2 q = uResolution - abs(uResolution - abs(p));
    return texture2D(uLayer, clamp(q, vec2(0.5), uResolution - 0.5) / uResolution);
}

void main() {
    vec2 p = gl_FragCoord.xy;
    float turn = radians(angle);
    vec2 along = vec2(cos(turn), sin(turn));
    vec2 across = vec2(-along.y, along.x);
    vec2 centered = p - uResolution * 0.5;
    vec2 q = vec2(dot(centered, along), dot(centered, across)) * TAU / max(wavelength, 1.0);
    float time = uTime * speed;

    vec2 flow = vec2(sin(q.y + time), sin(q.x * 0.83 - time * 0.71 + 1.3));
    if (detail > 0.0) {
        vec2 eddy = vec2(
            sin(q.y * 1.9 + flow.y * 1.7 - time * 1.13),
            sin(q.x * 2.1 + flow.x * 1.7 + time * 0.87)
        );
        flow = (flow + eddy * detail) / (1.0 + detail);
    }

    float reach = amount;
    if (holdEdges > 0.5) {
        reach *= smoothstep(0.0, max(amount * 1.5, 1.0), uEdge);
    }
    vec4 color = layerAt(p + (along * flow.x + across * flow.y) * reach);

    if (fillEmpty > 0.5) {
        float blend = smoothstep(-0.9, 0.9, flow.x * 0.6 + flow.y * 0.4 + centered.y / uResolution.y);
        color = vec4(mix(mix(fillStart, fillEnd, blend), color.rgb, color.a), 1.0);
    }

    float light = (flow.y - flow.x) * 0.16 * relief;
    color.rgb = clamp(color.rgb + light, 0.0, 1.0);
    gl_FragColor = color;
}
