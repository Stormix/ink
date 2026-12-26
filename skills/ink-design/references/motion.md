# Make layers move

Set `design.motion` on a layer. It holds keyframe animations by name, which change only what is drawn. Search for `Motion` to get the types.

```js
Update("glow", { design: { motion: { pulse: {
  tracks: [
    { property: "scale", keys: [{ at: 0, value: 1, easing: "ease_in_out" }, { at: 1, value: 1.08 }] },
    { property: "opacity", keys: [{ at: 0, value: 0.6, easing: "ease_in_out" }, { at: 1, value: 1 }] },
  ],
  ms: 1600, repeat: "forever", direction: "alternate",
} } } });
```

| For | Use |
| --- | --- |
| A drifting pattern, such as waves or clouds | `x` with `relative: true` and linear keys. Draw the pattern wider than its clipping frame by one repeat, and move it by exactly one repeat |
| Depth between layers | The same animation with a different `ms` on each layer |
| Copies that aren't in step | A negative `delay_ms`, which starts partway through |
| Pulse or float | `direction: "alternate"` with `ease_in_out` |
| Spin | `rotation` with `relative: true` from 0 to 360, linear |
| Fade in | `opacity` from 0 to 1, once. The last key stays |

- `easing` goes on the key that a stretch starts from.
- Draw the resting state as a finished design. Exports show it, and so does the canvas until the user presses play.
- Use `relative: true` for `x`, `y` and `rotation` in components, because each instance has its own place.
- One frame is enough. Don't link two frames with a delay to make a loop.

## Check it

`capture` the frame that clips the motion with `at_ms: [0, 2500, 5000, 7500]`. In a program use `After("capture", { node_id: "sea", at_ms: [0, 2500] })`.

- To check a loop, capture 0 and one millisecond before the end of a round. They should look almost the same.
- Look for gaps at the edges of the frame when a layer is furthest from its place.

Tell the user to press **Alt P** or play in the **Motion** control to see it.
