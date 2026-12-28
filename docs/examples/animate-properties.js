// Draws a card that animates its gradient, corners, size, stroke, shadow, blur, colour
// adjustments and a shader setting. Run it in the Scripts panel or with ink-cli, then press Alt+P.
const code = `/** @label Glow @default 0.2 @min 0 @max 1 */
uniform float glow;
/** @label Tint @default #7CB7FF */
uniform vec3 tint;
void mainImage(out vec4 color, in vec2 point) {
    vec2 uv = point / iResolution.xy;
    color = vec4(tint, glow * (1.0 - length(uv - 0.5)));
}`;

const keys = (from, to, easing = "ease_in_out") => [
  { at: 0, value: from, easing },
  { at: 1, value: to },
];
const track = (property, from, to, easing) => ({ property, keys: keys(from, to, easing) });
const spring = { spring: { stiffness: 180, damping: 14 } };
const loop = { repeat: "forever", direction: "alternate" };

Insert(ink.page, {
  kind: "rectangle",
  name: "Animated card",
  width: 240,
  height: 160,
  radius: 16,
  fill: {
    type: "linear",
    angle: 45,
    stops: [
      { offset: 0, color: "#264653" },
      { offset: 1, color: "#2A9D8F" },
    ],
  },
  stroke: { color: "#F4D35E", width: 2 },
  shadow: { x: 0, y: 4, blur: 12, spread: 0, color: "#00000040" },
  appearance: {
    fills: [
      {
        source: {
          type: "shader",
          shader: { pen: { type: "shader", code, uniforms: { glow: 0.2, tint: "#7CB7FF" } } },
        },
      },
    ],
    stroke: { dashes: [12, 8] },
    effects: [{ kind: { type: "layer_blur", radius: 0 } }],
  },
  design: {
    motion: {
      shape: {
        ms: 1600,
        ...loop,
        tracks: [
          track("width", 240, 300, spring),
          track("radius", 16, 48),
          track("stroke.width", 2, 6),
          track("shadow.y", 4, 18),
          track("shadow.blur", 12, 36),
        ],
      },
      color: {
        ms: 2400,
        ...loop,
        tracks: [
          track("fill.stops.0.color", "#264653", "#E76F51"),
          track("fill.stops.1.offset", 1, 0.6),
          track("appearance.adjust.saturation", 0, 0.4),
          track("appearance.fills.0.source.shader.pen.uniforms.glow", 0.2, 0.9),
          track("appearance.fills.0.source.shader.pen.uniforms.tint", "#7CB7FF", "#FFD166"),
        ],
      },
      dashes: {
        ms: 1000,
        repeat: "forever",
        tracks: [track("appearance.stroke.dash_offset", 0, 20, "linear")],
      },
      focus: {
        ms: 600,
        tracks: [track("appearance.effects.0.kind.radius", 12, 0, "ease_out")],
      },
    },
  },
});
