// Maps a photo's shadows and highlights to two inks.
precision highp float;

uniform vec2 uResolution;
uniform sampler2D uLayer;
uniform sampler2D uBackdrop;

/**
 * @label Shadows
 * @default #2A0F73
 */
uniform vec3 shadows;
/**
 * @label Highlights
 * @default #FFB59A
 */
uniform vec3 highlights;
/**
 * @label Contrast
 * @default 1.4
 * @min 0.5
 * @max 2
 */
uniform float contrast;
/**
 * @label Balance
 * @default 0
 * @min -1
 * @max 1
 */
uniform float balance;
/**
 * @label Strength
 * @default 1
 * @min 0
 * @max 1
 */
uniform float strength;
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

float adjusted(float tone) {
    tone = clamp((tone - 0.5) * contrast + 0.5, 0.0, 1.0);
    float lift = exp2(-2.0 * balance);
    return tone / (tone + (1.0 - tone) * lift);
}

void main() {
    vec4 source = photo(gl_FragCoord.xy / uResolution);
    float tone = adjusted(luminance(source.rgb));
    vec3 inks = mix(shadows, highlights, tone);
    gl_FragColor = vec4(mix(source.rgb, inks, strength), source.a);
}
