# Prototypes

Read this when the user wants to click through a design, asks for a flow between screens, or wants a form, menu or dialog to work.

What a layer does is `design.interactions`, by trigger: `click`, `hover`, `press`, `enter`, `leave`, `type`, `delay` or a key such as `key:Enter`. How it takes part otherwise is `design.prototype`: values, typing, conditions, states, tests, scrolling and starting points. Set entries with `Update`, and remove one with `null`. Search for `Interactions`, `PrototypeAction` and `PrototypeSettings` to see every field.

```js
Update("pay-button", { design: { interactions: { click: { actions: [
  { type: "go", to: "receipt", transition: { kind: "push", from: "right", ms: 280 } },
] } } } });
Update("receipt-close", { design: { interactions: { click: { actions: [{ type: "back" }] } } } });

const run = Play("cart", [{ click: "pay-button" }, { click: "receipt-close" }]);
if (!run.done || run.screen !== "cart") throw new Error(JSON.stringify(run.trace));
return run;
```

## Screens and what is on top

- Link the whole button, not its label or icon.
- Put navigation that repeats on its component once. Every instance follows it, and `Override` changes one.
- Give each screen a way out. Link close and back buttons with `back`, so they return to wherever the user came from.
- Draw dialogs, menus and sheets as their own frames, and show them with `open` or `toggle`. Use `place: { beside: { side: "bottom", align: "end" } }` for a menu, and `dim: true` for a dialog. Buttons in them that only close it use `close`.
- Use `push` to go deeper and `slide` from the bottom for something temporary. Keep transitions between 150 and 350 ms.
- Name the first screen of each flow: `design: { prototype: { start: { name: "Checkout" } } }`.

## Components

- For a toggle or tab that nothing else depends on, put a `change` on each variant that names the other one. Both have to be variants of one set. Every instance then works and keeps its own state and text.
- When a set has variants for a hover or pressed look, put `hover` or `press` on the resting variant: `Update("button", { design: { interactions: { hover: { actions: [{ type: "change", to: "button-hover" }] } } } })`. Both only take `change` and `open`, and undo themselves. Leave clicks off the hover variant, because it and the layers in it do what the resting one does. Do this for every size and kind in the set.

## States

A state is another look for the same layers. Declare it on the owner, and say on the owner and on each layer in it what differs there.

```js
Update("card", { design: { prototype: {
  values: { failed: false },
  states: { Hover: { on: "hover" }, Error: { tests: [{ value: "failed", is: "equal", than: true }] } },
  "in:Hover": { fill: { type: "solid", color: "#EEF2FF" } },
  "in:Error": { stroke: { color: "#DC2626", width: 1 } },
} } });
Update("card-title", { design: { prototype: { "in:Hover": { fill: { type: "solid", color: "#3730A3" } } } } });
```

- Prefer a state when the same layers look different. Make a variant when the layers themselves differ, when the user should be able to place that look, or when the set already has one for it.
- `on` is `hover` or `press`. A state has either `on` or `tests`. Add `transition` to ease it.
- `states` and each `in:` entry are replaced whole, so include what they should keep. `null` removes one. `x` and `y` in an entry are places in the parent, and move along when you move the layer without writing that entry in the same call.
- An `in:` entry takes looks such as `x`, `width`, `fill`, `stroke`, `opacity`, `visible`, `text` and `appearance`, but not `design`, children or a component. In a program, `fill` and `stroke` take a color there too.
- When several show, press wins over hover and hover over tests.
- `Play` says whether a layer can be hovered or clicked, but not how a state looks. Ordinary captures show the usual look only.

## Forms

Declare values on the screen with what they are at first. Then tie layers to them.

Text layers can show `{name}` or calculate `{48 * count}` during playback. Use `+`, `-`, `*`, `/` and parentheses. Unknown names and invalid calculations stay as written.

```js
Update("signup", { design: { prototype: { values: { email: "", agree: false, tried: false } } } });
Update("email-field", { design: { prototype: { input: { value: "email" } } } });
// The checkbox instance needs variants whose State is Checked and Unchecked, with a change on each.
Update("agree-box", { design: { prototype: { tie: {
  tests: [{ value: "agree", is: "equal", than: true }], property: "State", on: "Checked", off: "Unchecked",
} } } });
Update("email-error", { design: { prototype: { visible: { tests: [
  { value: "tried", is: "equal", than: true }, { value: "email", is: "at_most", than: 3, length: true },
] } } } });
Update("send", { design: { interactions: { click: { actions: [
  { type: "set", value: "tried", be: true },
  { type: "when", tests: [
    { value: "email", is: "contains", than: "@" }, { value: "agree", is: "equal", than: true },
  ], then: [{ type: "go", to: "welcome" }] },
] } } } });
```

- The drawn text of a field is its placeholder, so draw it in the placeholder color.
- Hide an error message on the canvas if it is in the way. `visible` shows it anyway when its tests pass.
- Wire the unhappy paths too, such as an error or an empty state, when the design has them.

## Reactions and dragging

`design.prototype.reactions` moves a layer while someone hovers, presses, taps, drags or scrolls, or as a value changes. Other layers stay where they are. Use a state instead when color, text or layout should change too.

```js
Update("card", { design: { prototype: { reactions: {
  Lift: { by: "hover", moves: { y: -6, scale: 1.02 }, spring: { stiffness: 500, damping: 38 } },
  Squash: { by: "press", moves: { scale: 0.97 }, spring: { stiffness: 500, damping: 38 } },
} } } });
// The title fades out over the first 120 units that its screen scrolls.
Update("title", { design: { prototype: { reactions: {
  Collapse: { by: { scroll: { to: 120 } }, moves: { opacity: [1, 0], y: [0, -24] } },
} } } });
```

- `moves` takes `x`, `y`, `rotation`, `scale` and `opacity`. Write `[from, to]`, or only `to` to start as drawn. Distances and degrees are added to the drawn place. `scale` and `opacity` are factors, so 1 is as drawn.
- Each `tap` goes to the other end and stays. For a short push on a click, use `press`.
- `scroll` follows the nearest frame around the layer that scrolls. `value` follows a number or a switch: `{ value: { value: "volume", from: 0, to: 100 } }`.
- Leave `spring` out for `scroll` and for a value that a drag sets, or the layer trails behind the hand.
- `reactions` is written whole, so include the ones to keep.

`design.prototype.drag` lets someone drag the layer. Limits and `stops` are distances from where it is drawn, so 0 is always inside the limits. This sheet is drawn closed, opens upwards and dims what is behind it:

```js
Update("screen", { design: { prototype: { values: { open: 0, seen: false } } } });
Update("sheet", { design: {
  prototype: { drag: {
    axis: "y", y: [-420, 0], stops: [-420, -200, 0], spring: { stiffness: 300, damping: 30 },
    sets: { value: "open", at: [100, 0] },
  } },
  interactions: { drop: { actions: [
    { type: "when", tests: [{ value: "open", is: "equal", than: 100 }], then: [{ type: "set", value: "seen", be: true }] },
  ] } },
} });
Update("shade", { design: { prototype: { reactions: {
  Dim: { by: { value: { value: "open", to: 100 } }, moves: { opacity: [0, 1] } },
} } } });

const run = Play("screen", [{ drag: { layer: "sheet", by: [0, -390] } }]);
if (!run.done || run.values.screen.open !== 100) throw new Error(JSON.stringify(run));
```

- Declare every value first, here `open` and `seen` on the screen.
- `sets.at` is what the value is at the lower and the upper limit. Without it, the value is the distance. The value also moves the layer, so a button that sets `open` to 100 opens the sheet with the same spring.
- `axis: "both"` takes `x` and `y` limits and stops such as `[0, 120]`. It can't set a value.
- `drop` runs after someone let go. The value is already the one it comes to rest at.
- In `Play`, springs arrive at once and a drag is let go without speed, so it stops at the nearest stop.

## Screen transitions

On a `go` action, `transition: { kind: "ink", from: "left", ms: 800, easing: "linear" }` reveals the destination behind a wave. Choose `left`, `right`, `top` or `bottom` for its starting edge. Going back reverses the wave. Use `ink` only for navigation between screens.

## Matched motion

`transition: { kind: "morph", ms: 300, easing: "ease_in_out" }` moves layers that are in both views to their new places and fades the rest. It works on `go`, on `change` and in a state, but not on `open` or `toggle`. Layers pair up when they are the same layer, the only instance of a component or its set, or have the same name, kind and place in the tree. Name layers alike on both screens. Where that is not enough, give both the same word:

```js
Update("list-photo", { design: { prototype: { pair: "photo" } } });
Update("detail-photo", { design: { prototype: { pair: "photo" } } });
```

The word `"-"` is reserved: a layer with `pair: "-"` never pairs, so it only fades.

## Scrolling

Set `scroll: "vertical"` on the frame and let its content go past its height. Pin a header or tab bar with `pin: "fixed"`. It has to be a direct child of that frame.

For a screen with `scroll: "vertical"` or `scroll: "both"`, set `design.prototype.fold` to the visible height in design units. The player uses the smaller of the fold and its available height.

## Test with Play

- `Play` stops at the first step that fails and says why. `covered` names the layer in the way. `needs_scroll` asks for `{ scroll: layer }` first. `out_of_view` means the layer is outside its screen or clipped.
- Fill a field with `{ fill: { layer: "email-field", text: "a@b.co" } }`, and test both the wrong and the right answer. `values` in the result says what every value is.
- `{ press: id }` holds until `"release"`. The pointer stays after a click, so add `"leave"` before you compare variants.
- `Replay()` repeats the recorded tests of the whole document, after the edits so far, and `Replay("cart")` those of one frame. An edit that breaks one still commits and lists it in `tests_failed`, so check first when you change screens that have tests:

```js
const broken = Replay().filter(test => !test.passed);
if (broken.length) throw new Error(JSON.stringify(broken));
```

- `{ drag: { layer, by: [x, y] } }` drags a layer that has `drag`. Recorded tests keep a drag as `{ do: "drag", to, by }`.
- `Play` checks where steps lead, not how the screens look. Capture them as well.
