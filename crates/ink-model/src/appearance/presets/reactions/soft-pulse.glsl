// A slow glow that swells inward from the edge and settles again.
// Draws only the light, for Normal blending over the layer.
precision highp float;

uniform vec2 uResolution;
uniform float uTime;
// Left at 0, the whole layer pulses evenly.
uniform float uEdge;
uniform sampler2D uLayer;
uniform sampler2D uBackdrop;

/**
 * @label Light
 * @default #8FB2FF
 */
uniform vec3 tint;
/**
 * @label Strength
 * @default 0.65
 * @min 0
 * @max 1
 */
uniform float strength;
/**
 * @label Depth
 * @default 0.6
 * @min 0.05
 * @max 1
 */
uniform float depth;
/**
 * @label Center light
 * @default 0.15
 * @min 0
 * @max 1
 */
uniform float core;
/**
 * @label Resting light
 * @default 0.15
 * @min 0
 * @max 1
 */
uniform float resting;
/**
 * @label Repeat
 * @type switch
 * @default 1
 */
uniform float repeating;
/**
 * @label Duration
 * @default 2.8
 * @min 0.5
 * @max 12
 */
uniform float duration;
/**
 * @label Progress
 * @default 0.5
 * @min 0
 * @max 1
 */
uniform float progress;
/**
 * @label Light glass
 * @type switch
 * @default 0
 */
uniform float glass;

vec4 surface(vec2 uv) {
    vec4 layer = texture2D(uLayer, uv);
    vec4 behind = texture2D(uBackdrop, uv);
    vec4 pane = vec4(mix(behind.rgb, layer.rgb, layer.a), max(layer.a, behind.a));
    return mix(layer, pane, glass);
}

void main() {
    vec4 base = surface(gl_FragCoord.xy / uResolution);

    float t = mix(progress, fract(uTime / duration), repeating);
    float swell = 0.5 - 0.5 * cos(6.2831853 * t);

    float reach = 0.5 * min(uResolution.x, uResolution.y) * depth * mix(0.6, 1.0, swell);
    float edge = 1.0 - clamp(uEdge / max(reach, 1.0), 0.0, 1.0);
    edge *= edge * edge;

    float light = mix(edge, 1.0, core) * mix(resting, 1.0, swell);
    gl_FragColor = vec4(tint, strength * light * base.a);
}
