# Layout

A frame or group places its children freely, in a row, in a column or in a grid. Ink works out every box in [`ink-scene`](../crates/ink-scene/src/layout.rs), so the canvas, captures, prototypes and exports agree.

These are ordinary layer properties. `layout` belongs to the frame and is replaced whole. `flow` belongs to each layer, and an update changes only the keys you give.

## Sizes

`width_mode` and `height_mode` are `fixed`, `fit` or `fill`. A layer that fills a free frame reaches its far edge.

Limits hold in every mode and every kind of parent.

| Property | Meaning |
| --- | --- |
| `flow.min_width`, `flow.min_height` | The smallest size. It wins if it is larger than the largest one |
| `flow.max_width`, `flow.max_height` | The largest size |

Each is `null` by default, for no limit.

- Fitted text wraps at its largest width.
- A fitted row, column or grid that reaches a limit counts as having that size. Its layers can fill it and wrap in it.
- An instance has its own limits. A new instance starts with those of its component.

## Rows and columns

| Property | Meaning |
| --- | --- |
| `layout.direction` | `row` or `column` |
| `layout.gap` | Space between layers |
| `layout.wrap` | Puts what does not fit on another line. Off by default |
| `layout.line_gap` | Space between lines. `null` uses `gap` |
| `layout.justify` | Where layers go along each line |
| `layout.align` | Where layers go across their line, and where the lines go in the frame. `space_between` and `space_around` spread the lines |

A row wraps when it has a width: `fixed`, `fill`, or `fit` with a largest width that it reaches. Any other fitted row stays on one line. Columns follow the same rule with their height.

A filling layer has no width of its own, so it only moves to another line if it has a smallest width. The layers on each line share what is left. This makes cards that are at least 240 wide:

```json
{ "layout": { "direction": "row", "wrap": true, "gap": 16 } }
{ "width_mode": "fill", "flow": { "min_width": 240 } }
```

Layers that fill the height of a wrapping row fill their line. If the row has a set height, its lines share what is left. If it fits its content, these layers count with their own height.

## Grids

| Property | Meaning |
| --- | --- |
| `layout.direction` | `grid` |
| `layout.columns` | Number of columns, from 1 to 100. `null` means one, or as many as fit with `min_column` |
| `layout.tracks` | 1 to 100 custom widths. Each entry is a pixel length or a fractional weight. Leave out `columns` and `min_column` |
| `layout.min_column` | Uses as many columns as fit at this width or wider, up to `columns` |
| `layout.gap`, `layout.line_gap` | Space between columns, and between rows |
| `layout.justify`, `layout.align` | Where a layer goes in its cell, across and down. The spaced values act like `start` |
| `flow.column_span`, `flow.row_span` | Columns and rows a layer covers, from 1 to 100. The default is 1 |

Choose **Equal** for a fixed number of equal columns, **Auto-fit** for as many as fit, or **Custom** to set each width. Layers take the next free cells in layer order, from left to right and top to bottom. A layer that needs more columns than are left starts on the next row, and later layers do not go back to fill the hole. A span wider than the grid covers all of it.

Rows are as tall as their content. When the grid has a set height, rows with a layer that fills down share what is left. When an equal grid fits its contents, the widest layer determines the column width.

```json
{ "layout": { "direction": "grid", "columns": 3, "min_column": 240, "gap": 16 } }
```

This grid has three columns, then two, then one as its frame gets narrower.

For a fixed sidebar, choose **Custom** and enter `240px 1fr` in **Widths**. The equivalent layout is

```json
{ "layout": { "direction": "grid", "tracks": [{ "px": 240 }, { "fr": 1 }] } }
```

With 480 px available after padding and gaps, each column gets 240 px. Widen the grid to 800 px of available space and the sidebar stays at 240 px while the other column grows to 560 px. If the sidebar no longer fits, the flexible column shrinks to zero and Ink reports the overflow.

Pixel widths can be zero. Positive `fr` weights share the remaining space in proportion to their values. Both have a limit of 10,000,000. A fitted grid uses the space its layers need, including layers that span columns. Scaling changes pixel widths and leaves weights alone.

## Outside the layout

A layer with `flow.absolute` keeps its own position and takes no space or cell. Hidden layers take none either. With `flow.include_stroke`, the frame makes room for its own inside stroke and for strokes painted outside its layers.

## Variables

Number variables can drive `layout.gap`, `layout.line_gap`, `layout.min_column`, `layout.padding` and the four limits.

## Older files

Ink saves files with custom columns in format v2. Earlier versions of Ink cannot open them. For an existing v1 file, choose **Save as v2** to upgrade it or **Save as…** to keep the original. Autosave waits for your choice while Ink keeps a recovery copy. Agents cannot approve the upgrade.

Designs without custom columns still save as v1. To make a v1 copy, change each custom grid to **Equal** or **Auto-fit**, then choose **Save as…**.

## Pen and Figma

Ink's Pen importer reads rows, columns and free frames. On export, wrapping rows and grids become free frames with every layer in the place Ink gave it. Layers with limits keep the size they have. The export report lists both. An instance that is larger or smaller than its component keeps the component's positions in a wrapping row or grid, unless it overrides those layers.

Figma import still keeps only the positions of wrapping rows and grids, and leaves out smallest and largest sizes.
