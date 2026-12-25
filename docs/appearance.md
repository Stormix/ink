# Paint, strokes and effects

Everything a layer paints is described by `Node.fill`, `Node.stroke`, `Node.shadow` and `Node.appearance`. The scene renderer in `crates/ink-scene/src/paint.rs` draws the canvas, captures and raster exports from the same resolved lists, so they agree.

## How the stacks fit together

`fill`, `stroke` and `shadow` are still the first entry of each stack. `appearance` mixes that entry in and adds more after it. Files and agents that only know the plain properties keep working.

| Key in `appearance` | What it holds |
| --- | --- |
| `fill` | `visible`, `opacity` and `blend` of the plain fill |
| `fills` | More fills over it, bottom first |
| `stroke` | `base` (mix of the stroke color), `paints` over it, `align`, `sides`, `cap`, `join`, `miter`, `dashes`, `dash_offset` |
| `shadow` | `visible`, `opacity` and `blend` of the plain shadow |
| `effects` | More effects, in order |
| `blend` | Blend mode of the finished layer |

Patches merge by these keys. A list such as `fills` is replaced as a whole.

```json
{"appearance": {"fills": [
  {"source": {"type": "gradient", "shape": "angular",
    "from": {"x": 0.5, "y": 0.5}, "to": {"x": 1, "y": 0.5}, "side": {"x": 0.5, "y": 1},
    "stops": [{"offset": 0, "color": "tomato"}, {"offset": 1, "color": "hsl(210 80% 60%)"}]},
   "opacity": 0.6, "blend": "multiply"}
]}}
```

Colors accept hex codes, CSS names, `rgb()` and `hsl()`. They are stored as `#RRGGBB` or `#RRGGBBAA`.

## Paint sources

Points are fractions of the layer's box.

- `solid` has a `color`.
- `gradient` has a `shape` of `linear`, `radial` or `angular` and three points. A linear one runs from `from` to `to`. A radial one is an ellipse around `from` that reaches `to` and `side`. An angular one turns clockwise around `from`, starting towards `to`.
- `mesh` has `columns`, `rows` and `(columns + 1) × (rows + 1)` points in rows from the top left. Each point has a `position`, a `color` and optional curve handles `left`, `right`, `up` and `down`. At most 24 columns and rows.
- `image` has an `asset`, a `fit`, an optional `crop` and an optional `link`. `crop` is the part of the picture to fit into the box, in fractions of the picture. The asset is never cut.

## Paint order

1. Background blur and glass, inside the layer's shape
2. Drop shadows. The layer's shape is cut out of them when it has step 1
3. Fills
4. Inner shadows
5. Stroke, then children. A clipping layer paints its children first
6. Layer blur, opacity and the layer's blend mode, over steps 2 to 5

Paints and shadows blend with everything behind the layer. A layer or parent with opacity below 100%, a layer blur or its own blend mode is flattened first, as in CSS, so blending and background effects inside it stop there. Clipping does not stop them.

Blur radii are twice the standard deviation. The plain `stroke` turns a stroke on and holds its width. `sides` works on frames and rectangles.

## On the canvas

| Paint | Handles |
| --- | --- |
| Gradient | Drag the ends to move, turn and stretch. Drag just past the square end to turn only. Shift snaps to 15°. Press the line to add a stop, and drag a swatch to move one. |
| Mesh | Drag points and their curve handles. Alt moves one handle without its opposite. Double-click a point to make it smooth or straight. |
| Image | Drag to move the picture and drag a corner to scale it. Alt lets the picture leave the box uncovered. |

Unfolding a gradient or mesh in the inspector shows its handles. Escape, or a press anywhere else, puts them away.

The eyedropper in the color popover reads any pixel on the screen. Click to pick, or press Escape or the right button to cancel.

## Linked images

The document keeps a copy of the pixels, so it opens and exports offline. During [Pen import](pen.md#pen-files), Ink asks before downloading linked web images. To refresh a saved copy, use the update button on a paint or **Update linked images**.

- File links are relative to the design file. The design has to be saved, and the image has to be on the same drive.
- A link that leaves the design's folder, or passes through a symbolic link or junction, is named in a confirmation before it is read.
- **Update linked images** also asks before it contacts a web address. Loading a typed address, or updating the one shown on a paint, does not ask again.
- Web images are limited to 32 MB and files to 64 MB. PNG, JPEG and WebP work.
- If a file is missing, damaged or only partly written, a refresh reports it and keeps the copy.
- File links are not rewritten when the design is saved in another folder.

### Changed files

While a saved design is on screen, Ink checks its linked files every few seconds. When a file differs from the copy, a message names it and offers **Refresh**, and the paint in the inspector says **Linked image changed**. The copy changes only when you refresh, as one undo step. Dismissing the message hides it until the file is saved again.

These links are not checked by themselves, but you can still update them:

- Web addresses, and links that leave the design's folder or pass through a symbolic link or junction
- Any link of a design on a network drive or, on macOS, on any disk under `/Volumes`
- Files that OneDrive, iCloud or a similar service keeps online only

## Limits

- Background effects need a shape, so they do nothing on groups and instances themselves.
- A shadow of an image, a mesh or an unfilled layer follows its pixels and ignores spread.
- Glass uses the shape's distance field at pixel resolution. Its look can shift slightly between zoom levels.
- Blurs reach at most 512 pixels past the edge of the view when they pick up what is behind a layer.
