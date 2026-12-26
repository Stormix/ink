# Prototypes in Ink

Status: approved on 2026-12-25. All six milestones are built, and [Prototypes](prototypes.md) describes them.

## The idea

Press Play on a frame and use the design in a small live window beside the canvas. Keep editing while it runs. Buttons respond, menus open, fields accept typing, and an agent can prove that the flow works before it hands it to you.

Figma's agent can already wire frames into a flow, so agent wiring alone won't set Ink apart. These five things can:

| Problem in Figma | In Ink |
| --- | --- |
| A frame or variant for every state. Its own example of five checkboxes takes 32 frames and 160 connections when done by hand. | One set of layers with states and values |
| No native text input that we could find. Users were still asking in April 2026. | Fields that accept typing, with the drawn text as the placeholder |
| Connector lines everywhere | Lines only for what you selected. Shared navigation is wired once, on the component. |
| You find a dead end by clicking into it | Agents and designers run a flow and get the failing step and the reason |
| Fixed-size frames | Drag the player's edge and the screen reflows, using Ink's own layout |

## Decisions

- **Older versions:** a design that uses prototypes won't open in Ink 0.2.2 and older. Designs without them are unaffected. The new format keeps unknown data, so later prototype features won't break files again.
- **First public release:** milestones 1 to 3. Nothing ships before typing, values and conditions work.
- **Player:** floats over the canvas, with a button to fill the window. It shares that space with the chat panel.
- **Hover, checked and error states:** component variants first, then states on layers in milestone 4. Both stay.
- **Sharing outside Ink:** one clickable HTML file, in milestone 6.

## Milestones

Milestones 1 to 3 make up the first public release. Each later one can ship alone.

### 1. Link and play

- **Link:** turn on links with Shift+E. Drag the handle on a selected layer to a frame, or choose the frame in the inspector. The inspector route also reaches frames on other pages.
- **Actions:** go to a screen, or go back.
- **Transitions:** instant, dissolve, push and slide.
- **Play:** Ctrl+Alt+Enter starts at the frame that holds the selection. The player has Back, Restart, Expand and Close. A click that hits nothing outlines what can be clicked.
- **Live edits:** when you or an agent changes the current screen, it redraws in place and keeps the Back history. The canvas never moves by itself.
- **Agents:** they read and write links, and call `Play()` inside a program to test edits that aren't committed yet.

### 2. Components that respond

- Hover, press, enter, leave, key and delay triggers.
- Switch an instance to another variant and keep its overrides. Two instances keep separate states.
- Open, close and toggle overlays. Scroll long screens, with fixed and sticky layers.
- Resize the player to see the screen reflow.
- Named starting points, stored on their frames.

### 3. Real input

- Text fields, checkboxes and choices tied to named values. Tab, Enter and input method editors work.
- When/then/otherwise rows. Comparisons include length, contains and is empty.
- Values belong to a screen or component, with one copy per instance. Restart resets all of them.
- A drawer shows the current values and the last steps.

Before starting this, time one state change on a dense screen. Typing triggers a layout per keystroke, so the result decides whether text needs a faster path.

### 4. States on the canvas

- Choose Hover, Checked, Error or your own state in the inspector and edit the real layers. Changed properties are listed and can be reset.
- Record a click-through as a test. Ink repeats it after each change and posts a quiet result such as "Checkout failed at step 3", with a button to watch. Agents can replay tests and learn which ones their edit broke.

### 5. Matched motion

Layers move between screens, variants or states. Ink pairs them by explicit choice, then as the same layer, then by component, then by name. You can see and correct the pairs between screens. The player draws the pictures in between from the layers, a little ahead of time.

### 6. A clickable file

Export a prototype as one HTML file that works in a browser, with a list of what it leaves out.

## How an agent uses it

```js
Update("pay-button", { design: { interactions: { click: { actions: [
  { type: "go", to: "receipt", transition: { kind: "push", from: "right", ms: 280 } },
] } } } });

const run = Play("cart", [{ click: "pay-button" }, "back"]);
if (!run.done || run.screen !== "cart") throw new Error(JSON.stringify(run.trace));
```

`Play` clicks through the same hit testing as the player. It fails with a reason, such as "Pay is covered by Toast". Throwing commits nothing. Review-only agents can play but can't wire.

## Technical design

### Data

Two maps join `NodeDesign` in `crates/ink-model/src/design.rs`. Both are skipped when empty.

```rust
interactions: BTreeMap<String, Open<Interaction>>, // key is the trigger: click, hover, key:Enter
prototype: BTreeMap<String, Value>,                // start, scroll, input, states, tests

enum Open<T> { Known(T), Later(Value) }            // keeps what a newer Ink wrote
```

- `design` already merges one entry at a time, removes with null and reaches component instances. Adding both names to `is_section` in `crates/ink-engine/src/record.rs` gives each trigger its own undo and conflicts.
- Every known struct inside `Open` needs `deny_unknown_fields`. Without it, Ink would silently drop a newer field on save.
- There is no document-level field. `crates/ink-engine/src/document.rs` lists those by hand, and one that is missed there loses edits without an error.
- `to` always holds a layer ID, so one function can rewrite links, even in actions this version doesn't know.
- Current screen, history, values and scroll position never enter the document.

### Player

A new module, `crates/ink-scene/src/play.rs`, takes an event and returns what happened. It has no window or clock. The desktop player, `Play()` and Tear share it.

- **Milestone 1** needs no new layout. `deck::Slide::new` already lifts a frame out of the laid-out page, as the slide show does.
- **From milestone 2**, state changes apply to a scratch copy of the current screen, which is laid out once per change and never per animation frame.
- **Clicks** go from front to back. The first layer with an action, on itself or a parent, wins. Text and frames that paint nothing let the click through. Any other painted layer stops it. Locked layers still respond.

### Rules I've chosen

- **Copying:** links between copied screens point at the copies. Today each selected layer is duplicated on its own, so this needs a pass over the whole batch.
- **Pasting:** links to screens left behind survive in the same document. In another document they are dropped, with a notice.
- **Deleting a screen:** the link stays and shows as broken. Undo reconnects it.
- **Links inside components** target screens and variants, never a layer within the component. Values do the rest. This keeps detaching safe.
- **Reduced motion:** the player follows the system setting and offers a Play motion switch.
- **Web links** open only from a person's click, never from an agent's run.

## Checks

- **Tear:** a new model for linking, copying, deleting, undoing and overriding, and for whether the player agrees with a simple model of screens and history. A file with made-up future actions must save back unchanged.
- **Direct:** wire and play a synthetic flow through a real MCP client while an agent edits the current screen. Paste between documents. Present a deck, because the player shares its drawing code.
- **Interface:** Impeccable's guidance, then `verify-ink` captures in light and dark, at the narrowest panel, with hover, empty and broken-link states.
- Each milestone gets a changeset and an update to the docs and agent skill.

## Risks

- **Speed.** A state change on a screen with 1,081 layers takes about 6 ms to lay out and 32 ms to draw away from the window's thread. Matched motion draws its pictures ahead on several threads for that reason.
- **Copy paths are scattered.** Duplicate, paste, slots, library import and detach each handle IDs separately. A missed one leaves a copy linked to the original with no error.
- **Work in progress.** The uncommitted chat work changes the same workspace and command files. I'd land it first, then build this in a separate worktree.

## Left out

Video, sensors, voice, device frames, a node graph for logic, free-form scripts in prototypes, and any change to the slide show.
