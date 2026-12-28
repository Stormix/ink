// Draws a badge that changes shape, a line that draws itself, a plane that follows it and a card
// that tilts. Run it in the Scripts panel or with ink-cli, then press Alt+P.
const keys = (from, to, easing = "ease_in_out") => [
  { at: 0, value: from, easing },
  { at: 1, value: to },
];
const track = (property, from, to, easing) => ({ property, keys: keys(from, to, easing) });
const loop = { repeat: "forever", direction: "alternate" };
const paint = (color) => ({ type: "solid", color });

const square = "M0 0L96 0L96 96L0 96Z";
const star = "M48 -6L62 34L102 48L62 62L48 102L34 62L-6 48L34 34Z";
const route = "M0 0C60 -110 150 -110 200 -40C250 30 340 30 400 -80";

const stage = Insert(ink.page, {
  kind: "frame",
  name: "Path and tilt",
  width: 640,
  height: 400,
  fill: paint("#F6F1E7"),
});

Insert(stage, [
  {
    kind: "path",
    name: "Badge",
    x: 48,
    y: 48,
    path: square,
    fill: paint("#E76F51"),
    design: { motion: { shape: { ms: 1400, ...loop, tracks: [track("path", square, star)] } } },
  },
  {
    kind: "path",
    name: "Route",
    x: 100,
    y: 300,
    path: route,
    fill: null,
    stroke: { color: "#264653", width: 3 },
    appearance: { stroke: { cap: "round" } },
    design: { motion: { draw: { ms: 2400, ...loop, tracks: [track("draw.end", 0, 1)] } } },
  },
  {
    kind: "path",
    name: "Plane",
    x: 86,
    y: 290,
    path: "M0 0L28 10L0 20L7 10Z",
    fill: paint("#2A9D8F"),
    design: {
      motion: {
        fly: { ms: 2400, ...loop, path: { d: route, turn: true }, tracks: [track("along", 0, 1)] },
      },
    },
  },
  {
    kind: "frame",
    name: "Card",
    x: 400,
    y: 40,
    width: 180,
    height: 112,
    radius: 14,
    clip: true,
    fill: paint("#264653"),
    shadow: { x: 0, y: 10, blur: 24, spread: 0, color: "#00000040" },
    children: [
      { kind: "ellipse", name: "Sun", x: 116, y: 20, width: 44, height: 44, fill: paint("#F4A261") },
      { kind: "rectangle", name: "Line", x: 20, y: 80, width: 90, height: 8, radius: 4, fill: paint("#E9C46A") },
    ],
    design: {
      motion: {
        tilt: {
          ms: 1800,
          ...loop,
          tracks: [
            track("tilt.y", -50, 50),
            track("tilt.x", 18, -18),
            { property: "tilt.distance", keys: keys(500, 500) },
          ],
        },
      },
    },
  },
]);
