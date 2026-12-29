# Layout in Ink

## Free, row, column or grid

Ask what should happen when the text gets longer.

| Answer | Use |
| --- | --- |
| The neighbours should move | `layout` with `direction: "row"` or `"column"` |
| Columns should line up across rows | `layout` with `direction: "grid"` |
| Nothing, the position is the design: a poster, an illustration, a map | A free frame with `x` and `y` |
| One layer sits on top of the flow: a badge, a close button | A row or column, with `flow: { absolute: true }` on that layer |

Nest them. A typical screen is a column of sections, and each section is a row or column. One frame per relationship is enough: if a frame has one child and no fill, padding or name worth having, leave it out.

In a row, column or grid, `x` and `y` of the children have no effect. Order comes from the layer order, so use `Move` or `Reorder`.

## Sizing

Each layer has a `width_mode` and a `height_mode`.

| Mode | Meaning | Typical use |
| --- | --- | --- |
| `fixed` | Uses `width` or `height`. The default for everything but new text | Screens, icons, avatars, a sidebar |
| `fit` | Hugs the content | Buttons, tags, the height of cards and lists |
| `fill` | Takes the space the parent has left. In a free frame, reaches its far edge | Text columns, cards in a list, a search field |

Rules that explain most surprises:

- **Fill needs a parent with a size.** Along a `fit` row there is no space left to take, so the child keeps its own width. Give the parent `fixed` or `fill`, all the way up to the screen.
- **Fixed and fit children do not shrink.** When a row is too narrow, only its `fill` children give way. Every row that must adapt needs one, or `wrap: true`.
- **`fit` text stays on one line** unless it has a `flow.max_width`. For text that should wrap, set `width_mode: "fill"`, or a fixed width, and keep `height_mode: "fit"`.
- **There is no stretch alignment.** Set `width_mode: "fill"` on each child of a column to make them equally wide.
- **A size without its mode may do nothing.** To give a `fit` layer a set width, send `{ width: 240, width_mode: "fixed" }`.
- **`layout` is replaced whole.** Change one part with `Update(id, n => ({ layout: { ...n.layout, gap: 12 } }))`.
- **Hidden layers leave the flow,** so the rest closes up.

## Limits, wrapping and grids

- **Limits** hold in every mode: `flow: { min_width, max_width, min_height, max_height }`. Use a `max_width` for readable text and a `min_width` for cards. `null` removes one.
- **`wrap: true`** puts what does not fit in a row on another line, `line_gap` apart. The row needs a width: `fixed`, `fill`, or `fit` with a `flow.max_width`. A `fill` child only moves to another line if it has a `flow.min_width`.
- **A grid** fills cells in layer order. Give children `width_mode: "fill"` to fill their cells. `flow: { column_span: 2 }` makes a layer cover two columns, and `row_span` works across rows.
- For equal columns, set `columns: 3`. Add `min_column: 240` to fit fewer columns on narrow screens. Leave out `columns` for as many as fit.
- For a fixed sidebar and flexible content, use `tracks: [{ px: 240 }, { fr: 1 }]` with `direction: "grid"`. Give 1 to 100 tracks. Fixed widths can be zero. Positive `fr` weights divide the width left after padding, gaps and fixed columns. Clear `columns` and `min_column` when switching to tracks.

Use wrapping for tags and buttons of different lengths, and a grid when columns should line up.

```js
const cards = Find({ name: "Card" }, "gallery").map(n => n.id);
Update("gallery", n => ({ layout: { ...n.layout, direction: "grid", tracks: null, columns: 3, min_column: 240, gap: 16 } }));
Update(cards, { width_mode: "fill" });
```

## Example: a departure row

The destination can be long, the time never is.

```js
const spot = Call("find_space", { page_id: ink.page, width: 342, height: 72 }).bounds;
const row = Insert(ink.page, {
  kind: "frame", name: "Departure", x: spot.x, y: spot.y, width: 342, height_mode: "fit", fill: "#FFFFFF",
  layout: { direction: "row", gap: 16, padding: [12, 16, 12, 16], align: "center" },
  children: [
    {
      kind: "frame", name: "Route", width_mode: "fill", height_mode: "fit", layout: { direction: "column", gap: 2 },
      children: [
        { kind: "text", name: "Destination", text: "Saltholm North", width_mode: "fill", font_weight: 600, fill: "#14213D" },
        { kind: "text", name: "Note", text: "Bikes on the lower deck", width_mode: "fill", font_size: 13, fill: "#52607A" },
      ],
    },
    { kind: "text", name: "Time", text: "07:40", font_size: 20, font_weight: 600, fill: "#14213D" },
  ],
});
return { row, issues: Check(row) };
```

The row has a width, so Route can fill what Time leaves. The heights fit, so a second line of text makes the row taller instead of being cut off.

## Spacing

- Choose a step of 4 or 8 and stay on it. Use the document's spacing variables if it has them.
- Put things that belong together closer than things that do not: 2 to 4 between a label and its hint, 12 to 16 inside a card, 24 to 40 between sections.
- Let `gap` and `padding` make the space. Do not use empty rectangles.
- Use `justify: "space_between"` for two ends of a bar. For a list, use `gap`, so that the distance does not depend on the frame's height.

## Clipped and overflowing text

`Check(id)` lists the problems inside a layer. `layout_issues` in the result has only those that your edit caused.

| `kind` | Meaning | Usual fix |
| --- | --- | --- |
| `text_overflow` | The text needs more room than its own box | `height_mode: "fit"`. If one word is too wide, more width or a smaller size |
| `clipped` | The frame in `by` cuts part of the layer off | Look for a fixed height between the text and `by`, and make it `fit` |
| `hidden` | Nothing of the layer shows | It is outside `by`. Check its position, or whether the content above grew |
| `overflow` | The layer sticks out of a frame that does not clip. `past` says how far: top, right, bottom, left | On the right, give the row a `fill` child. At the bottom, let the frame fit |

Turning `clip` off changes the report from `clipped` to `overflow` and fixes nothing. Content that scrolls in the real product is a good reason for a clipped list: say so in the layer's name, such as "Departures (scrolls)".

`Check` compares boxes. It does not see overlapping siblings, low contrast or a poor line break, so `capture` as well. With `layout_issues: true`, `capture` returns the same kinds of problem for what it draws, and `edges` names each crossed side with its distance, such as `{ "right": 24 }`.

## Check a second width

Use `capture` with `node_id: "departures"` and `responsive: { widths: [320, 768], themes: [{ mode: "light" }, { mode: "dark" }] }`. Use the document's own axes and values, or `themes: [{}]` for its current theme. Read each image's `findings`, check `overrides` for layers that keep their own theme and retry any `skipped` combinations in smaller batches. This works with review access.

To try longer text as well, use `dry_run: true` and `preview: { "node_id": "departures" }`. Leave the snippet uncommitted.

```js
Update("departures", { width: 320, width_mode: "fixed" });
for (const text of Find({ name: "Destination" }, "departures")) Update(text.id, { text: "Saltholm North via Little Heron Island" });
return { issues: Check("departures") };
```

Use 320 for a phone design. For the web, use the narrowest width at which the arrangement should hold. The layout passes when nothing is reported, no word stands alone on a line where it looks wrong, and the first thing you notice is still the right one.

A grid with `min_column` goes from two columns to one by itself. If the design needs another arrangement at that width, make a second frame. See `screens.md`.
