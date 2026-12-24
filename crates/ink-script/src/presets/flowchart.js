/**
 * @name Flow
 * @description Boxes joined by arrows, one step per line.
 * @size 760x160
 * @input steps: string = "Sketch, Review, Refine, Publish"
 * @input direction: enum("across", "down") = "across"
 * @input gap: number(min=20, max=200) = 48
 * @input color: color = #EEF2FF
 * @input lineColor: color = #4F46E5
 */
const { steps, direction, gap, color, lineColor } = ink.input;
const names = steps.split(/[,\n]/).map((name) => name.trim()).filter(Boolean);
if (!names.length) throw new Error("Add at least one step");

const across = direction === "across";
const padding = 24;
const room = (across ? ink.width : ink.height) - padding * 2 - gap * (names.length - 1);
const length = room / names.length;
if (length < 24) throw new Error("The steps do not fit. Make the frame larger or the gap smaller");
const thick = (across ? ink.height : ink.width) - padding * 2;

return names.flatMap((name, i) => {
  const along = padding + i * (length + gap);
  const box = {
    kind: "frame",
    name,
    x: across ? along : padding,
    y: across ? padding : along,
    width: across ? length : thick,
    height: across ? thick : length,
    radius: 10,
    fill: color,
    stroke: { color: lineColor, width: 1.5 },
    layout: { direction: "row", justify: "center", align: "center", padding: [8, 8, 8, 8] },
    children: [{ kind: "text", name: "Label", text: name, font_size: 14, font_weight: 600, fill: lineColor }],
  };
  if (i === names.length - 1) return [box];
  const from = along + length + 6;
  const to = along + length + gap - 6;
  const middle = padding + thick / 2;
  const head = Math.min(8, gap / 4);
  const arrow = across
    ? `M${from} ${middle}L${to} ${middle}M${to - head} ${middle - head}L${to} ${middle}L${to - head} ${middle + head}`
    : `M${middle} ${from}L${middle} ${to}M${middle - head} ${to - head}L${middle} ${to}L${middle + head} ${to - head}`;
  return [box, { kind: "path", name: `Arrow ${i + 1}`, path: arrow, stroke: { color: lineColor, width: 1.5 } }];
});
