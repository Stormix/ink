# Copy and export

Select one or more layers, then use the Export section of the inspector, the menu on a selected layer, or the command palette.

| Action | Result |
| --- | --- |
| Copy as PNG (Ctrl Shift C) | An image at the chosen scale, with transparency |
| Copy as SVG | Portable SVG, as `image/svg+xml` and as text |
| Copy as HTML | The selected layers as an HTML fragment with inline styles, as formatted HTML and as text |
| Export… (Ctrl Shift E) | A new PNG, JPEG, WebP or SVG file |
| Export clickable HTML… | A [clickable prototype](prototypes.md#share-a-clickable-file) with the starting screen and every screen reachable from it |

Check **Start screen** in the inspector before exporting a prototype. If the selection spans screens, includes a loose layer or is empty, choose a screen by name and page. With nothing selected, use the toolbar’s **Export** menu or the command palette. Choosing a screen leaves the canvas selection intact.

The scale is 0.5×, 1×, 2×, 3× or 4×, and starts at 2×. It applies to exported images and copied PNGs. The inspector shows the size in pixels before you export. Files made at another scale than 1× get a suffix, such as `Card@2x.png`.

The background can be none, white or black. White and black fill the clear areas of images, copied PNGs and SVG, behind everything else. Blending between layers stays the same. Copied HTML has no background.

Everything uses the committed document. Text or numbers you are still typing are committed first. An export never replaces a file: choose a new name if one exists.

Images, SVG, HTML and PDF show [motion](motion.md) at rest.

## What is included

- A single frame keeps its exact box, so anything outside it is cut off in images and SVG. Other layers include their strokes, shadows and overflowing children. Several layers are placed as they are on the canvas, in one image.
- A selected layer inside another selected layer is drawn once.
- Opacity and clipping of parents that are not selected are left out. Hidden layers are skipped, with a warning when you selected one.
- The canvas background is not included.

## Images

- PNG and WebP keep transparency unless you choose a background. WebP is lossless, and at most 16,383 pixels on a side.
- JPEG has no transparency, so clear areas become white, with a warning, unless you choose a background. Its quality is 92.
- PNG and JPEG record their resolution, 96 pixels per inch at 1×. Apps that read it place a 2× image at the size of its layers.
- Images can have 100 million pixels, and 32,767 on a side.

## SVG

Text is written as outlines, so the file looks the same without its fonts and is no longer editable as text. Links on text layers are kept.

These stay vector: solid, linear and radial fills, strokes, clipping, and all shapes. Shadows and layer blur use SVG filters. Blend modes use `mix-blend-mode`. Image fills embed the original file, except photos that rely on orientation metadata, which are turned and embedded as PNG.

These become embedded images at 2×, or at the chosen scale when that is higher. Each one is listed as a warning. An embedded image can have 16 million pixels, so a very large layer gets a lower scale, and the warning names it when it is under 1×.

- Angular and mesh gradients, inside a vector outline.
- What shows through a background blur or glass. The layer's own fills, text and children stay vector.

An SVG placed in a web page, and pasted HTML, only blend with their own layers and not with the page.

Known differences:

- Some apps ignore SVG filters or blend modes. Browsers support both.
- Color emoji have no outline and are left out, with a warning.
- A layer with a shadow cast by its content, with blending inside it and a clipped frame around it, can blend differently. It has a warning.

## PDF

The slide list exports frames as pages. Shapes and outlined text stay vector. A transparent text layer makes supported text searchable and selectable. Check the [PDF limitations](slides.md#pdf) before sharing. Shadows, blurs and the parts listed under SVG become images at 2×.

- Links on text layers can be clicked. The link covers the part of the layer's box that shows.
- Agents and `ink-cli` can also export layers that are not frames. The page then includes their strokes and shadows, like an image does.
- Some PDF readers show enlarged pictures with hard pixel edges, because the PDF does not ask for smoothing.

## HTML

Boxes, plain borders, gradients, images, shadows, blur and background blur become CSS. Text with one plain color stays live text, with the line breaks it has in Ink. Everything else is an inline SVG in the same place.

- Layers are positioned absolutely. Rows and columns are not turned into flex layouts.
- Fonts are named, not embedded. A page without them falls back to a sans-serif font.
- Text with a gradient, stroke or inner shadow becomes outlines, with a warning.
- Inner shadows on groups are left out, with a warning.
- Apps that paste formatted text, such as mail and document editors, may drop the positioning.

## Warnings

The message after a copy or export names the file and the first change. The Export section lists them for as long as the same layers stay selected.

A clipboard format can hold 32 MB, and a copied image 67 million pixels. Anything larger is refused before it touches the clipboard. The message says how large it is and which smaller scale has few enough pixels, and exporting a file still works.

## In code

`ink_scene` has `picture`, `picture_on`, `picture_size`, `portable_svg`, `html` and `clickable`. `picture_on` takes a background color, and so do the options of `portable_svg`. They take a list of layer IDs, and an empty list means the whole document. `clickable` takes the frame to start from instead. `portable_svg` can also avoid SVG filters, which the slide PDF uses.
