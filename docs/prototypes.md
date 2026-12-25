# Prototypes

Link layers to screens and use the design in a window beside the canvas. Everyone can keep editing while it plays.

## Link a layer to a screen

1. Press Shift E to show links.
2. Select a layer inside a frame. A round handle appears to its right.
3. Drag the handle to another frame.

In the inspector, **Prototype → On click** does the same and also reaches frames on other pages. Choose **Go back** to return to the screen before. Below it, choose how the next screen arrives: at once, by dissolving, by pushing the current screen away or by sliding over it.

With nothing selected, every link on the page shows. Select a layer or a frame to see only the links from and to it, and what it does on hover and press. A link to another page shows the name of its screen, which you can press to go there. A link to a deleted screen says so. Undo the deletion to repair it, or choose another screen.

A link on a component works in all its instances. Change it on one instance to make that one different.

## Change a component

A click can show another variant of a component, which makes toggles, checkboxes and tabs work without extra screens. Put the variants in one set first, as [Design systems](design-systems.md) describes. Then select one of them and choose **On click → Change to** and the variant to show. Do the same on that variant to change back.

Every instance works from then on. Each keeps its own state, text and other changes until you start over.

## React to the pointer

A component can show another variant while the pointer is over it or while it is held down.

1. Select the component.
2. Choose **While hovering → Make a Hover variant**. Ink copies the component, puts both in one set and selects the copy.
3. Change how the copy looks.

**While pressing** does the same for a Pressed variant. When a set already has variants named Hover or Pressed, **Use Hover variants** connects each one to the variant it belongs to, for the whole set at once.

The component keeps what it does on click, and so do the layers in it. A Hover variant needs no links of its own. If you link the variant itself, that link wins while it shows. The change ends when the pointer leaves or lets go. Something a click changed stays.

## Play

Press Ctrl Alt Enter, or **Play from this screen** in the inspector. The player starts at the frame with your selection.

| Action | How |
| --- | --- |
| Go back | ← or Backspace, or the button in the player |
| Start over | R |
| Fill the window, and return | The button in the player, and Escape to return |
| Find the screen on the canvas | **Show on canvas** |
| Close | Escape |

Drag the header to move the player and its lower right corner to resize it. These keys work while the player has focus. Click the canvas to edit again.

Edits to the screen you are on show at once, and you can still go back. A click where nothing is linked outlines what is. Text and empty frames let a click through to what is behind them. Other layers stop it. Locked layers still react.

If your system asks for less motion, screens change at once. **Play motion** in the player shows the transitions anyway.

## Copies and other files

Duplicating several screens together links the copies to each other. A link to a screen you left out still goes to the original. Pasting into another design removes links to screens that are not part of the paste.

A design with links does not open in Ink 0.2.2 or older. Pen files, SVG, HTML and PDF leave links out.

## Agents

Agents read and write `design.interactions` on a layer, and `Play` in a [program](code-mode.md) uses the prototype after the edits so far. A click goes through the same hit testing as the player and fails with the reason, such as another layer covering the button. If the program throws, nothing is committed. Agents limited to review can play but not link. Broken links are listed in `design_issues`.

```js
Update("pay-button", { design: { interactions: { click: { actions: [
  { type: "go", to: "receipt", transition: { kind: "push", from: "right", ms: 280 } },
] } } } });
const run = Play("cart", [{ click: "pay-button" }, "back"]);
if (!run.done || run.screen !== "cart") throw new Error(JSON.stringify(run.trace));
```

A run has a pointer too. `{ hover: "pay-button" }` moves it onto a layer, `"leave"` takes it away, and `{ press: "pay-button" }` holds a layer until `"release"` clicks it. After a click the pointer stays there, so `variants` can list the hover variant.

An agent's run never opens or moves your player.

## For contributors

- `ink-model/src/prototype.rs` has the stored types. Anything inside `Open` needs `deny_unknown_fields`, so what a newer Ink wrote is kept whole. `to` always holds a layer ID, which copying relies on.
- `ink-scene/src/play.rs` decides what the pointer does. A variant that is held is kept apart from one that lasts, and does what the resting one does. It has no window or clock, and the player, `Play` and Tear share it.
- `ink-desktop/src/prototype/` draws links, the inspector section and the player.
