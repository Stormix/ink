// Spreads light from the brightest parts. Returns only the glow, to draw over the photo.
precision highp float;

uniform vec2 uResolution;
uniform sampler2D uLayer;
uniform sampler2D uBackdrop;

/**
 * @label Intensity
 * @default 1.2
 * @min 0
 * @max 2
 */
uniform float intensity;
/**
 * @label Radius
 * @default 28
 * @min 2
 * @max 80
 * @step 1
 */
uniform float radius;
/**
 * @label Threshold
 * @default 0.68
 * @min 0
 * @max 0.98
 */
uniform float threshold;
/**
 * @label Softness
 * @default 0.2
 * @min 0.02
 * @max 0.5
 */
uniform float softness;
/**
 * @label Tint
 * @default #FFF0DC
 */
uniform vec3 tint;
/**
 * @label Include backdrop
 * @type switch
 * @default 0
 */
uniform float includeBackdrop;

vec4 photo(vec2 uv) {
    vec4 top = texture2D(uLayer, uv);
    if (includeBackdrop < 0.5) return top;
    vec4 under = texture2D(uBackdrop, uv);
    float shown = under.a * (1.0 - top.a);
    float alpha = top.a + shown;
    return vec4((top.rgb * top.a + under.rgb * shown) / max(alpha, 0.001), alpha);
}

float luminance(vec3 color) {
    return dot(color, vec3(0.2126, 0.7152, 0.0722));
}

float random(vec2 cell) {
    vec2 q = fract(cell * vec2(0.75487767, 0.56984029));
    q += dot(q, q.yx + vec2(23.71, 41.37));
    return fract((q.x + 3.17) * (q.y + 7.43));
}

void main() {
    // Neighboring pixels start at different angles, which hides the separate taps.
    float start = 6.2831853 * random(floor(gl_FragCoord.xy));
    vec2 direction = vec2(cos(start), sin(start)) * radius;
    mat2 golden = mat2(-0.73736888, 0.67549029, -0.67549029, -0.73736888);
    vec3 glow = vec3(0.0);
    for (int i = 0; i < 18; i++) {
        float reach = (float(i) + 0.5) / 18.0;
        vec4 tap = photo((gl_FragCoord.xy + direction * reach) / uResolution);
        float bright = smoothstep(threshold - softness, threshold + softness, luminance(tap.rgb));
        glow += tap.rgb * (tap.a * bright * (1.0 - reach * reach));
        direction = golden * direction;
    }
    // The weights above add up to about 12.
    glow = glow * tint * intensity / 12.0;
    glow = glow / (1.0 + 0.35 * glow);
    float alpha = clamp(max(glow.r, max(glow.g, glow.b)), 0.0, 1.0);
    gl_FragColor = vec4(min(glow / max(alpha, 0.001), 1.0), alpha);
}
