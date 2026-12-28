precision highp float;

uniform vec2 uResolution;
uniform float uTime;
uniform sampler2D uLayer;
uniform sampler2D uBackdrop;

/**
 * @label Center
 * @default 0.5, 0.5
 */
uniform vec2 center;
/**
 * @label Ring spacing
 * @default 40
 * @min 8
 * @max 200
 * @step 1
 */
uniform float spacing;
/**
 * @label Strength
 * @default 5
 * @min 0
 * @max 40
 * @step 0.5
 */
uniform float strength;
/**
 * @label Speed
 * @default 0.6
 * @min -3
 * @max 3
 */
uniform float speed;
/**
 * @label Fade
 * @default 0.4
 * @min 0
 * @max 1
 */
uniform float fade;
/**
 * @label Light
 * @default 0.3
 * @min 0
 * @max 1
 */
uniform float light;

// Layer over backdrop, premultiplied.
vec4 scene(vec2 p) {
    vec2 uv = p / uResolution;
    vec4 top = texture2D(uLayer, uv);
    vec4 back = texture2D(uBackdrop, uv);
    return vec4(top.rgb * top.a, top.a) + vec4(back.rgb * back.a, back.a) * (1.0 - top.a);
}

void main() {
    vec2 p = gl_FragCoord.xy;
    vec2 q = p - center * uResolution;
    float far = length(q);
    vec2 outward = q / max(far, 0.001);

    float phase = (far / spacing - uTime * speed) * 6.2831853;
    float decay = exp(-far * fade * 6.0 / length(uResolution));
    float slope = cos(phase) * decay * smoothstep(0.0, spacing * 0.5, far);

    // Settle at the box edge, where there is nothing beyond to read.
    vec2 gap = min(p, uResolution - p);
    float room = clamp(min(gap.x, gap.y) / (strength * 2.0 + 1.0), 0.0, 1.0);
    vec4 color = scene(p - outward * slope * strength * room);

    float lit = slope * dot(outward, vec2(-0.5, 0.8660254)) * light;
    float crest = max(slope, 0.0) * light * 0.25;
    color = mix(color, vec4(0.0, 0.0, 0.0, 1.0), max(-lit, 0.0) * 0.5);
    color = mix(color, vec4(1.0), min(max(lit, 0.0) + crest, 1.0));
    gl_FragColor = vec4(color.rgb / max(color.a, 0.0001), color.a);
}
