# Canvas

Selecting, arranging and laying out layers in the desktop app. [desktop.md](desktop.md) covers the basics such as drawing, moving and resizing.

## Selecting

| Action | How |
| --- | --- |
| Pick layers by dragging a box | Drag from empty space. Groups and instances count as one |
| Pick nested layers by dragging a box | Hold Ctrl and drag from anywhere outside the selection. The box reaches through groups and frames |
| Add to the selection | Hold Shift as well |
| Go to the front layer inside | Enter. On text, a path or a sticky note, Enter edits it |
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

**Paste to replace** puts what you copied in place of every selected layer, with its top left corner and its depth in the layer list. Plain text becomes a text layer. A layer inside an instance can't be replaced.

**Scaling** changes everything in a layer in proportion: its size, type, strokes, corner radii, effects, padding and gaps. Press K and drag a handle. The opposite side stays put, or the middle with Alt. To scale by an amount, open Scale in the inspector’s Layout section, choose one of nine pivots and type a percentage. Scaling an instance records overrides. A property bound to a variable keeps the scaled value and loses the binding.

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
- **Grid** has equal columns, filled in layer order. **At least** sets their smallest width, and the grid uses as many as fit, up to **Columns**.
- **Cells covered** makes a layer in a grid span several columns or rows.
- **Position freely** takes a layer out of its row or column. It keeps its own position there, takes no space, and doesn't count when the frame fits its content. Moving it to another frame puts it back in line.
- **Make room for strokes** adds the frame's own inside stroke to its padding, and keeps its layers apart by the strokes painted outside them. Without it, strokes don't affect layout.
- **Size when empty** is used by a Fit layer with nothing in it, and by a Fill layer whose parent has no size to fill.

**Size limits**, at the top of Position & size, sets a smallest and largest width and height. They hold whether a layer is Fixed, Fit or Fill. [Layout](layout.md) has all the rules.

## Compare sizes

Select one frame and choose **Compare sizes** under **Position & size** in the inspector. You can also right-click the frame or press Ctrl K and search for **Compare sizes**. Ink lays the frame out at 390, 768 and 1440 px wide and shows the results side by side at the same scale. Escape closes them.

Under the previews are the layout warnings for each width: layers that are cut off, out of view or sticking out of their frame, and text that needs more room than its box has. These are the same checks agents get. The previews follow edits agents make while they are open.

Only the frame's width changes. Rows, columns and Fill layers adapt, while layers with a fixed size or position stay as they are. A frame that fits its content gets a new height, and any other keeps the height it has. Previews are temporary: the design, its history, the selection and exports don't change.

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

A layer's own coordinates are flipped, then rotated, then placed in the parent. An instance holds its own flips, `absolute` and fallback sizes, while `include_stroke` comes from its component. `Document::scale` in `ink-model` builds the commands that scale layers about a point in their parent.
