# Web and mobile screens in Ink

## Start with the task

Finish this sentence before you draw: "Someone opens this screen to ___, and is done when ___." The first blank gets the best position and the most contrast. The second is usually the main button. Everything else is quieter, or on another screen.

For a ferry app, "to see when the next boat leaves" puts the next departure at the top in large type. The search field and the filters come after it, even though they are easier to draw.

If the document has screens already, `capture` one or two and keep their frame size, margins, navigation and type sizes.

## Show the work

Find the thing people came to look at or change, such as a route, a photo, a waveform or a queue. Give it the largest area and draw it as they would recognize it.

- Show the screen in use: something selected, a filter on, a decision waiting. Lists, counts and totals have to agree with that state.
- Put a control where its effect shows. The ends of a selected range can be its handles.
- Do not start from a sidebar, a row of number cards and a table. Use them when the task needs them.

Pick the control people expect:

| To | Use |
| --- | --- |
| Turn something on or off | A switch or checkbox |
| Choose one of two to four views or modes | Tabs or a segmented control |
| Choose one of many | A menu, with search for long lists |
| Set an amount | A stepper or field for exact values, a slider for rough ones |
| Choose a color | Swatches |
| Use a common tool | An icon people know, with a name for the others |

Several screens are one product. Decide the navigation, type sizes, color roles and how data is drawn before the first one, and make components of what repeats. Vary the arrangement with the task, so that a flow is not the same stack of cards four times. Keep the thing the user picked recognizable from screen to screen.

## Make the choice clear

Check the brief or the code behind the control before you name the action. If the next step is a preview, say "Preview booking". Save "Book two seats" for the step that books them. Use familiar terms and keep the verb through the task. After "Hold two seats", the message says "Two seats held".

Cover the body text and read the title, values and controls. What could someone still misunderstand? Cut instructions that repeat the controls. Keep the facts that change the decision visible before someone acts.

- Say what the action affects. If four rows are selected but the export includes every match, say "Export all 280 results".
- For permissions, say who gets access, what they can do, where and when. If an invitation grants access to the whole workspace, name the workspace.
- Say what cannot be undone. If recovery is possible, say how and give any known deadline.

Never promise a retry, an undo window or a refund without evidence. If a missing fact changes the choice, ask the user or flag it in your reply. Keep the question off the canvas.

## Frame and structure

| | Phone | Web |
| --- | --- | --- |
| Frame, if none is given | 390 × 844 | 1440 × 900 |
| Side margin | 16 to 24 | 24 to 40, with the content in a column up to about 1200 wide |
| Reading text | 16, lines of the full width | 16, lines up to about 680 wide |
| Touch or click target | At least 44 high | At least 32 high |

- Make the screen a column: header, content, then navigation if it sits at the bottom. Give the content `height_mode: "fill"`, so the bottom bar stays at the bottom.
- A long page can be taller than the frame. For the web, make the page frame `height_mode: "fit"`. For a phone, keep the frame and clip the list, so the user sees what fits on the device.
- Leave room for the system bars on a phone, about 48 at the top and 24 at the bottom. Draw them only if the user's other screens have them.

`layout.md` explains the sizing modes.

## From web to phone

Make a second frame beside the first instead of squeezing it. Keep the content, the names of layers and the components, and change the arrangement.

| Web | Phone |
| --- | --- |
| Sidebar, or five or more links in the header | Up to five destinations in a bottom bar, the rest behind "More" |
| Columns side by side | One column, the part that serves the task first |
| Table | A list. Each row has the two or three values people compare, the rest is on the detail screen |
| Details in a side panel | A screen of its own with a way back |
| Actions that show on hover | Always visible, or behind a menu button |
| Main button at the end of a form | Full width, within reach of a thumb |

Density follows the use. A tool that someone has open all day can have rows of 32 to 40 and 13 to 14 type. A screen used now and then, or while walking, needs larger rows and fewer of them. If the document has a theme axis for density or device, choose its value on the frame with `choose_theme` instead of changing sizes by hand.

## States

Design the screen with real content first. Then cover the states that this screen can really get into:

| State | What it needs |
| --- | --- |
| Empty | Why it is empty and the one action that changes that. "No saved routes. Save one from any departure." |
| Error | What happened, what still works, and a way to go on. Keep what the user typed |
| Loading | Only if it takes long enough to see. Same layout as the content, so nothing jumps |
| Long content | The longest real name, a large number, many rows, and a language with longer words |

For requested variations, put the copies beside the finished screen. Their instances stay linked to the masters.

```js
const base = Get("departures");
const names = ["Empty", "Offline", "Long names"];
const gap = 80;
const { x, y, width, height } = base.bounds;
const room = Call("find_space", {
  node_id: base.id, side: "right", margin: gap,
  width: names.length * (width + gap) - gap, height,
}).bounds;
return names.map((name, i) => {
  const id = Copy(base, { x: room.x - x + i * (width + gap), y: room.y - y });
  Update(id, { name: `Departures / ${name}` });
  return [name, id];
});
```

Then change the content of each copy. Layers in a copy have new ids, so find them by name inside it: `Find({ name: "List" }, copyId)`. If a component has a variant for the state, switch to it. See `components.md`.

To check an unrequested state, change the existing layers in a program with `dry_run: true` and a preview, without copying the screen. Leave the user's document unchanged.

## Dark mode and other themes

If `get_state` shows a theme axis such as `mode: ["light", "dark"]`, preview the screen in each value with a dry run, as in `components.md`. Commit a second frame only if the user wants to see both. If the document has no themes, design the mode that was asked for and do not invent an axis.

## Check

`capture` the screens together with `node_ids`, then look at each one alone.

- Within two seconds, can you tell what the screen is for and what to do next?
- Is there one main button?
- Are targets large enough and at least 8 apart on a phone?
- Does the text hold at 320 wide, or at the narrowest web width? See `layout.md`.
- Do the same things have the same names, order and look on web and phone?
- Does every message say something the user can act on?
- Read only the headings, labels and numbers. Is that enough to know the state of things and what to do?
