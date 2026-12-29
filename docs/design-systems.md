# Design systems and components

Variables, themes, styles, variant families and library links are stored in the document under `design`. Each layer keeps its own part under `node.design`. Ink resolves all of it before layout, so the canvas, captures and exports use the same values.

## Where to edit

- **On the controls.** Colors, sizes, spacing, radius, opacity, stroke width, type settings and effect values have a small link button. It lists the variables of the right type, with search. Return takes the first match. A control that follows a variable shows its name. The cross keeps the value and stops following it.
- **Variables and styles.** One window for everything: groups on the left, a column for each value of a theme, search by name, value or description, a color picker, and where each variable is used. Open it from the Components tab, any variable list, or the command palette with "Manage variables".
- **Design system panel.** Choose **Design system** in the inspector’s **Variables** section or the command palette to see variables, libraries and starters.

The themes here belong to the design. Ink's own colors are a preference and never change it.

### Replace selection colors

Select a frame or several layers and open **Selection colors** in the full inspector. You can also choose **Review selection colors** in the command palette.

Each solid fill or stroke has its own row, including those on nested layers. The row shows the variable name or hex value, paint opacity and color space. If two paints look alike, check the layer name and paint number before choosing one. Locked layers and inherited paints are read-only.

Check the paints to change. In **Replace with**, type a variable name to link them or enter a hex color such as `#3366CC` to remove their links. Each layer keeps its color space and paint opacity.

Choose **Preview** to compare the colors in each theme. **Back** lets you revise your choices. **Apply** changes the checked paints together, so one undo restores their previous colors and links.

## Variables

A variable is a color, number, text or on/off value. It has a default and can have more values for particular themes.

```json
{
  "color/accent": {
    "kind": "color",
    "values": [
      { "value": { "alias": "palette/blue" } },
      { "value": "#9CC2FF", "theme": { "mode": "dark" } }
    ]
  }
}
```

- The first value is the default and has no theme.
- The last value whose theme matches applies. The editor sorts values so that more specific ones come last.
- `{"alias": "name"}` refers to another variable of the same type. Missing targets, mixed types and cycles are rejected.
- `unitless` marks a number that CSS writes without `px`. One that only drives weights, opacity or line height doesn't need it, even through aliases.
- `origin` is the first name of a renamed variable. Documents that use this one as a library find their copy by it.

Slashes in names make groups. The **Used** count includes layers that follow a variable through other variables or styles.

Click the count to search all the layers that use a variable or style. Choose a layer to see it on the canvas. Press **Esc** to reopen the same row with your filter, page, zoom and selection restored.

### Binding a property

`node.design.bindings` maps a property path to a variable name:

```json
{ "design": { "bindings": { "fill": "color/accent", "layout.gap": "space/small" } } }
```

| Type | Paths |
| --- | --- |
| Color | `fill`, `fill.stops.N.color`, `stroke.color`, `shadow.color` |
| Number | `width`, `height`, `radius`, `opacity`, `rotation`, `font_size`, `font_weight`, `typography.line_height`, `typography.letter_spacing`, `layout.gap`, `layout.padding`, `layout.padding.0` to `.3` (top, right, bottom, left), `layout.line_gap`, `layout.min_column`, `flow.min_width`, `flow.max_width`, `flow.min_height`, `flow.max_height`, `stroke.width`, `shadow.x`, `.y`, `.blur`, `.spread`, `fill.stops.N.offset` |
| Text | `text`, `font_family` |
| On/off | `visible`, `clip` |

Other single values work by their path in the layer's JSON, such as `appearance.fills.0.source.color` or `appearance.effects.0.kind.blur`. In the editor, bindings move along when paints and effects change places.

Shader settings use the name of their uniform: `appearance.fills.0.source.shader.pen.uniforms.tint` for a paint or `appearance.effects.0.kind.pen.uniforms.tint` for an effect. A number, color or switch takes a variable of that type. For a point, bind the coordinates separately with `.0` for x and `.1` for y. Pasting new GLSL in the editor keeps the bindings of settings with the same name and type. If a setting is gone or changed its type, its binding has no effect and `design_issues` lists it. Saving for Pen [keeps the references Pen accepts](pen.md) and writes the current values of the others.

Setting a bound property to a different value by hand removes its binding, and the editor says so. Binding a radius, stroke width or size also clears the setting that would hide it, such as a radius for each corner. Deleting a variable keeps the values its layers show. Instances that showed another theme's value get it as an override.

## Styles

A text style holds a family, size, weight, line height, letter spacing and decoration. An effect style holds every shadow, blur and glass effect. Each value can follow a variable, so one style can look different in each theme.

```json
{ "design": { "styles": { "Heading/Large": {
  "kind": "text",
  "text": { "font_family": "Georgia", "font_size": 28, "font_weight": 600, "line_height": 1.2 },
  "bindings": { "font_size": "size/heading" }
} } } }
```

- A layer names its styles in `node.design.styles`, as `text` and `effects`.
- Changing a property by hand keeps the style and lists the property in `node.design.local`. The inspector shows what a layer changed, and can go back to the style or give the style the layer's look.
- A variable on the layer wins over the style.
- In an effect style, bindings name the effect by position, such as `0.color`. A layer that changes its effects keeps all of its own.
- Detaching or deleting a style keeps the look and the variables behind it.

## Effect recipes

A recipe saves a layer's fills, stroke, effects, finish and motion together, with the shaders, images, patterns and variables they use. Select a layer, open **Recipe** in the inspector and choose **Save as recipe…**. Choose the recipe on any other layer to use it there.

| Part | What it holds |
| --- | --- |
| `fills` | Every fill, with its opacity and blending |
| `stroke` | The stroke with its style and paints |
| `effects` | Shadows, blurs, glass, shader effects, glows, bevel and brightness |
| `finish` | Blend mode, adjustments, fade, dissolve, texture, soft edge and motion blur |
| `motion` | Animations by name |

A recipe has only the parts its layer had, and leaves the other parts of a layer alone. Size, position, corners, layer opacity, text, masks, prototype states and reactions are not included.

- **A layer gets a copy.** It looks the same without the recipe. A style changes its layers at once. A recipe changes them when you ask.
- **Updating.** **Update recipe from this layer** saves a new look. Then use **Update this layer** on one of the others, or **Update every layer that uses it**. Parts that only a layer changed stay as they are.
- **Changes on a layer.** The inspector lists the parts that differ from the recipe. The arrow beside them puts the recipe back.
- **Conflicts.** When the recipe and the layer both changed the same part, or the layer has another animation with the same name, Ink asks first. **Keep changes** leaves the layer's version. **Use recipe** replaces it.
- **Undo.** Each of these is one undo step, also across many layers. You can't undo the import of an image that a recipe uses.
- **Variables** stay linked, so one recipe can look different in each theme. A variable that is gone leaves the value it had when the recipe was saved.
- **Instances** follow the recipe on their component. Using a recipe on an instance changes only that instance.
- **Colour space.** A Display P3 recipe turns an sRGB layer into a P3 one and converts the colours it keeps. An sRGB recipe is converted for a P3 layer. Colours inside shaders are not converted.
- Deleting a recipe, or **Stop using, and keep the look**, leaves the layers as they are.

Recipes belong to one document. Copying a layer to another document takes its look along, but not the recipe. Linked libraries don't bring recipes either.

They are stored by ID in `design.recipes`. `node.design.recipe` holds the ID a layer used last and a mark for each part, which tells a change on the layer from one to the recipe.

## Themes

`design.themes` lists independent axes, such as `mode: light, dark` and `device: desktop, phone`. The first value of each is the default. `design.theme` picks another default for the whole document.

A frame or instance can choose a value in `node.design.theme`. Everything inside inherits it until something closer chooses again.

## Components

- **Instances of instances.** An instance can itself be a component. Override paths name the layers of the component at the end of the chain. The outermost instance wins for each property.
- **Slots.** A frame in a component can be marked as a slot, with suggested components. The first thing an instance adds replaces the placeholder content.
- **Properties.** A component can offer a text, whether a layer shows, or which component is used in a place, each under a name of its own. Select the layer inside the component to offer it. Variants with the same layer get the property too. Instances show the properties together, and setting one is an ordinary override or swap.
- **Swaps.** Any layer inside an instance can be replaced by a component or a copy of another layer. The instance stays linked.
- **Variants.** A family gives components properties such as Size or State. Select one instance, or several of the same family, and switch them together. A value that also changes another property shows what it changes to.
- **Kept changes.** Switching a variant or component keeps an override when the other one has the same layer: the same ID, the same names around it, or the only layer with that name and type. Nested instances also match by variant family. The editor names layers without a match. Undo brings their overrides back.
- **Changes in this instance.** The inspector lists the layers an instance changed, including those in nested instances and slots. Press one to show it, or restore only that layer.
- **Getting around.** A component lists its instances, including those in slots, and **Back to instance** returns to where you came from.
- **Back to a layer.** A component can become an ordinary layer again. Its instances are detached in the same step.

Resetting a layer inside an instance also restores content that was replaced in it. A value set by hand on an instance stays when its component starts to use a variable for that property.

Replaced content is stored in `node.design.replacements` on the outermost instance, by layer path. `whole: true` replaces the layer itself. Otherwise the content replaces the layer's children.

## Libraries

Any `.ink` file can be linked as a library. Ink copies its components, variables, styles and [motion styles](motion.md#motion-styles) into the document:

- Copies live on a page of their own, with IDs such as `library.button`. Variables and styles are named `library/name`.
- Theme axes with the same name are merged.
- The link stores a path relative to the design when both are on the same drive and the design has been saved.

**Refresh** reads the file again and changes only what differs, as one undo step. Your changes stay on layers that still exist, that moved, or that the library replaced with a matching layer. This includes layers in nested instances, swaps and slots. A component or variable the library removed is kept while this document uses it, and is listed as needing attention. The first refresh after its last use removes it.

**Review changes** lists every variable, style and component by name, with old and new values, what they link to and the layers that change.

- A variable or style renamed in the library with Ink is renamed here too, and everything that follows it stays linked.
- Something changed only here stays as it is. Choose **Library’s** to restore it on the next refresh.
- Something changed in both places is a conflict. The library's version is used unless you keep yours. Refreshing opens the review first when there is one.

Choose **Mine** to keep your version. Click a layer count and choose a layer to inspect it on the canvas. Press **Esc** or use **Return to library review** to return to the same row with your choices, page, zoom and selection restored. If either version of a conflict changed, choose again for that row. **Refresh** applies the choices together. **Close** discards them.

Links made before this have nothing to compare with until their next refresh, so an edit made here counts as an old version until then.

Ink looks for changes the first time the design system or Components panel is shown in a tab, then again when the library file is saved or its copies here change. The panel shows what a refresh would do and any changes it cannot keep. Ink never refreshes by itself.

Refresh reads the saved file, not unsaved edits in another tab. If one library is missing, the others are still refreshed. **Find the file again** points a link at a library that moved. Saving the design in another folder updates its relative links. Unlinking keeps the copies as ordinary components.

### Starters

Harbor, Almanac and Signal come with Ink. They are ordinary libraries whose source is `starter:harbor` and so on.

## CSS

Export writes defaults to `:root` and themed values to blocks such as `[data-mode="dark"]`. A comment at the top keeps the original names and types, so importing the same file restores them.

Import reads custom properties from `:root`, `html`, `@theme`, `[data-…="…"]`, `.dark`, `.light` and `@media (prefers-color-scheme: …)`. `rem` and `em` become pixels at 16 to 1. Colors can be hex, names, `rgb()`, `hsl()`, `oklab()` or `oklch()`. Ones outside sRGB lose chroma until they fit. Other selectors, `calc()` and other colors are skipped and reported.

## Design tokens

Export writes variables and styles in the format of the Design Tokens Community Group. Slashes in names become groups, aliases become references such as `{palette.blue}`, text styles become `typography` tokens, and effect styles become `shadow` tokens.

The format has no themes, blurs or glass. Those go in `$extensions` under `ink`, so Ink restores them and other tools read the default values.

Import reads the same format, with colors as objects or CSS text and dimensions in `px`, `rem` or `em`. Types Ink has nothing like, such as durations and curves, are skipped and reported.

## For agents

Everything above is an ordinary command.

| To | Use |
| --- | --- |
| Edit variables, themes, styles, families | `set_document` with `{"design": {"variables": {…}}}` |
| Create, use, detach, rename or delete a style | `edit_design` |
| Save, use, update, refresh, detach, rename or delete an effect recipe | `edit_design` |
| See which layers use a recipe and what differs | `find_uses` with `recipe` |
| Offer, set, rename or remove a component property, or choose its swap suggestions | `edit_design` |
| See an instance's properties and their values | `inspect` with the instance in `node_ids`, under `component_properties` |
| See where a variable, style, motion style or component is used | `find_uses` |
| Read or write a token file's text | `export_design_tokens`, and `import_tokens` in `edit_design` |
| Bind, theme, mark a slot | `update` or `override` with `{"design": {…}}` |
| Switch component or variant | `swap_component` |
| Restore one layer of an instance, or replaced content | `restore_layer` or `restore_content` in `edit_design` |
| Turn a component into a layer | `unmake_component` |
| See linked libraries, allowed files and starters | `list_libraries` |
| Review what linking or refreshing would change | `review_library` |
| Link, refresh or relink a library | `update_library` |
| Unlink a library | `unlink_library` in `edit_design` |

In Code Mode, `edit_design` is `Design`, tools that read go through `Call`, and `update_library` goes through `After`.

### Recipes

```js
Design({ action: "save_recipe", id: "hero-card", name: "Night glow" });
Design({ action: "apply_recipe", ids: ["card-1", "card-2"], name: "Night glow" });
```

Later, after changing `hero-card`:

```js
Design({ action: "update_recipe", name: "Night glow", id: "hero-card" });
Design({ action: "refresh_recipe", name: "Night glow" });
```

`find_uses` with `recipe` gives each part of a layer one state.

| State | Meaning |
| --- | --- |
| `current` | It matches the recipe |
| `outdated` | Only the recipe changed |
| `changed` | Only the layer changed |
| `conflict` | Both changed, or the layer has its own version |

`apply_recipe` stops at `changed` and `conflict` parts and names them. `refresh_recipe` stops only at `conflict` and leaves `changed` parts alone. Pass `changes: "keep"` or `changes: "replace"` to go on. Nothing is written until every layer in the call is settled. `parts` in `save_recipe` and `update_recipe` limits what is saved. A part you name that the layer lacks is saved as empty and clears it on other layers.

`get_document` lists recipes with their name, parts and animations, without their contents.

### Library files

Agents can read a library file only after you allow it, and at first none is. Linking a library in the editor does not allow it for agents.

- **In Ink**, open **Agent permissions** and choose **Allow library…**. The same list takes access back. It is empty again when you close the window.
- **With `ink-host`**, start it with `--allow-library FILE`. With `--console` it also takes `libraries`, `allow-library FILE` and `revoke-library ID` on standard input while it runs.

Agents see the file's name and an ID that is made when you allow it. They never see or give a path. Nothing they do with a library writes to its file. An agent limited to reviewing can read an allowed library but not link or refresh it.

An update takes two steps:

1. `review_library` with `file` to link, `library` to refresh, or both to relink. It returns `version`, `revision`, every change and what needs a choice.
2. `update_library` with that `version`, the `revision` as `base_revision`, and `choices`.

```json
{
  "document_id": "…",
  "action": "refresh",
  "library": "brand",
  "version": "9f0c…",
  "base_revision": 14,
  "request_id": "refresh-brand-1",
  "choices": { "brand/color/accent": "document", "brand/space/small": "library" }
}
```

- Every conflict needs a choice. `document` keeps the version here and `library` takes the library's. Without one you get `needs_choice` and nothing changes.
- Something edited only here stays, unless you choose `library` to restore it.
- If the file was saved after the review you get `library_changed`. If someone edited the same things here you get `conflict`. Review again in both cases.
- The update is one undo step. Undo does not need access to the file.
- After you take access back, copies stay and can be edited, undone and unlinked, but not refreshed.

`design` patches merge one entry at a time, and `null` removes an entry. Edits to different variables do not conflict.
