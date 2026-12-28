// Recolors a photo by brightness through four stops.
precision highp float;

uniform vec2 uResolution;
uniform sampler2D uLayer;
uniform sampler2D uBackdrop;

/**
 * @label Shadows
 * @default #10132E
 */
uniform vec3 shadows;
/**
 * @label Low tones
 * @default #7A2E6E
 */
uniform vec3 lowTones;
/**
 * @label High tones
 * @default #F2805A
 */
uniform vec3 highTones;
/**
 * @label Highlights
 * @default #FFF1C9
 */
uniform vec3 highlights;
/**
 * @label Contrast
 * @default 1.1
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
 * @label Softness
 * @default 1
 * @min 0
 * @max 1
 */
uniform float softness;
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

// Softness 1 blends the whole way between two stops. 0 cuts halfway.
float blend(float start, float tone) {
    float width = max(softness, 0.02) * 0.5;
    return clamp(((tone - start) * 3.0 - 0.5) / (width * 2.0) + 0.5, 0.0, 1.0);
}

void main() {
    vec4 source = photo(gl_FragCoord.xy / uResolution);
    float tone = adjusted(luminance(source.rgb));
    vec3 color = mix(shadows, lowTones, blend(0.0, tone));
    color = mix(color, highTones, blend(0.33333333, tone));
    color = mix(color, highlights, blend(0.66666667, tone));
    gl_FragColor = vec4(mix(source.rgb, color, strength), source.a);
}
