# Motion in Ink

Status: approved on 2026-12-26. Milestones 1 and 2 are built, and [Motion](motion.md) describes them. Milestones 3 to 5 need another go-ahead.

## The idea

Any layer can hold named, looping keyframe animations. The canvas plays them, and an agent can capture any moment to check its work. Milestones 1 and 2 are enough to rebuild the waves in one frame, without the two linked frames and the timer.

```js
Update("wave1", { design: { motion: { drift: {
  tracks: [{ property: "x", relative: true, keys: [
    { at: 0, value: 0 }, { at: 1, value: -426.67 }] }],
  ms: 10000, repeat: "forever",
} } } });
```

## Decisions

- **Older versions:** a design that uses motion won't open in Ink 0.2.3 and older. Designs without it are unaffected.
- **Ending:** an animation with a set number of repeats holds its last key, and shows its first key during a delay.

## Milestones

### 1. Tracks and canvas playback

- Tracks for `x`, `y`, `rotation`, `scale` and `opacity`.
- `ms`, `delay_ms`, `repeat`, `direction`, `relative`, and every easing in your proposal, including bezier and spring.
- Play and pause on the canvas. Playing never edits the document or adds an undo step.
- Agents can write motion with `Insert` and `Update`, and `search` describes it.

Only `play: "load"` is accepted at first. `hover`, `click`, `visible`, `fill`, `path` and `dash_offset` are refused with a clear error until the milestone that plays them, so nobody saves motion that does nothing.

### 2. Capture at a time

`capture` takes `at_ms` as one number or a list, such as `at_ms: [0, 2500, 5000, 9999]`. Layers times moments stay within today's limit of 16 images, and the pixel limit covers the whole call. Every moment of a layer uses the same area, so the pictures line up. Without `at_ms`, capture shows the resting state as it does now.

### 3. Inspector, player and timeline

A Motion section with Drift, Float, Pulse, Spin and Fade in. Then the timeline with a playhead and draggable keys. The prototype player plays motion too, and adds `hover`, `click` and `visible`.

### 4. Export

Animated SVG, CSS keyframes and the clickable HTML file first, since they need no encoder. Then GIF and MP4. Lottie later.

### 5. Path morphing, colors and `ink.time`

`path` reports an error unless anchor counts match. `ink.time` bakes frames ahead. Each script run starts its own process, which is too slow to repeat for every frame.

## Rules

- **At rest:** saved values, layout, selection outlines and hit areas don't move. Only the drawn picture does.
- **Clock:** the whole canvas shares one clock, and each value is worked out from the time since play began, so layers can't drift apart.
- **Loops:** the moment at `ms` is the moment at 0. The last key and first key never both show, so there is no pause.
- **Relative:** `x`, `y`, `rotation` and `opacity` add to the layer's own value. `scale` is always a factor around the layer's center, where 1 is its own size, so it refuses `relative`.
- **Auto layout:** a moving child doesn't push its siblings.
- **Two animations on one property:** relative ones add up. Of the others, the last by name wins.
- **Reduced motion:** the canvas always opens at rest, and only the designer starts it. Capture with `at_ms` ignores the setting, because it returns still images.
- **Components:** instances inherit each animation by name, and can replace or remove one without touching the others.

## Technical design

- **Model:** new `crates/ink-model/src/motion.rs`. `Motion` already names the transition kinds, so the types are `Animation`, `Track` and `Key`. Each animation is wrapped in the existing `Open<T>`, so later additions survive a save by this version.
- **Where the field has to be listed:** `NodeDesign` and its validation, `inherit` in `components.rs`, `artwork` in `prototype.rs`, and `is_section` in `crates/ink-engine/src/record.rs`, which gives each animation its own undo and conflicts. Motion holds no layer IDs, so copying and pasting need no rewriting.
- **Drawing:** `Scene::at(ms)` in `ink-scene` returns the laid-out scene with new transforms, opacity and painted bounds. It doesn't lay anything out again. Canvas and capture share it.
- **Canvas:** `Ink::draw` in `crates/ink-desktop/src/state.rs` gives the renderer the scene for the current time. Hit testing keeps reading the resting one. The tile renderer already redraws only what changed, and finishes one step before it takes the next.
- **Capture:** `crates/ink-agent/src/read.rs`, with its schema in `tools.rs`.

## Checks

- **Tear:** loops meet without a jump, a layer's values depend only on the time, playing leaves the document unchanged, instances inherit and override, and motion from a newer version saves back unchanged.
- **Direct:** rebuild the waves in one frame through a real MCP client, capture several moments, and play it on the canvas while editing another layer.
- **Interface:** the play control is designed in an `.ink` file first, then compared in light and dark.
- A changeset, and updates to the docs and the agent skill.

## Risks

- **Speed.** Ink draws on the processor, not the graphics card. A screen with 1,081 layers was measured at 32 ms to draw, about 30 frames a second. Large moving shapes at high zoom will drop frames, but keep correct time. If the waves don't look smooth, the next step is to draw each moving layer once and let the window move that picture.
- **Other work in progress.** The uncommitted chat skills work also changes `ink-agent/src/schema.rs` and `docs/agents.md`. I'd build this in a separate worktree and merge after that lands.
