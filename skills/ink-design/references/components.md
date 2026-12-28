# Components in Ink

A **master** is a layer marked as a component. An **instance** follows its master except where it has an override. Variables and themes apply to both.

Examples are programs for `execute`. [Granular tools](#granular-tools) has the same edit for a harness without it.

## Find a master

`get_state` lists the components. This program shows what each match is made of. Run it with `dry_run: true`:

```js
return Call("find_components", { query: "setting" }).components.map(c => {
  const { width, height, width_mode, height_mode } = Get(c.id);
  return {
    ...c, width, height, width_mode, height_mode,
    parts: Find(n => n.id !== c.id, c.id).map(n => [n.id, n.name, n.kind, n.text]),
  };
});
```

The query matches component, family and library names, not the text inside. Try the words a designer would use, such as "row", "cell" or "list item", then leave the query out to see them all.

`capture` the best match. It fits when its structure and purpose match, and only text, visibility, a variant or slot content has to differ. If you would have to hide or move most of it, look for another or [make one](#make-a-master).

## Example: add a row to a settings screen

The user asks: "Add quiet hours to Settings, and make the reminder hint clearer." The document has a master `setting-row` and a frame `settings`, whose column `settings-list` holds an instance named "Reminders".

### 1. Add it

Send this with the `document_id`, the `page_id`, the `request_id` "quiet-hours-1", the label "Add quiet hours" and, as `base_revision`, the revision at which you read the screen:

```js
const part = (row, name) => {
  const found = Find({ name }, row);
  if (found.length !== 1) throw new Error(`${name} matches ${found.length} layers`);
  return found[0].id;
};
const reminders = Children("settings-list").find(n => n.name === "Reminders");

const quiet = Instantiate("setting-row", "settings-list", { name: "Quiet hours", width_mode: "fill" });
Update(part(quiet, "Label"), { text: "Quiet hours" });
Update(part(quiet, "Hint"), { text: "Hold notifications overnight" });
Update(part(quiet, "Value"), { text: "22:00 to 07:00" });
Update(part(reminders, "Hint"), { text: "One hour before departure" });

return { quiet, overrides: Get(quiet).overrides, issues: Check("settings") };
```

`part` returns an id such as `instance-1f/setting-text/setting-label`. `Update` on such an id changes that instance only.

Without `base_revision` the program commits on the newest document, so it would replace an edit made since you looked.

Check that `overrides` has only the three texts and `issues` is empty. Fix what is wrong with another small edit.

### 2. If it conflicts

Suppose someone rewrote the Reminders hint after you read it. You get `conflict`, and nothing was applied, not even the new row. `conflicts` names the layer, its `current` value, `changed_by` and the `label` of their edit.

1. Read the row again with `dry_run: true` and note `read_revision`:

   ```js
   const row = Children("settings-list").find(n => n.name === "Reminders");
   return Find({ kind: "text" }, row).map(n => [n.name, n.text]);
   ```

2. Decide for each conflicting field. Here the other person already made the hint clearer, so keep theirs.
3. Keep the edit's `error.details.snippet_id` for the retry. The reread has its own snippet ID for the inspection program. Use a new `request_id` and the revision you just read.

   ```json
   {
     "document_id": "…",
     "snippet_id": "snippet-1",
     "replacements": [{ "old": "Update(part(reminders, \"Hint\"), { text: \"One hour before departure\" });", "new": "" }],
     "request_id": "quiet-hours-2",
     "base_revision": 13
   }
   ```

If their text does not do what the user asked, leave it and tell the user what both versions say.

### 3. Look at the result

`capture` the `settings` frame. Done means the new row is there and lines up with its neighbours, the Reminders hint has the newest text, the other rows look as before and `setting-row` itself is unchanged. Tell the user if you kept someone else's wording.

## Override or master edit

| The change | Do this |
| --- | --- |
| Belongs to this one use, such as its text | Set a property the component offers, or override the layer |
| Is a state or size the family has | Switch the variant |
| Should appear everywhere | Edit the master |
| Is a color, size or spacing that a variable holds | Edit the variable if the user wants it everywhere, otherwise bind a different one |

When it is unclear whether "make the button bigger" means one or all, look at how many instances there are. Change the one the user pointed at and mention the others.

**Offered properties.** `find_components` lists `properties` that a component offers by name. Prefer them, because they keep working when its layers are rearranged: `Design({ action: "set_property", id: quiet, name: "Label", value: "Quiet hours" })`.

**Paths.** `Override(instance, target, patch)` takes the path from the master down, such as `setting-text/setting-label`. A nested layer's own id alone is not found. Reading the id with `Find`, as in the example, avoids this.

**Restoring.** `Reset(instance, "setting-text/setting-hint")` removes one layer's overrides. `Reset(instance)` removes them all, including other people's. `Detach` ends the link to the master, so use it only when the user wants a one-off.

### Before you edit a master

List what follows it:

```js
const master = Call("get_document").components.find(c => c.id === "setting-row");
return master.instances.map(id => {
  const n = Get(id);
  return { id, name: n.name, page: n.page_id, overrides: n.overrides };
});
```

- An instance inside another master affects everything that follows that one too. Repeat the list for it.
- Components placed in an instance's slot are not in that list. `Call("find_uses", { component: "setting-row" })` has them too.
- A field an instance overrides does not change with the master.
- Instances keep their own width, height and sizing modes. Resizing a master does not resize those that exist.
- A master on another page needs `scope: "document"`, or `execute` on its page. Copies from a linked library belong to that library, so ask before you change them.

Afterwards, `capture` the master and several instances with `node_ids`, choosing the one with the longest text and the narrowest one. Run `Check()` on every page that has instances.

## Variants and slots

```js
const swap = Design({ action: "swap_component", id: "row-1", master: "setting-row-compact" });
return swap.overrides_lost_on ?? [];
```

`find_components` shows each match's `family` with its property `values`. Search by the family name to find the siblings. Overrides stay on layers that both variants have. If any are listed as lost, compare a preview before you commit.

A slot is a frame in the master that is meant to hold your layers. Find it inside the instance, then fill it:

```js
const slot = Find(n => n.design?.slot?.name === "Actions", "card-1")[0];
Design({ action: "fill_slot", id: slot.id, component: "button-quiet" });
```

The first fill replaces the placeholder and later ones add to it. `slot.design.slot.suggestions` has the components its author had in mind.

## Variables, styles and themes

- Use an existing variable by its role: `Design({ action: "bind", id: "card", property: "fill", variable: "color/surface" })`.
- Setting a bound property to a different value removes the binding, and that layer stops following the theme. Bind another variable instead of writing a hex value.
- If the document has `styles`, use them for type and effects through `apply_style`.
- If it has `recipes`, use them for finished looks made of fills, light, shaders and motion: `Design({ action: "apply_recipe", ids: ["card-1", "card-2"], name: "Night glow" })`. Save a look you repeat with `save_recipe`. After `update_recipe`, run `refresh_recipe` for the other layers. When Ink names parts that were changed on a layer, keep the user's changes with `changes: "keep"` unless they asked for the recipe's.
- Before you change or delete a shared variable or style, see what follows it with `Call("find_uses", { variable: "color/surface" })`.
- Creating or changing variables needs `scope: "document"` and reaches every page. `search` for `DocumentPatch` has the shape.

### Theme modes

`themes` in `get_state` lists axes such as `mode: ["light", "dark"]`, the first being the usual default. A frame or instance can choose a value, and everything inside inherits it.

Check a component in each mode without changing the document. Run this with `dry_run: true` and `preview: { "node_id": "settings" }`, once per value:

```js
Design({ action: "choose_theme", id: "settings", axis: "mode", value: "dark" });
```

A part that keeps its light color has a fixed value or an override. Find it and bind it:

```js
return Find(n => n.fill && !n.design?.bindings?.fill, "settings").map(n => [n.id, n.name, n.fill]);
```

A layer that chooses the mode itself does not follow the frame around it. `value: null` makes it inherit again.

### Linked libraries

`get_state` lists `libraries`, and `library_files` the user allowed. You cannot read any other file. If one is missing, ask the user to allow it under Agent permissions.

Review with `dry_run: true`:

```js
const { libraries } = Call("list_libraries");
return libraries.filter(l => l.refresh !== "not_allowed").map(l => {
  const r = Call("review_library", { library: l.library });
  return { library: l.library, version: r.version, revision: r.revision, needs_choice: r.needs_choice, changes: r.changes, lost: r.overrides_lost_on };
});
```

Then line up the update in a program without `dry_run`. Pass the `revision` you reviewed:

```js
After("update_library", { action: "refresh", library: "brand", version: "…", base_revision: 14, choices: { "brand/color/accent": "document" } });
```

- Every conflict needs a choice. `document` keeps what is here. When you cannot tell what the user wants, show them both values and ask.
- Edits made only here stay. `library` as the choice restores the library's version, so do that only when asked.
- To link an allowed file, review with `{ file }` and use `action: "link"`. `relink` with both points a library at a file that moved.
- On `library_changed` or `conflict`, review again. Undo takes the whole update back.

## Make a master

Make a master when repeated elements should change together. Name parts by their role, because people and programs find them by name.

```js
const spot = Call("find_space", { page_id: ink.page, width: 342, height: 80 }).bounds;
const row = Insert(ink.page, {
  id: "setting-row", kind: "frame", name: "Setting row",
  x: spot.x, y: spot.y, width: 342, height_mode: "fit", fill: "#FFFFFF", radius: 12,
  layout: { direction: "row", gap: 12, padding: [12, 16, 12, 16], align: "center" },
  children: [
    {
      id: "setting-text", kind: "frame", name: "Text", width_mode: "fill", height_mode: "fit",
      layout: { direction: "column", gap: 2 },
      children: [
        { id: "setting-label", kind: "text", name: "Label", text: "Setting", width_mode: "fill", font_weight: 600, fill: "#14213D" },
        { id: "setting-hint", kind: "text", name: "Hint", text: "What it changes", width_mode: "fill", font_size: 13, fill: "#52607A" },
      ],
    },
    { id: "setting-value", kind: "text", name: "Value", text: "On", font_size: 15, fill: "#1D4E89" },
  ],
});
MakeComponent(row);
```

Bind its colors when the document has variables for them. Before you place it widely, try one instance with long text and one at the narrowest width it will get.

## Granular tools

With `--tools granular`, read with `find_components`, then `inspect` with the instance in `node_ids` and `expand_instances: true`. Its `revision` is your `base_revision`. Send the edit with `apply`. You choose the instance's id:

```json
[
  { "op": "instantiate", "master": "setting-row", "id": "quiet-hours", "parent": "settings-list", "x": 0, "y": 0 },
  { "op": "update", "id": "quiet-hours", "patch": { "name": "Quiet hours", "width_mode": "fill" } },
  { "op": "override", "id": "quiet-hours", "target": "setting-text/setting-label", "patch": { "text": "Quiet hours" } }
]
```

`edit_design` takes the same operations as `Design`. There is no dry run for `apply`, so `capture` right after and use `undo` if it is wrong. Conflicts work as above: inspect, decide, then send only what still applies.
