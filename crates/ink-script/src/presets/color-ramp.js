/**
 * @name Color ramp
 * @description Steps from light to dark around one color, with their hex values.
 * @size 720x140
 * @input color: color = #3B82F6
 * @input steps: number(min=3, max=16) = 9
 * @input lightest: number(min=50, max=99) = 96
 * @input darkest: number(min=2, max=49) = 16
 * @input labels: boolean = true
 */
const { color, steps, lightest, darkest, labels } = ink.input;
const [r, g, b] = [1, 3, 5].map((at) => parseInt(color.slice(at, at + 2), 16) / 255);
const high = Math.max(r, g, b);
const low = Math.min(r, g, b);
const spread = high - low;
const lightness = (high + low) / 2;
const saturation = spread ? spread / (1 - Math.abs(2 * lightness - 1)) : 0;
const hue = !spread
  ? 0
  : 60 * (high === r ? ((g - b) / spread + 6) % 6 : high === g ? (b - r) / spread + 2 : (r - g) / spread + 4);
const hex = (light) => {
  const reach = saturation * Math.min(light, 1 - light);
  const channel = (offset) => {
    const k = (offset + hue / 30) % 12;
    const value = light - reach * Math.max(-1, Math.min(k - 3, 9 - k, 1));
    return Math.round(value * 255).toString(16).padStart(2, "0");
  };
  return `#${channel(0)}${channel(8)}${channel(4)}`.toUpperCase();
};

const count = Math.round(steps);
const width = ink.width / count;
return Array.from({ length: count }, (_, i) => {
  const light = (lightest + ((darkest - lightest) * i) / (count - 1)) / 100;
  const value = hex(light);
  return {
    kind: "frame",
    name: value,
    x: i * width,
    y: 0,
    width,
    height: ink.height,
    fill: value,
    children: labels
      ? [{ kind: "text", name: "Hex", text: value, x: 8, y: ink.height - 24, font_size: 11, fill: light > 0.55 ? "#111827" : "#FFFFFF" }]
      : [],
  };
});
