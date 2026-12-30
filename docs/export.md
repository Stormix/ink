# Copy and export

Select one or more layers, then use the Export section of the inspector, the menu on a selected layer, or the command palette.

| Action | Result |
| --- | --- |
| Copy as PNG (Ctrl Shift C) | An image at the chosen scale, with transparency |
| Copy as SVG | Portable SVG, as `image/svg+xml` and as text |
| Copy as HTML | The selected layers as an HTML fragment with inline styles, as formatted HTML and as text |
| Copy as HTML and CSS, Copy as Tailwind | The selected layers as [code that is laid out like the design](#code-for-the-web), as text to paste into a project |
| Export… (Ctrl Shift E) | A new PNG, JPEG, WebP or SVG file |
| [Batch export](#batch-export) | A separate file for each export setting on each selected layer |
| Export as HTML and CSS…, Export as Tailwind… | A new page with the same [code](#code-for-the-web), which opens in a browser |
| Export motion… | A new MP4, WebM, GIF or Lottie file of layers that [move](#motion) |
| Export effect code… | A new zip file with a shader fill or effect as [code for apps and websites](#effects-as-code) |
| Export clickable HTML… | A [clickable prototype](prototypes.md#share-a-clickable-file) with the starting screen and every screen reachable from it |

Check **Start screen** in the inspector before exporting a prototype. If the selection spans screens, includes a loose layer or is empty, choose a screen by name and page. With nothing selected, use the toolbar’s **Export** menu or the command palette. Choosing a screen leaves the canvas selection intact.

The scale is 0.5×, 1×, 2×, 3× or 4×, and starts at 2×. It applies to exported images and copied PNGs. The inspector shows the size in pixels before you export. Files made at another scale than 1× get a suffix, such as `Card@2x.png`.

The background can be none, white or black. White and black fill the clear areas of images, copied PNGs and SVG, behind everything else. Blending between layers stays the same. Copied HTML has no background.

Everything uses the committed document. Text or numbers you are still typing are committed first. An export never replaces a file. Choose a new name if one exists.

Images, SVG, HTML and PDF show [motion](motion.md) at rest. [MP4, WebM, GIF and Lottie](#motion) play it.

## Batch export

Select one or more layers and choose **Batch export** in the Export menu or the command palette. In the inspector, press **+** three times to add a 1× PNG, a 2× PNG and an SVG. A layer named `Cover` will produce `Cover.png`, `Cover@2x.png` and `Cover.svg`.

- Choose a format and scale for each row. PNG, JPEG and WebP show the output size in pixels. SVG keeps the layer’s size. PDF creates one upright page per layer and shows its size in points.
- Edit the suffix to change the text before the file extension. Press **−** to remove a setting. Ink saves the rows with each layer. When the selected layers have different settings, select one to edit its rows.
- Review the names and dimensions, then choose a folder. Ink counts hidden layers and layers without settings as skipped. If two names match or a file already exists, change a layer name or suffix, or choose another folder for existing files.
- Press **Export** to write the files. You can keep editing while Ink exports the revision you previewed. **Stop exporting** keeps finished files and removes the unfinished one.

Use the back arrow to return to a single combined export. The folder stays out of the design.

## What is included

- A single frame keeps its exact box, so anything outside it is cut off in images and SVG. Other layers include their strokes, shadows and overflowing children. Several layers are placed as they are on the canvas, in one image.
- A selected layer inside another selected layer is drawn once.
- Opacity and clipping of parents that are not selected are left out. Hidden layers are skipped, with a warning when you selected one.
- The canvas background is not included.

## Images

Ink writes a PNG, JPEG, WebP or SVG to a temporary file in the folder you chose. The finished file gets the name you picked only if that name is still free. If another app saves a file there first, choose a different name.

- PNG and WebP keep transparency unless you choose a background. WebP is lossless, and at most 16,383 pixels on a side.
- JPEG has no transparency, so clear areas become white, with a warning, unless you choose a background. Its quality is 92.
- PNG and JPEG record their resolution, 96 pixels per inch at 1×. Apps that read it place a 2× image at the size of its layers.
- Images can have 100 million pixels, and 32,767 on a side.

## SVG

Text is written as outlines, so the file looks the same without its fonts and is no longer editable as text. Links on text layers are kept.

These stay vector: solid, linear and radial fills, strokes, clipping, and all shapes. Shadows and layer blur use SVG filters. Blend modes use `mix-blend-mode`. Image fills embed the original file, except photos that rely on orientation metadata, which are turned and embedded as PNG.

These become embedded images at 2×, or at the chosen scale when that is higher. Each one is listed as a warning. An embedded image can have 16 million pixels, so a very large layer gets a lower scale, and the warning names it when it is under 1×.

- Angular and mesh gradients and 3D models, inside a vector outline.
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

## Motion

When something in the selection moves, the Export section has a **Motion** block. Choose a format, the frames per second and a length, then **Export motion as MP4…**. The scale and background above it apply here too. Motion, animated shaders and video fills all play. The inspector shows the size and number of frames before you export and the progress while it draws. **Cancel export** stops it and leaves no file.

| Format | Needs | Clear areas |
| --- | --- | --- |
| MP4 (H.264) | ffmpeg | White, unless you choose a background |
| WebM (VP9) | ffmpeg | Kept, with soft edges |
| GIF | Nothing | Kept, but each pixel is either clear or solid. A frame has up to 255 colours |
| Lottie | Nothing, except that video fills need ffmpeg | Kept |

- **Length.** *Loop* takes one round. Loops of different lengths run until they meet again, if that takes up to a minute, and otherwise for the longest. Motion that ends runs until it rests. Shaders and videos alone get 5 seconds.
- **Area.** A frame that stays in place keeps its box. Other layers get the room they need over the whole export.
- **Timing.** Each frame is drawn for its own moment, however long that takes, so a slow computer makes the same file. GIF counts in hundredths of a second and spreads the rounding, so the whole length is right.
- **Repeats.** GIF files loop. The player decides for the others.
- **Limits.** 3,600 frames, 16 billion pixels in all frames together, 1 GB and an hour. Videos can be 8,192 pixels on a side and a GIF 4,096.
- **Sound.** Files are silent, also when a video fill has sound.
- **Colour.** Display P3 becomes sRGB, with a warning.

Ink looks for ffmpeg in the `INK_FFMPEG` environment variable, next to its own program and on the `PATH`. It never downloads it. MP4 needs a build that writes H.264, and WebM one that writes VP9 or VP8.

### Lottie

Layers, groups, clips and blend modes stay what they are. Rectangles, ellipses, paths and outlined text become vector shapes with solid, linear and radial fills and strokes. A number or colour that follows one of your tracks gets the same keys and curves. That covers position, rotation, scale, opacity, size, corners, colours, gradient stops, stroke widths and dashes. Springs, and values that several animations change together, become straight lines between frames.

Other things become images inside the file, and each one is listed as a warning.

- Shadows, blurs, glows, adjustments, noise, masks, patterns, image fills, and angular, mesh and styled gradients become one image. It still moves by your keys.
- Shaders, video fills and effects that change become a series of images, up to 30 a second.
- 3D models become images.
- Background blur, glass and shaders that read what is behind them turn the whole export into images.

These files can get large, up to 256 MB. Prefer a video when most of a design is effects.

### From a program

`ink-cli` takes the format from the file name. `.json` is Lottie.

```text
ink-cli Player.ink -c ".export cover.mp4 cover --scale 2 --fps 60"
ink-cli Player.ink -c ".export cover.gif cover --fps 25 --start 500 --duration 3000 --background #FFFFFF"
ink-cli Player.ink -c ".export cover.json cover"
```

Agents call `export`.

```json
{ "document_id": "…", "node_ids": ["cover"], "format": "lottie", "fps": 60 }
{ "document_id": "…", "node_ids": ["cover"], "format": "mp4", "scale": 2, "start_ms": 0, "duration_ms": 4000 }
```

The result has the file as data, with `width`, `height`, `frames`, `fps` and `warnings`. An agent’s export can have 1,800 frames, 4 billion pixels, 40 MB and five minutes. One runs at a time, and another gets `busy`. It stops when the program that asked disconnects.

## Effects as code

A shader fill, stroke or effect can leave Ink as source code for four platforms:

| Folder in the zip | Runs on | Contents |
| --- | --- | --- |
| `web` | WebGL 2 | `effect.js`, a module without dependencies, and `index.html`, a page with its settings |
| `react-native` | React Native Skia with Reanimated | One component |
| `swiftui` | iOS 17, macOS 14 and tvOS 17 | A Swift file and its Metal shader |
| `android` | Android 13 and later | A Gradle project that runs, with the effect in one Kotlin file |

1. Select one layer and unfold its shader under Fill, Stroke or Effects.
2. Choose **Export code…**. The text under the button says where the code runs, or what is in the way.
3. Choose a file name. Changes from the design appear in the Export section and in the README of the zip.

**Export effect code…** in the command palette exports the front shader of the selected layer.

Ink compiles a shader to plain arithmetic before it draws, and writes that arithmetic in the language of each platform. All four versions therefore share one calculation, including the cases where the platforms disagree, such as `mod` and `pow` with negative numbers. The original GLSL is not in the zip.

- **Settings** become parameters with the values from the design. Colours are numbers from 0 to 1. One that decides how often a loop runs keeps its value.
- **Size** is in CSS pixels, points or dp and follows the view.
- **Time** is in seconds. The effect plays by itself, or holds the `time` you give it. It holds its first moment when the system asks for less motion.
- **The pointer** is measured from the top left of the view.
- **Layer content**, `uLayer` in the shader, is the view the effect is applied to on SwiftUI and Android, the Skia elements inside it in React Native, and an image, canvas or video on the web. A page can’t read its own HTML.
- **The outline**, `uEdge`, is a box with one corner radius. Ink measures the real outline on a coarse grid, so effects that follow the edge differ a little even on a plain box.

These can’t be exported, and Ink says which one applies:

- Shaders with extra images or an image mask.
- Shaders that Ink can’t run, or that divide by a constant zero.

All 41 presets export. For effects such as Liquid glass, supply the picture behind the layer as a separate `backdrop` input cropped to the same bounds. The code accepts an image, video or canvas on the web, a bitmap on Android, an Image on SwiftUI and a SkImage in React Native Skia. When using two pictures in React Native, pass the foreground as the `content` SkImage. The generated examples use sample artwork. No screen capture permission is needed.

Blend modes other than Normal, Display P3 and [motion](motion.md) on shader settings stay in Ink. The code starts from the resting values. Noise made from the last digits of a sine can look different on each device, and a warning says so. Graphics processors also round differently, which can move single pixels at hard edges.

### Compare a phone with Ink

Hold both at the same moment. In Ink, `capture` takes `at_ms: 1500`. For the Android project, build it and start it without its settings:

```sh
adb shell am start -S -n com.example.inkaurora/.MainActivity --ef time 1.5 --ez bare true
```

On the web, open `index.html?time=1.5`. In SwiftUI and React Native, pass `time`.

### Effects from a program

```sh
ink-cli Player.ink -c ".effect aurora.zip cover --fill 2"
ink-cli Player.ink -c ".effect aurora --preset aurora --for web,android"
ink-cli Player.ink -c ".effect cover --check"
```

A name without `.zip` is a folder. Fills, strokes and effects count from the back, with the layer’s own one as 1. Agents use `export_effect` with the same options, and can ask for the text of each file instead of a zip:

```js
return Call("export_effect", { node_id: "cover", place: { list: "fill", number: 2 }, targets: ["swiftui"], output: "files" });
```

`ok` is false when there is no code, and `problems` says why. Otherwise `settings` lists the parameters and `warnings` what differs from the canvas.

## Code for the web

**Copy as HTML and CSS** and **Copy as Tailwind** write the selection as code to build from. They are in the command palette and under **Copy as** in the menu of a layer. To save a page, choose **HTML and CSS…** or **Tailwind CSS…** under **Selection** in the toolbar’s **Export** menu. The command palette calls these actions **Export as HTML and CSS…** and **Export as Tailwind…**.

| In Ink | In the code |
| --- | --- |
| Row, column | `display: flex`, with the gap, padding and alignment |
| Wrap, space between lines | `flex-wrap`, and a row gap of its own |
| Equal grid columns | `display: grid` with equal columns. With a smallest column, as many columns as fit, up to the number you set |
| Fixed and flexible grid columns | A 240 px sidebar and a flexible column become `grid-template-columns: 240px minmax(0,1fr)` or `grid-cols-[240px_minmax(0,1fr)]` |
| Columns and rows a layer covers | `grid-column` and `grid-row` |
| Fixed, fit, fill | A size, the size of the content, or a share of the room |
| Smallest and largest size | `min-width`, `max-width` and the heights |
| Variables | Custom properties on `:root`, named as [variable export](design-systems.md#css) names them |
| Themes | A selector for each value, such as `[data-mode="dark"]`. The page has the theme of the layers on `<html>`, and a layer with a theme of its own has it on its element |
| Component | One class per layer of the component, with what all its instances share. An instance adds a class for what it changes |
| Variant under the pointer or held down | `:hover` and `:active` on that class |
| Text with a link, or a text style named after a heading level | `<a>`, and `<h1>` to `<h6>` |

Only layers that Ink places by their own position are positioned in the page: layers that are absolute in a row, column or grid, and layers in a frame that places them freely. The message after the export counts them, and the report for agents lists each one.

**Tailwind** uses Tailwind 4 classes. Colour variables are in `@theme inline`, so `bg-surface` follows the theme. Lengths use the default scale, where one step is 4 pixels, and other values are written in brackets. A component is a class made with `@apply`. The exported page loads Tailwind's browser build from a CDN so it opens by itself. In a project, move the style block into your stylesheet.

- **A top-level frame takes the width of the page** when it has a row, column or grid and a fixed width, the way a screen does. Other layers keep their width. Agents and `ink-cli` can keep the frame's width too.
- **Elements.** A layer named after a button, a link, `nav`, `header`, `footer`, `main` or `section` becomes that element. So does a layer that reacts to the pointer in a prototype, which becomes a button. Large, heavy text without a text style becomes a heading by its size. Each of these is a guess, and the export names them.
- **States** are written when the variant has the same layers and only styles them differently. A variant that adds, removes or redraws layers, changes text or starts on a layer inside the component is left out, with a message.
- **Drawings.** Paths, shapes made of others and frames that only hold shapes become inline SVG. Text with a gradient, stroke, list or path becomes outlines. Noise, glows, bevels, masks, tilt and colour adjustments become an image of the layer. Each has the size it has in Ink.
- **Strokes.** A solid stroke inside a box is a border, and the padding shrinks by its width so the content stays where it is. Centre and outside strokes are outlines. Other strokes are drawn over the layer.
- **Images** are embedded. Fonts are named, not embedded.
- **The same design gives the same text.** Names come from layer names and nothing depends on the revision, so comparing two exports shows what changed.

A wide screen and a narrow one match the frame at that width in Ink, as far as the browser lays out text the same way. Themed values that use two themes at once only apply where one element has both attributes.

### Code from a program

```text
ink-cli Shop.ink -c ".export landing.html landing --css"
ink-cli Shop.ink -c ".export card.html card --tailwind --fragment --layer-ids"
```

`--fragment` writes the styles and the markup without a page around them. `--layer-ids` adds `data-ink-id` and `data-ink-name` to every element. `--fixed-width` keeps the width of a top-level frame.

Agents call `export` with `styles`.

```json
{ "document_id": "…", "node_ids": ["landing"], "format": "html", "styles": "tailwind", "layer_ids": true }
```

The result has the code as text, the `warnings` and a `report`.

| In `report` | What it lists |
| --- | --- |
| `absolute` | Layers that kept a position of their own, and why |
| `guessed` | Elements chosen without the layer saying what it is |
| `pictures` | Layers that became an image |
| `components` | Each component with its class, the number of instances and whether it has `hover` and `press` |
| `states_left_out` | Variants that could not be written as `:hover` or `:active` |
| `themes` | The attribute and values of each theme |

## HTML

**Copy as HTML** keeps every layer in the place it has in Ink, which suits mail and documents. For a page to build on, use the [code](#code-for-the-web).

Boxes, plain borders, gradients, images, shadows, blur and background blur become CSS. Text with one plain color stays live text, with the line breaks it has in Ink. Everything else is an inline SVG in the same place.

- Layers are positioned absolutely. Rows and columns only become flex and grid in the [code](#code-for-the-web).
- Fonts are named, not embedded. A page without them falls back to a sans-serif font.
- Text with a gradient, stroke or inner shadow becomes outlines, with a warning.
- Inner shadows on groups are left out, with a warning.
- Apps that paste formatted text, such as mail and document editors, may drop the positioning.

## Warnings

The message after a copy or export names the file and the first change. The Export section lists them for as long as the same layers stay selected.

A clipboard format can hold 32 MB, and a copied image 67 million pixels. Anything larger is refused before it touches the clipboard. The message says how large it is and which smaller scale has few enough pixels, and exporting a file still works.
