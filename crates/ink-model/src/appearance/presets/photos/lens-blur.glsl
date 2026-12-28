// Blurs around a focus point. Returns only the blurred part, to draw over the photo.
precision highp float;

uniform vec2 uResolution;
uniform sampler2D uLayer;
uniform sampler2D uBackdrop;

/**
 * @label Focus
 * @default 0.5,0.5
 */
uniform vec2 focus;
/**
 * @label Focus size
 * @default 0.22
 * @min 0
 * @max 1
 */
uniform float focusSize;
/**
 * @label Falloff
 * @default 0.45
 * @min 0.02
 * @max 1
 */
uniform float falloff;
/**
 * @label Blur
 * @default 16
 * @min 0
 * @max 48
 * @step 0.5
 */
uniform float blur;
/**
 * @label Highlights
 * @default 0.5
 * @min 0
 * @max 1
 */
uniform float highlights;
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
    vec2 offset = (gl_FragCoord.xy - focus * uResolution) / min(uResolution.x, uResolution.y);
    float radius = blur * smoothstep(focusSize, focusSize + falloff, length(offset));
    // Neighboring pixels start at different angles, which hides the separate taps.
    float start = 6.2831853 * random(floor(gl_FragCoord.xy));
    vec2 direction = vec2(cos(start), sin(start)) * radius;
    mat2 golden = mat2(-0.73736888, 0.67549029, -0.67549029, -0.73736888);
    vec3 color = vec3(0.0);
    float alpha = 0.0;
    float total = 0.0;
    for (int i = 0; i < 20; i++) {
        float reach = sqrt((float(i) + 0.5) / 20.0);
        vec4 tap = photo((gl_FragCoord.xy + direction * reach) / uResolution);
        float tone = luminance(tap.rgb);
        // Bright points win, so they open into discs of light.
        float weight = 1.0 + highlights * 6.0 * tone * tone * tone * tone;
        color += tap.rgb * (tap.a * weight);
        alpha += tap.a * weight;
        total += weight;
        direction = golden * direction;
    }
    float blurred = smoothstep(0.0, 1.5, radius);
    gl_FragColor = vec4(color / max(alpha, 0.001), alpha / total * blurred);
}
