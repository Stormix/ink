precision highp float;

uniform vec2 uResolution;
uniform float uTime;
uniform sampler2D uLayer;
uniform sampler2D uBackdrop;

/**
 * @label Wave size
 * @default 100
 * @min 20
 * @max 400
 * @step 1
 */
uniform float waveSize;
/**
 * @label Speed
 * @default 0.5
 * @min 0
 * @max 3
 */
uniform float speed;
/**
 * @label Refraction
 * @default 8
 * @min 0
 * @max 40
 * @step 0.5
 */
uniform float refraction;
/**
 * @label Caustics
 * @default 0.45
 * @min 0
 * @max 1
 */
uniform float caustics;
/**
 * @label Water
 * @default #1787A8
 */
uniform vec3 water;
/**
 * @label Water amount
 * @default 0.3
 * @min 0
 * @max 1
 */
uniform float waterAmount;

// Layer over backdrop, premultiplied.
vec4 scene(vec2 p) {
    vec2 uv = p / uResolution;
    vec4 top = texture2D(uLayer, uv);
    vec4 back = texture2D(uBackdrop, uv);
    return vec4(top.rgb * top.a, top.a) + vec4(back.rgb * back.a, back.a) * (1.0 - top.a);
}

void main() {
    vec2 p = gl_FragCoord.xy;
    vec2 q = p / waveSize * 6.2831853;
    float time = uTime * speed;

    // Each wave is turned, shortened and pushed around by the ones before it.
    mat2 turn = mat2(-0.3624, 0.9320, -0.9320, -0.3624);
    vec2 heading = vec2(0.8, 0.6);
    vec2 slope = vec2(0.0);
    float height = 0.0;
    float rate = 0.8;
    float size = 0.55;
    for (int i = 0; i < 3; i++) {
        float phase = dot(q + slope.yx * 1.6, heading) * rate + time * (1.0 + rate) + rate * 7.0;
        slope += heading * cos(phase) * size;
        height += sin(phase) * size;
        heading = turn * heading;
        rate *= 1.6;
        size *= 0.78;
    }

    vec2 gap = min(p, uResolution - p);
    float room = clamp(min(gap.x, gap.y) / (refraction * 2.0 + 1.0), 0.0, 1.0);
    vec4 color = scene(p + slope * refraction * room);

    float web = max(1.0 - abs(height) * 1.3, 0.0);
    float bright = web * web * web * (0.55 + 0.45 * clamp(slope.y + 0.5, 0.0, 1.0));
    float deep = clamp(0.8 - height * 0.35, 0.0, 1.3);
    color = mix(color, vec4(water, 1.0), min(waterAmount * deep, 1.0));
    color = mix(color, vec4(0.93, 1.0, 0.98, 1.0), bright * caustics);
    gl_FragColor = vec4(color.rgb / max(color.a, 0.0001), color.a);
}
