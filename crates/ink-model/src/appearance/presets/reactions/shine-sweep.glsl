// A band of light that crosses the layer, with a thin streak behind it.
// Draws only the light, for Normal blending over the layer.
precision highp float;

uniform vec2 uResolution;
uniform float uTime;
uniform sampler2D uLayer;
uniform sampler2D uBackdrop;

/**
 * @label Light
 * @default #FFFFFF
 */
uniform vec3 tint;
/**
 * @label Strength
 * @default 0.55
 * @min 0
 * @max 1
 */
uniform float strength;
/**
 * @label Width
 * @default 0.3
 * @min 0.05
 * @max 1
 */
uniform float band_width;
/**
 * @label Angle
 * @default -20
 * @min -180
 * @max 180
 * @step 1
 */
uniform float angle;
/**
 * @label Streak
 * @default 0.5
 * @min 0
 * @max 1
 */
uniform float streak;
/**
 * @label Repeat
 * @type switch
 * @default 1
 */
uniform float repeating;
/**
 * @label Duration
 * @default 1.4
 * @min 0.2
 * @max 8
 */
uniform float duration;
/**
 * @label Pause
 * @default 1.6
 * @min 0
 * @max 10
 */
uniform float pause;
/**
 * @label Progress
 * @default 0.5
 * @min 0
 * @max 1
 */
uniform float progress;
/**
 * @label Light glass
 * @type switch
 * @default 0
 */
uniform float glass;

vec4 surface(vec2 uv) {
    vec4 layer = texture2D(uLayer, uv);
    vec4 behind = texture2D(uBackdrop, uv);
    vec4 pane = vec4(mix(behind.rgb, layer.rgb, layer.a), max(layer.a, behind.a));
    return mix(layer, pane, glass);
}

// Keeps coloured surfaces vivid under the light, and leaves greys neutral.
vec3 glow(vec3 base) {
    float peak = max(base.r, max(base.g, base.b));
    return tint * mix(vec3(1.0), (base + 0.12) / (peak + 0.12), 0.35);
}

float bump(float x) {
    float inside = max(1.0 - x * x, 0.0);
    return inside * inside;
}

void main() {
    vec2 at = gl_FragCoord.xy;
    vec4 base = surface(at / uResolution);

    float turn = min(mod(uTime, duration + pause) / duration, 1.0);
    float t = mix(progress, turn, repeating);
    t = t * t * (3.0 - 2.0 * t);

    float lean = radians(angle);
    vec2 along = vec2(cos(lean), sin(lean));
    float width = max(0.5 * band_width * sqrt(uResolution.x * uResolution.y), 1.0);
    // Far enough for the band and its streak to start and end out of sight.
    float travel = 0.5 * dot(abs(along), uResolution) + 1.6 * width;
    float x = dot(at - 0.5 * uResolution, along);
    float across = (x - mix(-travel, travel, t)) / width;

    float band = bump(across);
    float light = 0.65 * band + 0.35 * band * band;
    light += streak * bump((across + 1.35) / 0.2) * 0.6;
    gl_FragColor = vec4(glow(base.rgb), strength * light * base.a);
}
