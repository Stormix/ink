# Find a layer in a screenshot

If three buttons have the same name, ask for a numbered capture of their frame. This works with Review access in [Code Mode](code-mode.md) and with the [granular tools](agents.md).

```json
{
  "document_id": "board",
  "node_id": "toolbar",
  "numbered": true,
  "scale": 2,
  "at_ms": [0, 500]
}
```

For each moment, Ink sends the clean PNG first and a numbered copy second. Both moments use the same crop. Each entry in `captures` has its own `capture_id`, page, revision, `bounds` in design units, scale, time and `legend`. A single layer at one moment returns those fields directly. Without `numbered`, you get only the clean image.

Match the number on the middle button to `legend[].number`. The entry gives its layer ID, name, kind and clipped bounds in image pixels measured from the top left. The label can sit outside those bounds. Follow its line to the layer.

## Pick through a stack

If the label covers another layer, pick a point on the clean image. Use the same connection and replace `CAPTURE_ID` with the ID of that image.

```json
{
  "document_id": "board",
  "query": { "kind": "pick", "capture_id": "CAPTURE_ID", "x": 112, "y": 24 }
}
```

Ink maps the pixel through the recorded crop and scale. `hits` lists up to 100 layers from front to back using the canvas hit test, including clipping and masks. Locked layers can have numbers but do not appear in hits. Check `truncated` if many layers overlap.

## Measure a gap

Pass the two IDs from the legend or the hit list to `capture`.

```json
{
  "document_id": "board",
  "query": {
    "kind": "measure",
    "capture_id": "CAPTURE_ID",
    "first": "toolbar/left",
    "second": "toolbar/middle"
  }
}
```

`measurement.gap_x` and `gap_y` use the visible, axis-aligned boxes in design units. Positive values give the space between edges, zero means the edges touch and negative values give the length shared on that axis. A 32-pixel horizontal gap at 2× gives `gap_x: 16`. If both axes overlap, `overlap` gives the shared rectangle. `first_contains_second` and `second_contains_first` test containment. The boxes account for rotated frame clips and mask bounds. Use picking to check a particular point on a curved or transparent mask.

Numbers belong to one image. To edit, use the layer ID and the usual revision check. For a child inside an instance, use `instance_id` as the override ID and `override_path` as its target. Check `read_only` before editing. A capture never grants edit access.

## Limits and retries

- A request can return 16 images and 32 million pixels in total. Each numbered pair counts twice. Reduce the scale or request fewer layers or moments if you reach a limit.
- Each image has up to 99 labels, through depth 12. Ink labels the outer layers first so a detailed illustration leaves room for nearby controls. Hidden and fully clipped boxes are excluded. Check `omitted` for boxes smaller than 4 pixels on either side, deeper layers, crowded labels or the label limit. Capture a smaller subtree or increase the scale to see more detail.
- A connection remembers the last 16 numbered views. After an edit, reconnection or `stale_capture` error, take a fresh numbered capture and use its ID. A query takes its settings from that view. Leave out render options.
- For a pending chat proposal, pass `proposal` on the capture and the query. Add `proposal_version` from the receipt to request a specific version. Replacing the proposal invalidates earlier images even when the proposal ID stays the same.
