// Reduces a photo to a few tones with an 8 by 8 ordered pattern.
precision highp float;

uniform vec2 uResolution;
uniform sampler2D uLayer;
uniform sampler2D uBackdrop;

/**
 * @label Pixel size
 * @default 3
 * @min 1
 * @max 16
 * @step 1
 */
uniform float pixelSize;
/**
 * @label Tones
 * @default 2
 * @min 2
 * @max 8
 * @step 1
 */
uniform float tones;
/**
 * @label Contrast
 * @default 1.2
 * @min 0.5
 * @max 2
 */
uniform float contrast;
/**
 * @label Brightness
 * @default 0
 * @min -0.5
 * @max 0.5
 */
uniform float brightness;
/**
 * @label Pattern
 * @default 1
 * @min 0
 * @max 1
 */
uniform float pattern;
/**
 * @label Dark
 * @default #17202A
 */
uniform vec3 dark;
/**
 * @label Light
 * @default #E9F0D8
 */
uniform vec3 light;
/**
 * @label Photo colors
 * @type switch
 * @default 0
 */
uniform float photoColors;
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

// Each turn places the four quarters of a square as far apart as possible.
float threshold(vec2 cell) {
    float total = 0.0078125;
    float weight = 0.25;
    for (int i = 0; i < 3; i++) {
        vec2 side = mod(cell, 2.0);
        total += (2.0 * abs(side.x - side.y) + side.y) * weight;
        cell = floor(cell * 0.5);
        weight *= 0.25;
    }
    return total;
}

void main() {
    vec2 cell = floor(gl_FragCoord.xy / pixelSize);
    vec4 source = photo((cell + 0.5) * pixelSize / uResolution);
    float alpha = photo(gl_FragCoord.xy / uResolution).a;
    float steps = floor(tones + 0.5) - 1.0;
    float offset = mix(0.5, threshold(cell), pattern);
    vec3 color = clamp((source.rgb - 0.5) * contrast + 0.5 + brightness, 0.0, 1.0);
    if (photoColors < 0.5) {
        float tone = floor(luminance(color) * steps + offset) / steps;
        color = mix(dark, light, clamp(tone, 0.0, 1.0));
    } else {
        color = clamp(floor(color * steps + offset) / steps, 0.0, 1.0);
    }
    gl_FragColor = vec4(color, alpha);
}
