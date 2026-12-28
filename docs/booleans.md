# Boolean groups

A boolean group draws the combined outline of the shapes in it. The shapes stay layers, so you can move, resize or reshape them and the outline follows.

```js
const badge = Combine("subtract", ["disc", "notch"], { live: true });
Update("notch", { x: 40 });
Update(badge, { shape: { boolean: "xor" }, fill: "#0EA5E9" });
Flatten(badge);
```

| `shape.boolean` | Keeps |
| --- | --- |
| `union` | Everything the shapes cover |
| `subtract` | The first shape without the later ones |
| `intersect` | What all shapes share |
| `xor` | What an odd number of shapes cover, called Exclude in the editor |

- The first shape is the one at the back. Reorder the layers to change what is subtracted.
- The group's own fill, stroke and effects are drawn. A new group copies those of its first shape. The shapes keep theirs, which show again when `shape.boolean` is set to null or the group is ungrouped.
- It can hold rectangles, ellipses, polygons, arcs, paths, empty frames and other boolean groups. Text, instances and ordinary groups cannot be in one. Neither can its layers be laid out in a row, column or grid.
- Hidden shapes do not count. Open paths count as closed, and strokes add no area.
- Gradients, images and shaders fill the group's box, which covers all of its shapes, including parts that were cut away.
- A group’s box stays as it is when a shape moves out of it, as with any group.
- When nothing is left, the group draws nothing. It draws again as soon as the shapes overlap as needed.

`flatten` replaces the group with a path under the same ID. The path gets a tight box when only solid colors depend on it. Otherwise it keeps the group's box, so gradients, animations and rows look the same.

## In the editor

Select two or more shapes and choose **Union**, **Subtract**, **Intersect** or **Exclude** under **Combine** in the inspector, in the context menu or in the command palette. They become a boolean group, which has its operation as its icon in Layers.

- With the group selected, **Combine** shows the current operation. Choose another to switch.
- Thin lines show every shape while the group, or a shape in it, is selected. Double-click a shape to select it, also one that was cut away. Then move, resize or edit it as usual.
- **Fill**, **Stroke** and **Effects** on the group paint the result.
- When nothing is left to draw, the inspector says so.
- **Convert to path** flattens the group and opens its anchors.
- Ungrouping gives the shapes back with their own paint.

SVG, HTML and PDF exports hold the combined outline. Pen files hold a path. Figma’s boolean groups open as one path. Versions of Ink from before boolean groups cannot open a design that has one.
