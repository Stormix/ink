---
name: ink-diagram
description: Draw flowcharts, architecture, sequences, timelines and other diagrams as editable layers in Ink. Use when the user wants a system, process or relationship shown visually in an Ink document.
---

# Diagrams in Ink

A diagram answers one question. Write that question down first, and leave out everything that does not help answer it.

## Choose a form

| The reader asks | Draw |
| --- | --- |
| What happens next? | Flow, left to right or top to bottom |
| What talks to what? | Boxes in layers, with labelled arrows |
| Who does what, in which order? | Lanes, one per participant, time going down |
| When? | Timeline with a true scale |
| What contains what? | Nested frames |
| How do these compare? | Table or small charts. The `bar-chart` and `line-chart` presets help |
| How does a total split? | One divided bar, or the `donut-chart` preset for two to four parts |

More than about twelve boxes is usually two diagrams: an overview and a detail.

## Lay it out

- Put the most important path on one straight line. Branches leave it at right angles.
- Use one box size per role, one gap between boxes and one larger gap between groups.
- Give arrows a direction and label them with a verb when the meaning is not obvious.
- Use colour for one distinction only, and add a legend if it needs explaining.
- Labels are 12 px or larger. Keep them to a few words, and put longer notes beside the diagram.

## Build it

Compute positions rather than typing coordinates. Run a program with `execute`, giving the `document_id`, the `page_id`, a new `request_id` and a `label`. Commit it straight to the canvas, where the user can follow, then `capture` it and refine.

```js
const steps = ["Request", "Check", "Commit"];
const width = 160, height = 64, gap = 56;
const size = { width: 24 * 2 + steps.length * width + (steps.length - 1) * gap, height: 112 };
const { x, y } = Call("find_space", { page_id: ink.page, ...size }).bounds;
const root = Insert(ink.page, { kind: "frame", name: "Commit flow", x, y, ...size, fill: "#FFFFFF" });

steps.forEach((name, i) => {
  const x = 24 + i * (width + gap);
  Insert(root, {
    kind: "frame", name, x, y: 24, width, height, radius: 8, fill: "#EEF2FF",
    layout: { direction: "row", justify: "center", align: "center" },
    children: [{ kind: "text", name: "Label", text: name, font_size: 14, font_weight: 600, fill: "#312E81" }],
  });
  if (i) {
    const end = x - 6, start = x - gap + 6, y = 24 + height / 2;
    Insert(root, { kind: "path", name: `To ${name}`, path: `M${start} ${y}L${end} ${y}M${end - 7} ${y - 5}L${end} ${y}L${end - 7} ${y + 5}`, stroke: { color: "#4F46E5", width: 1.5 } });
  }
});
return { root, issues: Check(root) };
```

For a simple row or column of steps, use the `flowchart` preset instead of `source`, with `inputs` such as `{ "steps": "Request, Check, Commit", "direction": "across" }`. Place it with `at`.

With granular tools, call `find_space` first, use its `bounds.x` and `bounds.y` in place of the `Call` line, and send the program to `run_script`. It takes `preset`, `inputs` and `at` too.

Draw arrows after the boxes, name them after where they go, and keep the whole diagram in one frame so it moves and exports as a unit. Ink arrows are plain paths: they do not follow a box that moves, so redraw them when you change the layout.

## Check

Fix what `Check` reports, then `capture` the frame at the size it will be used. Every arrow should touch the right box, no line should cross a label, and someone who has not seen the system should be able to say what it shows. Check each claim against its source, such as the code, rather than memory.
