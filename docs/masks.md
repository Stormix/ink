# Layer masks

A mask decides how much of the layers above it shows. It is an ordinary layer that is not drawn itself, so it can be moved, edited and animated.

```js
Update("disc", { appearance: { mask: "shape" } });
Update("disc", { appearance: { mask: null } });
```

| `appearance.mask` | What shows |
| --- | --- |
| `shape` | Whatever is inside the outline. Paint, opacity and effects do not count. A group uses the outlines of its layers |
| `transparency` | As much as the finished mask is opaque, with its opacity, blur, fade and children |
| `brightness` | As much as the finished mask is light. Black and clear parts hide |

- A mask covers the later layers in the same frame or group, up to the next mask. Layers under it are not masked. Several masks do not add up. Put one masked group in another for that.
- Hide the mask to see everything above it. A mask directly on a page or in a boolean group does nothing.
- Rows, columns and grids still make room for the mask.
- Layers under a mask blend with what is behind the group, and their background blur and glass still see it. Background blur or glass on the mask has nothing behind it.
- Brightness is measured in sRGB with the weights SVG uses, also for Display P3 layers. A layer brighter than white counts as its SDR look.
- A shadow on the group follows what shows.
- In a morph, a frame or group with a mask fades as one piece.

This is separate from the image mask of a [shader](appearance.md#shader-previews), which only cuts that shader.

## In the editor

Select a layer in a frame or group and choose **Use as mask** from the context menu, the command palette or the **+** beside **Mask** in the inspector. For a selected frame or group, **Mask what is inside** uses its back layer.

- With the mask selected, **Mask** shows its kind and how many layers it covers.
- With the frame or group selected, **Layer** picks another mask. The new one moves to the back unless the layers are in a row, column or grid.
- Clicks go through hidden parts. While the group or a layer in it is selected, thin lines show the mask, and clicks also reach hidden parts.
- Masks have their own icon in Layers.

## Exports

| Format | Result |
| --- | --- |
| PNG, JPEG, WebP, PDF, video | As on the canvas |
| SVG | An SVG mask with editable shapes. The selection becomes an image when a masked layer blends with what is behind it, or when the mask has a background effect |
| HTML | Masked layers stay live, and the mask is an image. In interactive HTML it keeps its first look and place |
| Pen | Has no layer masks, so the mask shows and hides nothing. The export lists each one |

Figma’s masks still open as clipping frames, and SVG masks are left out on import. Versions of Ink from before layer masks cannot open a design that has one.
