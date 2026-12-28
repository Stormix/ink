// Spills a warm band of light over a photo, as if the camera back was opened.
precision highp float;

uniform vec2 uResolution;
uniform float uTime;
uniform sampler2D uLayer;
uniform sampler2D uBackdrop;

/**
 * @label Position
 * @default 0.08,0.6
 */
uniform vec2 position;
/**
 * @label Angle
 * @default 72
 * @min -180
 * @max 180
 * @step 1
 */
uniform float angle;
/**
 * @label Size
 * @default 0.55
 * @min 0.1
 * @max 1.5
 */
uniform float size;
/**
 * @label Intensity
 * @default 0.85
 * @min 0
 * @max 1.5
 */
uniform float intensity;
/**
 * @label Outer light
 * @default #D92B1A
 */
uniform vec3 outerLight;
/**
 * @label Inner light
 * @default #FF9838
 */
uniform vec3 innerLight;
/**
 * @label Drift
 * @default 0
 * @min 0
 * @max 2
 */
uniform float drift;
/**
 * @label Light empty areas
 * @type switch
 * @default 1
 */
uniform float lightEmpty;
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

float random(vec2 cell) {
    vec2 q = fract(cell * vec2(0.75487767, 0.56984029));
    q += dot(q, q.yx + vec2(23.71, 41.37));
    return fract((q.x + 3.17) * (q.y + 7.43));
}

float falloff(float away) {
    float close = max(1.0 - away, 0.0);
    return close * close * (3.0 - 2.0 * close);
}

void main() {
    vec4 source = photo(gl_FragCoord.xy / uResolution);
    vec2 offset = (gl_FragCoord.xy - position * uResolution) / min(uResolution.x, uResolution.y);
    float c = cos(radians(angle));
    float s = sin(radians(angle));
    float along = c * offset.x + s * offset.y;
    float across = c * offset.y - s * offset.x;

    float time = uTime * drift;
    float bend = 0.09 * sin(along * 2.3 + time) + 0.04 * sin(along * 4.7 - time * 0.7 + 1.7);
    float spread = abs(across + bend) / size;
    float body = falloff(abs(across + bend * 0.4) * 1.7 / size);
    float fade = 1.0 - smoothstep(0.2, 1.7, abs(along));
    fade *= 0.8 + 0.2 * sin(along * 3.1 - time * 0.5 + 0.6);

    vec3 core = mix(innerLight, vec3(1.0), 0.65);
    vec3 light = outerLight * falloff(spread) * 0.7 + innerLight * body * 0.6 + core * falloff(spread * 3.6) * 0.45;
    // Less than one step of noise hides bands in the long fades.
    light = clamp(light * fade * intensity + (random(floor(gl_FragCoord.xy)) - 0.5) / 255.0, 0.0, 1.0);

    float peak = max(light.r, max(light.g, light.b));
    float alpha = mix(source.a, 1.0 - (1.0 - source.a) * (1.0 - peak), lightEmpty);
    vec3 spilled = (1.0 - (1.0 - source.rgb * source.a) * (1.0 - light)) / max(alpha, 0.001);
    vec3 kept = 1.0 - (1.0 - source.rgb) * (1.0 - light);
    gl_FragColor = vec4(mix(kept, min(spilled, 1.0), lightEmpty), alpha);
}
