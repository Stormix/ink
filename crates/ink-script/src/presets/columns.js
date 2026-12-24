/**
 * @name Columns
 * @description Evenly spaced columns that fill the frame.
 * @size 480x320
 * @input columns: number(min=1, max=48) = 6
 * @input gap: number(min=0, max=200) = 16
 * @input margin: number(min=0, max=400) = 24
 * @input radius: number(min=0, max=200) = 6
 * @input color: color = #5B8DEF
 */
const { columns, gap, margin, radius, color } = ink.input;
const count = Math.round(columns);
const width = (ink.width - margin * 2 - gap * (count - 1)) / count;
if (width <= 0) throw new Error("The gaps and margins leave no room for columns");

return Array.from({ length: count }, (_, i) => ({
  kind: "rectangle",
  name: `Column ${i + 1}`,
  x: margin + i * (width + gap),
  y: margin,
  width,
  height: Math.max(ink.height - margin * 2, 1),
  radius,
  fill: color,
}));
