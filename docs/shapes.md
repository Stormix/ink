# Shapes, icons, notes and path editing

Shapes keep their plain `kind`. What they draw beyond it sits in `node.shape`, so older files and clients still see a rectangle, ellipse, frame or path.

| `node.shape` | On | Meaning |
| --- | --- | --- |
| `corners: [tl, tr, br, bl]` | rectangle, frame | Replaces `radius`. Radii that meet on a side shrink together |
| `smoothing` | rectangle, frame | How far rounded corners ease into the sides, from 0 for plain arcs to 1. At 1 a corner takes 1.57 times its radius of each side. Corners without that much room get less, so a pill stays as it is. Files leave out 0 |
| `polygon: { sides }` | rectangle | A regular polygon, 3 to 128 sides, touching its box. `radius` rounds it |
| `arc: { start, sweep, inner }` | ellipse | Degrees clockwise from the right. `inner` 0 is a slice, 1 an open line |
| `icon: { library, name, license }` | path | Where an icon came from |
| `boolean` | group | Draws the combined outline of its shapes. See [Boolean groups](booleans.md) |
| `note: { status, to }` | frame | A sticky note. `status` is `open`, `sent` or `done` |

In a patch, only the parts of `shape` you name change. `null` removes one.

Paths have two more properties. `even_odd` picks the fill rule. `view_box` keeps the coordinates of an SVG: that rectangle is stretched over the layer's box, resizing leaves the path alone, and editing leaves the box alone. Without it, the box follows the curves.

Painting, SVG and clipping take outlines from `ink_scene::style::outline`. Everything else can call `ink_paths::outline(&node)`, which returns the resolved path in the layer's own space.

## On the canvas

- **Polygon** is Y and **note** is N. **Icons** open with I.
- With one shape selected, drag the round handles inside it. Corners move together, or one at a time with Alt. On an ellipse they set the start, end and hole. Shift steps by 15°.
- Handles hide when the shape is smaller than 56 pixels on screen.

## Editing a path

Double-click a path or press Enter.

| Do this | To |
| --- | --- |
| Press, Shift-press or drag a box | Select anchors |
| Drag, or Alt-drag | Move or duplicate the selected anchors |
| Press a segment | Select it, so Delete removes only that segment |
| Drag a segment, or Ctrl-drag | Bend it. With Ctrl the curves next to it stay as they are |
| Double-click a segment | Straighten it |
| Alt-press a segment, or press it with the pen | Add an anchor |
| Double-click an anchor | Switch between corner and smooth |
| Ctrl-drag an anchor | Pull out two mirrored handles. Ctrl-press removes them |
| Alt-drag a handle, or Alt-press | Break it from the other one, or delete it |
| C, then press or drag across the path | Cut it in one place or along a line |
| Ctrl+J | Join the selected endpoints, nearest first |
| Ctrl+A, Ctrl+D, arrows | Select all, duplicate, nudge |

These edits are `ink_paths::Operation` values. `operate` returns the new path, which is sent as an ordinary `Update` of `path`, so undo and conflicts work as for any other property.

## Notes for harnesses

A note is a frame on the page with a text inside. Sending one sets its status to `sent`, and `to` to a session or to nothing for any harness. Agents list the notes waiting for them and mark them done with an update.

## Icons

Press **I** or choose **Change icon** on a selected icon. Search by name or use **All families** to limit the results to one set.

### Import an icon folder

1. Choose **Import icon folder…** and select a folder of SVG files. Ink uses the folder name as the family and each filename without its extension as the icon name. It reads only files directly in the folder.
2. Review the previews and any skipped files. Choose **Import icons**. The picker switches to the new family.
3. Search for a name and click an icon, or press Enter for the first result. Spaces, hyphens and underscores work interchangeably in searches.

Use single-color SVGs with solid fills or strokes. Ink converts strokes to outlines and fits each icon in a square without stretching it. Files with multiple colors, gradients, text, images or effects can be placed separately with **Place SVG on this page**. Ink accepts up to 10,000 SVGs per folder, 1 MB per file and 64 MB of saved icon data.

Ink stores a copy in its local data folder. Scripts and connected agents can use those icons. To update the collection, import a folder with the same name and confirm **Replace family**. To remove it, select the family and choose **Remove family…**. Neither action changes the source files or icons already in designs. Placed paths travel with the design. To browse the family on another computer, import the folder there too.

### Bundled families

| Library | Icons | Licence | Version |
| --- | ---: | --- | --- |
| [Lucide](https://lucide.dev) | 2,204 | ISC, partly MIT from Feather | lucide-static 1.95.0 |
| [Phosphor](https://phosphoricons.com) Regular, Bold and Fill | 1,435 each | MIT | @phosphor-icons/core 2.1.1 |
| [Material Symbols Rounded](https://github.com/google/material-design-icons/tree/master/variablefont) | 4,304 names | Apache-2.0 | 2.978 |

The licence texts in [third-party notices](../THIRD-PARTY-NOTICES.md#icons) ship inside the app and appear under Licences in the picker. Phosphor includes the Apple and Google logos and omits other company logos. The Material Symbols font is subset to the published codepoints, with optical size 24, fill and grade 0, and a variable weight from 100 to 700. New symbols use weight 400.

Search or insert icons with the library IDs `lucide`, `phosphor`, `phosphor-bold`, `phosphor-fill` and `material-symbols-rounded`. Phosphor uses the base name in every set, such as `person-simple-walk`. Material Symbols uses underscores, such as `self_improvement`.
