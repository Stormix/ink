---
name: ink-handoff
description: Turn an Ink design into code or a precise specification. Use when the user wants a frame implemented, documented for developers, or compared with an existing implementation.
---

# Hand off an Ink design

## 1. Read the design

1. `get_state` with the `document_id` for the pages, components, variable names and the user's selection, which is on the participant with `human: true`. Agree on which frame to build. The user's selection is usually it.
2. Read the frame down to every leaf. Run this with `execute` and `dry_run: true`, which works with review permission too:

   ```js
   return {
     design: Call("inspect", { node_ids: ["frame-id"], depth: 12, expand_instances: true }),
     tokens: Call("export_css_variables"),
   };
   ```

   `inspect` leaves out default values. If the result is too long, `truncated` is true or a node has `omitted_children`, read one section at a time.
3. `capture` the frame at scale 2, or use `user_selection: true` if it is what the user has selected, and keep the picture for the final comparison.
4. Note the revision. If the design may have changed while you worked, `Call("get_changes", { since: revision })` lists what did.

If the harness has individual tools instead of `execute`, start with `list_documents` and `get_document`, and call `inspect`, `export_css_variables` and `get_changes` directly with the same arguments and the `document_id`.

## 2. Translate

Start from Ink's own code instead of writing the layout from the properties. In a program, this attaches the frame as HTML that is laid out like the design:

```js
return Call("export", { node_ids: ["frame-id"], format: "html", styles: "tailwind", fragment: true, layer_ids: true });
```

Use `styles: "css"` for a stylesheet with one class per layer. `export` is also an individual tool, with the `document_id`.

- Rows, columns, wrapping and grids are already flex and grid, with the gaps, padding, limits and spans. Variables are custom properties, themes are selectors such as `[data-mode="dark"]`, and each component is one class that its instances reuse. Hover and pressed variants are `:hover` and `:active`.
- `layer_ids` puts `data-ink-id` and `data-ink-name` on every element, so you can match the code to `inspect` and to later changes. Remove them from what you ship.
- Read `report` before you use the code. `absolute` lists the layers that kept a position of their own because Ink places them that way: decide for each whether the project wants a layout there. `guessed` lists elements chosen from a name or a size, such as `<button>` and heading levels: confirm or correct them. `pictures` lists layers that became an image, and `states_left_out` the variants you have to write yourself.
- The export does not know the project. Move its structure into the project's framework and components, replace its classes and custom properties with the project's tokens, and turn each entry of `report.components` into one component with props.
- Export again after the design changes and compare the two texts. The same design gives the same code, so the differences are the changes.

The table says what each property means, for the parts you write or adjust by hand.

| Ink | Code |
| --- | --- |
| `layout.direction` row or column | Flex row or column |
| `gap`, `padding`, `justify`, `align` | The same properties |
| `wrap`, `line_gap` | Flex wrap, and the gap between lines |
| Grid with `columns` or `min_column` | Equal columns. With `min_column`, use `auto-fill` and `minmax`, capped at `columns` when set |
| Grid with `layout.tracks` | Keep each `px` width and give flexible columns `minmax(0,Nfr)` in order. If weights total less than one, divide each by the total so the columns use all remaining space. For example, `[{ px: 240 }, { fr: 1 }]` gives `grid-cols-[240px_minmax(0,1fr)]` |
| `flow.column_span`, `flow.row_span` | The columns and rows an item spans |
| `flow.min_width`, `flow.max_width` and the heights | The same limits |
| `width_mode: fill` | Grow, or stretch across the other axis |
| `width_mode: fit` | Size to content |
| `width_mode: fixed` | A fixed size. Ask whether it should respond to the window |
| `direction: free` | Positioned children. Look for a layout that was meant before using coordinates |
| Component and instances | One component with props. Overrides show what the props are |
| Variables and themes | The project's tokens. Map names, do not paste values |
| `clip` | Hidden overflow |

Read the target project first. Use its framework, components, tokens and naming. Add a dependency only if the user agrees.

Export icons and artwork instead of redrawing them by hand. In a program, `Call("export_svg", { node_id })` returns the source of an icon, and `Call("export", { node_ids, format: "svg" })` attaches a file, which suits larger artwork. Both are also individual tools.

## 3. Fill the gaps

A static frame does not show everything. List what is missing and choose a sensible default, or ask when the answer changes the product:

- narrow and wide windows, long text, empty, loading and error states
- hover, focus, pressed and disabled
- what each control does, and its keyboard and screen reader behaviour. `design.interactions` says where a click leads when the design has a prototype

## 4. Check

Render the result at the frame's size and compare it with the capture. A frame with a row, column or grid follows the width of the page in the export, so also compare a narrow and a wide window with the frame at those widths. A `dry_run` can set the frame's `width` for that check without changing the design. Check sizes, spacing, type, colour and corner radius against the values from `inspect`, not by eye alone. Report any difference you left and why.

If the designer supplied a handoff folder, match its viewport, theme, scale and motion time. Compare the build offline with the frozen reference and settings.

```text
ink-cli -c ".compare --handoff handoff phone.png --out proof"
```

Check `status`, `metrics.inexact_pixels` and `metrics.ignored_pixels` in `proof/report.json`. Omit `--out proof` for a local check without saving pictures. A saved proof includes the entire original screenshot in `screenshot.bin`, even ignored areas. Keep it private unless the user asks you to share it. Ink checks the image against its current handoff when the designer opens the report.

For a live design, hold the app at a fixed time, save a PNG and compare it with the same moment of the design. Check `theme` and `at_ms` separately in the result. Use the shell command if you have one, or the tool with a file from the folder the user shared.

```text
ink-cli Design.ink -c ".compare phone.png frame-id --at 1500 --out proof"
```

```js
return Call("compare_screenshot", { node_id: "frame-id", file: "phone.png", at_ms: 1500 });
```

Fix `size_mismatch` first by matching the frame to the app's viewport. For part of a larger screenshot, pass `scale`, `left` and `top`. Then work through `regions`, largest first. Check two or three other times when the frame moves. Text and curves rarely match exactly across renderers, so state the `tolerance` you accepted. Leave out phone chrome with `ignore`, never a real difference. `pictures: true` sends the screenshot to your model, so ask for it only when the numbers are not enough.

## Writing a specification instead

Give the frame, page and revision, then: purpose, layout with sizing rules, type styles, colours by variable name, components with their props, states, behaviour, and open questions. Leave out properties that have their default value.
