// Adds soft clumps of grain that are strongest in the middle tones.
precision highp float;

uniform vec2 uResolution;
uniform float uTime;
uniform sampler2D uLayer;
uniform sampler2D uBackdrop;

/**
 * @label Amount
 * @default 0.35
 * @min 0
 * @max 1
 */
uniform float amount;
/**
 * @label Grain size
 * @default 1.6
 * @min 0.8
 * @max 8
 * @step 0.1
 */
uniform float grainSize;
/**
 * @label Roughness
 * @default 0.4
 * @min 0
 * @max 1
 */
uniform float roughness;
/**
 * @label Protect extremes
 * @default 0.7
 * @min 0
 * @max 1
 */
uniform float protect;
/**
 * @label Color
 * @default 0
 * @min 0
 * @max 1
 */
uniform float colorAmount;
/**
 * @label Frames per second
 * @default 0
 * @min 0
 * @max 24
 * @step 1
 */
uniform float frameRate;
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

float clumps(vec2 at) {
    vec2 cell = floor(at);
    vec2 part = fract(at);
    part = part * part * (3.0 - 2.0 * part);
    float low = mix(random(cell), random(cell + vec2(1.0, 0.0)), part.x);
    float high = mix(random(cell + vec2(0.0, 1.0)), random(cell + vec2(1.0, 1.0)), part.x);
    return mix(low, high, part.y) - 0.5;
}

// The second layer is turned so the two grids never line up.
float grain(vec2 at) {
    vec2 turned = vec2(0.8 * at.x - 0.6 * at.y, 0.6 * at.x + 0.8 * at.y);
    return mix(clumps(at), clumps(turned * 2.1 + 17.0), roughness * 0.6);
}

void main() {
    vec4 source = photo(gl_FragCoord.xy / uResolution);
    float frame = mod(floor(uTime * frameRate), 240.0);
    vec2 at = gl_FragCoord.xy / grainSize + vec2(mod(frame * 37.0, 241.0), mod(frame * 101.0, 239.0));
    vec3 noise = vec3(grain(at));
    if (colorAmount > 0.0) {
        vec3 tinted = vec3(noise.r, grain(at + 311.0), grain(at + 523.0));
        noise = mix(noise, tinted, colorAmount);
    }
    float tone = luminance(source.rgb);
    float response = mix(1.0, 4.0 * tone * (1.0 - tone), protect);
    vec3 color = clamp(source.rgb + noise * amount * response, 0.0, 1.0);
    gl_FragColor = vec4(color, source.a);
}
