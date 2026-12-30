# Direction in Ink

Use this for a new design, a redesign or a set of variations. The user's brand and instructions win over everything here, also when they ask for a look this guide warns about.

## Find the idea

If the brief does not say what the product is, who it is for or what the design has to achieve, choose a specific answer yourself and tell the user. "A ferry pass for people who commute to the islands" gives you something to draw. "A modern app" does not.

Start from what is particular to the subject: what people handle, how it is made, what they compare, where they are when they need it. A ferry company has tides, ramps, a timetable and weather. Its site could open on tomorrow's tide curve with the departures sitting on it. That page would make no sense for a bank, which is the test to use.

Think of two or three structures before you choose:

- one led by the subject itself, shown large
- one led by a comparison, a sequence or a measurement
- one that borrows the form of an object the audience knows, such as a ticket, a ledger or a map

If two of them differ only in color or font, they are one idea. When the user wants to choose, offer three or four directions in a line each, with ground color, accent, typeface and idea, and draw the one they pick.

Then give the idea more than one job. The tide curve that opens the page can become the control for choosing a crossing, and later the axis of the price chart. Repeating it as decoration does not count.

## Write it down, then doubt it

Before you draw, put the plan in a few lines:

- **Color:** four to six hex values, each with a job: ground, text, action, perhaps one for state
- **Type:** the families, what each is for, and the sizes
- **Layout:** one sentence for each section or screen, and what lines up with what
- **The bold part:** the one thing people will remember

Now imagine the same request for another company. If you would have written nearly the same plan, change the part that is interchangeable. Avoiding one common look usually leads straight to the next, so replace it with something from the subject, not with the opposite.

These are the usual results when nobody chose:

- a cream ground, a serif headline and a terracotta accent
- near-black with one bright green or orange accent, or purple-to-blue gradients and glowing edges
- a newspaper look with hairlines and dense columns, for a subject that is not news
- identical rounded cards with the same soft shadow, three in a row
- a huge number with a small label and three statistics as the opening

## Make the plan part of the document

The plan's colors, type and spacing belong in variables and styles, so that every layer follows them and the user can change them in one place.

- **The document has some:** plan with them. Read them from `get_state`, use each by its role and add only what is missing. Never add a second name for a color that exists.
- **It has none:** create them in the program that draws the first frame. Name them by role, such as `color/action`, not `color/orange`. Four to six colors, two or three text styles and the spacing step are enough to start.
- **The user has a library:** `Call("list_libraries")` shows what is linked or allowed. Use its parts before you make your own.

This program needs `scope: "document"`. It also works as one proposal with **Ask to edit**.

```js
const color = value => ({ kind: "color", values: [{ value }] });
Command({ op: "set_document", patch: { design: { variables: {
  "color/ground": color("#F4EFE4"), "color/ink": color("#14213D"), "color/action": color("#C4421F"),
  "space/step": { kind: "number", values: [{ value: 8 }] },
} } } });
const spot = Call("find_space", { page_id: ink.page, width: 360, height: 200 }).bounds;
const card = Insert(ink.page, {
  kind: "frame", name: "Departure", x: spot.x, y: spot.y, width: 360, height_mode: "fit",
  layout: { direction: "column", gap: 8, padding: [24, 24, 24, 24] },
  design: { bindings: { fill: "color/ground", "layout.gap": "space/step" } },
  children: [
    { kind: "text", name: "Time", text: "07:40", font_size: 48, font_weight: 700, design: { bindings: { fill: "color/ink" } } },
    { kind: "text", name: "Route", text: "Saltholm North", font_size: 18, design: { bindings: { fill: "color/ink" } } },
  ],
});
const part = name => Find({ name }, card)[0].id;
Design({ action: "create_style", id: part("Time"), kind: "text", name: "Display" });
Design({ action: "create_style", id: part("Route"), kind: "text", name: "Body" });
return { card, issues: Check(card) };
```

Later layers follow a style with `Design({ action: "apply_style", id, name: "Body" })`. For light and dark, add a `mode` theme and a second value to the same variables instead of new names. Make repeated parts components. When a fill, glow or shader look repeats, save it with `save_recipe`. `components.md` has the details.

## Composition

- Be bold in one place and quiet around it. When the design is done, look for one decoration to remove.
- Decide what the eye reaches first and make it clearly larger, darker or more alone than the next thing.
- Let sections differ in density and scale. Keep a few alignments through the whole design.
- Group with space and shared edges first. If a card still works without its border, fill and shadow, it does not need to be a card. Do not put cards inside cards.
- Lines, numbers and labels have to tell the reader something. Number items only when their order matters. Leave out the small label above a heading when the heading is clear alone.

## Type

- `font_family` is Segoe UI until you set it, so choose one on purpose. Prefer families the document already uses. Ink shows a stand-in for a font the computer lacks and you cannot list the installed ones, so look at the letters in the first `capture` and tell the user which fonts the design needs.
- Use one family with clear steps in size and weight, or two that are clearly different.
- Let large type do some of the work through its size, its line breaks and its place against the picture. Coloring or slanting one word of the headline is not a type idea.
- Write labels in sentence case. Keep letter spacing at 0 unless the typeface needs help at that size. Check large, heavy letters for strokes that touch.
- Use a monospaced face for code, not to look technical. For figures that must line up, set `typography: { features: { tnum: 1 } }`.

## Words

Write what a finished version would say, with names, prices, times and units that fit together. Use the reader's words. "Bikes travel free before 09:00" helps more than "Seamless journeys". Keep text the user supplied. Mark facts you made up as sample content when you report back.

- The design speaks to its reader, never about itself. Words from the brief, such as "bold" or "premium", do not belong on the page.
- Each piece of text has one job. Cut a caption that repeats its heading, and any badge that says nothing.
- Join facts with words, layout or a comma. Rows of dots, dashes between label and text, and arrows after every link look generated.

## Pictures, motion and shaders

- Use pictures from the document or the user. Never invent an image address. If a design depends on a photo you do not have, put a named frame such as "Photo: harbour at dawn" in its place, at the right size, and tell the user.
- Draw diagrams, charts, maps, marks and controls as layers, with positions computed from the data.
- Do not assemble people, animals or products from basic shapes. The result rarely looks intended.
- A 3D model can carry a product shot. When the user supplies a GLB file, put it in `appearance.fills` as `{ source: { type: "model", model: { asset } } }` and set `camera` and `light` in `model` for the composition. Copy the layer for a second angle, since copies share the file. To show a screen, label or package design on it, build that as a frame and link it with `artwork: [{ material, layer }]` in `model`, with the material from `Materials(asset)`. For a film, hold a clip from `Clips(asset)` in `poses` and animate it, the camera or the focus in `design.motion`. Capture each change of camera, because a small turn can hide what matters.
- Use a shader where it stands for a material, light or movement that belongs to the subject: water behind the tide curve, paper on a ticket, grain on a photo. Set its colors from the palette. One or two in a design are usually enough, and text needs a calm area. `ShaderPresets()` lists them.
- Motion either answers what a person did or marks one moment. The same fade on every section does neither.

## References

When the user gives a reference, say what you take from it: its rhythm, type sizes, spacing, color balance or the way it treats pictures. Do not copy its artwork, logo or text. When the design should match the reference, capture yours at the same size, compare the two part by part and list the differences before you repair them.

## Variations

For an assigned copy, check `edit_access` in `get_state`. Claim the available pin with `After("set_presence", {request: comment_id})` in a separate call. Start each edit and reply ID with the returned `request_id_prefix`. Keep edits inside the pinned frame and leave shared resources alone. Capture the result before replying on that pin, since the reply ends temporary access.

Each variation answers the same brief with its own idea. Change the composition, the reading order or the main interaction. Keep the content and the facts the same, so that the user compares ideas and not texts.

Name each frame after its idea, such as "Tide curve" or "Departure board", and say in one sentence what it does better than the others. If the user asked to keep the style, keep the type, colors and components, and change the structure.
