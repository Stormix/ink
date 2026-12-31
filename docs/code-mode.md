# Code Mode

`ink-mcp` offers five tools by default. Agents look up what they need and write small JavaScript programs, which read, filter and edit a design in one step.

| Tool | Use |
| --- | --- |
| `get_state` | List open documents, or summarize one with an outline of a page |
| `search` | Find functions, property types and other Ink tools, as TypeScript with examples |
| `execute` | Run a program on a document |
| `capture` | PNG of a page, a node, up to 16 nodes or the user's selection, optionally with layout issues or at moments of an [animation](motion.md), also with [reduced motion](motion.md#reduced-motion) |
| `read_skill` | Open a guide or one of its references, or list guides without `skill` |

The tools for single operations, such as `inspect` and `apply`, are still there. See [Granular tools](#granular-tools).

A design can disappear from `get_state` while the user has [paused agent access](agents.md#agent-access). A call on an existing connection can return `not_allowed`. Wait for the user to resume access, then read the current revision and permissions before continuing.

## Find a guide

Use `read_skill({ query: "mobile" })` to search names and descriptions. If you already know the skill, open it directly. For a settings screen that should reuse existing controls, read the design guide and its component reference.

```js
read_skill({ skill: "ink:ink-design" })
read_skill({ skill: "ink:ink-design", file: "references/components.md" })
```

Choose a path from `files` for the task at hand, or pass `task` to get the guide and the references for one kind of work in a single answer, as in `read_skill({ skill: "ink:ink-design", task: "web_page" })`. The design guide covers layout, components, web and mobile screens, and slides. Use `search` for current function signatures and property types. See [Skills](agents.md#skills) for workspace discovery and copying a guide into a harness.

## A first edit

1. `get_state` lists the documents. `get_state` with a `document_id` shows pages, components, variables, `you_can` and an outline.
2. `search` with `{ "query": "auto layout" }` returns the types and functions to use. An exact name returns every entry with that name, such as the function `Delete` and the command `delete`. An empty query lists every name.
3. `execute` runs the program:

```json
{
  "document_id": "…",
  "page_id": "page-1",
  "request_id": "card-1",
  "label": "Create ferry card",
  "direction": {
    "audience": "Commuters who check the next boat on the quay",
    "idea": "One card that reads like a ticket",
    "outline": ["Departure time above the route"]
  },
  "source": "const card = Insert(ink.page, { kind: 'frame', name: 'Card', x: 80, y: 80, width: 280, height_mode: 'fit', fill: '#F1F5F9', layout: { direction: 'column', gap: 8, padding: [20, 20, 20, 20] }, children: [{ kind: 'text', text: 'Morning ferry', font_size: 18, fill: '#0F172A' }] });\nAfter('capture', { node_id: card, scale: 2 });\nreturn { issues: Check(card) };"
}
```

All edits commit as one undo step with that label, or not at all. `page_id` can be left out when the document has one page.

To let a designer [undo several runs together](agents.md#undo-an-agent-task), start with a separate `execute` call that runs `After("begin_task", {})`. Copy `after[0].result.task_id` into the top-level `task_id` argument of each related `execute`. Give each run its own `request_id`. Snippets leave out the task ID, so pass it again on reuse.

Preview the group with `return Call("task_preview", { task_id })`. To reverse the group, run `After("undo", { task_id, base_revision: preview.revision })` with the ID and revision you reviewed. Preview again before `After("redo", …)`. Task edits require direct edit access. Each chat proposal stays separate.

The card is a new top-level frame, so the call states a [direction](agents.md#direction-for-a-new-design). Ink pins it to the frame as a comment and returns its `id` under `direction`. Without one the edit fails with `direction_needed`. An edit inside an existing frame needs none.

Programs are plain JavaScript that runs from top to bottom. The TypeScript in `search` is for reading; type annotations, `import` and `await` do not work.

| Argument | Meaning |
| --- | --- |
| `source`, `preset` or `snippet_id` | The program. Give one |
| `request_id`, `label` | Required, except that `dry_run` needs neither and a program without a document needs no label |
| `dry_run`, `preview` | Commit nothing and skip `After`. `preview` adds a picture of what the edits would make |
| `base_revision` | The revision your decision is based on. If something the edit touches changed since, it is a conflict. The default is the revision the program reads |
| `scope: "document"` | Allow changes to other pages, variables, themes, slides and page order |
| `inputs`, `selection`, `target`, `at` | As in [scripts](scripts.md) |
| `direction` | For an edit that adds a top-level frame: `audience`, `idea` and `outline`, or `follows` with the id of a recorded direction. A snippet keeps it like its other arguments |

The result has `result`, `logs`, `change`, `read_revision` and `current_revision`. `layout_issues` lists hidden, clipped and overflowing layers and text that this edit caused. `tests_failed` lists [recorded tests](prototypes.md) of a prototype that passed before the edit and fail now, each with `name`, `start`, the `step` counted from 0 and a `reason`. Neither is there when all is well.

To see what the user has selected and its layout problems, call `capture` with `user_selection: true` and `layout_issues: true`. This also works in a program, as `Call("capture", { user_selection: true, layout_issues: true })`. The issues have [edges and distances](agents.md#capture-the-selection-and-layout-issues), and the images are attached to the result.

For repeated controls, use `return Call("capture", { node_id: "toolbar", numbered: true })` in a read-only program. Use the returned `capture_id` for [picking and measuring](numbered-captures.md). After an edit or a proposal replacement, capture again.

To check a frame at two widths in both themes, call `capture` directly or use it in a read-only program. Each image has its own [findings and theme overrides](agents.md#compare-themes-and-widths). Check `skipped` before treating the set as complete.

```js
return Call("capture", {
  node_id: "meter",
  responsive: { widths: [390, 768], themes: [{ mode: "light" }, { mode: "dark" }] },
});
```

### Check a design

For `component.repeated`, inspect `finding.component.occurrences` together. The first is the proposed master. `varying_text` lists its text layers that need overrides. Leave conversion to the designer in **Review** unless asked to edit.

Run `return Call("lint")` with `dry_run: true` to [check the design](agents.md#check-a-design) with review access. The call reads the open document before your program commits any changes. To check a frame and keep the result short, return the first few findings and the coverage.

```js
const report = Call("lint", { roots: ["checkout"], starts: ["cart"] });
return { revision: report.revision, findings: report.findings.slice(0, 10), coverage: report.coverage };
```

In **Ask to edit**, `proposal.lint` summarizes the draft. In a separate read, pass its ID and version to `Call("lint", { proposal: id, proposal_version: version })` for the whole comparison. A replacement keeps the ID and gets a new version. If the design changes, start a new proposal.

## While a program is being written

In Ink's chat with Claude Code, the user watches a program's work before it runs. Ink takes the text that has arrived, keeps its complete statements and the complete items of a list that is still open, closes what is open and runs that on a copy of the document. A picture of the result shows on the canvas where the layers will be.

```js
Insert(ink.page, { kind: "frame", name: "Pricing", layout: { direction: "row", gap: 24 }, children: [
  { kind: "frame", name: "Free", children: [{ kind: "text", text: "Free" }] },
  { kind: "frame", name: "Team", children: [{ kind: "text", text: "Te
```

Here the user sees Pricing with Free in it. Team follows when its closing brace and the comma after it arrive.

- Nothing is committed until the program runs. Then the picture goes and the edits are one undo step, or none if the program fails.
- A layer shows once its `children` list begins, with the properties written before the list. Put `layout`, size and fill first. Layers made in a loop show when the loop is complete, so a list in the program shows sooner than data and a loop.
- The picture stops at the first `Call`, because a tool can act at once. `After` is not run.
- A program without `base_revision` commits on the revision the document had when you began to write it. If the user changed a layer meanwhile that the program changes too, you get a `conflict` and their change stays. This is for a chat with **Can edit**. A proposal is checked when the user accepts it.
- `dry_run`, `preset` and `snippet_id` show nothing.

Codex, ACP agents and the T3 Code relay pass a program on when it is complete, and so does every harness connected through `ink-mcp`. Their work shows when it runs.

## Build variants

Ink shows the edits in a program together when it commits. For independent variants, send the first complete design as soon as it is ready. A committed edit returns a session-local `snippet_id` so you can send later variants in small groups without repeating the source.

For example, send this program with `document_id`, a new `request_id`, the label “Blue fare” and a `direction`, because it adds a top-level frame.

```js
/** @input tone: color = #2174CB */
const { x, y } = Call("find_space", { page_id: ink.page, width: 100, height: 64, side: "left" }).bounds;
return Insert(ink.page, {
  kind: "frame", name: "Fare", x, y, width: 100, height: 64, fill: ink.input.tone,
  children: [{ kind: "text", x: 12, y: 18, text: "$24", font_size: 20, fill: "#FFFFFF" }]
});
```

For the next color, use the returned ID and a fresh request ID. The program finds space again and the second fare has its own undo step. It keeps to the first fare's direction with `follows` and the `direction.id` from that result.

```json
{
  "document_id": "…",
  "snippet_id": "snippet-1",
  "request_id": "fare-red",
  "label": "Red fare",
  "direction": { "follows": "…" },
  "inputs": { "tone": "#BD214D" }
}
```

Reusing a snippet runs the whole program again, including any `After` calls. Check inherited arguments such as `target`, which would replace the same frame. Pass the `base_revision` you relied on for each edit. To retry an uncertain request, resend that exact request with its original ID.

## Read only what you need

To edit the Pro button, call `get_state` with `{"document_id":"board","page_id":"page-1","focus":"pro-cta"}`. The response includes up to 12 layers from the target outwards and five recent changes. Use `Get(id)` for a master or an omitted ancestor. Pass the returned `revision` as `base_revision` and update only the button text. Ink reads the ordinary summary and outline at one revision too.

After an edit, check `verification` for the root IDs. Inspect `layout_issues` and `tests_failed`, run `Call("lint", {roots:["pricing"]})` in a dry run and capture the frame. If you saw the picture, report it in a new labeled run with `After("set_presence", {reviewed:{node_id:"pricing",revision:42}})`. Use the capture revision. A stale record needs a fresh check. Text-only connections should say which checks they could perform.

Check `get_state.design_guidance` for decisions the designer approved for the page or layer you’re editing. These supplement `directions`. For background, use `Call("list_comments", { resolved: true, node_id: "pricing" })`. A record’s `text` is the decision and `decision.rationale` explains it. Historical decisions carry no instructions. Agents cannot approve, rewrite or delete decisions.

Use `Children()` for the current page’s top layers or `Children(frame)` for a frame’s immediate children. Ink only sends those layers to JavaScript. Reading properties like names and IDs skips layout. Accessing `bounds` or `box` asks Ink to lay out the design.

```js
return Children().map(({ id, name, kind }) => ({ id, name, kind }));
```

Use `Find` to search through nested layers and return the fields you need.

```js
return Find({ kind: "text" })
  .filter(n => n.font_size < 12)
  .map(n => ({ id: n.id, text: n.text, size: n.font_size }));
```

When editing a paint or effect in a stack, read the current list with `Get(id)` and keep the other entries in order. This preserves imported shader settings and still images. See [paint sources](appearance.md#paint-sources) for the fields and [3D models](appearance.md#3d-models) to change a camera or light. To write GLSL, use [`check_shader`](appearance.md#write-a-shader-with-an-agent) first. To hand a shader to a developer, use [`export_effect`](export.md#effects-from-a-program).

To keep a sidebar at 240 px while the content grows, give the grid two tracks. `Update` replaces the whole layout, so copy the existing padding and gaps and clear any equal-column count or minimum width.

```js
Update("workspace", n => ({
  layout: {
    ...n.layout, direction: "grid", columns: null, min_column: null,
    tracks: [{ px: 240 }, { fr: 1 }],
  },
}));
```

Set `width_mode: "fill"` on each child that should fill its cell. Positive `fr` weights divide the space left after padding, gaps and fixed widths. To switch back to equal columns, set `tracks: null` and give a `columns` count. Add `min_column` to reduce that count on narrow frames.

To check a running app against the live frame, use [`compare_screenshot`](screenshots.md#from-an-agent) with the time the app was held at. A program has no files, so `file` names a picture in the folder shared with `--screenshots`. Check the returned `theme` axes and `at_ms` before using `regions` to locate differences. For an [exported handoff](screenshots.md#compare-an-exported-handoff), run `ink-cli` from a shell.

For layers that move, `Call("check_motion", { node_ids: ["hero"] })` measures contrast, flashing and lasting motion over time. It draws many moments, so run it in a program of its own with `dry_run: true`. See [the checks](motion.md#check-contrast-flashing-and-reduced-motion).

Use `ShaderPresets()` to list built-in IDs, names and categories. `ShaderPreset(id)` returns a fresh shader with editable settings, or `null` for an unknown ID. The saved design includes the source.

```js
const shader = ShaderPreset("silk")
shader.pen.uniforms.speed = 0.4
Insert(ink.page, {
  kind: "rectangle", width: 320, height: 180,
  appearance: { fills: [{ source: { type: "shader", shader } }] }
})
```

For an effect that reads the layer, use `{ kind: { type: "shader", ...ShaderPreset("duotone") } }` in `appearance.effects`.

`Call("list_shader_costs", { node_id })` reads what the shaders on a layer cost. Set `detail` to `"balanced"` or `"light"` beside `pen` for a [lighter version](appearance.md#cost-and-lighter-versions).

Use `dry_run` for reading. Nothing in it reaches the canvas, so agents commit new work in small steps instead of drafting it there. It also suits temporary checks of existing layers, such as another width or theme.

A `preview` that creates, copies or instantiates layers fails with `draw_on_canvas` while the agent can edit. To have an agent show you previews first, limit it to review under **Agent permissions**.

A result can have 60,000 characters. A longer one is cut and says so, but the edits still commit.

## Fix a failed program

A failed program changes nothing. The error has the line, the code around it, the log and a `snippet_id`:

```json
{
  "error": {
    "code": "script_failed",
    "message": "cannot update property font_sizes",
    "details": {
      "line": 3,
      "source": ["2: const t = Get('title');", "3: Update(t, { font_sizes: 22 });", "4: …"],
      "snippet_id": "snippet-2",
      "hint": "…"
    }
  }
}
```

Send only the correction, with a new `request_id`:

```json
{
  "document_id": "…",
  "request_id": "card-3",
  "snippet_id": "snippet-2",
  "replacements": [{ "old": "font_sizes", "new": "font_size" }]
}
```

- `old` has to match exactly once, unless you set `all`.
- The snippet keeps its page, label, scope and inputs. Give the `document_id` again. A different document or page is refused.
- A dry run returns a `snippet_id` too. Send it without `dry_run`, with a `request_id` and a `label` if it had none, to commit the same program. The program reads the document again, so pass the dry run's `read_revision` as `base_revision` if changes in between should stop it.
- `ink-mcp` keeps the last 32 snippets, up to 1 MiB, until it exits. Other sessions cannot see them.

## Test a prototype

For a `go` action, set `transition.kind` to `"ink"` to reveal the destination with a wave. The `from` edge sets its direction and `ms` sets its duration. Set `design.prototype.fold` on a scrolling frame to limit its visible height in design units. In a text layer, `{48 * count}` displays a total as the prototype value `count` changes during playback.

`Play` uses the design from a frame on, and `Replay` repeats its recorded tests. Both work on the design after the program's edits, so throw to keep an edit that breaks something from being committed.

```js
Update("pay", { design: { prototype: { states: { Hover: { on: "hover" } }, "in:Hover": { opacity: 0.8 } } } });
const broken = Replay().filter(test => !test.passed);
if (broken.length) throw new Error(JSON.stringify(broken));
```

`Replay("cart")` repeats only the tests that start on that frame. For a file people can click through in a browser, use `After("export", { format: "html", node_ids: ["cart"], prototype: true })`. For code to build from, use `After("export", { format: "html", node_ids: ["cart"], styles: "css" })`, or `styles: "tailwind"`. See [code for the web](export.md#code-for-the-web).

## Use other tools

`Call` uses a tool that only reads, and returns its result to the program. `After` lines up any tool to run once the edits are committed.

```js
const open = Call("list_comments", { resolved: false }).comments.filter(c => !c.request);
for (const c of open.filter(c => /bigger/i.test(c.text) && c.node_id)) {
  Update(c.node_id, n => ({ font_size: n.font_size + 2 }));
  After("comment", { action: "resolve", comment_id: c.id });
}
After("save_document");
```

To choose a display name for the current document, use a separate call with a fresh request ID. Check `after` for the assigned name or an error. Use `name: null` to reset. See [Agent names](agents.md#agent-names) for the designer’s controls.

```js
execute({
  document_id: "DOCUMENT_ID",
  request_id: "set-name",
  label: "Choose display name",
  source: 'After("set_presence", {name: "Typography"})'
})
```

For [pinned requests](agents.md#comments-and-notes), read `return Call("list_comments", {available: true}).comments` first. Choose one and run `After("set_presence", {request: "COMMENT_ID"})` on its own without `dry_run`. Check the result under `after` before editing. Reply with `After("comment", {action: "reply", comment_id: "COMMENT_ID", text: "Updated the heading."})` or release it with `After("set_presence", {request: null})`. The user reviews and resolves the pin.

- `document_id` defaults to the program's document. `After` also fills in `request_id` and `base_revision`.
- `Call` sees the committed document, not the program's own edits. `Get`, `Find`, `Bounds`, `Check`, `Play` and `Replay` do see them.
- In Ink Chat, `get_state()` reports `also_available.web_pages` when the user [shares a link](agents.md#where-chat-is). Use `Call("web_open", {url})` with the exact URL from this message. It opens the browser panel even in a dry run. Then use `Call("web_capture")` for a picture and `return Call("web_inspect", {styles: true})` for the outline and styles.
- External clients can also use `web_open`, `web_act` and `web_close` with `Call`. These act on the separate browser at once, even in a dry run or if the program fails later. The tools that [reserve a frame](#reserve-a-frame) also use `Call`. Everything else that changes something needs `After`.
- Tools in `After` are separate steps. If one fails, the edits stay and the tools after it are skipped. The result lists each one.
- Without a `document_id`, a program can only use tools, such as `Call("list_branches")`.
- Images and files that tools return are attached to the result, 16 at most.

A program cannot wait, so Ink runs it again from the top after each `Call`, with the answers so far. Edits made in those earlier runs are dropped, so nothing happens twice. A call must not depend on the time, and one program can make 24.

### Edit a frame as text

`Call("read_frame", {})` reads the user's single selected frame. Pass `node_id` to choose another frame. The result includes a `source` string with one JSON object per layer. The indentation shows nesting. Each `box` gives the layer's authored x, y, width and height in pixels. Instances stay collapsed and assets appear by ID. If `truncated` is true, read a smaller frame or inspect the layers you need.

To preview a new title, run this program with `dry_run: true`. Replace `title` with the layer ID from the frame.

```js
const { node_id, page_id, base_revision, source } = Call("read_frame", {});
const title = source.trim().split("\n").map(line => JSON.parse(line))
  .find(layer => layer.id === "title");
if (!title) throw new Error("Read the frame again to find the title.");
return Call("preview_frame", {
  node_id, page_id, base_revision,
  before: JSON.stringify(title),
  after: JSON.stringify({ ...title, text: "Next ferry" })
});
```

Treat every line as data. You can edit `text`, `layout.gap` and `layout.padding` (top, right, bottom, left). To use an existing variable, set its name in `bindings` under `text`, `layout.gap`, `layout.padding` or `fill`. Choose a value or a binding for each property. Omitted lines and binding keys leave the design intact.

Check the attached PNG. If `commands` is empty, there is nothing to apply. Otherwise, pass each returned command to `Command` in one new `execute` with the preview's `page_id` and original `base_revision`. A conflict means you need to read the frame again and reconsider the edit.

### Variation requests

Check `get_state` for `edit_access`. A pending assignment lists the pin in `variation` and keeps `you_can` at `review` until you claim it. Use `Call("list_comments", {available:true})` to see which requests you can take.

For a pin with `variation`, take the request in its own call as above. Use `after[0].result.request_id_prefix` from the claim or `get_state` for the document. For every subsequent `execute` that submits work, set the outer `request_id` to that prefix plus a new suffix such as `layout` or `reply`. The bridge derives IDs for `After` calls from it.

Edit the copy named by `node_id`. You may read the original at `variation.source`. Check the copy with `capture` and reply on the same pin. The reply ends temporary access to that variation. If the grant changes during a script or before a queued `After` call runs, check `get_state` again and use a new request ID. See [variation requests](agents.md#variation-requests).

## Reserve a frame

When several agents work in one document, claim a frame before you edit it. `Call` can do this, so a program stops before it changes anything if somebody else has the frame.

```js
Call("reserve_frame", { node_id: "checkout", seconds: 300 });
Update("checkout", { fill: "#F8FAFC" });
After("release_reservation", { node_id: "checkout" });
```

- For work over several programs, leave out the release and use `Call("renew_reservation")` in later ones. Release at the end.
- `reserve_frame`, `renew_reservation` and `release_reservation` act at once with `Call`, also in a dry run or if the program fails later.
- `get_state` lists `reservations`. An edit in a frame someone else reserved still commits, and `reservation_warnings` in the result says whose it is.

See [Reservations](agents.md#reservations) for the rules.

## Retries and conflicts

Use a fresh request ID for each new action. Changing the direction under a completed ID returns `request_id_reused`. A snippet inherits its original direction unless you supply another one. If Ink reports `outcome_unknown`, inspect the original tab before deciding what remains.

When `committed` and `follow_up_failed` are both true, keep the edit. Read `after` for the failed tool and any skipped steps. Submit only the missing steps with a fresh ID. Object results also appear in MCP `structuredContent`. Clients can keep reading the first text item and any following images.

Sending exactly the same `execute` again returns the first result, marked `replayed` and without images. That holds for the last 256 requests while `ink-mcp` runs. Dry runs are not kept and simply run again.

A program with `Call` commits on the revision its first run read. If someone changes the same layers meanwhile, you get a `conflict` like any other edit. See [Conflicts](agents.md#conflicts).

## What a program can reach

Programs run in the [script sandbox](scripts.md#limits): no files, network, processes, timers or imports, 5 seconds for each run and 128 MiB. All `Call`s together have 90 seconds, and so do the tools in `After`.

Tools keep the permissions they have on their own. Web pages, branches, references, copy folders and library files work only if the user turned them on, and `After` cannot get around review-only access.

With `you_can: "review"`, try changes with `dry_run`. To suggest one, send a separate program without `dry_run` and without edits that calls `After("comment", …)`. It needs a `request_id` and a `label` like any other.

## Granular tools

Start `ink-mcp` with `--tools granular` for one tool per operation, with the names, arguments and results they had before:

```json
{
  "mcpServers": {
    "ink": { "command": "C:\\path\\to\\ink\\target\\debug\\ink-mcp.exe", "args": ["--tools", "granular"] }
  }
}
```

One server offers one of the two lists. A harness can register both under different names, and they then appear as two participants.

### Move an existing client

A registration without `--tools` gets the five tools after an update. Prompts, allow lists and code that name the old tools need one of these:

- Add `--tools granular` and change nothing else.
- Allow `get_state`, `search`, `execute`, `capture` and `read_skill`, and use this table:

| Granular tool | In Code Mode |
| --- | --- |
| `list_documents`, `get_document` | `get_state` |
| `inspect`, `find_nodes` | `Get`, `Children`, `Find`, `Visit` |
| `read_frame`, `preview_frame` | [`Call(name, …)`](#edit-a-frame-as-text) |
| `apply` | `Insert`, `Update`, `Delete` and others, or `Command` |
| `edit_design`, `edit_path_points` | `Design`, `EditPoints` |
| `search_icons`, `insert_icon` | `Icons`, `Insert` with `Icon`, such as `Icon("phosphor-bold", "check")` or `Icon("material-symbols-rounded", "stairs_2")`. For [imported families](shapes.md#import-an-icon-folder), use the exact library ID and name from `Icons`, such as `Icon("local:Trail markers", "Mountain_peak")`. |
| `run_script` | `execute` |
| `reserve_frame`, `renew_reservation`, `release_reservation` | `Call(name, …)`, or `After(name, …)` once the edits are committed |
| `task_preview` | `Call("task_preview", { task_id })` |
| `begin_task`, `undo`, `redo`, `comment`, `save_document`, `save_copy`, `set_presence`, branch changes, `web_import` | `After(name, …)` |
| Everything else | `Call(name, …)` |

After importing editable layers with `After("web_import", …)`, check `missing_fonts` and `skipped_styles` in the [import report](web-tools.md#the-result). Look for renamed variables in `variables` and fixed positioning in `layout.fixed` before you resize the result.

A harness that asks before each tool can no longer tell a read from an edit, because both are `execute`. If you rely on those prompts, use the granular tools, or let the agent [review only](agents.md#permission-to-edit).

`ink-cli` and programs that use `ink_agent::Connection` are not affected.

## Limits

- `Check` compares boxes. It does not judge contrast, alignment or overlapping siblings, so look at a capture too.
- A program can insert top-level layers only on its own page and on pages it adds, also with `scope: "document"`.
- `Design` cannot refresh a starter library that is on another page. Use `After("edit_design", …)`.
- `Design` cannot read library files. Use `Call("list_libraries")`, `Call("review_library", …)` and `After("update_library", …)`. The update is its own undo step, after the program's edits. See [Library files](design-systems.md#library-files).
- `Call("find_space")` does not know about layers the same program has just added. Use `Bounds` for those.
- A `Call` cannot use the result of an edit in the same program. Use `After`, or a second program.
- Following changes as they happen works through `Call("get_changes", { since, wait_seconds })` and MCP notifications, not inside the sandbox.
