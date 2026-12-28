// Draws rings that follow the outline inward, over the layer.
precision highp float;

uniform vec2 uResolution;
uniform float uTime;
uniform float uEdge;
uniform sampler2D uLayer;

/** @label Rings
 * @default 7
 * @min 1
 * @max 40
 * @step 1
 */
uniform float rings;
/** @label Spacing
 * @default 14
 * @min 3
 * @max 80
 * @step 1
 */
uniform float spacing;
/** @label Thickness
 * @default 3
 * @min 0.5
 * @max 40
 * @step 0.5
 */
uniform float thickness;
/** @label Inset
 * @default 4
 * @min 0
 * @max 80
 * @step 1
 */
uniform float inset;
/** @label Softness
 * @default 0
 * @min 0
 * @max 1
 * @step 0.01
 */
uniform float softness;
/** @label Fade inward
 * @default 0.5
 * @min 0
 * @max 1
 * @step 0.01
 */
uniform float fadeInward;
/** @label Travel
 * @default 10
 * @min -60
 * @max 60
 * @step 1
 */
uniform float travel;
/** @label Sweep
 * @default 0.35
 * @min 0
 * @max 1
 * @step 0.01
 */
uniform float sweep;
/** @label Sweep speed
 * @default 0.6
 * @min -3
 * @max 3
 * @step 0.1
 */
uniform float sweepSpeed;
/** @label Outer color
 * @default #FF6B4A
 */
uniform vec3 outerColor;
/** @label Inner color
 * @default #7A5CFF
 */
uniform vec3 innerColor;
/** @label Show layer
 * @type switch
 * @default 1
 */
uniform float showLayer;

void main() {
    vec2 p = gl_FragCoord.xy;
    float gap = max(spacing, 1.0);
    float depth = uEdge - inset;
    float band = gap * max(rings, 1.0);

    // Distance to the middle of the nearest ring.
    float phase = fract((depth - uTime * travel) / gap);
    float off = abs(phase - 0.5) * gap;
    float width = min(thickness, gap) * 0.5;
    float blur = 0.6 + softness * gap * 0.35;
    float line = 1.0 - smoothstep(max(width - blur, 0.0), width + blur, off);

    // Rings appear and leave gradually at both ends of the band.
    float ends = smoothstep(0.0, 1.5, depth) * (1.0 - smoothstep(band - gap * 0.5, band, depth));
    float inward = clamp(depth / band, 0.0, 1.0);
    line *= ends * (1.0 - inward * fadeInward);

    if (sweep > 0.0) {
        float turn = uTime * sweepSpeed + 0.9;
        vec2 away = (p - uResolution * 0.5) / uResolution;
        float lit = 0.5 + 0.5 * dot(away / max(length(away), 0.001), vec2(cos(turn), sin(turn)));
        line *= mix(1.0, lit * lit, sweep);
    }

    vec3 ink = mix(outerColor, innerColor, inward);
    vec4 base = vec4(0.0);
    if (showLayer > 0.5) {
        base = texture2D(uLayer, p / uResolution);
    }
    float alpha = line + base.a * (1.0 - line);
    vec3 color = (ink * line + base.rgb * base.a * (1.0 - line)) / max(alpha, 0.0001);
    gl_FragColor = vec4(color, alpha);
}
