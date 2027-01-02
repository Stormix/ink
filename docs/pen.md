# Pen, Figma and SVG

Ink imports Figma, SVG and the published Pen JSON format into new, editable designs. It leaves the original files untouched. A `.pen` file that holds anything other than the published JSON is [refused](#files-ink-does-not-read).

Pen 2.0.6 opened one Ink export made for the purpose with every layer in place. How it looks there was not compared.

| Format | Open | Paste | Save |
| --- | --- | --- | --- |
| Pen `.pen` | Published JSON only | – | New JSON file only |
| Pen schema `.json` | Yes | – | New file only |
| Figma `.fig` | Yes, with a choice of pages | Layers copied in Figma | – |
| Figma, running | [Sent by its plugin](#figma-plugin) | – | – |
| SVG `.svg` | Yes, or placed on a page | SVG markup | See [export](export.md) |

In the editor, use **More → Import and interchange**, the Open dialog, or drop a file on the window. Every import and save lists what was changed or left out, with missing content first. Asking for a file that is already being imported does nothing, and neither does saving a design for Pen twice at once.

```
ink-pen import  design.svg design.ink
ink-pen pages   design.fig
ink-pen import  design.fig design.ink 1 3
ink-pen layers  clipboard.html design.ink
ink-pen check   design.ink
ink-pen export  design.ink design.pen
```

In code, use `ink_pen::import`, `preflight`, `export`, `svg::import` and `figma::File`.

## What has been checked

The Pen checks were run on 28 December 2026 against published schema 2.28. Each file was imported, saved as a copy, imported again and saved again, and the two copies were compared. Files made for the purpose are meant unless a line says otherwise.

- **Pen, schema 2.28:** the two copies matched, apart from the image folder's name. The file had two pages, variables, themes, an instance of an instance, replaced content, a slot, variants, icons, a missing font, and images that were present, missing, outside the folder or on the web.
- **Layers new to Ink, schema 2.28:** the copies matched for a file with styled words in a text and in a sticky note, a script with its file and inputs, two browser layers, two lines, a variant set with nested components and a fallback, and two connections. The script came back as Pen wrote it. Styled words came back as plain text, browser layers as frames and connections as paths.
- **Reported by a user:** a `.pen` file of their own opens, since layers with empty text were fixed. The file itself was not inspected.
- **Opened in Pen 2.0.6:** the copy saved from that file opened in Pen with the same 22 layers of the same types and the same text, including the script with its file and inputs. Pen's own tools read the layers back. Nobody compared how they look.
- **Saved by Pen 2.0.6:** a document that Pen created and saved during the bridge check, with the layers Ink had sent, went through the same steps, and the copies matched.
- **Bridge with Pen 2.0.6 running:** see [Pen bridge](#pen-bridge).
- **Not checked:** how an Ink export looks in Pen, a file that a person drew and saved in Pen, and cloud documents.
- **Figma:** a generated `.fig` with two pages, an image, a vector network, and an instance nested in a component. Files saved by Figma itself, and real clipboard data from Figma, have not been tried.
- **SVG:** one file with groups, CSS, gradients, a clip, a shadow filter, an image pattern and text.

## Pen files

Ink reads and writes Pen schema 2.28, which Pen 2.0.6 uses, as JSON with comments.

- Ink converts older 2.x files during import using the published schemas for versions 2.10 through 2.21. Newer 2.x versions open with a warning.
- Saving never replaces a file, even if the system dialog offers to. Ink suggests a free name instead. Images go in a new `<name>-assets` folder beside the file, with a number if that folder exists.
- Ink reads embedded images and files inside the design’s folder. For linked web images, the desktop editor asks once per import and lists the sites it will contact. Choose **Load** to download and keep a copy in the design. The command-line importer stays offline.
- Layers with a repeated or unusable ID get a new one, and a path that cannot be read becomes empty. The rest of the file still opens.
- Ink keeps shader fills and effects in stack order, including disabled entries, source code and settings. Saving for Pen writes them back with edits to visibility, opacity and blend mode. Paints and effects each have a limit of 32 entries per stack.
- Pen has no 3D models. A copy leaves them out and lists their layers.
- Pen's published schema has no video fills. Ink reads an `image` or `video` fill whose `url` is a local or embedded MP4, MOV or WebM file, with an optional `poster`. The desktop editor takes the first frame when there is no poster. The command-line importer leaves a placeholder. A copy saved for Pen has the poster as an image fill, without the video.
- A shader can supply a still `fallback`, an alpha `mask` and up to four entries in `images`. Each can be a URL string or an object with a `url`. Ink loads local and embedded images under the same limits as image fills. A missing image leaves its channel empty. Saving for Pen preserves the original references for missing images, other mask modes and channels past the fourth.
- Ink reads inline `code` and relative `.glsl` URLs inside the design folder. Keep the assets folder next to the Pen file when importing. Ink stores linked UTF-8 source up to 64 KiB per file, with a limit of 1,024 URLs and 8 MiB across placements. Saving for Pen writes each distinct source once in the new assets folder and updates references. Missing sources retain their original URLs.
- When a shader has no `images` list, PNG, JPEG and WebP paths in `uniforms` supply named texture channels. Ink can [preview simple GLSL fragments](appearance.md#shader-previews). Unsupported programs use their saved still or leave the underlying content visible.
- A `$name` in a shader's `uniforms` binds the setting when the variable has its type: a number for a numeric uniform, a color for a color, or a boolean for a `bool`. Saving for Pen writes the reference back. Ink keeps any other reference as written, such as one to a missing variable, and reports it on import. Coordinates and switches on `float` uniforms that follow Ink variables are saved for Pen with their current values. Pen draws a [lighter shader](appearance.md#cost-and-lighter-versions) at full detail.
- Linear burn and linear dodge carry over on paints and shadows.
- Words with a style of their own keep their font, size, weight, letter spacing, italic, underline and strikethrough when Ink reads them, in text layers and sticky notes. A link, line height or alignment on part of a text takes the layer's. Saving for Pen writes plain text in the layer's style.
- A line is a path from the top left to the bottom right of its box.
- A variant set can hold its components at any depth. One that is only `reusable: true` stands for every choice, and an instance that asks for a missing variant shows the first component, as in Pen.

### Linked libraries

Ink reads the libraries a file names under `imports` and copies them into the design. Each library becomes a page named after its alias, such as **ui library**. Its layers, variables and theme axes get the alias in front with a dot, so Pen's `ui:button` and `$ui:accent` are `ui.button` and `ui.accent` in Ink.

- A library must be a `.pen` file in the folder of the file or in a folder inside it. Nothing outside is read.
- A library that the file names by an address, such as `pencil:name.lib.pen`, is read when a file named `name.lib.pen` is beside the file. Otherwise Ink reports it and leaves its instances as empty frames.
- The copy does not follow later changes to the library. Saving for Pen writes one file without `imports`.
- A name that the file and a library both define keeps the file's meaning, and the report lists it.
- A `.lib.pen` file opens without the libraries it names, as in Pen. Libraries of libraries are not followed.
- A library keeps the defaults of its own schema version, such as the font size of text that names none.

### Scripts, browsers and connections

- **Scripts.** A script layer becomes an empty frame that holds the script and its inputs. Ink reads the `.js` file from the folder of the file, up to 256 KiB. Pen scripts draw with Pen's layer format, so Ink cannot run them, and **Run again** fails without changing anything. Inputs that follow a variable get its value. Saving for Pen writes the script layer back, with the source in the assets folder, while the frame is still empty.
- **Browsers.** A browser layer becomes a frame with its size, corners and stroke, and a text layer that holds the address. The import report lists the device, zoom and scroll position. [Browser on Canvas](desktop.md#browser-on-canvas) belongs to a window and is not saved in a design, so no page is opened. Select the frame and choose **Open browser beside frame**. A copy saved for Pen has the frame, not a browser.
- **Connections.** A connection becomes a straight path between the two anchors where they were at import. It does not follow its layers. One with a missing end is left out.

### Files Ink does not read

Ink reads `.pen` files that hold the published JSON. It refuses any other content, says that the file holds something else and changes nothing.

### What is kept

Kept in both directions: pages, hierarchy, layout, absolute children, flips and rotation, corner radii, polygons, arcs, `viewBox` and even-odd paths, type settings, paint stacks, blend modes, gradients, meshes, image crops, stroke sides, caps, joins and dashes, shadows, blurs, variables with aliases and themes, slots, components, instances of instances, overrides and replaced content. Variant sets stay together when one frame holds all of their components.

Kept by name or address when Ink cannot show them:

- **Fonts** that are not installed keep their name. The desktop editor [downloads open ones from Google Fonts](type.md#downloads-for-imports) and saves them in the design. Another font stands in for the rest until you replace them under **Document fonts**.
- **Images** that Ink can’t load get a gray placeholder when the link is valid. If you skip web images, choose **Review images** in the import notice or **Update linked images** later. You can also replace a single image in its layer settings. A copy saved for Pen keeps the original address for placeholders.
- **Icons** from Lucide, Phosphor (regular, bold and fill) and Material Symbols Rounded (weights 100–700) open as editable paths. Missing icons become crossed boxes. Use **Change icon** to pick another. If you leave the box as it is, a copy saved for Pen holds the original icon.

Changed or lost on import:

- [Linked libraries](#linked-libraries) are copied in. One that Ink may not read, or that is missing, leaves its instances as empty frames.
- [Scripts](#scripts-browsers-and-connections) are kept but cannot run. Browsers become frames with their address, and connections become straight paths.
- Feather icons are drawn with their Lucide version.
- A link, line height or alignment on part of a text takes the layer's.
- An instance that replaces all of its component's layers at the root becomes ordinary layers.
- Variables stay bound only where Ink has a matching property. Opacity, rotation, font weight and a few others become fixed values.
- `context`, `metadata` and `placeholder` are dropped.

Changed or lost on export:

- Locks, layer blend modes, shadow spread, comments, slide order, prototype links, attached fonts and fallback fonts.
- Redrawn or stretched icons become paths. Unchanged icons keep their library and name.
- Width profiles, brushes, arrowheads and wiggle. The stroke becomes even.
- Strokes, underlines, strikethrough and links on text, which Pen itself drops.
- Words with a style of their own, which take the style of their layer.
- Scripts made in Ink become their layers. Only a Pen script in a frame that is still empty is written as a script.
- Strokes are left out of the layout. Glass is approximated.
- [Boolean groups](booleans.md) become paths.
- [Layer masks](masks.md) show and hide nothing. The report lists them.
- Wrapping rows and grids keep their positions only. Layers with a smallest or largest size keep the size they have. See [Layout](layout.md#pen-and-figma).

## Figma

Ink uses [`open-pencil-fig`](https://crates.io/crates/open-pencil-fig), an MIT-licensed reader. Figma does not document the format, so a new Figma version can break it.

- Instances stay linked when their component is on an imported page and has the same layers. Otherwise they become ordinary layers. Pasted instances always do.
- Component sets become variant families.
- Boolean groups become one path. Masks become clipping frames, with a rectangle for other shapes.
- Styled words stay editable when you open a file or paste layers. Ink keeps the font family, size, weight, italics, letter spacing, underline, strikethrough, small caps and solid color. The import report lists missing fonts.
- Links, line heights, effects and complex fills on part of a text take the layer’s settings. Lists become plain text. Ink keeps up to 1,024 styled ranges per text layer.
- Layers keep up to 32 [export settings](export.md), including filename suffixes and image scales up to 4×. SVG and PDF use the layer’s size. Ink skips exports with a fixed width or height and lists them in the report.
- Variables become the values they had. Wrapping rows and grids keep their positions only.
- Copied layers usually do not include their images. Those fills are left out and listed.
- Limits: 256 MB per file, 384 MB unpacked, 64 MB per image and 60,000 layers.

## Figma plugin

Use [Ink 0.3.2 or later](https://ink.stormix.dev/docs/install/) and Figma desktop on the same computer. See the [setup and troubleshooting guide](https://ink.stormix.dev/docs/figma/).

1. [Download the Figma plugin ZIP](https://github.com/stormixlabs/ink/releases/latest/download/Ink-Figma-Plugin.zip) and extract it. Keep `manifest.json` and the `dist` folder together.
2. Open a design in Figma, choose **Plugins → Development → Import plugin from manifest** and select the extracted `manifest.json`.
3. Open Ink. In Figma, select layers or clear the selection for the whole page. Choose **Plugins → Development → Ink**, then **Sync with Ink**.
4. The first time, both windows show a number. Choose **Allow** in Ink only if the numbers match.

The first time opens a new design. From then on both sides stay the same by themselves, for as long as the plugin window is open. An edit in Figma reaches Ink about half a second after it ends, and an edit in Ink, also by an agent, goes back as soon. Choose **Pause** to keep edits on their own side. **Sync with Ink** brings both sides up to date again, also when the design is closed or was saved somewhere else. Every page of the Figma file goes to its own page. If the design is gone from Home, the plugin starts a new one.

The plugin follows the page that you synced, also when you go to another one. To follow that one instead, choose **Pause** and sync there. Figma ends plugins with their file, so the file has to stay open too. If Ink closes, the plugin waits until it is back. If only the design is closed, the plugin stops and says so.

What comes by itself never ends what you are typing or dragging in Ink, and never brings another design to the front. It is a **Live edit** by **Figma** in the history. Undo reaches it, like an agent’s edit.

With layers selected, the plugin sends the whole frames around them and leaves the rest of the page as it was. Frames that are gone from the page in Figma go in Ink too.

Simple edits made in Ink go back to Figma in the same sync, as one step to undo there:

- words, and plain fill and stroke colors
- size and position
- gaps and padding in auto layout
- new frames, rectangles, ellipses and text, with their name, size, plain fills, corner radius, font and auto layout

Everything else stays in Ink and as it was in Figma, such as effects, gradients, images, fonts of existing layers, new names, deleted layers and layers that moved to another frame. The plugin and Ink’s import panel list it by layer. A layer that someone changes in Figma during the sync is left alone until the next one. Undoing an update in Ink is an edit too, so the next sync takes simple parts of it back to Figma.

An update adds what changed in Figma since the last one, as one step to undo. Work done in Ink stays. If both sides changed the same property, or one deleted a layer that the other changed, Ink keeps what it has and asks. **Review** in the message, or in the import panel, lists each one with both versions. The message stays until you answer or dismiss it. Whatever you leave for later comes up again when something else changes on both sides, or when you press **Sync with Ink**.

A copy of a Figma file updates the same design as the original, because Figma copies the plugin's name for the file too.

### Get from Ink

**Get from Ink** in the plugin takes the page on screen in Ink to Figma as editable layers. Select frames in Ink first to take only those. It fills the current Figma page if that is empty and makes a new one otherwise. After that the page syncs like any other, and getting it again updates the same Figma page. One Figma file goes with one design in Ink.

| In Ink | In Figma |
| --- | --- |
| Frames, rows, columns and wrapping rows | Frames with auto layout, sizing and limits |
| Text, styled words, bullets and numbers | Live text |
| Paths and icons | Vectors, in a frame when there is room around them |
| Fills, gradients, images, strokes, corners, shadows and blurs | The same |
| Components | Components |
| Instances that differ only in words, fills and what shows | Instances |
| Other instances | Frames with the same layers |
| Combined shapes, masks, text on a path and effects that Figma lacks | Drawings made of vectors |

Grids arrive without auto layout, with every layer in its place. A component has to be on the same page as its instances. Text in a font that Figma doesn’t have shows in Inter or the nearest weight. The plugin and Ink’s import panel list all of this by layer. Icons, instances and drawings stay what they are in Ink when they come back: only their name, place, size and whether they show follow Figma.

To build [the plugin](../apps/figma-plugin) from source, run `pnpm install --frozen-lockfile` and `pnpm --filter @ink/figma-plugin check` at the repository root. In step 2, select `apps/figma-plugin/manifest.json`.

Ink listens on `127.0.0.1:47615` while it is open. After **Allow**, the plugin sends a secret that both keep, so Ink doesn’t ask again. **Disconnect** in the import panel forgets the plugin and stops listening until you choose **Connect to Figma**. The plugin can send up to 256 MB and 60,000 layers at a time.

The plugin keeps styled words, lists, wrapping rows, size limits and grids with equal columns and no gaps in the layer order. The import report lists missing fonts and images. Instances become plain frames. Variables and shared styles keep their current values.

## SVG

[`usvg`](https://crates.io/crates/usvg) resolves CSS, units, `use` and `viewBox`. Each file becomes a frame with its groups, shapes and text inside.

- Rectangles, circles and ellipses stay shapes, unless they are skewed. Other shapes are paths.
- Rectangular clips become clipping frames. Other clips use their bounds. Masks are left out.
- Evenly spaced lines become one paragraph. Text on a path, turned letters and vertical text become outlines.
- Shadow and blur filters become effects. Other filters are left out.
- Patterns are kept only when they hold a single image.
- Scripts, animation and embedded HTML are left out. Compressed `.svgz` files are not read.
- Limits: 32 MB and 50,000 layers.

## Pen bridge

The bridge sends one page into a document that is open in Pen, or reads every page of one, through the MCP server Pen offers to agents and schema 2.28.

**Checked with Pen 2.0.6.** On 28 December 2026, [Check the bridge](#check-the-bridge) was run with new test documents. `active` named the focused document. `push` filled the marked document and refused one with a second rectangle, leaving it unchanged. `pull` read the same layers back, and refused once another document had focus. Not checked: that one undo in Pen removes a transfer, a design with images, and a cloud document.

Variables become fixed values, styled words become plain, a script stays a frame, and designs with replaced content are refused.

The bridge names only documents that Pen lists as open, and relies on the checks below.

To send a document:

1. Run `ink-pen marker`. It prints a one-time name.
2. In Pen, create a new document with one rectangle and give it that name. Keep that document focused.
3. Run `ink-pen push design.ink "<marker>"`. To send to a document that is open but not focused, add the path of its `.pen` file at the end.

The document must have one page that holds that one rectangle and nothing else, and no linked library. Pen applies the whole transfer or none of it. Save the result in Pen yourself.

To read one, run `ink-pen active`. It prints the address of the focused document and lists the others. Confirm the document, then run `ink-pen pull "<uri>" design.ink`. Ink reads only the focused document and refuses when the focus changes while it reads, so do not switch documents in Pen meanwhile.

Set `INK_PEN_SERVER` to the path of the server program in the `pencil` entry that Pen adds to your coding tool's MCP settings.

### Check the bridge

Use a design made for the test and an empty Pen document. Stop at the first step that differs and keep the message.

1. Start Pen 2.0.6 and create a new document. Leave it focused.
2. Run `ink-pen active`. It should print that document's address, then `Focused:` with its name.
3. Run `ink-pen marker`. In the new document, draw one rectangle and give it the printed name.
4. Run `ink-pen push test.ink "<marker>"`. It should end with `Pen assigned new layer ids`. In Pen the rectangle is gone and the layers of `test.ink` are there. One undo in Pen should remove all of them.
5. Undo in Pen, so the rectangle is back, then add a second rectangle. Run the same `push` again. It should stop with `This is not the Ink destination` and change nothing.
6. Delete the second rectangle and run the `push` once more. Then run `ink-pen pull "<address from step 2>" back.ink`. `back.ink` should hold the same layers.
7. Click into another open document and run the `pull` again. It should stop with `Another document is focused in Pen now`.
