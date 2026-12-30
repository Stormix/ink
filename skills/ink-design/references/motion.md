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
| Colour change | `fill`, `stroke.color` or `fill.stops.0.color` with colours as values |
| Focus or glow | `appearance.effects.0.kind.radius`, `shadow.blur` or `appearance.outer_glow.opacity` |
| Marching dashes | `appearance.stroke.dash_offset` by one dash and gap, linear |
| Shape morph | `path` on a path layer, with SVG path data in its own space as values. Equal anchor counts give the cleanest result |
| Line that draws itself | `draw.end` from 0 to 1. Wipe it away with `draw.start` |
| Follow a curve | `along` from 0 to 1, with `path: { d, turn }` on the animation. `M0 0` is the middle of the layer at rest |
| Card flip or 3D tilt | `tilt.x` and `tilt.y` in degrees. `tilt.distance` of 400 is dramatic, 1000 is normal |
| Shader setting | `appearance.fills.0.source.shader.pen.uniforms.NAME` |
| Turn around a 3D model | `appearance.fills.0.source.model.camera.yaw`, 360 more for a full round, linear |
| Clip of a 3D model | Hold it with `poses: [{ clip, at: 0 }]` in `model`, then `appearance.fills.0.source.model.poses.CLIP.at` from 0 to 1. `Clips(asset)` has the names and lengths |
| Focus pull | `appearance.fills.0.source.model.camera.focus` from 0 to 1, with `camera.blur` above 0 |

- `property` is a path into the layer, as for variables. Search for `Motion` for the list.
- `width` and `height` change the layer's own box. Layers inside keep their place, so use `scale` to grow a whole card.
- A tilted layer is a flat card with everything in it. Put glass and background blur outside of it, because inside they can’t see the page.
- `easing` goes on the key that a stretch starts from.
- Draw the resting state as a finished design. Exports of still images show it, and so does the canvas until the user presses play.
- Use `relative: true` for `x`, `y` and `rotation` in components, because each instance has its own place.
- One frame is enough. Don't link two frames with a delay to make a loop.

## Share motion

Before you write an animation, look at `motion_styles` in `get_state`. Use one that fits, and make a style when several layers should move alike.

```js
Design({ action: "create_motion_style", id: "card-1", animation: "enter", name: "Enter" });
Design({ action: "reduce_motion_style", name: "Enter", reduced: "no_movement" });
Design({ action: "apply_motion_style", id: "card-2", name: "Enter", delay_ms: 80 });
```

- A layer follows a style with `design.motion.enter = { style: "Enter", delay_ms: 80 }`. Use `delay_ms` for a stagger.
- Give a style that moves, scales or spins a layer a version for people who ask for less motion. `no_movement` keeps its fades and colours, `still` leaves the layer at rest, and an animation of its own works too. Ask first if the document’s styles have none on purpose.
- Writing styles with `Command({ op: "set_document", … })`, and renaming, reducing or deleting one, needs `scope: "document"`.
- See what follows a style with `Call("find_uses", { motion_style: "Enter" })` before you change it.

## Check it

`capture` the frame that clips the motion with `at_ms: [0, 2500, 5000, 7500]`. In a program use `After("capture", { node_id: "sea", at_ms: [0, 2500] })`.

- To check a loop, capture 0 and one millisecond before the end of a round. They should look almost the same.
- Look for gaps at the edges of the frame when a layer is furthest from its place.
- Add `reduced_motion: true` beside `at_ms` to see what motion styles play for people who ask for less motion.

Then run `check_motion` on the frame, or `return Call("check_motion", { node_ids: ["sea"] })` with `dry_run: true`. It measures text against what moves behind it, flashing, and motion that goes on or hides content when it is off.

- Fix findings with `severity: "warning"`. `capture` at `worst_ms` shows the moment, and `layers` names what is involved. A `note` is a judgement call.
- For `low_contrast`, put a solid or darker layer behind the text before changing the brand's colors.
- For `flashes`, slow the change to 3 a second or fewer, or make it smaller or softer.
- For `hidden_at_rest`, give the layer its final look and animate from the hidden one.
- Tell the user what `not_checked` lists. Never call a design safe or accessible because nothing was found.

For a file, use `After("export", { node_ids: ["sea"], format: "gif" })`. `mp4` and `webm` need ffmpeg on the user's computer, and `lottie` keeps vector shapes and easing. `fps`, `start_ms` and `duration_ms` are optional. Tell the user what the warnings say.

Tell the user to press **Alt P** or play in the **Motion** control to see it.
