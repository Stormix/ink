# Pen, Figma and SVG

Ink imports Figma, SVG and the published Pen JSON format into new, editable designs. It leaves the original files untouched. Ink cannot open encrypted files.

Opening an Ink export in Pen has not been verified.

| Format | Open | Paste | Save |
| --- | --- | --- | --- |
| Pen `.pen` | Published JSON only | – | New JSON file only, unverified in Pen |
| Pen schema `.json` | Yes | – | New file only |
| Figma `.fig` | Yes, with a choice of pages | Layers copied in Figma | – |
| SVG `.svg` | Yes, or placed on a page | SVG markup | See [export](export.md) |

In the editor, use **Tools and agents › Import and interchange**, the Open dialog, or drop a file on the window. Every import and save lists what was changed or left out, with missing content first. Asking for a file that is already being imported does nothing, and neither does saving a design for Pen twice at once.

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

These checks used small files made for the purpose.

- **Pen, schema 2.28:** a file was imported, saved as a copy, imported again and saved again. The two copies matched, apart from the image folder's name. The file had two pages, variables, themes, an instance of an instance, replaced content, a slot, variants, icons, missing fonts, and images that were present, missing, outside the folder or on the web.
- **Pen, schema 2.10:** the same steps with strokes, icons, a line, a prompt, a group with a layout and bound text in their older form.
- **Reported by a user:** a `.pen` file of their own opens, since layers with empty text were fixed. The file itself was not inspected.
- **Not checked:** whether the Pen app opens a file saved by Ink. The code follows the published format only.
- **Figma:** a generated `.fig` with two pages, an image, a vector network, and an instance nested in a component. Files saved by Figma itself, and real clipboard data from Figma, have not been tried.
- **SVG:** one file with groups, CSS, gradients, a clip, a shadow filter, an image pattern and text.

## Pen files

Ink reads and writes Pen schema 2.28 as JSON with comments. Encrypted files are unsupported.

- Ink converts older 2.x files during import using the published schemas for versions 2.10 through 2.21. Newer 2.x versions open with a warning.
- Saving never replaces a file, even if the system dialog offers to. Ink suggests a free name instead. Images go in a new `<name>-assets` folder beside the file, with a number if that folder exists.
- Ink reads embedded images and files inside the design’s folder. For linked web images, the desktop editor asks once per import and lists the sites it will contact. Choose **Load** to download and keep a copy in the design. The command-line importer stays offline.
- Layers with a repeated or unusable ID get a new one, and a path that cannot be read becomes empty. The rest of the file still opens.

Kept in both directions: pages, hierarchy, layout, absolute children, flips and rotation, corner radii, polygons, arcs, `viewBox` and even-odd paths, type settings, paint stacks, blend modes, gradients, meshes, image crops, stroke sides, caps, joins and dashes, shadows, blurs, variables with aliases and themes, slots, components, instances of instances, overrides and replaced content. Variant sets stay together when one frame holds all of their components.

Kept by name or address when Ink cannot show them:

- **Fonts** that are not installed keep their name, and another font stands in. Replace them under **Document fonts**.
- **Images** that Ink can’t load get a gray placeholder when the link is valid. If you skip web images, choose **Review images** in the import notice or **Update linked images** later. You can also replace a single image in its layer settings. A copy saved for Pen keeps the original address for placeholders.
- **Icons** from Lucide, Phosphor (regular, bold and fill) and Material Symbols Rounded (weights 100–700) open as editable paths. Missing icons become crossed boxes. Use **Change icon** to pick another. If you leave the box as it is, a copy saved for Pen holds the original icon.

Changed or lost on import:

- Linked Pen libraries are not read, so their components are missing and their instances become empty frames.
- Scripts and browsers become empty frames. Shaders are dropped.
- Feather icons are drawn with their Lucide version.
- Text with several styles takes the style of its layer.
- An instance that replaces all of its component's layers at the root becomes ordinary layers.
- Variables stay bound only where Ink has a matching property. Opacity, rotation, font weight and a few others become fixed values.
- Linear burn and linear dodge become normal.
- `context`, `metadata` and `placeholder` are dropped.

Changed or lost on export:

- Locks, layer blend modes, shadow spread, comments, slide order, prototype links, attached fonts and fallback fonts.
- Redrawn or stretched icons become paths. Unchanged icons keep their library and name.
- Strokes, underlines, strikethrough and links on text, which Pen itself drops.
- Strokes are left out of the layout. Glass is approximated.

## Figma

Ink uses [`open-pencil-fig`](https://crates.io/crates/open-pencil-fig), an MIT-licensed reader. Figma does not document the format, so a new Figma version can break it.

- Instances stay linked when their component is on an imported page and has the same layers. Otherwise they become ordinary layers. Pasted instances always do.
- Component sets become variant families.
- Boolean groups become one path. Masks become clipping frames, with a rectangle for other shapes.
- Text with several styles takes the layer's style. Lists become plain text.
- Variables become the values they had. Wrapping rows and grids keep their positions only.
- Copied layers usually do not include their images. Those fills are left out and listed.
- Limits: 256 MB per file, 384 MB unpacked, 64 MB per image and 60,000 layers.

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

The bridge moves one page to or from the document that is open in Pen 1.2.22, through Pen's own MCP server and schema 2.22. Variables become fixed values, and designs with replaced content are refused. It was last tried before this round of changes and has not been run since.

**Pen's fallback.** When Pen does not recognize the document in a request, it uses the active document and does not say so. The bridge therefore relies on the checks below.

To send a document:

1. Run `ink-pen marker`. It prints a one-time name.
2. In Pen, create a new document with one rectangle and give it that name.
3. Run `ink-pen push design.ink "<marker>"`. To name an existing destination, add its path at the end.

The document must hold that one rectangle, with nothing else and no variables. Pen applies the whole transfer or none of it. Save the result in Pen yourself.

To read one, run `ink-pen active`, confirm the document, then run `ink-pen pull "<uri>" design.ink`. Do not switch documents in Pen while it runs.
