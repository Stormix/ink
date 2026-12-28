precision highp float;

uniform vec2 uResolution;
uniform float uTime;
uniform sampler2D uLayer;
uniform sampler2D uBackdrop;

/**
 * @label Rib width
 * @default 20
 * @min 4
 * @max 100
 * @step 1
 */
uniform float ribWidth;
/**
 * @label Angle
 * @default 0
 * @min -90
 * @max 90
 * @step 1
 */
uniform float ribAngle;
/**
 * @label Refraction
 * @default 0.6
 * @min 0
 * @max 1
 */
uniform float refraction;
/**
 * @label Softness
 * @default 0.25
 * @min 0
 * @max 1
 */
uniform float softness;
/**
 * @label Highlight
 * @default 0.3
 * @min 0
 * @max 1
 */
uniform float highlight;
/**
 * @label Shade
 * @default 0.25
 * @min 0
 * @max 1
 */
uniform float shade;
/**
 * @label Tint
 * @default #EEF4F8
 */
uniform vec3 tint;
/**
 * @label Tint amount
 * @default 0.06
 * @min 0
 * @max 1
 */
uniform float tintAmount;
/**
 * @label Drift
 * @default 0
 * @min -2
 * @max 2
 */
uniform float drift;

// Layer over backdrop, premultiplied.
vec4 scene(vec2 p) {
    vec2 uv = p / uResolution;
    vec4 top = texture2D(uLayer, uv);
    vec4 back = texture2D(uBackdrop, uv);
    return vec4(top.rgb * top.a, top.a) + vec4(back.rgb * back.a, back.a) * (1.0 - top.a);
}

void main() {
    vec2 p = gl_FragCoord.xy;
    float angle = radians(ribAngle);
    vec2 across = vec2(cos(angle), sin(angle));
    float at = dot(p - uResolution * 0.5, across) / ribWidth + drift * uTime;

    // -1 to 1 over one rib, with the seam softened over a unit.
    float x = fract(at) * 2.0 - 1.0;
    float curve = x * x;
    float seam = min((1.0 - abs(x)) * ribWidth * 0.5, 1.0);
    float bend = x * (0.4 + 0.6 * curve) * seam * refraction * ribWidth * 1.6;
    float blur = softness * ribWidth * 0.4;
    vec4 color = (scene(p + across * (bend + blur)) + scene(p + across * (bend - blur))) * 0.5;

    float glint = max(1.0 - abs(x + 0.5) * 2.5, 0.0);
    float groove = curve * curve * (0.65 + 0.35 * x);
    color = mix(color, vec4(tint, 1.0), tintAmount);
    color = mix(color, vec4(0.0, 0.0, 0.0, 1.0), groove * shade);
    color = mix(color, vec4(1.0), glint * glint * highlight);
    gl_FragColor = vec4(color.rgb / max(color.a, 0.0001), color.a);
}
