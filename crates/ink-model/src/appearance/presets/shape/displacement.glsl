// Looks at the layer, and what is behind it, through uneven glass.
precision highp float;

uniform vec2 uResolution;
uniform float uTime;
uniform float uEdge;
uniform sampler2D uLayer;
uniform sampler2D uBackdrop;

/** @label Amount
 * @default 20
 * @min 0
 * @max 80
 * @step 1
 */
uniform float amount;
/** @label Grain size
 * @default 64
 * @min 8
 * @max 400
 * @step 1
 */
uniform float grainSize;
/** @label Stretch
 * @default 0
 * @min -1
 * @max 1
 * @step 0.01
 */
uniform float stretch;
/** @label Detail
 * @default 0.3
 * @min 0
 * @max 1
 * @step 0.01
 */
uniform float detail;
/** @label Color split
 * @default 0
 * @min 0
 * @max 0.5
 * @step 0.01
 */
uniform float colorSplit;
/** @label Light
 * @default 0.35
 * @min 0
 * @max 1
 * @step 0.01
 */
uniform float light;
/** @label Speed
 * @default 0
 * @min 0
 * @max 2
 * @step 0.05
 */
uniform float speed;
/** @label Hold edges
 * @type switch
 * @default 1
 */
uniform float holdEdges;
/** @label Show backdrop
 * @type switch
 * @default 1
 */
uniform float showBackdrop;
/** @label Fill empty areas
 * @type switch
 * @default 1
 */
uniform float fillEmpty;
/** @label Fill start
 * @default #5B6CF0
 */
uniform vec3 fillStart;
/** @label Fill end
 * @default #F3C6E8
 */
uniform vec3 fillEnd;

float scatter(vec2 cell) {
    float h = fract(dot(cell, vec2(0.7548777, 0.5698403)));
    return fract(h * (h + 37.31) * 91.7);
}

// The slope of a smooth random surface, worked out exactly instead of from extra lookups.
vec2 slopeAt(vec2 p) {
    vec2 cell = floor(p);
    vec2 f = p - cell;
    vec2 ease = f * f * (3.0 - 2.0 * f);
    vec2 rise = 6.0 * f * (1.0 - f);
    float a = scatter(cell);
    float b = scatter(cell + vec2(1.0, 0.0));
    float c = scatter(cell + vec2(0.0, 1.0));
    float d = scatter(cell + vec2(1.0, 1.0));
    float twist = a - b - c + d;
    return rise * vec2(b - a + twist * ease.y, c - a + twist * ease.x);
}

vec2 inside(vec2 p) {
    vec2 q = uResolution - abs(uResolution - abs(p));
    return clamp(q, vec2(0.5), uResolution - 0.5) / uResolution;
}

vec4 over(vec4 top, vec4 bottom) {
    float under = bottom.a * (1.0 - top.a);
    float alpha = top.a + under;
    return vec4((top.rgb * top.a + bottom.rgb * under) / max(alpha, 0.0001), alpha);
}

void main() {
    vec2 p = gl_FragCoord.xy;
    vec2 grain = max(grainSize, 1.0) * vec2(exp2(stretch * 2.0), exp2(-stretch * 2.0));
    vec2 q = (p - uResolution * 0.5) / grain + vec2(0.31, 0.73) * uTime * speed;

    vec2 slope = slopeAt(q);
    if (detail > 0.0) {
        slope += slopeAt(q * 2.3 + 17.0) * detail;
    }
    // Steep spots level off, so no offset goes past the chosen amount.
    slope /= 1.0 + length(slope);

    float reach = amount;
    if (holdEdges > 0.5) {
        reach *= smoothstep(0.0, max(amount * 1.5, 1.0), uEdge);
    }
    vec2 offset = slope * reach;

    vec4 color = texture2D(uLayer, inside(p + offset));
    if (colorSplit > 0.0) {
        vec4 wide = texture2D(uLayer, inside(p + offset * (1.0 + colorSplit)));
        vec4 tight = texture2D(uLayer, inside(p + offset * (1.0 - colorSplit)));
        color.r = mix(color.r, wide.r, wide.a);
        color.b = mix(color.b, tight.b, tight.a);
    }
    if (showBackdrop > 0.5) {
        color = over(color, texture2D(uBackdrop, inside(p + offset)));
    }
    if (fillEmpty > 0.5) {
        vec2 uv = (p + offset * 2.0) / uResolution;
        float blend = smoothstep(0.0, 1.0, uv.x * 0.4 + uv.y * 0.6);
        color = over(color, vec4(mix(fillStart, fillEnd, blend), 1.0));
    }

    float shade = dot(slope, vec2(0.6, -0.8)) * light * 0.35;
    gl_FragColor = vec4(clamp(color.rgb + shade, 0.0, 1.0), color.a);
}
