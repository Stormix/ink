/**
 * @name Radial burst
 * @description Rays around a center, alternating between two lengths.
 * @size 400x400
 * @input rays: number(min=3, max=180) = 36
 * @input inner: number(min=0, max=0.95, step=0.05) = 0.35
 * @input shorter: number(min=0.1, max=1, step=0.05) = 0.7
 * @input thickness: number(min=0.5, max=40, step=0.5) = 5
 * @input color: color = #F4A261
 */
const { rays, inner, shorter, thickness, color } = ink.input;
const count = Math.round(rays);
const reach = Math.min(ink.width, ink.height) / 2 - thickness;
const from = reach * inner;

return Array.from({ length: count }, (_, i) => {
  const length = Math.max((i % 2 ? shorter : 1) * reach - from, 1);
  const angle = (i / count) * 360;
  const turn = (angle * Math.PI) / 180;
  const middle = from + length / 2;
  return {
    kind: "rectangle",
    name: `Ray ${i + 1}`,
    x: ink.width / 2 + Math.sin(turn) * middle - thickness / 2,
    y: ink.height / 2 - Math.cos(turn) * middle - length / 2,
    width: thickness,
    height: length,
    radius: thickness / 2,
    rotation: angle,
    fill: color,
  };
});
