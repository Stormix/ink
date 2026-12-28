precision highp float;

uniform vec2 uResolution;
uniform vec2 uPointer;
uniform sampler2D uLayer;
uniform sampler2D uBackdrop;

/**
 * @label Center
 * @default 0.5, 0.5
 */
uniform vec2 center;
/**
 * @label Follow pointer
 * @type switch
 * @default 0
 * @min 0
 * @max 1
 */
uniform float follow;
/**
 * @label Radius
 * @default 0.32
 * @min 0.05
 * @max 1
 */
uniform float radius;
/**
 * @label Magnification
 * @default 1.7
 * @min 0.5
 * @max 4
 */
uniform float magnification;
/**
 * @label Edge bend
 * @default 0.5
 * @min 0
 * @max 1
 */
uniform float edgeBend;
/**
 * @label Dispersion
 * @default 0.25
 * @min 0
 * @max 1
 */
uniform float dispersion;
/**
 * @label Highlight
 * @default 0.55
 * @min 0
 * @max 1
 */
uniform float highlight;
/**
 * @label Shadow
 * @default 0.3
 * @min 0
 * @max 1
 */
uniform float shadow;

// Layer over backdrop, premultiplied.
vec4 scene(vec2 p) {
    vec2 uv = p / uResolution;
    vec4 top = texture2D(uLayer, uv);
    vec4 back = texture2D(uBackdrop, uv);
    return vec4(top.rgb * top.a, top.a) + vec4(back.rgb * back.a, back.a) * (1.0 - top.a);
}

void main() {
    vec2 p = gl_FragCoord.xy;
    // The pointer is zero when there is none.
    float tracked = follow * step(0.001, dot(uPointer, uPointer));
    vec2 middle = mix(center * uResolution, uPointer, tracked);
    float size = radius * min(uResolution.x, uResolution.y);
    vec2 q = (p - middle) / size;
    float round = dot(q, q);
    float far = sqrt(round);
    float cover = clamp((1.0 - far) * size + 0.5, 0.0, 1.0);

    float bulge = round * round;
    float zoom = mix(1.0 / magnification, 1.0, bulge * edgeBend);
    float split = bulge * dispersion * 0.08;
    vec4 warm = scene(middle + q * size * (zoom - split));
    vec4 cool = scene(middle + q * size * (zoom + split));
    vec4 glass = vec4(warm.r, (warm.g + cool.g) * 0.5, cool.b, (warm.a + cool.a) * 0.5);

    float facing = dot(q, vec2(-0.5, 0.8660254));
    float rim = bulge * bulge * bulge;
    float glint = rim * (0.2 + 0.8 * facing * facing);
    float sheen = max(facing, 0.0) * (1.0 - far) * 0.35;
    glass = mix(glass, vec4(0.0, 0.0, 0.0, 1.0), bulge * max(0.3 - facing, 0.0) * 0.2);
    glass = mix(glass, vec4(1.0), clamp(glint + sheen, 0.0, 1.0) * highlight);

    // Outside the lens only its shadow is drawn, so the layer stays as it was.
    float below = length(q + vec2(0.0, 0.08));
    float soft = 1.0 - smoothstep(0.85, 1.3, below);
    vec4 color = mix(vec4(0.0, 0.0, 0.0, soft * shadow), glass, cover);
    gl_FragColor = vec4(color.rgb / max(color.a, 0.0001), color.a);
}
