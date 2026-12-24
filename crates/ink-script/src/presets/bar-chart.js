/**
 * @name Bar chart
 * @description Labelled bars from a list of values.
 * @size 520x320
 * @input values: string = "Mon 12, Tue 18, Wed 9, Thu 24, Fri 16"
 * @input color: color = #2A9D8F
 * @input labelColor: color = #6B7280
 * @input radius: number(min=0, max=60) = 6
 * @input gap: number(min=0, max=0.9, step=0.05) = 0.3
 * @input showValues: boolean = true
 */
const { values, color, labelColor, radius, gap, showValues } = ink.input;
const bars = values
  .split(/[,\n]/)
  .map((entry) => entry.trim())
  .filter(Boolean)
  .map((entry) => {
    const match = /^(.*?)\s*(\d+(?:\.\d+)?)$/.exec(entry);
    if (!match) throw new Error(`“${entry}” needs a label and a number, such as Mon 12`);
    return { label: match[1], value: Number(match[2]) };
  });
if (!bars.length) throw new Error("Add at least one value");

const padding = 24;
const line = 16;
const top = padding + (showValues ? line + 4 : 0);
const bottom = ink.height - padding - line - 8;
const slot = (ink.width - padding * 2) / bars.length;
const width = slot * (1 - gap);
const peak = Math.max(...bars.map((bar) => bar.value), 1);
const label = (name, text, x, y) => ({
  kind: "text",
  name,
  text,
  x,
  y,
  width: slot,
  height: line,
  font_size: 12,
  fill: labelColor,
});

return bars.map((bar, i) => {
  const height = Math.max((bar.value / peak) * (bottom - top), 1);
  const inset = (slot - width) / 2;
  return {
    kind: "group",
    name: bar.label || `Bar ${i + 1}`,
    x: padding + i * slot,
    y: 0,
    width: slot,
    height: ink.height,
    children: [
      { kind: "rectangle", name: "Bar", x: inset, y: bottom - height, width, height, radius: Math.min(radius, width / 2, height / 2), fill: color },
      ...(showValues ? [label("Value", String(bar.value), inset, bottom - height - line - 4)] : []),
      ...(bar.label ? [label("Label", bar.label, inset, bottom + 8)] : []),
    ],
  };
});
