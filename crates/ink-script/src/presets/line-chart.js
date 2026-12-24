/**
 * @name Line chart
 * @description A line with an optional filled area, from a list of numbers.
 * @size 520x280
 * @input values: string = "8, 14, 11, 19, 17, 26, 24, 31"
 * @input color: color = #7C5CFC
 * @input thickness: number(min=1, max=24, step=0.5) = 3
 * @input smooth: boolean = true
 * @input area: boolean = true
 * @input points: boolean = true
 */
const { values, color, thickness, smooth, area, points } = ink.input;
const data = values.split(/[\s,]+/).filter(Boolean).map(Number);
if (data.length < 2 || data.some(Number.isNaN)) throw new Error("Write at least two numbers separated by commas");

const padding = 24;
const low = Math.min(...data);
const span = Math.max(...data) - low || 1;
const at = data.map((value, i) => ({
  x: padding + (i / (data.length - 1)) * (ink.width - padding * 2),
  y: ink.height - padding - ((value - low) / span) * (ink.height - padding * 2),
}));
const n = (value) => value.toFixed(2);
let line = `M${n(at[0].x)} ${n(at[0].y)}`;
for (let i = 1; i < at.length; i++) {
  const from = at[i - 1];
  const to = at[i];
  const middle = (from.x + to.x) / 2;
  line += smooth
    ? `C${n(middle)} ${n(from.y)} ${n(middle)} ${n(to.y)} ${n(to.x)} ${n(to.y)}`
    : `L${n(to.x)} ${n(to.y)}`;
}

const layers = [];
if (area) {
  const base = n(ink.height - padding);
  layers.push({
    kind: "path",
    name: "Area",
    path: `${line}L${n(at.at(-1).x)} ${base}L${n(at[0].x)} ${base}Z`,
    fill: {
      type: "linear",
      angle: 90,
      stops: [
        { offset: 0, color: `${color.slice(0, 7)}55` },
        { offset: 1, color: `${color.slice(0, 7)}00` },
      ],
    },
  });
}
layers.push({ kind: "path", name: "Line", path: line, stroke: { color, width: thickness } });
if (points) {
  const size = thickness * 3;
  for (const [i, point] of at.entries()) {
    layers.push({
      kind: "ellipse",
      name: `Point ${i + 1}`,
      x: point.x - size / 2,
      y: point.y - size / 2,
      width: size,
      height: size,
      fill: "#FFFFFF",
      stroke: { color, width: thickness },
    });
  }
}
return layers;
