# Type and fonts

Text is shaped once, in `crates/ink-scene/src/text.rs`, with Parley and Skrifa. Layout, the canvas, captures and exports all read the resulting `Block`, so they agree on every glyph.

## Settings

`Node.typography` covers the whole layer. There are no styles for part of a text.

| Setting | Value |
| --- | --- |
| `line_height` | A multiple of the font size. `null` uses the font's own. The inspector also takes `150%`, `24px` and `Auto`. |
| `letter_spacing` | Document units. The inspector also takes a percentage of the font size. Ligatures are off when it is not 0. |
| `align` | `start`, `left`, `center`, `right` or `justify`. `start` follows the direction of the text. The last line of a justified paragraph is not stretched. |
| `vertical_align` | `top`, `middle` or `bottom`. It shows when the box is taller than the text. |
| `italic` | The family's italic face, or a slanted upright one when it has none. |
| `underline`, `strikethrough` | Drawn with the glyphs, so they share the layer's fill, stroke and shadow. |
| `link` | An `http`, `https` or `mailto` address. Nothing follows it on the canvas. The inspector has a button that opens it. |

Patches merge by key, for example `{"typography": {"italic": true}}`. An instance override changes only the settings it names.

## Shortcuts

They work on selected text layers and while typing.

| Keys | Action |
| --- | --- |
| Ctrl+L, Ctrl+E, Ctrl+R, Ctrl+J | Align left, center, right, justify |
| Ctrl+B, Ctrl+I, Ctrl+U | Bold, italic, underline |
| Ctrl+Shift+X | Strikethrough |

## Fonts

`text::Fonts::of(document)` holds the installed fonts and the ones attached to that document. An attached font replaces an installed one of the same name. Other documents do not see it, and Ink never installs a font in Windows.

- **Attach** TTF, OTF, TTC or OTC files by dropping them on the canvas or the fonts panel, or with Add fonts. WOFF and WOFF2 are refused. Each file is an asset of the document, and `Document.fonts` lists its faces.
- **Missing fonts** are families that layers name first and neither Windows nor the document has. Replace everywhere changes layers and instance overrides on every page in one undo step. A family that comes from a variable has to be changed there.
- **Remove** takes a file out of `Document.fonts`. Its bytes stay in `Document.assets` so that undo works.

## Typing on the canvas

The field over a text layer is transparent and draws only the caret and the selection. The scene draws the glyphs. `typography::field_style`, `field_box` and `field` give the field the layer's type settings so that its caret follows them.

Rune lays out that field with its own shaper. The caret can sit slightly off the glyphs where the two differ, such as ligatures with letter spacing. Rune also has one font list for the whole window: when two open documents attach different files under one family name, the field uses the one it loaded last. The canvas is not affected.

## Limits

- `Block::unpainted` counts glyphs that exist only as color or bitmap images, such as some emoji. They are not drawn.
- A weight the family lacks uses the nearest face. It is not emboldened.
- The font's embedding permission is not checked when a file is attached.
