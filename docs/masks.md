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

## Remove an image background

Select one unlocked still image and choose **Background → Remove background…**. The first time, choose **Download and preview** to get U²-Net (4.6 MB). Ink downloads the model from GitHub. Your image stays on this device. After that you can work offline.

Check the preview on the canvas. **Trim** brings the edge in and **Expand** brings it out. Use **Apply mask** to keep the result in one undo step. **Cancel** or Escape leaves the design alone. If someone edits the design while Ink works, preview the image again.

The **Cutout** group keeps the original image above a transparency mask. The image keeps its crop and link. Select the group or image to **Hide mask**, **Show mask**, **Refine edges…** or **Discard mask**. Refining starts a fresh preview from the original photo. Discarding restores the image to its place in the parent. If you rearrange the group, use the ordinary layer and mask controls to edit it.

**Remove model** deletes the download from this computer. Saved masks still work when you reopen or export the design.

Use a JPEG, PNG or WebP up to 16 megapixels and 16,384 pixels per side. The layer needs one image fill and no stroke. A single mask can’t follow a video or animation. Choose an image outside other mask stacks, components and scripts.

### Model and processing

Ink uses Xuebin Qin and colleagues’ [U²-Netp](https://github.com/xuebinqin/U-2-Net) with the [rembg v0.0.0 ONNX conversion](https://github.com/danielgatis/rembg/releases/download/v0.0.0/u2netp.onnx). The authors [license the weights under Apache 2.0](https://github.com/xuebinqin/U-2-Net/issues/208#issuecomment-847883906). The [matching model card](https://huggingface.co/BritishWerewolf/U-2-Netp/blob/7112208dbac3a3642496c8d54e2f0f9bb3dc1dc8/README.md) credits the conversion. See [third-party notices](../THIRD-PARTY-NOTICES.md).

Ink checks the 4,574,861-byte file against SHA-256 `309c8469258dda742793dce0ebea8e6dd393174f89934733ecc8b14c76f4ddd8` before installation and again before inference. The separate `ink-image-worker` process runs Tract ONNX on the CPU. It receives a 320 × 320 RGB copy of the selected image and returns a soft alpha mask. Fine hair and busy backgrounds can need adjustment. Ink stores the mask as a lossless RGBA PNG at the oriented image size, subject to the design’s 128 MiB asset limit.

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
