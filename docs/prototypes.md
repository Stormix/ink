# Prototypes

Link layers to screens and use the design in a window beside the canvas. Everyone can keep editing while it plays.

## Link a layer to a screen

1. Press Shift E to show links.
2. Select a layer inside a frame. A round handle appears to its right.
3. Drag the handle to another frame.

In the inspector, **Prototype → On click** does the same and also reaches frames on other pages. Choose **Go back** to return to the screen before. The next screen can appear at once, fade in, push the current screen away, slide over it or [move matching layers](#move-layers-between-screens). Choose **Ink** to reveal it behind a blue wave. Pick the edge where the wave starts and how long it takes to cross the screen.

With nothing selected, every link on the page shows. Select a layer or a frame to see only the links from and to it, and what it does on hover and press. A link to another page shows the name of its screen, which you can press to go there. A link to a deleted screen says so. Undo the deletion to repair it, or choose another screen.

A link on a component works in all its instances. Change it on one instance to make that one different.

## Open something on top

For a dialog, menu or sheet, choose its frame under **On click** and set **Shows** to **On top of this screen**. **Place** puts it at an edge, in the middle or next to the layer that opens it. It moves to the other side when there is no room.

A click outside closes it and does nothing else. Turn that off to keep it open until something in it uses **Close what is on top**. **On top, and again to close** makes a menu button that closes its own menu.

## Change a component

A click can show another variant of a component, which makes toggles and tabs work without extra screens. Put the variants in one set first, as [Design systems](design-systems.md) describes. Then select one of them and choose **On click → Change to** and the variant to show. Do the same on that variant to change back.

Every instance works from then on. Each keeps its own state, text and other changes until you start over.

## Draw a state on the layers

A state is another look for the same layers, such as Hover, Pressed or Error. It needs no second frame and no component.

1. Select a frame, group or component, such as a card, a field or a whole screen.
2. Choose **States → Shows → New state: Hover**, or another one. A bar at the top of the canvas says which state you are editing.
3. Change the real layers, such as the fill of the card and the color of its title.
4. Choose **Done** to return to the usual look.

**Starts** decides when a state shows: on hover, on press or by [values](#values-and-conditions). Checked and Error follow a value, so add one first. **Transition** makes a state dissolve or move its layers instead of showing at once.

The frame and all layers in it can change their position, size, colors, text and most other looks. The inspector lists what the selected layer changes, with a button to reset each change. Whatever a state leaves alone follows the usual look, so later edits there show in every state. Moving a layer moves it by the same distance in each state that places it elsewhere. Adding, deleting and reordering layers, editing their paths, or choosing a variable or shared style always counts for all states.

When several states show at once, press wins over hover, and hover wins over states that follow values. Copies take their states along, and instances get those of their component.

| Use | When |
| --- | --- |
| A state | The same layers look different, such as a hover color, an error border or an open row |
| A variant | The layers themselves differ, or people should be able to pick that look and place it on a screen |

## Show a variant on hover or press

A component can show another variant while the pointer is over it or while it is held down.

1. Select the component.
2. Choose **While hovering → Make a Hover variant**. Ink copies the component, puts both in one set and selects the copy.
3. Change how the copy looks.

**While pressing** does the same for a Pressed variant. When a set already has variants named Hover or Pressed, **Use Hover variants** connects each one to the variant it belongs to, for the whole set at once. Both can also open a frame on top, such as a tooltip.

The component keeps what it does on click, and so do the layers in it. A Hover variant needs no links of its own. If you link the variant itself, that link wins while it shows. The change ends when the pointer leaves or lets go. Something a click changed stays.

**Another trigger** adds what happens when the pointer comes or goes, on a key, after a while or when someone types.

## Values and conditions

A value remembers what someone types, picks or counts. Select a screen or a component and choose **Values and scrolling → Add value**. Give it a name and what it is at first, such as `email` and nothing, or `agree` and `false`. Each instance of a component has its own values. A screen can also use the values of other screens.

In a text layer, write `{name}` to show a value or `{48 * count}` to calculate a total during playback. You can use `+`, `-`, `*`, `/` and parentheses. Unknown names and invalid calculations stay as written.

| To make | Do this |
| --- | --- |
| A text field | Select the field or its text and choose the value under **Typing changes**. The drawn text is the placeholder. |
| Text that shows a value | Select the text and choose **Shows the value**. |
| A checkbox | Select the instance, turn on **Variant follows values** and test that the value is `true`. A click that changes the variant sets the value too. |
| A choice between several | Give each instance a test for its own answer, such as `plan` is `pro`. |
| An error message | Select it and turn on **Show it only when…**. It can stay hidden on the canvas. |
| A button that checks first | Choose **On click → Do it only when…**, then what happens and what happens otherwise. |

**Set a value** changes one from any trigger. Type another value's name in braces, such as `{email}`, to compare with it or copy it. Tests also compare the number of characters. Values stay when you change screens, and starting over resets them.

## Move layers between screens

Choose **Transition → Move layers** (**Glide** in Wet ink). Layers that are on both screens move, resize and change color on the way, and the rest fades. It also works when a click changes a variant and when a state comes or goes, but not for a frame on top.

Ink pairs layers up by your choice first. Next come the same layer, the only instance of a component or its set, and then the same name and type in the same place in the layer tree. Between screens, Ink also checks the remaining layers for matching words, pictures and unnamed shapes.

Under the transition, the inspector says how many layers move, come and go. Press that line to see the pairs and why they belong together. To correct one, select the layer on the first screen and choose another layer under **Moves to**, or **Nothing** to let it fade.

## Scroll

Set **Scrolls** on a frame whose content is larger than it. A screen that scrolls fills the height of the player. Layers directly in it can **Stay in place**, such as a header or a tab bar, or **Stop at the edge**.

On a screen that scrolls vertically, drag the **Fold** marker or set **Fold** in **Values and scrolling** to limit the visible height. The player also respects its own window height.

## Reactions and dragging

Select a layer and open **Reactions** in the inspector. **Add reaction** moves the layer while someone hovers, presses or drags it, on each tap, as they scroll or as a value changes. For each one, set what it changes **From** and **To**: across, down, turn, scale and fade. **Feel** picks a spring, or **Custom** for your own stiffness and damping.

**Dragging** lets people move the layer sideways, up and down or any way. **From** and **To** limit how far, counted from where the layer is drawn. **Stops at** takes places it snaps to, such as `-320, -160, 0`. A quick flick carries it to a stop further on.

**Sets value** keeps a value in step with the drag, for a slider or a sheet. Other layers can follow the value, conditions can test it, and a button that changes it moves the layer. **When it is let go**, under **Another trigger**, runs steps afterwards.

Reactions only show in the player. Other layers don’t make room, and the canvas and exports show the layer as drawn. They don’t move the starting frame itself. If your system asks for less motion, layers go to where they belong at once.

## Play

Press Ctrl Alt Enter or choose **Play** under **Prototype** in the inspector. **Start screen** names the outermost frame containing the whole selection. If you select a loose layer, select across screens or clear the selection, choose a screen from the list. Ink lists the current page first and gives priority to frames marked as **Starting point**. Choosing a screen keeps your current page and selection.

| Action | How |
| --- | --- |
| Go back | ← or Backspace, or the button in the player |
| Start over | R |
| Close what is on top | Escape, or a click outside |
| Move between text fields | Tab |
| Show links briefly | L |
| Fill the window, and return | Ctrl+Enter (⌘ Return on Mac) or the button in the player. Escape also returns |
| Find the screen on the canvas | **Show on canvas** |
| Close | Escape |

The options in the player's header choose another starting point and lay the screen out at another width. A screen with auto layout, or with layers that fill it, follows that width. Others stay as they are drawn. **Show values** lists every value and what happened last.

Drag the header to move the player and its lower right corner to resize it. These keys work while the player has focus, and a key that the design uses goes to the design. Click the canvas to edit again.

Edits to the screen you are on show at once, and you can still go back. A click where nothing is linked outlines what is. Text and empty frames let a click through to what is behind them. Other layers stop it. Locked layers still react.

If your system asks for less motion, screens change at once. **Play motion** in the options shows the transitions anyway.

## Record a test

A test is a click-through that has to keep working.

1. Select a frame directly on the canvas and choose **Tests → Record a test** in the inspector. You can also search for **Record a test** in the command palette. It uses the same screen choice as Play.
2. Click, type and go through the screens. Moving the pointer over something is only recorded when it brings up what you click, such as a menu.
3. Choose **Stop**.

The test holds your steps, the screen you ended on and the values there. Select the starting frame to rename, watch or remove a test under **Tests**. Choose **Record another test** above the list to start again from that frame. **Record a test** also stays available in the command palette and the player’s options.

Tests run by themselves shortly after every edit, whether it came from you or an agent. When one stops working, a message names the step and the reason, and **Watch** plays it in the player up to that point. The message goes away once the test works again.

## Share a clickable file

Select a frame or a layer inside it. Check **Start screen** under **Prototype** and choose **Export clickable HTML…** beside **Play**. The same command is in the toolbar’s **Export** menu, the inspector’s **Export** section and the command palette.

If the selection doesn’t identify one screen, choose the starting screen before naming the file. The file includes every screen reachable from there and opens in a browser without Ink or a connection. To copy just the selected layers, use **Copy selection as → HTML** in the inspector.

Links, frames on top, variants, states, typing, values, conditions, scrolling, keys and delays work as in the player. These differ:

- **Move layers** becomes a dissolve.
- Reactions and dragging do nothing.
- A screen that is larger than the window is scaled down to fit, and one that scrolls only to its width. It never gets another layout.
- When a variant, a state or a text changes size, the layers around it stay where they are.
- Text looks different on a computer without its font, unless the font is attached to the design.
- There is no Back or Restart button. Reload the page to start over.

The message after the export names the first thing that differs in your prototype. The Export section lists more while the same layers are selected, or the first screen if nothing was.

## Copies and other files

Duplicating several screens together links the copies to each other. A link to a screen you left out still goes to the original. Pasting into another design removes links to screens that are not part of the paste. Duplicating a screen leaves its starting point and tests with the original, while duplicating a page copies them too.

A design with links does not open in Ink 0.2.2 or older. Pen files, SVG, copied HTML and PDF leave links out.

## Agents

Agents read and write `design.interactions` and `design.prototype` on a layer, and `Play` in a [program](code-mode.md) uses the prototype after the edits so far. A click goes through the same hit testing as the player and fails with the reason, such as another layer covering the button. If the program throws, nothing is committed. Agents limited to review can play but not link. Broken links are listed in `design_issues`.

```js
Update("pay-button", { design: { interactions: { click: { actions: [
  { type: "go", to: "receipt", transition: { kind: "push", from: "right", ms: 280 } },
] } } } });
const run = Play("cart", [{ click: "pay-button" }, "back"]);
if (!run.done || run.screen !== "cart") throw new Error(JSON.stringify(run.trace));
```

A run has a pointer too. `{ hover: "pay-button" }` moves it onto a layer, `"leave"` takes it away, and `{ press: "pay-button" }` holds a layer until `"release"` clicks it. After a click the pointer stays there, so `variants` can list the hover variant. `{ fill: { layer: "email", text: "a@b.co" } }` types, `{ key: "Enter" }` presses a key, `{ drag: { layer: "sheet", by: [0, -300] } }` drags a layer and lets go, `{ scroll: "footer" }` brings a layer into view and `{ wait: 2000 }` lets delays run. No other time passes.

`Replay()` repeats the recorded tests after the edits so far. When the edits of a program break a test that passed before, `execute` returns it in `tests_failed` with the step and the reason.

An agent's run never opens or moves your player.

## For contributors

- `ink-model/src/prototype.rs` has the stored actions and `prototype/settings.rs` the stored settings. States and recorded tests are in `prototype/poses.rs`. Anything inside `Open` needs `deny_unknown_fields`, so what a newer Ink wrote is kept whole. `to` always holds a layer ID, which copying relies on.
- `prototype/reactions.rs` in ink-model has reactions, dragging and the spring. `play/reactions.rs` in ink-scene puts layers there after layout, so clicks and drawing agree. Only `Session::advance` lets time pass for springs, and a run has none.
- `ink-scene/src/play.rs` decides what the pointer, keys and time do. It has no window or clock, and the player, `Play` and Tear share it. `play/view.rs` lays out the screen with everything on top as one picture, so clicks and drawing agree.
- A variant that is held is kept apart from one that lasts. It only decides how a component looks, and the resting one decides what it does.
- `play/morph.rs` pairs layers up and draws them on their way, and `play/replay.rs` repeats tests.
- `ink-scene/src/clickable/player.js` plays the HTML file. It follows the rules in `play.rs`, so change both together.
- `ink-desktop/src/prototype/` draws links, the inspector sections and the player. `posing.rs` stores edits with the state on screen instead of on the layer.
