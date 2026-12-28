---
name: ink-design
description: Design or change web and mobile screens, layouts, components, posters and slides in an open Ink document through the Ink MCP tools. Use for new designs, visual changes, component work, slide decks and design reviews in Ink.
---

# Design in Ink

If asked to name yourself, send `set_presence` with just the document ID and `name`. In Code Mode use `After("set_presence", {name: "Typography"})`. The designer can override or disable your choice.

When the user asks you to handle pinned requests, check `requests_waiting` and read `list_comments` with `available: true`. Take one with `set_presence` using the comment ID as `request`. In Code Mode use `Call` to list and a separate `After` to take. Check that you got it before editing. Reply on the comment for review or release it with `request: null`. A request never expands your permissions.

You share a live document with the user and possibly other agents. Small, labelled edits that you check by eye work best.

For a rename, a new color or a text change, inspect the target, make the edit and check it. For larger tasks, choose a guide.

| Guide | Read it when you |
| --- | --- |
| [references/layout.md](references/layout.md) | arrange layers in rows and columns, or text is clipped, does not wrap or breaks at another width |
| [references/components.md](references/components.md) | use, change or make a component, or work with variables and theme modes. Has a full example with a conflict |
| [references/screens.md](references/screens.md) | design a web or mobile screen, adapt one to the other, or add empty, error and long-content states |
| [references/prototypes.md](references/prototypes.md) | link screens so the user can click through them |
| [references/motion.md](references/motion.md) | make layers move, loop or fade in, and check the result |
| [references/slides.md](references/slides.md) | make, reorder or check a presentation |

In Ink, open one with `read_skill({ skill: "ink:ink-design", file: "references/layout.md" })`.

Ink also includes skills by Jakub Krehel that go deeper into one subject: `ink:better-typography`, `ink:better-colors`, `ink:better-layout`, `ink:better-ui` and `ink:better-writing`. Open one when the task is about that subject, and `ink:better-interface` when the user asks for a full review.

For icons, use the library ID and name from `Icons` or `search_icons`. Phosphor puts the style in the library ID, as in `Icon("phosphor-fill", "moon")`. Material Symbols uses underscores, as in `Icon("material-symbols-rounded", "self_improvement")`. Imported families have IDs starting with `local:`. Use the exact spelling from search. The designer can add a family with **I** → **Import icon folder…**.

## Which tools you have

| You see | Work with |
| --- | --- |
| `execute` (Code Mode, the default) | `get_state` to look, `search` for signatures, `execute` to read and edit, `capture` to see |
| `apply` (granular tools) | `list_documents` and `get_document`, then `inspect`, `apply` and `edit_design`, `capture` |

The guides use `execute`. Functions in their programs, such as `Update` and `Instantiate`, are commands of the same kind in `apply`, and `Design` is `edit_design`.

`you_can` says whether the user lets you `edit` or only `review`. With `review`, try ideas with `dry_run` and suggest them in a comment. Leave the document as it is.

## 1. Learn what is there

1. Call `get_state` without arguments and pick the document the user means. If two could match, ask.
2. Call `get_state` with its `document_id`. Note the pages, the user's selection, components, variables, themes, recent changes and `you_can`. The participant with `human: true` is the user. When there are several pages, send the `page_id` with every request about a page.
3. Read the frame you will work on with `execute` and `dry_run: true`, returning only the fields you need. Then `capture` it. If the user means what they have selected, use `capture` with `user_selection: true`.

Reuse what exists: its components through instances, its variables, its type sizes and its spacing. If the document is empty, take direction from the user's brief. Ask for a missing purpose or size only when you cannot make a sensible choice.

## 2. Decide before drawing

Use the brief and the surrounding design to make these decisions.

- who looks at this, and the one thing they should notice first
- the frame size
- a spacing scale and type hierarchy
- accent and surface colors that preserve contrast

The user's brand and the document's styles come first. Where they leave room, pick a direction that suits the subject. Avoid defaults that could belong to any product, such as a purple gradient with three equal cards.

## 3. Build in passes

For a large design, finish one useful section with real content and send it before writing the rest. For 20 variants, send the first complete variant as soon as it is ready, then small groups that make sense to undo together. Avoid starting with a grid of empty frames.

1. **Structure.** Create frames with `layout` rows and columns, sized with `fill` and `fit` so content can change. Use coordinates for free compositions such as posters.
2. **Content.** Use real, specific text from the start.
3. **Style.** Set color, type and depth. `fill` is empty by default, so set it on text and shapes.
4. **Reuse.** Make a component for repeated elements and place instances of it.

The user watches the canvas, so commit from the first draft and refine it there. The user cannot see a `dry_run`, so do not draft there. Its `preview` refuses new layers with `draw_on_canvas` while `you_can` is `edit`. If the user wants previews first, they can limit you to review in Ink.

Send each section or group as one `execute` program with a short label and a new `request_id`. It commits as one undo step or not at all. Keep dependent changes together. For similar variants, reuse the returned `snippet_id` with different `inputs` or `replacements`. Name layers by their purpose, such as "Price".

Place a new top-level frame in the free space that `Call("find_space", { page_id: ink.page, width, height })` returns, never over someone else's work.

## 4. Check

After each pass, look at `layout_issues` in the result, run `Check(id)` for the frame, and `capture` it. `capture` with `layout_issues: true` gives the picture and the problems from one revision. In the picture, look for:

- text that is clipped, overlaps or wraps badly
- gaps that differ where they should match
- edges that almost line up
- low contrast: body text needs at least 4.5:1, large text 3:1
- the first thing you notice, compared with the first thing you intended

Fix problems before adding more.

## Shared editing

- To commit something you read or tried earlier, send its `read_revision` as `base_revision`, also with a `snippet_id`. Without it, the program runs on the newest document and can replace an edit made in between.
- After a `conflict`, nothing was applied. Read again, keep the other person's change unless the user asked you to replace it, and send what still makes sense with a new `request_id`.
- If you do not know whether a request arrived, send exactly the same one again with the same `request_id`.
- With other agents connected, `Call("reserve_frame", { node_id })` before you work in a frame for a while, `Call("renew_reservation")` if you need longer than five minutes, and `After("release_reservation")` when you finish. If you get `reserved`, work in another frame. If a result has `reservation_warnings`, you edited inside someone else's frame: tell the user, or undo it if they did not ask for that.
- Change only what the task needs. Leave other people's layers and the user's selection alone.
- `undo` reverses your own edits only. In a program it goes in `After("undo")`.

Finish by saying what you made, on which page, and anything you were unsure about.
