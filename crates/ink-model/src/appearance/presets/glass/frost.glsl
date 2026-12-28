precision highp float;

uniform vec2 uResolution;
uniform float uEdge;
uniform sampler2D uLayer;
uniform sampler2D uBackdrop;

/**
 * @label Blur
 * @default 8
 * @min 0
 * @max 48
 * @step 1
 */
uniform float blur;
/**
 * @label Grain
 * @default 0.3
 * @min 0
 * @max 1
 */
uniform float grain;
/**
 * @label Grain size
 * @default 1
 * @min 0.5
 * @max 6
 * @step 0.5
 */
uniform float grainSize;
/**
 * @label Tint
 * @default #F2F7FC
 */
uniform vec3 tint;
/**
 * @label Tint amount
 * @default 0.22
 * @min 0
 * @max 1
 */
uniform float tintAmount;
/**
 * @label Edge light
 * @default 0.4
 * @min 0
 * @max 1
 */
uniform float edgeLight;

// Layer over backdrop, premultiplied.
vec4 scene(vec2 p) {
    vec2 uv = p * (1.0 / uResolution);
    vec4 top = texture2D(uLayer, uv);
    vec4 back = texture2D(uBackdrop, uv);
    return vec4(top.rgb * top.a, top.a) + vec4(back.rgb * back.a, back.a) * (1.0 - top.a);
}

vec2 scatter(vec2 cell) {
    vec2 a = fract(cell * vec2(0.7391, 0.5813) + cell.yx * vec2(0.2137, 0.3571));
    return fract((a + 0.37) * (a.yx + 5.19) * 641.3);
}

void main() {
    vec2 p = gl_FragCoord.xy;
    vec2 speck = scatter(floor(p / grainSize)) - 0.5;

    // Three spread reads, a third of a turn apart, stand in for a wide blur.
    mat2 turn = mat2(-0.5, 0.8660254, -0.8660254, -0.5);
    vec2 arm = speck * (1.1 * blur) + vec2(0.0, 0.5 * blur);
    vec4 color = vec4(0.0);
    for (int i = 0; i < 3; i++) {
        color += scene(p + arm);
        arm = turn * arm;
    }
    color *= 1.0 / 3.0;

    color = color * (1.0 - tintAmount) + vec4(tint, 1.0) * tintAmount;
    color.rgb += speck.x * (grain * 0.2) * color.a;
    float rim = max(1.0 - max(uEdge, 0.0) * 0.67, 0.0);
    color = mix(color, vec4(1.0), rim * edgeLight);
    gl_FragColor = vec4(color.rgb * (1.0 / max(color.a, 0.0001)), color.a);
}
