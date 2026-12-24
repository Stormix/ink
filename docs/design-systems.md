# Design systems and components

Variables, themes, variant families and library links are stored in the document under `design`. Each layer keeps its own part under `node.design`. Ink resolves all of it before layout, so the canvas, captures and exports use the same values.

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

### Binding a property

`node.design.bindings` maps a property path to a variable name:

```json
{ "design": { "bindings": { "fill": "color/accent", "layout.gap": "space/small" } } }
```

| Type | Paths |
| --- | --- |
| Color | `fill`, `fill.stops.N.color`, `stroke.color`, `shadow.color` |
| Number | `width`, `height`, `radius`, `opacity`, `rotation`, `font_size`, `font_weight`, `layout.gap`, `layout.padding`, `layout.padding.0` to `.3` (top, right, bottom, left), `stroke.width`, `shadow.x`, `.y`, `.blur`, `.spread`, `fill.stops.N.offset` |
| Text | `text`, `font_family` |
| On/off | `visible`, `clip` |

Other single values work by their path in the layer's JSON, such as `typography.line_height` or `appearance.fills.0.source.color`. The inspector offers the common ones.

Setting a bound property to a different value by hand removes its binding. Deleting a variable keeps the values its layers show. Instances that showed another theme's value get it as an override.

## Themes

`design.themes` lists independent axes, such as `mode: light, dark` and `device: desktop, phone`. The first value of each is the default. `design.theme` picks another default for the whole document.

A frame or instance can choose a value in `node.design.theme`. Everything inside inherits it until something closer chooses again.

## Components

- **Instances of instances.** An instance can itself be a component. Override paths name the layers of the component at the end of the chain. The outermost instance wins for each property.
- **Slots.** A frame in a component can be marked as a slot, with suggested components. The first thing an instance adds replaces the placeholder content.
- **Swaps.** Any layer inside an instance can be replaced by a component or a copy of another layer. The instance stays linked.
- **Variants.** A family gives components properties such as Size or State. Select one instance, or several of the same family, and switch them together. A value that also changes another property shows what it changes to.
- **Kept changes.** Switching a variant or component keeps an override when the other one has the same layer: the same ID, the same names around it, or the only layer with that name and type. Nested instances also match by variant family. The editor names layers without a match. Undo brings their overrides back.
- **Changes in this instance.** The inspector lists the layers an instance changed, including those in nested instances and slots. Press one to show it, or restore only that layer.
- **Getting around.** A component lists its instances, including those in slots, and **Back to instance** returns to where you came from.
- **Back to a layer.** A component can become an ordinary layer again. Its instances are detached in the same step.

Resetting a layer inside an instance also restores content that was replaced in it. A value set by hand on an instance stays when its component starts to use a variable for that property.

Replaced content is stored in `node.design.replacements` on the outermost instance, by layer path. `whole: true` replaces the layer itself. Otherwise the content replaces the layer's children.

## Libraries

Any `.ink` file can be linked as a library. Ink copies its components and variables into the document:

- Copies live on a page of their own, with IDs such as `library.button`. Variables are named `library/name`.
- Theme axes with the same name are merged.
- The link stores a path relative to the design when both are on the same drive and the design has been saved.

**Refresh** reads the file again and changes only what differs, as one undo step. Your changes stay on layers that still exist, that moved, or that the library replaced with a matching layer. This includes layers in nested instances, swaps and slots. A component or variable the library removed is kept while this document uses it, and is listed as needing attention. The first refresh after its last use removes it.

Ink looks for changes the first time the design system or Components panel is shown in a tab, then again when the library file is saved or its copies here change. The panel shows what a refresh would do and any changes it cannot keep. Ink never refreshes by itself.

Refresh reads the saved file, not unsaved edits in another tab. If one library is missing, the others are still refreshed. **Find the file again** points a link at a library that moved. Saving the design in another folder updates its relative links. Unlinking keeps the copies as ordinary components.

### Starters

Harbor, Almanac and Signal come with Ink. They are ordinary libraries whose source is `starter:harbor` and so on.

## CSS

Export writes defaults to `:root` and themed values to blocks such as `[data-mode="dark"]`. A comment at the top keeps the original names and types, so importing the same file restores them.

Import reads custom properties from `:root`, `html`, `@theme`, `[data-…="…"]`, `.dark`, `.light` and `@media (prefers-color-scheme: …)`. `rem` and `em` become pixels at 16 to 1. Other selectors, `calc()` and colors other than hex, names, `rgb()` and `hsl()` are skipped and reported.

## For agents

Everything above is an ordinary command.

| To | Use |
| --- | --- |
| Edit variables, themes, families | `set_document` with `{"design": {"variables": {…}}}` |
| Bind, theme, mark a slot | `update` or `override` with `{"design": {…}}` |
| Switch component or variant | `swap_component` |
| Turn a component into a layer | `unmake_component` |

`design` patches merge one entry at a time, and `null` removes an entry. Edits to different variables do not conflict.
