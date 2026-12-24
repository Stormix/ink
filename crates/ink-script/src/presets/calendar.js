/**
 * @name Calendar month
 * @description A month laid out in weeks.
 * @size 420x380
 * @input year: number(min=1900, max=2200) = 2027
 * @input month: number(min=1, max=12) = 1
 * @input weekStart: enum("Monday", "Sunday") = "Monday"
 * @input highlight: number(min=0, max=31) = 0
 * @input accent: color = #E11D48
 * @input color: color = #1F2937
 */
const { year, month, weekStart, highlight, accent, color } = ink.input;
const names = ["January", "February", "March", "April", "May", "June", "July", "August", "September", "October", "November", "December"];
const letters = weekStart === "Monday" ? ["M", "T", "W", "T", "F", "S", "S"] : ["S", "M", "T", "W", "T", "F", "S"];
const first = new Date(Date.UTC(year, month - 1, 1)).getUTCDay();
const lead = weekStart === "Monday" ? (first + 6) % 7 : first;
const days = new Date(Date.UTC(year, month, 0)).getUTCDate();
const padding = 24;
const cell = (ink.width - padding * 2) / 7;
const top = 100;
const row = (ink.height - top - padding) / 6;

const centered = (name, text, x, y, fill, weight) => ({
  kind: "frame",
  name,
  x,
  y,
  width: cell,
  height: row,
  layout: { direction: "row", justify: "center", align: "center" },
  children: [{ kind: "text", name: "Label", text, font_size: 13, font_weight: weight, fill }],
});

const layers = [
  { kind: "text", name: "Month", text: `${names[month - 1]} ${year}`, x: padding, y: padding, font_size: 20, font_weight: 600, fill: color },
  ...letters.map((letter, i) => centered(`Weekday ${i + 1}`, letter, padding + i * cell, top - row, "#9CA3AF", 600)),
];
for (let day = 1; day <= days; day++) {
  const at = lead + day - 1;
  const x = padding + (at % 7) * cell;
  const y = top + Math.floor(at / 7) * row;
  if (day === highlight) {
    const size = Math.min(cell, row) * 0.8;
    layers.push({ kind: "ellipse", name: "Highlight", x: x + (cell - size) / 2, y: y + (row - size) / 2, width: size, height: size, fill: accent });
  }
  layers.push(centered(`Day ${day}`, String(day), x, y, day === highlight ? "#FFFFFF" : color, day === highlight ? 600 : 400));
}
return layers;
