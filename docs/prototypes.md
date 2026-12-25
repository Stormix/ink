# Prototypes

Link layers to screens and use the design in a window beside the canvas. Everyone can keep editing while it plays.

## Link a layer to a screen

1. Press Shift E to show links.
2. Select a layer inside a frame. A round handle appears to its right.
3. Drag the handle to another frame.

In the inspector, **Prototype → On click** does the same and also reaches frames on other pages. Choose **Go back** to return to the screen before. Below it, choose how the next screen arrives: at once, by dissolving, by pushing the current screen away or by sliding over it.

With nothing selected, every link on the page shows. Select a layer or a frame to see only the links from and to it, and what it does on hover and press. A link to another page shows the name of its screen, which you can press to go there. A link to a deleted screen says so. Undo the deletion to repair it, or choose another screen.

A link on a component works in all its instances. Change it on one instance to make that one different.

## Open something on top

For a dialog, menu or sheet, choose its frame under **On click** and set **Shows** to **On top of this screen**. **Place** puts it at an edge, in the middle or next to the layer that opens it. It moves to the other side when there is no room.

A click outside closes it and does nothing else. Turn that off to keep it open until something in it uses **Close what is on top**. **On top, and again to close** makes a menu button that closes its own menu.

## Change a component

A click can show another variant of a component, which makes toggles and tabs work without extra screens. Put the variants in one set first, as [Design systems](design-systems.md) describes. Then select one of them and choose **On click → Change to** and the variant to show. Do the same on that variant to change back.

Every instance works from then on. Each keeps its own state, text and other changes until you start over.

## React to the pointer

A component can show another variant while the pointer is over it or while it is held down.

1. Select the component.
2. Choose **While hovering → Make a Hover variant**. Ink copies the component, puts both in one set and selects the copy.
3. Change how the copy looks.

**While pressing** does the same for a Pressed variant. When a set already has variants named Hover or Pressed, **Use Hover variants** connects each one to the variant it belongs to, for the whole set at once. Both can also open a frame on top, such as a tooltip.

The component keeps what it does on click, and so do the layers in it. A Hover variant needs no links of its own. If you link the variant itself, that link wins while it shows. The change ends when the pointer leaves or lets go. Something a click changed stays.

**Another trigger** adds what happens when the pointer comes or goes, on a key, after a while or when someone types.

## Values and conditions

A value remembers what someone types, picks or counts. Select a screen or a component and choose **Values and scrolling → Add value**. Give it a name and what it is at first, such as `email` and nothing, or `agree` and `false`. Each instance of a component has its own values. A screen can also use the values of other screens.

| To make | Do this |
| --- | --- |
| A text field | Select the field or its text and choose the value under **Typing changes**. The drawn text is the placeholder. |
| Text that shows a value | Select the text and choose **Shows the value**. |
| A checkbox | Select the instance, turn on **Variant follows values** and test that the value is `true`. A click that changes the variant sets the value too. |
| A choice between several | Give each instance a test for its own answer, such as `plan` is `pro`. |
| An error message | Select it and turn on **Show it only when…**. It can stay hidden on the canvas. |
| A button that checks first | Choose **On click → Do it only when…**, then what happens and what happens otherwise. |

**Set a value** changes one from any trigger. Type another value's name in braces, such as `{email}`, to compare with it or copy it. Tests also compare the number of characters. Values stay when you change screens, and starting over resets them.

## Scroll

Set **Scrolls** on a frame whose content is larger than it. A screen that scrolls fills the height of the player. Layers directly in it can **Stay in place**, such as a header or a tab bar, or **Stop at the edge**.

## Play

Press Ctrl Alt Enter, or **Play from this screen** in the inspector. The player starts at the frame with your selection. Without one it starts at a frame marked as **Starting point**, and then at the first linked frame.

| Action | How |
| --- | --- |
| Go back | ← or Backspace, or the button in the player |
| Start over | R |
| Close what is on top | Escape, or a click outside |
| Move between text fields | Tab |
| Fill the window, and return | The button in the player, and Escape to return |
| Find the screen on the canvas | **Show on canvas** |
| Close | Escape |

The options in the player's header choose another starting point and lay the screen out at another width. A screen with auto layout, or with layers that fill it, follows that width. Others stay as they are drawn. **Show values** lists every value and what happened last.

Drag the header to move the player and its lower right corner to resize it. These keys work while the player has focus, and a key that the design uses goes to the design. Click the canvas to edit again.

Edits to the screen you are on show at once, and you can still go back. A click where nothing is linked outlines what is. Text and empty frames let a click through to what is behind them. Other layers stop it. Locked layers still react.

If your system asks for less motion, screens change at once. **Play motion** in the options shows the transitions anyway.

## Copies and other files

Duplicating several screens together links the copies to each other. A link to a screen you left out still goes to the original. Pasting into another design removes links to screens that are not part of the paste. A copy is never a starting point.

A design with links does not open in Ink 0.2.2 or older. Pen files, SVG, HTML and PDF leave links out.

## Agents

Agents read and write `design.interactions` and `design.prototype` on a layer, and `Play` in a [program](code-mode.md) uses the prototype after the edits so far. A click goes through the same hit testing as the player and fails with the reason, such as another layer covering the button. If the program throws, nothing is committed. Agents limited to review can play but not link. Broken links are listed in `design_issues`.

```js
Update("pay-button", { design: { interactions: { click: { actions: [
  { type: "go", to: "receipt", transition: { kind: "push", from: "right", ms: 280 } },
] } } } });
const run = Play("cart", [{ click: "pay-button" }, "back"]);
if (!run.done || run.screen !== "cart") throw new Error(JSON.stringify(run.trace));
```

A run has a pointer too. `{ hover: "pay-button" }` moves it onto a layer, `"leave"` takes it away, and `{ press: "pay-button" }` holds a layer until `"release"` clicks it. After a click the pointer stays there, so `variants` can list the hover variant. `{ fill: { layer: "email", text: "a@b.co" } }` types, `{ key: "Enter" }` presses a key, `{ scroll: "footer" }` brings a layer into view and `{ wait: 2000 }` lets delays run. No other time passes.

An agent's run never opens or moves your player.

## For contributors

- `ink-model/src/prototype.rs` has the stored actions and `prototype/settings.rs` the stored settings. Anything inside `Open` needs `deny_unknown_fields`, so what a newer Ink wrote is kept whole. `to` always holds a layer ID, which copying relies on.
- `ink-scene/src/play.rs` decides what the pointer, keys and time do. It has no window or clock, and the player, `Play` and Tear share it. `play/view.rs` lays out the screen with everything on top as one picture, so clicks and drawing agree.
- A variant that is held is kept apart from one that lasts. It only decides how a component looks, and the resting one decides what it does.
- `ink-desktop/src/prototype/` draws links, the inspector section and the player.
