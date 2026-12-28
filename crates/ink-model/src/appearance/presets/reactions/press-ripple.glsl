// A ring that spreads from the press, bending the layer as it passes.
// Draws the bent pixels and the light, for Normal blending over the layer.
precision highp float;

uniform vec2 uResolution;
uniform float uTime;
// Exactly 0,0 means there is no pointer.
uniform vec2 uPointer;
uniform sampler2D uLayer;
uniform sampler2D uBackdrop;

/**
 * @label Light
 * @default #FFFFFF
 */
uniform vec3 tint;
/**
 * @label Strength
 * @default 0.4
 * @min 0
 * @max 1
 */
uniform float strength;
/**
 * @label Ring width
 * @default 0.2
 * @min 0.05
 * @max 1
 */
uniform float ring_width;
/**
 * @label Bend
 * @default 8
 * @min 0
 * @max 40
 */
uniform float bend;
/**
 * @label Repeat
 * @type switch
 * @default 1
 */
uniform float repeating;
/**
 * @label Duration
 * @default 1.1
 * @min 0.2
 * @max 6
 */
uniform float duration;
/**
 * @label Pause
 * @default 0.9
 * @min 0
 * @max 10
 */
uniform float pause;
/**
 * @label Progress
 * @default 0.4
 * @min 0
 * @max 1
 */
uniform float progress;
/**
 * @label Follow pointer
 * @type switch
 * @default 1
 */
uniform float follow;
/**
 * @label Origin
 * @default 0.5,0.5
 */
uniform vec2 origin;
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
    vec2 at = gl_FragCoord.xy;
    float cover = surface(at / uResolution).a;

    float turn = min(mod(uTime, duration + pause) / duration, 1.0);
    float t = mix(progress, turn, repeating);
    float life = smoothstep(0.0, 0.08, t) * (1.0 - smoothstep(0.35, 1.0, t));

    float touching = follow * step(0.001, abs(uPointer.x) + abs(uPointer.y));
    vec2 center = mix(origin * uResolution, uPointer, touching);
    vec2 corner = max(abs(center), abs(uResolution - center));
    float width = max(ring_width * sqrt(uResolution.x * uResolution.y), 1.0);
    float front = (1.0 - (1.0 - t) * (1.0 - t)) * (length(corner) + width);

    vec2 away = at - center;
    float far = length(away);
    float across = (far - front) / width;
    float ring = max(1.0 - across * across, 0.0);
    ring *= ring;

    // 3.5 brings the steepest part of the ring to 1. The limit keeps it from folding.
    float slope = 3.5 * across * ring;
    float push = slope * life * min(bend, width * 0.25);
    vec4 bent = surface((at + away / max(far, 0.001) * push) / uResolution);
    float body = smoothstep(0.0, 0.02, ring) * smoothstep(0.0, 0.05, life);
    body *= step(0.001, bend) * bent.a * cover;

    float wash = 1.0 - smoothstep(front - width, front, far);
    float light = strength * life * (0.75 * ring + 0.25 * wash) * cover;

    float alpha = light + body * (1.0 - light);
    vec3 color = tint * light + bent.rgb * body * (1.0 - light);
    gl_FragColor = vec4(color / max(alpha, 0.0001), alpha);
}
