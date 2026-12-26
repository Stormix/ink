# Motion

Layers can move, turn, scale and fade on the canvas, once or in a loop. Animations belong to a layer and change only what is drawn. Its saved values, the layout and what you can click stay at rest.

Agents add motion for now. There is no motion section in the inspector yet.

## Play

When something on the page moves, a **Motion** control shows at the top of the canvas. Press play there, or press Alt P. The same key pauses. The square stops and shows everything at rest again. An animation that ends keeps its last key until you stop.

You can edit while it plays. Selection outlines and handles stay where the layers are at rest. Everything on a page starts together and shares one clock. If a page takes long to draw, Ink leaves out pictures and the timing stays right.

Nothing plays by itself, so a design opens at rest whatever your system’s setting for motion is. The prototype player and the slide show don’t play these animations yet.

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
| `tracks` | One for each property: `x`, `y`, `rotation`, `scale` or `opacity` |
| `keys` | 2 to 200, in order. `at` is the part of the round that has passed, from 0 to 1 |
| `easing` | On a key, how the value moves on to the next one: `linear`, `ease_in`, `ease_out`, `ease_in_out`, `{ bezier: [x1, y1, x2, y2] }` or `{ spring: { stiffness, damping } }`. Linear when left out |
| `relative` | Adds to the layer’s own value. Without it, the key replaces the value |
| `ms` | How long one round takes |
| `delay_ms` | How long it waits, showing its first key. A negative delay starts partway through |
| `repeat` | A number of rounds, or `forever`. Once when left out |
| `direction` | `normal`, `reverse` or `alternate`, which runs every second round backwards |

- For a loop without a jump, make the last key look like the first. A pattern that repeats every 400 units can move by 400.
- `scale` is a factor around the middle of the layer, so 1 is its own size. It can’t be relative.
- `x` and `y` are in the parent’s coordinates. A layer in an auto layout moves without pushing the others.
- When two animations change one property, relative ones add up. Of the others, the last by name wins.
- A spring arrives by the next key. Leave it enough time to settle.
- Set an animation to null to remove it.

Instances move like their component. Give an instance an animation of the same name to replace it there, or null to remove it.

## Check it with capture

`capture` takes `at_ms`, in milliseconds since everything began.

```json
{ "document_id": "…", "node_id": "sea", "at_ms": [0, 2500, 5000, 9999] }
```

A list returns `captures` with one image for each moment, all of the same area so that they line up. Layers times moments can be 16 at most. Without `at_ms` you get the resting state.

## Other files

Exports show motion at rest. A design with motion doesn’t open in Ink 0.2.3 or older.

## For contributors

[`motion.rs` in ink-model](../crates/ink-model/src/motion.rs) has the data and works out values for a time. [`Scene::at`](../crates/ink-scene/src/motion.rs) puts layers there without another layout, for the canvas and for `capture`. [`motion.rs` in ink-desktop](../crates/ink-desktop/src/motion.rs) has the clock and the control, whose design is [Motion.ink](../design/Motion.ink). [The plan](motion-plan.md) lists what comes next.
