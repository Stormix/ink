# Motion

Layers can move, turn, scale and fade on the canvas, once or in a loop. Their colours, gradients, blurs, shadows, corners, size, strokes, shader settings and adjustments can change too. Animations belong to a layer and change only what is drawn. Its saved values, the layout and what you can click stay at rest.

They can also turn into another shape, draw their stroke, follow a path and tilt out of the page.

Add motion on the [timeline](#timeline), or ask an agent for it.

## Play

When something on the page moves, a **Motion** control shows at the top of the canvas. Press play there, or press Alt P. The same key pauses. The square stops and shows everything at rest again. An animation that ends keeps its last key until you stop.

You can edit while it plays. Selection outlines and handles stay where the layers are at rest. Everything on a page starts together and shares one clock. If a page takes long to draw, Ink leaves out pictures and the timing stays right.

Nothing plays by itself, so a design opens at rest whatever your system’s setting for motion is. The prototype player and the slide show don’t play these animations yet.

## Timeline

Press Alt T, or choose **Motion timeline** in the menu. It lists the layers that move, and the selected ones show a row for each property.

1. Select a layer and press **+** to choose a property. Ink adds it at the playhead with the value the layer has.
2. Drag the ruler to another moment. The page shows it, videos included.
3. Press the diamond beside the property to add or remove a key there, or double-click its row. Drag keys to move them. They snap to other keys and the playhead, and Shift-click selects several.
4. Select a key to type its time and value, choose how it moves on to the next one, or drag the two handles of its curve.

With no key selected, the side shows how long the layer’s animation takes, how long it waits, how often it repeats and which way it runs. In a narrow window, the curve button swaps the rows for the side.

To send a layer along a curve, draw the curve as a path layer, select the layer that should move, press **+** and choose the curve under **Follow a path**. Ink copies the curve, so you can hide or delete that path layer afterwards. While the animation is selected, the canvas shows its path, and **Turn with path** in the side turns the layer as it goes.

To change a shape, add **Shape** to a path layer, turn on Auto-key, move the playhead and edit its points. You can also paste SVG path data into the value of a key.

While the timeline has focus, Delete removes the selected keys, the arrow keys move them by 10 ms, or 100 ms with Shift, and Escape lets go of them.

**Auto-key** turns edits into keys. While it is on, outlines, handles and the inspector show the moment under the playhead. Move, turn, resize or restyle a layer there and Ink adds keys for what changed, starting from how the layer looks at rest. What can’t be animated, such as text or a new fill, changes the layer itself, and so do edits that also add, group or reorder layers. An edit during playback pauses it first.

## Motion styles

A motion style is an animation that layers share by name. Change the style and everything that follows it changes.

1. Select a layer that moves. Under **Style** beside the timeline choose **Create style…** and name it.
2. Give it to other layers from the same menu, or from **+** for a layer that is still.
3. Change **Wait** on a layer to start it later. It keeps following the style.

Any other change to the keys or timing makes the animation the layer’s own. **Update … from this layer** then gives it to the style, and choosing the style again drops it. **Detach** keeps the motion without the style, and so does deleting the style. Copied layers bring their motion to another design, and [libraries](design-systems.md) bring their styles.

### Reduced motion

Some people ask their system for less motion. A style can have a version for them, under **Reduced**:

| Choice | What plays |
| --- | --- |
| **Same motion** | The style itself. Every style starts with this |
| **No movement** | Only its opacity, colours, adjustments and brightness |
| **Stay still** | Nothing. The layer stays as it is at rest |

Agents can also write an animation of its own for `reduced`, which shows as **Custom**.

The canvas plays these versions when **Settings → Appearance** or your system asks for reduced motion. **Preview reduced motion** switches between the two, whatever your settings are. Animations without such a version play as before, and so does everything while Auto-key is on. Exported files always have the full motion.

## Write an animation

`design.motion` holds animations by name.

```js
Update("wave", { design: { motion: { drift: {
  tracks: [{ property: "x", relative: true, keys: [{ at: 0, value: 0 }, { at: 1, value: -400 }] }],
  ms: 10000, repeat: "forever",
} } } });
```

| Field | Meaning |
| --- | --- |
| `tracks` | Up to 64, one for each [property](#properties) |
| `keys` | 2 to 200, in order. `at` is the part of the round that has passed, from 0 to 1. `value` is a number or a colour |
| `easing` | On a key, how the value moves on to the next one: `linear`, `ease_in`, `ease_out`, `ease_in_out`, `{ bezier: [x1, y1, x2, y2] }` or `{ spring: { stiffness, damping } }`. Linear when left out |
| `relative` | Adds to the layer’s own value. Without it, the key replaces the value |
| `ms` | How long one round takes |
| `delay_ms` | How long it waits, showing its first key. A negative delay starts partway through |
| `repeat` | A number of rounds, or `forever`. Once when left out |
| `direction` | `normal`, `reverse` or `alternate`, which runs every second round backwards |
| `path` | What the `along` track follows, as `{ d, turn }`. See [Follow a path](#follow-a-path) |

- For a loop without a jump, make the last key look like the first. A pattern that repeats every 400 units can move by 400.
- Colours can’t be relative. A spring that swings past a limit, such as an opacity of 1, stops there.
- `scale` is a factor around the middle of the layer, so 1 is its own size. It can’t be relative.
- `x` and `y` are in the parent’s coordinates. A layer in an auto layout moves without pushing the others.
- When two animations change one property, relative ones add up. Of the others, the last by name wins.
- A spring arrives by the next key. Leave it enough time to settle.
- Set an animation to null to remove it.

### Write a motion style

Styles are in `design.motion_styles` of the document. A layer follows one with `style` in place of tracks. `delay_ms` is optional there and replaces the delay of the style.

```js
Command({ op: "set_document", patch: { design: { motion_styles: { Enter: {
  animation: { ms: 400, tracks: [
    { property: "y", relative: true, keys: [{ at: 0, value: 24, easing: "ease_out" }, { at: 1, value: 0 }] },
    { property: "opacity", keys: [{ at: 0, value: 0 }, { at: 1, value: 1 }] },
  ] },
  reduced: { ms: 200, tracks: [
    { property: "opacity", keys: [{ at: 0, value: 0 }, { at: 1, value: 1 }] },
  ] },
} } } } });
Update("card", { design: { motion: { enter: { style: "Enter", delay_ms: 80 } } } });
```

`reduced` is an animation or `"still"`. Leave it out to play the same for everyone. `Design` has `create_motion_style`, `apply_motion_style`, `update_motion_style`, `reduce_motion_style`, `detach_motion_style`, `rename_motion_style` and `delete_motion_style`.

### Properties

`property` is a short name or the path of the value inside the layer. These are the paths that [variables](design-systems.md#binding-a-property) use. Lists count from 0.

| For | Property |
| --- | --- |
| Place and size | `x`, `y`, `rotation`, `scale`, `opacity`, `width`, `height` |
| Shape of a path layer | `path`, with SVG path data as values. See [Change shape](#change-shape) |
| Way along a path | `along`, from 0 to 1 |
| Drawn part of the stroke | `draw.start` and `draw.end`, from 0 to 1 |
| Tilt | `tilt.x`, `tilt.y` in degrees and `tilt.distance` |
| Corners | `radius`, `shape.corners.0` to `.3` clockwise from the top left, `shape.smoothing` |
| Fill | `fill` for a colour, `fill.stops.0.color`, `fill.stops.0.offset`, `fill.angle`, `fill.center.x`, `fill.radius`, `appearance.fill.opacity` |
| More fills | `appearance.fills.0` with `.opacity`, `.source.color`, `.source.stops.0.color`, `.source.from.x`, `.source.to.x`, `.source.side.x` or `.source.mesh.points.0.color` |
| Stroke | `stroke.color`, `stroke.width`, and in `appearance.stroke` `sides.0`, `dashes.0`, `dash_offset`, `miter`, `base.opacity` and `paints.0`, which has the parts of a fill |
| Shadow | `shadow.x`, `.y`, `.blur`, `.spread` or `.color`, and `appearance.shadow.opacity` |
| Effects | `appearance.effects.0.kind` with the name of a value, such as `.radius`, `.blur`, `.color`, `.tint` or `.progressive.start` |
| Adjustments | `appearance.adjust` with `.exposure`, `.contrast`, `.highlights`, `.shadows`, `.warmth` or `.saturation` |
| Finish | Numbers and colours in `appearance.fade`, `dissolve`, `motion_blur`, `noise`, `rough_edge`, `outer_glow`, `inner_glow`, `bevel` and `soft_edge`, and `appearance.headroom` |
| [3D model](appearance.md#3d-models) | `appearance.fills.0.source.model` with `.poses.CLIP.at` from 0 to 1, `.camera.yaw`, `.pitch`, `.lens`, `.blur` or `.focus`, and `.light.yaw`, `.pitch`, `.color`, `.strength`, `.fill` or `.shadow`. `.camera.distance` and `.camera.target.0` to `.2` work once the camera has them |
| Shader settings | `appearance.fills.0.source.shader.pen.uniforms.NAME` or `appearance.effects.0.kind.pen.uniforms.NAME`, with `.0` or `.1` for a point |

- Adjustments and finishes work on a layer that has none. They start without strength. Paints, strokes, shadows and entries in `effects` have to exist, and a track for a missing one does nothing.
- A size changes the layer’s own box. The layers inside keep their place, and text and groups have no size to animate.
- Two gradients mix when the stops are animated one by one. To go from a colour to a gradient, put one fill over the other and animate its opacity.
- Reordering paints or effects doesn’t change the numbers in a track.
- An animated shader setting compiles the shader again for each picture. Prefer `iTime` for a heavy shader that only has to keep moving.

[This script](examples/animate-properties.js) animates a card in all these ways.

### Change shape

`path` turns one shape of a path layer into another. Its keys hold SVG path data in the space of the layer’s own path, so `Get(id).path` shows where the numbers are.

- With as many anchors in both shapes, the first goes to the first and so on. A closed shape may start at another anchor, so that it doesn’t twist.
- Otherwise each shape gets anchors where the other has them. Both keep their exact outline.
- Contours pair up in order. One without a partner grows out of a point.
- Rectangles, ellipses, text and boolean groups have no `path`. Draw the shape as a path layer first.

### Draw a line

`draw.start` and `draw.end` are the ends of the part of the stroke that shows, as shares of its length. Move `draw.end` from 0 to 1 to draw it, then `draw.start` from 0 to 1 to wipe it away. Every contour draws at the same time. Dashes and brushes stay in place while the line grows, and arrowheads travel with its ends. The fill stays, so fade it in separately.

### Follow a path

```js
Update("plane", { design: { motion: { fly: {
  path: { d: "M0 0C80 -120 220 -120 300 0", turn: true },
  tracks: [{ property: "along", keys: [{ at: 0, value: 0, easing: "ease_in_out" }, { at: 1, value: 1 }] }],
  ms: 2400,
} } } });
```

`d` is measured from the middle of the layer at rest, in the units of its parent, so `M0 0` starts at its own place. Only the first contour counts. The speed is even whatever the curve does, and easing changes it. `turn` turns the layer with the path, starting from a layer that points right. On a closed path, values past 1 go round again. Two animations with paths add up.

### Tilt

`tilt.y` turns the right side of a layer away from the viewer, and `tilt.x` its top. Past 90 degrees you see its back, mirrored. `tilt.distance` is how far away the viewer is in the layer’s own units, 1000 when left out. A smaller distance looks closer and bends more.

The layer is drawn flat with everything in it, its shadow and its effects, and then projected with real perspective. The canvas, `capture` and exports of motion all use the same drawing.

- Each tilted layer is a flat card. A tilted layer inside another one doesn’t stick out of it.
- Glass, background blur and blend modes inside a tilted layer only see what is in that layer. The blend mode of the tilted layer itself works as usual.
- Selection, handles and clicks stay where the layer lies flat.
- Layers in a boolean group can’t tilt, and a mask that cuts by its shape stays flat.

[This script](examples/path-and-tilt.js) shows all four.

Instances move like their component. Give an instance an animation of the same name to replace it there, or null to remove it.

## Check contrast, flashing and reduced motion

Press Alt T and choose **Check motion**, or find it in the command palette. Pick what to look for and press **Check page**, or **Check selection** when layers are selected. You can keep working while it runs, and cancel it. Choose a result to put the playhead at its worst moment and read what was measured, what to try and which layers are involved. Press a layer to select it.

| Check | What it reports |
| --- | --- |
| Contrast | Text with less contrast than WCAG 2 asks for against what is behind it at that moment. AA asks for 4.5 to 1, and 3 to 1 from 24 units, or from 18.66 in bold. AAA asks for 7 and 4.5 |
| Flashing | More than 3 flashes in one second, by the definitions in WCAG 2.3.1. Changes in brightness and changes to and from a saturated red count apart |
| Reduced motion | Motion that starts by itself and goes on for more than 5 seconds (WCAG 2.2.2), large movement, and text or pictures that only an animation brings in |

A filled dot misses the figure that the result names. A ring is worth a look: contrast that is low for less than half a second, flashing in a small area, layers that keep changing only in color or opacity, and large movement, which is Ink’s own measure.

How it measures:

- **Moments.** Contrast is measured at 24 moments over one loop, or until everything rests. Flashing is looked for in 60 pictures a second, and a loop goes on for one more second so that flashes across its seam count. Reduced motion compares 48 moments. Shaders and videos alone get 5 seconds.
- **Contrast.** Ink draws the design with and without the text layer, so opacity, blending, masks and layers above or below it count. When sizes or weights vary, Ink checks each run separately against the target for its size and weight. The ratio is the minimum that 95% of the sampled letters’ pixels reach. The text’s own shadow and outline are not counted as help. Text in a layer that tilts is measured where it shows, and its size is the one it has lying flat. Clear areas count as white.
- **Flashing.** Each top-level layer is looked at on its own, as a small picture. Flashing in more than 25% of any 341 × 256 units misses the guideline. One unit counts as one CSS pixel, so a design that is shown larger can flash over more of what people see. Ink leaves out the moving layers one by one to find the one that flashes.
- **At rest.** Without motion, layers keep the position, opacity and color they have outside the timeline. Ink has no separate reduced-motion version of a design.

**Not checked** lists what was left out, such as shaders that show their saved still, videos without ffmpeg, all but the 60 largest texts, or what there was no time for. A check stops after two minutes with what it has. For a page that is too much, check one frame.

These checks look at moments and can miss things, such as flashing faster than the pictures, patterns finer than a pixel of the small picture, and color emoji. Prototype transitions, scrolling and sound are not checked. A check without results doesn’t show that a design is safe or accessible for everyone, and it isn’t medical advice.

### Preview a contrast backing

In **Review**, check the selection or page. Under **Low contrast**, choose **Preview backing**. The preview shows the design at the worst sampled moment, with the contrast before and after adding a rectangle behind the text. You can try it without moving your selection or playhead.

Ink checks the frame at its current size in every theme combination. You can include 390, 768 and 1440 px and require WCAG AAA. Ink measures the original colors even when a color vision preview is on. It tries black and white at 10% opacity, then in steps of 10% through 90%, then at 95%. It offers the lowest tested opacity that passes every view and sampled moment.

If Ink can’t measure a run, align the backing, or protect nearby text and controls, it leaves the design alone. Try changing the text color or moving the text. Locked layers and text inside instances need a manual change.

Choose **Add backing** to insert the rectangle as an editable layer outside the layout flow. Ink checks the design again. One undo removes the backing. **Cancel** discards the preview. Token fixes stay separate.

### From a program

```text
ink-cli Player.ink -c ".check"
ink-cli Player.ink -c ".check cover --only contrast,flashing --level aaa"
ink-cli Player.ink -c ".check cover --at 0,500,1200 --json"
```

Agents call `check_motion`. It changes nothing and works with review permission.

```json
{ "document_id": "…", "node_ids": ["cover"], "checks": ["contrast", "flashing"], "duration_ms": 4000 }
```

```json
{
  "findings": [{
    "check": "contrast", "issue": "low_contrast", "severity": "warning",
    "title": "“Title” has 1.9 to 1 contrast", "detail": "…", "advice": "…",
    "layers": [{ "id": "title", "name": "Title", "role": "subject" }, { "id": "aurora", "name": "Aurora", "role": "around" }],
    "from_ms": 870, "to_ms": 2087, "worst_ms": 1217,
    "measured": { "ratio": 1.93, "needed": 4.5, "share_below": 0.62, "text_color": "#FFFFFF", "behind_color": "#C9B7F2" }
  }],
  "looked_at": { "start_ms": 0, "end_ms": 4000, "texts": 3, "contrast_at_ms": [0, 174, 348], "flash_frames": 241, "flash_fps": 60 },
  "not_checked": [],
  "about": "…"
}
```

`issue` is `low_contrast`, `flashes`, `red_flashes`, `keeps_moving`, `large_movement` or `hidden_at_rest`. `at_ms` takes up to 32 moments for contrast. `start_ms`, `duration_ms`, `fps` from 10 to 60 and `background` are optional. An agent’s check can use 1,800 pictures and 45 seconds. One runs at a time, and another gets `busy`. Pass `worst_ms` to `capture` as `at_ms` to see the moment.

## Check it with capture

`capture` takes `at_ms`, in milliseconds since everything began.

```json
{ "document_id": "…", "node_id": "sea", "at_ms": [0, 2500, 5000, 9999] }
```

A list returns `captures` with one image for each moment, all of the same area so that they line up. Layers times moments can be 16 at most. Without `at_ms` you get the resting state. Add `reduced_motion: true` to see what [motion styles](#reduced-motion) play for people who ask for less motion. The user’s own setting never changes a capture.

To check an app against the same moment, [compare it with a screenshot](screenshots.md).

## Other files

[MP4, WebM, GIF and Lottie exports](export.md#motion) play motion. Other exports show it at rest. In Lottie, a line that draws itself, a layer that follows a path and a shape that keeps its number of anchors stay vectors. A tilt and other shape changes become images. A design with motion doesn’t open in Ink 0.2.3 or older. Versions that only know `x`, `y`, `rotation`, `scale` and `opacity` keep animations with other properties and leave them out when playing.

## For contributors

[`motion.rs` in ink-model](../crates/ink-model/src/motion.rs) has the data and works out values for a time. Its [`motion` folder](../crates/ink-model/src/motion) has the list of properties and puts values into a layer. `outline.rs`, `morph.rs` and `route.rs` there read, mix and follow paths. [`tilt.rs`](../crates/ink-scene/src/tilt.rs) has the perspective, [its painter](../crates/ink-scene/src/paint/tilt.rs) projects the pixels, and [`drawn.rs`](../crates/ink-scene/src/paint/stroke/drawn.rs) cuts strokes. [`Scene::at`](../crates/ink-scene/src/motion.rs) puts layers there without another layout, for the canvas and for `capture`. [`motion.rs` in ink-desktop](../crates/ink-desktop/src/motion.rs) has the clock and the control, whose design is [Motion.ink](../design/Motion.ink).

The timeline is in [`motion/`](../crates/ink-desktop/src/motion) and its design is [Motion timeline.ink](../design/Motion%20timeline.ink). `keys.rs` moves keys and `moment.rs` turns an edit into keys. Both are free of Rune, so the `timeline` suite in Tear covers them. `follow.rs` copies a path layer’s curve and draws it on the canvas, as in [Path and tilt motion.ink](../design/Path%20and%20tilt%20motion.ink). `checks.rs` shows the checks, whose design is [Motion checks.ink](../design/Motion%20checks.ink). The checks themselves are in [`film/checks.rs`](../crates/ink-scene/src/film/checks.rs) in ink-scene, with [properties](../tools/tear/tests/motion_checks.rs) of their own. `autokey.rs` puts the page at the playhead through `Shown::pose`.

Motion styles are in [`motion/styles.rs`](../crates/ink-model/src/motion/styles.rs), and the edits to them in [`design/motion_styles.rs`](../crates/ink-model/src/design/motion_styles.rs). Resolving a document puts the style’s animation into the layer, so nothing else has to know about styles. `NodeDesign::shared_motion` of a resolved layer says which style it was, and is never saved. `Scene::with_reduced_motion` swaps in the versions for less motion before `Scene::at`. The design is [Motion styles.ink](../design/Motion%20styles.ink), and the `motion_styles` suite in Tear covers all of this but the controls.

The timeline builds on these functions, and other features can too:

| Function | Use |
| --- | --- |
| `animatable(node)` | Properties to offer for a resolved layer, with a group and a label |
| `Node::animated_value(local, property)` | The value at rest. Pass `Item::local` of the resting scene |
| `Animated::kind`, `Animated::limits` | Whether a property takes numbers or colours, and how far they go |
| `Animation::record` | Auto-key: puts what should show at a place into a track, and adds the track if needed |
| `Track::set_key`, `Track::value`, `Ease::ease` | Change a key, read the value at a place, draw a curve |
| `Animation::check` | Why a command that writes the animation would be refused |
| `Scene::at_clock`, `Scene::is_moving_by` | Give each animation its own time by layer and name. `None` leaves it out, and a gesture can scrub by returning `progress * ms` |
