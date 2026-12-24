/**
 * @name Dot grid
 * @description Dots on a regular grid that can grow from one corner to the other.
 * @size 400x400
 * @input spacing: number(min=8, max=200) = 28
 * @input smallest: number(min=0, max=100) = 3
 * @input largest: number(min=1, max=100) = 14
 * @input direction: enum("diagonal", "across", "down", "from center") = "diagonal"
 * @input color: color = #E76F51
 */
const { spacing, smallest, largest, direction, color } = ink.input;
const columns = Math.floor(ink.width / spacing);
const rows = Math.floor(ink.height / spacing);
if (columns * rows > 1900) throw new Error("That makes too many dots. Increase the spacing");
const left = (ink.width - (columns - 1) * spacing) / 2;
const top = (ink.height - (rows - 1) * spacing) / 2;

const dots = [];
for (let row = 0; row < rows; row++) {
  for (let column = 0; column < columns; column++) {
    const u = columns > 1 ? column / (columns - 1) : 0;
    const v = rows > 1 ? row / (rows - 1) : 0;
    const amount = {
      diagonal: (u + v) / 2,
      across: u,
      down: v,
      "from center": 1 - Math.min(Math.hypot(u - 0.5, v - 0.5) * 2, 1),
    }[direction];
    const size = smallest + (largest - smallest) * amount;
    if (size <= 0) continue;
    dots.push({
      kind: "ellipse",
      name: `Dot ${row + 1}.${column + 1}`,
      x: left + column * spacing - size / 2,
      y: top + row * spacing - size / 2,
      width: size,
      height: size,
      fill: color,
    });
  }
}
return dots;
