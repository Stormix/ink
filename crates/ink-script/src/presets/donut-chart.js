/**
 * @name Donut chart
 * @description Shares of a whole from a list of up to 10 values. Colors is optional, with one for each value.
 * @size 520x320
 * @input values: string = "Design 45, Code 30, Review 15, Other 10"
 * @input color: color = #2A9D8F
 * @input colors: string = ""
 * @input labelColor: color = #6B7280
 * @input hole: number(min=0, max=0.9, step=0.05) = 0.6
 * @input showLegend: boolean = true
 */
const { values, color, colors, labelColor, hole, showLegend } = ink.input;
const limit = 10;
const slices = values
  .split(/[,\n]/)
  .map((entry) => entry.trim())
  .filter(Boolean)
  .map((entry, i) => {
    // A hyphen inside a label, as in Q1-5, is not a minus sign.
    const match = /^(.*?)\s*((?:(?<!\S)-)?\d+(?:\.\d+)?)$/.exec(entry);
    if (!match) throw new Error(`“${entry}” needs a label and a number, such as Design 45`);
    const value = Number(match[2]);
    if (value < 0) throw new Error(`“${entry}” is negative. Use zero or more for each value`);
    return { label: match[1] || `Slice ${i + 1}`, value };
  });
if (!slices.length) throw new Error("Add at least one value");
if (slices.length > limit) {
  throw new Error(`A donut chart can have up to ${limit} values, not ${slices.length}. Combine the smallest into “Other”`);
}
const total = slices.reduce((sum, slice) => sum + slice.value, 0);
if (!total) throw new Error("The values add up to zero. Make at least one larger than zero");

const own = colors
  .split(/[\s,]+/)
  .filter(Boolean)
  .map((entry) => {
    if (!/^#?([\da-f]{3,4}|[\da-f]{6}|[\da-f]{8})$/i.test(entry)) {
      throw new Error(`“${entry}” in colors needs to be a color such as #2A9D8F`);
    }
    const digits = entry.replace("#", "");
    return `#${digits.length < 6 ? digits.replace(/./g, "$&$&") : digits}`;
  });
if (own.length && own.length < slices.length) {
  throw new Error(`Add a color for each of the ${slices.length} values, or leave colors empty. There are ${own.length}`);
}
const channels = [1, 3, 5].map((at) => parseInt(color.slice(at, at + 2), 16));
// Shades of a light color get darker, because lighter ones would all look white.
const end = channels[0] * 0.299 + channels[1] * 0.587 + channels[2] * 0.114 > 186 ? 0 : 255;
const shade = (i) => {
  const mix = (i / Math.max(slices.length - 1, 1)) * 0.7;
  const mixed = channels.map((value) => Math.round(value + (end - value) * mix).toString(16).padStart(2, "0"));
  return `#${mixed.join("")}${color.slice(7)}`;
};
const fill = (i) => own[i] ?? shade(i);

const padding = 24;
const room = showLegend ? ink.width / 2 - padding : ink.width - padding * 2;
const outer = Math.max(Math.min(ink.height - padding * 2, room) / 2, 1);
const inner = outer * hole;
const cx = showLegend ? padding + outer : ink.width / 2;
const cy = ink.height / 2;
const n = (value) => value.toFixed(3);
const at = (radius, turn) => {
  const angle = (turn - 0.25) * Math.PI * 2;
  return `${n(cx + Math.cos(angle) * radius)} ${n(cy + Math.sin(angle) * radius)}`;
};
const ring = (from, to) => {
  // Two arcs for each edge, because one arc can't draw a full circle.
  const middle = (from + to) / 2;
  const arc = (radius, sweep, turn) => `A${n(radius)} ${n(radius)} 0 0 ${sweep} ${at(radius, turn)}`;
  const edge = `M${at(outer, from)}${arc(outer, 1, middle)}${arc(outer, 1, to)}`;
  if (!inner) return `${edge}L${n(cx)} ${n(cy)}Z`;
  return `${edge}L${at(inner, to)}${arc(inner, 0, middle)}${arc(inner, 0, from)}Z`;
};

const layers = [];
let turn = 0;
for (const [i, { label, value }] of slices.entries()) {
  const next = turn + value / total;
  if (value) layers.push({ kind: "path", name: label, path: ring(turn, next), fill: fill(i) });
  turn = next;
}
if (showLegend) {
  const line = 18;
  const key = 10;
  const row = Math.min((ink.height - padding * 2) / slices.length, 28);
  const x = padding * 2 + outer * 2;
  const top = cy - (row * slices.length) / 2;
  const width = Math.max(ink.width - x - padding, 1);
  const text = Math.max(width - key * 2, 1);
  // Text can't cut itself off, and a second line would cover the next row. A letter is about 8 wide.
  const letters = Math.max(Math.floor(text / 8) - 6, 1);
  for (const [i, { label, value }] of slices.entries()) {
    const percent = (value / total) * 100;
    const share = value && percent < 1 ? "<1%" : `${Math.round(percent)}%`;
    const short = label.length > letters ? `${label.slice(0, letters).trim()}…` : label;
    layers.push({
      kind: "group",
      name: `${label} legend`,
      x,
      y: top + i * row,
      width,
      height: row,
      children: [
        { kind: "ellipse", name: "Key", x: 0, y: (row - key) / 2, width: key, height: key, fill: fill(i) },
        { kind: "text", name: "Label", text: `${short}  ${share}`, x: key * 2, y: (row - line) / 2, width: text, height: line, font_size: 14, fill: labelColor },
      ],
    });
  }
}
return layers;
