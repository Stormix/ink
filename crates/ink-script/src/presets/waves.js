/**
 * @name Waves
 * @description Layered waves rising from the bottom edge.
 * @size 640x360
 * @input layers: number(min=1, max=12) = 4
 * @input height: number(min=0, max=200) = 28
 * @input waves: number(min=0.5, max=8, step=0.5) = 1.5
 * @input seed: number(min=1, max=9999) = 7
 * @input color: color = #1D4ED8
 */
const { layers, height, waves, seed, color } = ink.input;
const random = Random(seed);
const count = Math.round(layers);
const steps = Math.max(Math.ceil(waves * 12), 12);

return Array.from({ length: count }, (_, i) => {
  const base = ink.height * (0.35 + (0.55 * i) / count);
  const shift = random() * Math.PI * 2;
  const swell = height * (0.6 + random() * 0.8);
  let path = `M0 ${ink.height}`;
  for (let step = 0; step <= steps; step++) {
    const along = step / steps;
    const y = base + Math.sin(along * waves * Math.PI * 2 + shift) * swell;
    path += `L${(along * ink.width).toFixed(2)} ${y.toFixed(2)}`;
  }
  return {
    kind: "path",
    name: `Wave ${i + 1}`,
    path: `${path}L${ink.width} ${ink.height}Z`,
    opacity: (i + 1) / count,
    fill: color,
  };
});
