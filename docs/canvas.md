# Canvas

Selecting, arranging and laying out layers in the desktop app. [desktop.md](desktop.md) covers the basics such as drawing, moving and resizing.

## Selecting

| Action | How |
| --- | --- |
| Pick layers by dragging a box | Drag from empty space. Groups and instances count as one |
| Pick nested layers by dragging a box | Hold Ctrl and drag from anywhere outside the selection. The box reaches through groups and frames |
| Add to the selection | Hold Shift as well |
| Go to the front layer inside | Enter. On text, a path, a sticky note or a [3D model](appearance.md#3d-models), Enter edits it |
| Go to what contains the selection | Shift Enter |
| Step through the layers beside it | Tab and Shift Tab, in the order of the layer list |

A Ctrl-drag treats an instance as one layer unless you draw the box inside it. Hidden and locked layers are skipped, and so are parts cut off by a clipping frame. Moving to a layer that is out of view brings it into view.

## Arranging

| Action | Keys |
| --- | --- |
| Align left, right, top, bottom | Alt A, Alt D, Alt W, Alt S |
| Align horizontal, vertical centres | Alt H, Alt V |
| Flip horizontally, vertically | Shift H, Shift V |
| Turn a quarter right, left | Shift R, Alt Shift R |
| Paste to replace | Ctrl Shift R |
| Scale with the handles | K |

One layer aligns with its parent, several align with each other. Flips and turns go around the middle of the selection.

To space three or more layers evenly, open **More actions** beside Align and choose **Distribute horizontal spacing** or **Distribute vertical spacing**. Both commands also appear in the command palette. Ink keeps the first and last layers in place and equalizes the gaps between edges.

To keep a particular layer in place, select two or more layers and choose it under **Key object** in **More actions**. Enter an **X gap** or **Y gap** to move the other layers around it. The distribute commands also keep the key object fixed while it’s selected. Close **More actions** or change the selection to clear it.

**Paste to replace** puts what you copied in place of every selected layer, with its top left corner and its depth in the layer list. Plain text becomes a text layer. A layer inside an instance can't be replaced.

**Scaling** changes everything in a layer in proportion: its size, type, strokes, corner radii, effects, padding and gaps. Press K and drag a handle. The opposite side stays put, or the middle with Alt. To scale by an amount, open Scale in the inspector’s Layout section, choose one of nine pivots and type a percentage. Scaling an instance records overrides. A property bound to a variable keeps the scaled value and loses the binding.

### Tidy up loose layers

Select two or more freely positioned layers on the same page or inside the same parent. Under **Spacing**, the inspector shows the row, column or grid Ink sees. Choose **Tidy up** to even out the gaps. Choosing another arrangement or changing **Cols** in a grid moves the layers straight away.

Drag a short handle between layers on the canvas, or type a distance in **X gap** or **Y gap**. In a field, Up and Down change the gap by one unit, or ten with Shift. Press Enter to apply the preview or Escape to cancel. You can also drag a field label. Undo reverses the whole edit.

Ink starts at the top left of the visible selection in the parent’s coordinates, even inside a rotated frame. It reads each row from left to right. The widest layer sets each column’s width and the tallest sets each row’s height. A short last row starts in the first column. Layers keep their sizes, parents and order in the layer list.

Unlock any locked layers and their parents first. Select an instance as a whole. For layers in auto layout, edit the parent’s gap or turn on **Position freely**. Shift A still adds or removes auto layout.

## Zooming

| Action | How |
| --- | --- |
| Zoom into a region | Hold Z and drag |
| Zoom one step at the pointer | Hold Z and click, with Alt to zoom out |
| Look at everything for a moment | Hold Shift Z. Letting go returns to where you were, and a click goes to that point |

## Snapping

Three settings are remembered between sessions: snapping to layers, snapping to pixels, and the pixel grid. Shift ' shows or hides the grid, which appears from 800%. Hold Ctrl while moving or resizing to turn off snapping to layers.

With snapping to pixels on, layers you move, draw, resize or scale land on whole units unless they line up with another layer.

## Auto layout

| Action | Keys |
| --- | --- |
| Wrap the selection in a frame | Ctrl Alt G |
| Add or remove auto layout | Shift A |

Shift A on one frame or group turns it into a row or column, whichever its layers already look like, and works out the gap, padding and alignment. On anything else it wraps the selection in a new frame that has auto layout. Pressing it again removes the layout and leaves every layer where it was.

These are under Auto layout in the inspector:

- **Wrap to new lines** moves what doesn't fit in a row or column to another line. The row needs a width, or the column a height.
- **Grid** fills columns in layer order. Choose **Equal** and set a count, or **Auto-fit** and set **At least** and an optional maximum. Choose **Custom** to enter [column widths](layout.md#grids) such as `240px 1fr`.
- **Cells covered** makes a layer in a grid span several columns or rows.
- **Position freely** takes a layer out of its row or column. It keeps its own position there, takes no space, and doesn't count when the frame fits its content. Moving it to another frame puts it back in line.
- **Make room for strokes** adds the frame's own inside stroke to its padding, and keeps its layers apart by the strokes painted outside them. Without it, strokes don't affect layout.
- **Size when empty** is used by a Fit layer with nothing in it, and by a Fill layer whose parent has no size to fill.

**Size limits**, at the top of Position & size, sets a smallest and largest width and height. They hold whether a layer is Fixed, Fit or Fill. [Layout](layout.md) has all the rules.

## Compare sizes

Select a frame and choose **Compare sizes** under **Position & size** in the inspector. You can also right-click the frame or press Ctrl K and search for **Compare sizes**.

Choose any of 390, 768 and 1440 px. If your document has themes, choose one or more values for each axis. For example, check **light** and **dark** under **mode** and leave two widths checked. You’ll see four previews at the same scale, with findings under each. A layer with its own theme keeps it. The preview lists those overrides so you can tell why a layer stayed light.

Ink resolves each theme before resizing the frame. Rows, columns and Fill layers adapt. A frame set to Fit gets a new height. If Ink skips a combination, its label tells you why. Try fewer widths or themes to stay within the [capture limits](agents.md#compare-themes-and-widths).

Under **Color vision**, switch from **Original** to **Protanopia**, **Deuteranopia** or **Tritanopia**. Each preview uses the same width and theme as before. Ink converts Display P3 to sRGB, draws the frame with its masks and effects, then applies the [Machado simulation](https://www.inf.ufrgs.br/~oliveira/pubs_files/CVD_Simulation/CVD_Simulation.html) at full severity in linear sRGB. Transparent areas show the canvas color listed beside the control.

To check two status colors, choose a solid fill or stroke for **A** and **B** under **Color pair**. Each preview shows the two swatches and their OKLab distance in that theme. Ink measures each paint at its own opacity over the preview backdrop. Check the image above the swatches to see how surrounding layers and masks affect the result.

**Close colors** is an advisory for distances of 0.02 or less. If the colors are hard to tell apart, try adding a label or shape. **Show layer** closes Compare and selects the layer that uses that paint. WCAG text contrast checks always use the original design.

Previews refresh as agents edit. Switching views leaves your selection, document theme, revision and history intact. Captures, build proofs and exports keep the original colors. Press Escape to close the comparison.

## Agents on the canvas

Each connected agent has a pointer with its name and colour, next to an outline around what it selected. Only agents working on the page in view are shown. The pointer eases from place to place, or jumps when motion is reduced.

## In the document

These are ordinary layer properties, so agents set them with the same commands as any other.

| Property | Meaning |
| --- | --- |
| `flip_x`, `flip_y` | Mirrors the layer about the middle of its box, before `rotation` |
| `flow.absolute` | Position freely |
| `flow.include_stroke` | Make room for strokes, on a row or column |
| `flow.width_fallback`, `flow.height_fallback` | Size when empty |

A layer's own coordinates are flipped, then rotated, then placed in the parent. An instance holds its own flips, `absolute` and fallback sizes, while `include_stroke` comes from its component.
