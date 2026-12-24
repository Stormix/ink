/**
 * @name Type scale
 * @description Sample lines at sizes that grow by a fixed ratio.
 * @size 640x520
 * @input sample: string = "Quick notes on type"
 * @input base: number(min=8, max=40) = 16
 * @input ratio: enum("1.125", "1.2", "1.25", "1.333", "1.5", "1.618") = "1.25"
 * @input steps: number(min=2, max=10) = 6
 * @input font: string = "Segoe UI"
 * @input color: color = #111827
 */
const { sample, base, ratio, steps, font, color } = ink.input;
let y = 24;

return Array.from({ length: Math.round(steps) }, (_, i) => Math.round(steps) - 2 - i).map((power) => {
  const size = Math.round(base * Number(ratio) ** power * 10) / 10;
  const height = Math.ceil(size * 1.4);
  const row = {
    kind: "group",
    name: `${size} px`,
    x: 24,
    y,
    width: ink.width - 48,
    height,
    children: [
      { kind: "text", name: "Size", text: String(size), x: 0, y: (height - 16) / 2, font_size: 11, fill: "#9CA3AF" },
      { kind: "text", name: "Sample", text: sample, x: 56, y: 0, font_size: size, font_family: font, fill: color },
    ],
  };
  y += height + 12;
  return row;
});
