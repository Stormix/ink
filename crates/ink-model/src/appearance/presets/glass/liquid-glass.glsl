precision highp float;

uniform vec2 uResolution;
uniform float uTime;
uniform float uEdge;
uniform sampler2D uLayer;
uniform sampler2D uBackdrop;

/**
 * @label Refraction
 * @default 0.55
 * @min 0
 * @max 1
 */
uniform float refraction;
/**
 * @label Edge width
 * @default 28
 * @min 4
 * @max 120
 * @step 1
 */
uniform float edgeWidth;
/**
 * @label Corner roundness
 * @default 0.5
 * @min 0
 * @max 1
 */
uniform float corner;
/**
 * @label Dispersion
 * @default 0.25
 * @min 0
 * @max 1
 */
uniform float dispersion;
/**
 * @label Highlight
 * @default 0.65
 * @min 0
 * @max 1
 */
uniform float highlight;
/**
 * @label Light angle
 * @default 125
 * @min 0
 * @max 360
 * @step 1
 */
uniform float lightAngle;
/**
 * @label Shade
 * @default 0.25
 * @min 0
 * @max 1
 */
uniform float shade;
/**
 * @label Tint
 * @default #F4F8FF
 */
uniform vec3 tint;
/**
 * @label Tint amount
 * @default 0.08
 * @min 0
 * @max 1
 */
uniform float tintAmount;
/**
 * @label Flow
 * @default 0
 * @min 0
 * @max 1
 */
uniform float flow;

// Layer over backdrop, premultiplied.
vec4 scene(vec2 p) {
    vec2 uv = p / uResolution;
    vec4 top = texture2D(uLayer, uv);
    vec4 back = texture2D(uBackdrop, uv);
    return vec4(top.rgb * top.a, top.a) + vec4(back.rgb * back.a, back.a) * (1.0 - top.a);
}

void main() {
    vec2 p = gl_FragCoord.xy;
    vec2 halfSize = uResolution * 0.5;
    vec2 q = p - halfSize;
    float reach = min(halfSize.x, halfSize.y);
    float rim = min(edgeWidth, reach);
    float radius = max(corner * reach, rim);

    // A rounded box gives the direction. uEdge gives the depth inside the real outline.
    vec2 past = max(abs(q) - halfSize + radius, 0.0);
    float away = length(past);
    vec2 normal = sign(q) * past / max(away, 0.001);
    vec2 side = halfSize - abs(q);
    float inside = clamp(min(uEdge, min(side.x, side.y)) / rim, 0.0, 1.0);
    float slope = (1.0 - inside) * (1.0 - inside);

    vec2 wave = sin(q.yx / (rim * 1.5) + vec2(1.3, 0.9) * uTime) * rim * 0.12 * flow;
    vec2 bend = wave - normal * slope * rim * refraction * 1.4;
    vec4 warm = scene(p + bend * (1.0 + dispersion * 0.3));
    vec4 cool = scene(p + bend * (1.0 - dispersion * 0.3));
    vec4 color = vec4(warm.r, (warm.g + cool.g) * 0.5, cool.b, (warm.a + cool.a) * 0.5);

    float angle = radians(lightAngle);
    float facing = dot(normal, vec2(cos(angle), sin(angle)));
    float line = slope * slope * slope;
    float glint = line * (0.12 + 0.88 * facing * facing) * (0.8 + 0.2 * facing);
    color = mix(color, vec4(tint, 1.0), tintAmount);
    color = mix(color, vec4(0.0, 0.0, 0.0, 1.0), slope * shade * (0.5 - 0.35 * facing));
    color = mix(color, vec4(1.0), glint * highlight);
    gl_FragColor = vec4(color.rgb / max(color.a, 0.0001), color.a);
}
