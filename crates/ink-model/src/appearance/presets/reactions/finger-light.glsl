// A pool of light that follows the pointer and catches the nearest edge.
// Draws only the light, for Normal blending over the layer.
precision highp float;

uniform vec2 uResolution;
// Exactly 0,0 means there is no pointer.
uniform vec2 uPointer;
uniform float uEdge;
uniform sampler2D uLayer;
uniform sampler2D uBackdrop;

/**
 * @label Light
 * @default #FFF0D9
 */
uniform vec3 tint;
/**
 * @label Strength
 * @default 0.6
 * @min 0
 * @max 1
 */
uniform float strength;
/**
 * @label Size
 * @default 0.6
 * @min 0.1
 * @max 2
 */
uniform float size;
/**
 * @label Edge light
 * @default 0.7
 * @min 0
 * @max 1
 */
uniform float rim;
/**
 * @label Edge width
 * @default 3
 * @min 1
 * @max 24
 */
uniform float rim_width;
/**
 * @label Idle light
 * @default 0.6
 * @min 0
 * @max 1
 */
uniform float idle;
/**
 * @label Idle position
 * @default 0.5,0.72
 */
uniform vec2 rest;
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

// Keeps coloured surfaces vivid under the light, and leaves greys neutral.
vec3 glow(vec3 base) {
    float peak = max(base.r, max(base.g, base.b));
    return tint * mix(vec3(1.0), (base + 0.12) / (peak + 0.12), 0.5);
}

void main() {
    vec2 at = gl_FragCoord.xy;
    vec4 base = surface(at / uResolution);

    float touching = step(0.001, abs(uPointer.x) + abs(uPointer.y));
    vec2 center = mix(rest * uResolution, uPointer, touching);
    float radius = max(size * sqrt(uResolution.x * uResolution.y), 1.0);
    vec2 away = (at - center) / radius;
    float reach = dot(away, away);

    float pool = max(1.0 - reach, 0.0);
    pool *= pool;
    float light = 0.6 * pool + 0.4 * pool * pool * pool;

    // The edge answers from further away than the pool does.
    float near = max(1.0 - reach * 0.45, 0.0);
    float line = smoothstep(0.0, 0.75, uEdge)
        * (1.0 - smoothstep(0.75, 0.75 + rim_width, uEdge));
    float glint = rim * line * near * near;

    float amount = 1.0 - (1.0 - light) * (1.0 - glint);
    amount *= strength * mix(idle, 1.0, touching);
    gl_FragColor = vec4(glow(base.rgb), amount * base.a);
}
