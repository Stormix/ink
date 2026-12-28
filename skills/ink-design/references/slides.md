# Slides in Ink

A slide is an ordinary frame. The document's `slides` list says which frames are in the deck and in what order. While that list is empty, every top-level frame on every page is a slide, in page and layer order.

## Plan the sequence

Write one line per slide before you draw, saying what the audience knows after it. If two slides have the same line, merge them. If a line needs "and", split it.

Use the line as the title. "Morning boats are full by 07:30" tells more than "Capacity".

## Look at the deck first

Run this with `dry_run: true`:

```js
const deck = Call("get_document").slides;
return {
  chosen: deck.length > 0,
  deck: deck.map(id => { const n = Get(id); return [id, n.name, n.width, n.height, n.visible]; }),
  frames: Pages().flatMap(p => Children(p.id).filter(n => n.kind === "frame").map(n => [n.id, n.name, p.name])),
};
```

- **The list has entries:** new frames are not in the deck until you add them.
- **The list is empty:** all of `frames` are slides now. The first list you write replaces that, so include the ones that belong in the deck. If you cannot tell, ask.

## Consistent frames

- Match the existing slide size. For a new deck, try 1280 × 720 and keep it consistent.
- Give every slide a fill. In the show and in the PDF, a frame without one is on white.
- Keep the margin, the title's position and the type sizes the same throughout. Vary the layout of the content area instead.
- For 1280 × 720, use titles of 40 to 56, text of 24 to 28, and nothing under 18. Scale these with the frame.
- Aim for one idea and at most about 40 words. Details belong in what the speaker says or in a handout.
- For repeated parts, such as a footer or a quote, use a component. See `components.md`.

## Choose each layout

Let the line you wrote for a slide decide what is on it.

| The slide says | Show |
| --- | --- |
| One number matters | The number at 160 or more, what it counts, and what it is compared with |
| This changed, or this beats that | Two sides on the same scale, the stronger one with more weight |
| It happens in this order | Three to five steps, drawn as the thing that moves through them |
| This is what it looks like | The object or screen, as large as the slide allows |
| The data proves it | One chart, with the point that proves it in the accent color |
| Remember this | One sentence, very large, and nothing else |

Two or three slides in a row with only a title and text need another layout. Hold the deck together with one device, such as a line that continues from slide to slide.

## Example: add three slides

Run with `scope: "document"` because this changes the deck. Start from the chosen order, or preserve the automatic order of top-level frames when the list is empty.

```js
const W = 1280, H = 720, GAP = 80;
const plan = [
  { name: "Problem", title: "Morning boats are full by 07:30", body: "One in five commuters waits for the next departure." },
  { name: "Proposal", title: "Add a 07:15 from Saltholm", body: "The Heron is free until 08:00 and needs no extra crew." },
  { name: "Decision", title: "Start the trial on 1 March", body: "We need a yes from the harbour office by Friday." },
];
const chosen = Call("get_document").slides;
const deck = chosen.length ? chosen : Pages().flatMap(p =>
  Children(p.id).filter(n => n.kind === "frame").map(n => n.id)
);
const room = Call("find_space", { page_id: ink.page, width: plan.length * (W + GAP) - GAP, height: H, margin: GAP }).bounds;

const added = plan.map(({ name, title, body }, i) => Insert(ink.page, {
  kind: "frame", name, x: room.x + i * (W + GAP), y: room.y, width: W, height: H, clip: true, fill: "#F7F5EF",
  layout: { direction: "column", gap: 24, padding: [96, 96, 72, 96] },
  children: [
    { kind: "text", name: "Title", text: title, width_mode: "fill", font_size: 52, font_weight: 700, fill: "#14213D" },
    { kind: "text", name: "Body", text: body, width_mode: "fill", font_size: 28, fill: "#3D4A63", typography: { line_height: 1.4 } },
  ],
}));

Command({ op: "set_document", patch: { slides: [...deck, ...added] } });
After("capture", { node_ids: added, scale: 0.5 });
return { added, issues: added.flatMap(id => Check(id)) };
```

This is the frame that all slides share. Next, give each one what its message needs: a chart, a map, a large number. `ink:ink-scripts` covers charts. Text and shapes stay editable, so avoid pasting a picture of a slide.

Writing the list makes the order explicit. If the user wants automatic ordering to continue, omit the `set_document` command and add top-level frames in reading order.

## Order

To move, add or remove a slide, write the whole list:

```js
const deck = Call("get_document").slides;
const next = deck.filter(id => id !== "decision");
next.splice(1, 0, "decision");
Command({ op: "set_document", patch: { slides: next } });
```

- Moving frames on the canvas does not change a chosen order. Place them in deck order anyway, because people read the canvas too.
- Leaving a frame out of the list keeps the frame.
- Hidden frames stay in the list but are not shown or exported.
- Someone may reorder slides while you work. Send the `base_revision` you read the deck at. After a conflict, read the list again and apply your change to the new order.

Within a slide, keep the layers in reading order: title, main content, supporting text, footer. In a column this is the order you see. In a free layout, set it with `Reorder`, and remember that later layers paint on top.

## Check

1. Read the deck again with the first program. The names in order should tell the story.
2. `capture` the slides with `node_ids` in deck order, up to 16 at a time. At `scale: 0.25` you see the rhythm: titles in the same place, and no slide much fuller than the rest.
3. `capture` the densest slide at full size. If you have to search for the point, cut text before you make it smaller.
4. Run `Check` on each slide. Whatever sticks out of the frame is cut off in the PDF.

Make a PDF only when the user wants one, with `After("export", { format: "pdf" })`. Without `node_ids` it has the whole deck in order. Check warnings for text that could not be made searchable. Remove sensitive text before export, since covering it with a shape can still leave it searchable.

With granular tools, the same steps are `get_document` for `slides`, `apply` with `create` and `set_document`, `capture` with `node_ids`, and `export`.
