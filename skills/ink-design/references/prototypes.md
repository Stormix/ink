# Prototypes

Read this when the user wants to click through a design or asks for a flow between screens.

A layer does something when `design.interactions` has a `click`, `hover` or `press`. Set one with `Update`, and remove it with `null`. Search for `Interactions` to see every field.

```js
Update("pay-button", { design: { interactions: { click: { actions: [
  { type: "go", to: "receipt", transition: { kind: "push", from: "right", ms: 280 } },
] } } } });
Update("receipt-close", { design: { interactions: { click: { actions: [{ type: "back" }] } } } });

const run = Play("cart", [{ click: "pay-button" }, { click: "receipt-close" }]);
if (!run.done || run.screen !== "cart") throw new Error(JSON.stringify(run.trace));
return run;
```

- Link the whole button, not its label or icon.
- Put navigation that repeats on its component once. Every instance follows it, and `Override` changes one.
- For a toggle, checkbox or tab, put a `change` on each variant that names the other one: `Update("switch-off", { design: { interactions: { click: { actions: [{ type: "change", to: "switch-on" }] } } } })`, and the reverse on `switch-on`. Both have to be variants of one set. Every instance then works and keeps its own state and text.
- For a hover or pressed look, make it a variant in the same set and put `hover` or `press` on the resting variant: `Update("button", { design: { interactions: { hover: { actions: [{ type: "change", to: "button-hover" }] } } } })`. Both only take `change`, and undo themselves. Leave clicks off the hover variant, because it and the layers in it do what the resting one does. Do this for every size and kind in the set.
- Test it with `Play("cart", [{ hover: "pay-button" }])` and read `variants`. `{ press: id }` holds until `"release"`. The pointer stays after a click, so add `"leave"` before you compare variants.
- Give each screen a way out. Link close and back buttons with `back`, so they return to wherever the user came from.
- Wire the unhappy paths too, such as an error or an empty state, when the design has screens for them.
- Use `push` to go deeper and `slide` from the bottom for something temporary. Keep transitions between 150 and 350 ms.
- `Play` stops at the first step that fails and says why. `covered` names the layer in the way. `out_of_view` means the layer is outside its screen or clipped.
- `Play` checks where clicks lead, not how the screens look. Capture them as well.
