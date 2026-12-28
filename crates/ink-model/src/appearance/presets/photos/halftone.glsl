// Prints a photo as rows of dots, in one ink or in four process colors.
precision highp float;

uniform vec2 uResolution;
uniform sampler2D uLayer;
uniform sampler2D uBackdrop;

/**
 * @label Dot size
 * @default 8
 * @min 3
 * @max 40
 * @step 0.5
 */
uniform float dotSize;
/**
 * @label Angle
 * @default 45
 * @min 0
 * @max 90
 * @step 1
 */
uniform float angle;
/**
 * @label Contrast
 * @default 1.1
 * @min 0.5
 * @max 2
 */
uniform float contrast;
/**
 * @label Detail
 * @default 0.3
 * @min 0
 * @max 1
 */
uniform float detail;
/**
 * @label Softness
 * @default 0.1
 * @min 0
 * @max 1
 */
uniform float softness;
/**
 * @label Ink
 * @default #16181D
 */
uniform vec3 inkColor;
/**
 * @label Paper
 * @default #F7F1E5
 */
uniform vec3 paper;
/**
 * @label Process colors
 * @type switch
 * @default 0
 */
uniform float processColors;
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

vec2 turn(vec2 point, float degrees) {
    float c = cos(radians(degrees));
    float s = sin(radians(degrees));
    return vec2(c * point.x - s * point.y, s * point.x + c * point.y);
}

// Position on a turned grid with one dot in each unit square.
vec2 grid(float degrees) {
    return turn(gl_FragCoord.xy - uResolution * 0.5, degrees) / dotSize;
}

// Detail 0 gives a dot one color from its center. Detail 1 follows the photo inside it.
vec3 tapped(vec2 at, float degrees) {
    vec2 center = mix(floor(at) + 0.5, at, detail);
    vec2 point = turn(center * dotSize, -degrees) + uResolution * 0.5;
    vec4 source = photo(point / uResolution);
    vec3 color = clamp((source.rgb - 0.5) * contrast + 0.5, 0.0, 1.0);
    return mix(vec3(1.0), color, source.a);
}

// Dots grow from the center of a square, then join and leave shrinking gaps.
float coverage(vec2 at, float amount) {
    vec2 wave = abs(fract(at) - 0.5) * 2.0;
    wave = wave * wave * (3.0 - 2.0 * wave);
    float height = 1.0 - (wave.x + wave.y) * 0.5;
    float edge = min(1.1 / dotSize + softness * 0.4, 0.5);
    return smoothstep(-edge, edge, height - 1.0 - edge + amount * (1.0 + 2.0 * edge));
}

// Amounts of cyan, magenta, yellow and black.
vec4 separated(vec3 color) {
    float light = max(color.r, max(color.g, color.b));
    return vec4((light - color) / max(light, 0.001), 1.0 - light);
}

void main() {
    float alpha = photo(gl_FragCoord.xy / uResolution).a;
    vec3 color = paper;
    if (processColors < 0.5) {
        vec2 at = grid(angle);
        float amount = 1.0 - luminance(tapped(at, angle));
        color = mix(paper, inkColor, coverage(at, amount));
    } else {
        // Each ink has its own angle, so the dots form rosettes instead of stripes.
        vec2 c = grid(angle - 30.0);
        vec2 m = grid(angle + 30.0);
        vec2 y = grid(angle - 45.0);
        vec2 k = grid(angle);
        color *= mix(vec3(1.0), vec3(0.0, 0.66, 0.90), coverage(c, separated(tapped(c, angle - 30.0)).x));
        color *= mix(vec3(1.0), vec3(0.90, 0.08, 0.52), coverage(m, separated(tapped(m, angle + 30.0)).y));
        color *= mix(vec3(1.0), vec3(1.0, 0.90, 0.05), coverage(y, separated(tapped(y, angle - 45.0)).z));
        color *= mix(vec3(1.0), vec3(0.09, 0.09, 0.11), coverage(k, separated(tapped(k, angle)).w));
    }
    gl_FragColor = vec4(color, alpha);
}
