# Type and fonts

Text is shaped once, with Parley and Skrifa, so layout, the canvas, captures and exports agree on every glyph.

## Settings

`Node.typography` covers the whole layer. Its [spans](#spans) and [lists](#paragraphs-and-lists) cover part of the text.

| Setting | Value |
| --- | --- |
| `line_height` | A multiple of the font size. `null` uses the font's own. The inspector also takes `150%`, `24px` and `Auto`. |
| `letter_spacing` | Document units. The inspector also takes a percentage of the font size. Ligatures are off when it is not 0. |
| `align` | `start`, `left`, `center`, `right` or `justify`. `start` follows the direction of the text. The last line of a justified paragraph is not stretched. |
| `vertical_align` | `top`, `middle` or `bottom`. It shows when the box is taller than the text. |
| `italic` | The family's italic face, or a slanted upright one when it has none. |
| `underline`, `strikethrough` | Drawn with the glyphs, so they share the layer's fill, stroke and shadow. |
| `link` | An `http`, `https` or `mailto` address. Nothing follows it on the canvas. The inspector has a button that opens it. |
| `small_caps` | Lowercase letters as small capitals. A font without its own gets capitals at 70% of the size. |
| `paragraph_spacing` | Extra space between paragraphs, in document units. |
| `axes` | Settings of a variable font by tag, such as `{ wdth: 85, opsz: 24 }`. `wght` wins over `font_weight`. Fonts ignore axes they lack. |
| `features` | OpenType features by tag, such as `{ tnum: 1, ss01: 1 }`. 0 turns one off. |

Patches merge by key, for example `{"typography": {"italic": true}}`. An instance override changes only the settings it names. `axes`, `features`, `spans` and `lists` are each replaced as a whole, so read the current value first to add to it. They are missing from `Get(id).typography` while they are empty.

### Spans

A span sets some properties for the characters from `start` up to `end`. Positions are the ones JavaScript strings use, so `indexOf` finds them.

```js
const text = "Total 1,284 km";
const start = text.indexOf("1,284");
Insert(ink.page, {
  kind: "text", text, font_size: 20, fill: "#3D4A63",
  typography: {
    spans: [{ start, end: start + 5, font_weight: 700, color: "#0B6E4F", features: { tnum: 1 } }]
  }
});
```

A span can set `color`, `font_family`, `font_size`, `font_weight`, `letter_spacing`, `italic`, `underline`, `strikethrough`, `small_caps`, `axes` and `features`. What it leaves out comes from the layer. Where spans overlap, the later one wins. `color` takes the place of all the layer's fills. Strokes and shadows still cover the whole text.

When only the text changes, spans and lists stay on their words. Typing continues the style of the character before it, and what replaces a selection takes the style of the selection's first character. A patch with both `text` and `spans` uses the spans it gives.

### Paragraphs and lists

A line break starts a new paragraph. A list makes items of the paragraphs it touches.

```js
const text = "Pack\nTent\nStove\nDrive north";
Insert(ink.page, {
  kind: "text", text, width: 320, width_mode: "fixed", fill: "#14213D",
  typography: {
    paragraph_spacing: 6,
    lists: [
      { marker: "number" },
      { start: text.indexOf("Tent"), end: text.indexOf("Drive"), marker: "bullet", level: 1 }
    ]
  }
});
```

| Key | Value |
| --- | --- |
| `start`, `end` | Without them the list runs from the first character to the last. |
| `marker` | `bullet`, `number` or `letter` |
| `level` | 0 to 8. Each level adds 1.5 font sizes to the indent, and bullets change with it. |
| `first` | What the first item counts from. 1 by default. |
| `indent` | Document units from the edge of the box to the text. Without it, the indent has room for the widest number. |

A later list inside another interrupts it without restarting its count. The marks are drawn in the style of the item's first character and are not part of `text`.

## Text on a path

A text layer follows the first contour of its own `path` when `shape.text_path` is set.

In the app, select the text and choose **Along a curve** or **Around a circle** under **Path**. **Slide** moves the text along the path as a percentage of its length, and so does the round handle on the canvas. Hold Shift to slide in steps of 5%. **Lift** sets the distance from the path, **Switch sides** runs the text along the other side, and **Edit curve** shows the anchors. To use a path or shape you already have, select it together with the text and choose **Put text on path**. The shape stays where it is.

From a script

```js
Insert(ink.page, {
  kind: "text", text: "Harbour swimming club", font_size: 18, fill: "#14213D", x: 80, y: 80,
  path: { contours: [{ closed: false, anchors: [
    { position: { x: 0, y: 100 }, outgoing: { x: 0, y: 45 } },
    { position: { x: 200, y: 100 }, incoming: { x: 200, y: 45 } }
  ] }] },
  shape: { text_path: { lift: 4 } },
  typography: { align: "center" }
});
```

| Key | Value |
| --- | --- |
| `offset` | Moves the text along the curve from where `typography.align` puts it, from -1 to 1 times the curve's length. |
| `lift` | Distance from the curve to the baseline, in document units. Positive is towards the top of the letters. |
| `flip` | Runs along the other side of the curve, in the other direction. On a clockwise circle that is the inside. |

- Each letter turns about the middle of its baseline. Lines are never wrapped, and a line break starts another line beside the first.
- Text goes round a closed curve once. An open curve cuts it off at its ends. Letters without room are not drawn, and `Check()` reports `text_overflow`.
- The layer's box fits the curve, not the letters. Resizing the layer scales the curve and leaves the font size alone. `EditPath` and `EditPoints` work as they do on paths.
- `shape: { text_path: null }` sets the text straight again and keeps the curve for later.
- Marks of lists, `vertical_align` and stretching with `justify` have no effect on a path.
- SVG and HTML exports draw the letters as outlines. PDF text stays selectable. Pen files get straight text.

## In the inspector

Double-click a text layer and select words in it. The **Text** section then changes only those words and shows them at the top. They stay chosen, and tinted on the canvas, while you use the inspector. The cross beside them goes back to the whole layer, and so does Escape or a press on the canvas. **Clear part styles** removes every span.

**Type details** holds lists, paragraph spacing, small capitals and what the font offers: its axes and the features designers pick by hand. A list button changes the paragraphs that the chosen words or the caret touch, or the whole layer when nobody is typing.

## Shortcuts

They work on selected text layers and while typing.

| Keys | Action |
| --- | --- |
| Ctrl+L, Ctrl+E, Ctrl+R, Ctrl+J | Align left, center, right, justify |
| Ctrl+B, Ctrl+I, Ctrl+U | Bold, italic, underline |
| Ctrl+Shift+X | Strikethrough |

## Fonts

A design sees the installed fonts and the ones attached to it. An attached font replaces an installed one of the same name. Other documents do not see it, and Ink never installs a font in Windows.

- **Attach** WOFF2, TTF, OTF, TTC or OTC files with **Add fonts** or drop them on the canvas or the fonts panel. Ink saves the font in the document and keeps the original filename. It unpacks WOFF2 once and stores the OpenType data. Adding the same data again takes no extra space.
- **Missing fonts** are families that layers or spans name first and neither Windows nor the document has. Replace everywhere changes layers and instance overrides on every page in one undo step. A family that comes from a variable has to be changed there.
- **Missing fonts in an import** are [downloaded](#downloads-for-imports) if they are in Ink's list of open fonts.
- **Remove** takes a file out of `Document.fonts`. Its bytes stay in `Document.assets` so that undo works.

Each file must fit in 64 MiB, both on disk and after decoding. For a collection, use TTC or OTC. Ink doesn’t accept WOFF1 or WOFF2 collections.

### Font Studio

Select a frame, text layers or a few words. Open **Font Studio** from the Text section, **Document fonts** or Ctrl+K. Ink searches installed and attached families on this computer. Font Studio sends no text or font names out and downloads nothing.

On a frame with several text sizes, **Pair** treats the largest visible, unlocked text as headings and the rest as body text. With one size, Ink starts on Heading at 20 px or larger and Body below that. You can try either role.

1. To keep the heading, choose **Body**. Ink ranks body fonts against the existing heading. Choose **Heading** to keep the body instead.
2. Search by family name or try a mood such as `classic`, `friendly` or `modern`. **Similar** ranks alternatives by letter width, lowercase height and typeface class. For a missing family, Ink can use its known class and the other role to suggest substitutes.
3. Hover over a match to see it on your selection. Click to keep that preview, or use the arrow keys in the search field. Check the counts below the picture for glyphs Ink cannot draw, text layers with different line breaks and layers that overflow or get clipped.
4. Choose **Apply body**, **Apply heading** or **Apply pair**. Undo reverses the whole change in one step. **Cancel** or Escape leaves the design alone.

Whole-layer changes keep fallback families and spans with their own fonts. Layers whose font comes from a variable or a shared text style stay linked and keep that font. To change just a few words, select them before opening Font Studio. If someone edits the design while you compare, reopen Font Studio to see the current version.

### Downloads for imports

After you open or place a Pen, Figma or SVG design, or paste Figma layers or SVG, Ink looks up its missing fonts in a [list](../crates/ink-pen/src/fonts/catalog.tsv) that ships with it. The list has 295 popular Google Fonts families under the SIL Open Font License or Apache License 2.0. The files for the weights and italics in use are saved in the design, like fonts you add yourself. The import opens at once, and the text changes when the fonts arrive. **Undo** takes them out again.

- **Privacy.** Ink sends ordinary requests for files in the public [google/fonts](https://github.com/google/fonts) repository on GitHub. GitHub can see your IP address and which listed fonts you need. Nothing else about the design is sent. A font that is not in the list is never looked up, so its name stays on your computer.
- **Turn it off.** Press Ctrl K and choose **Turn font downloads for imports on or off**. It starts off if you had turned off **Look for new versions**. Sessions with `INK_DATA_DIR` set and the command-line importer never download fonts.
- **Offline**, the import opens with stand-ins and the missing fonts stay listed under **Document fonts**.
- **Names.** Spans count as well as whole layers. Case, spaces, hyphens and underscores don't matter, so `OpenSans` finds Open Sans, and `Inter Variable` finds Inter. A name with a style, such as `Poppins SemiBold`, gets a file of exactly that style. If the family only comes as a variable font, the layers must also be set to that weight. The font is saved under the name the design uses, so no layer changes. Any other extra word means the font is not in the list.
- **Limits.** One import takes at most 32 files, 32 MB and two minutes. Each file must match the size and SHA-256 in the list.

## Limits

- Spans can't carry links, gradients or variables.
- Pen export keeps the text and reports the settings it drops.
- HTML export keeps spans as live text when every line has the same height. Lists, paragraph spacing and lines of mixed height become outlines.
- Text in a PDF can be selected and searched without the marks of its lists.
- Glyphs that exist only as color or bitmap images, such as some emoji, are not drawn.
- A weight the family lacks uses the nearest face. It is not emboldened.
- While you type on the canvas, the caret can sit slightly off the glyphs where ligatures meet letter spacing, and an input method’s window can open slightly off the caret.
- When two open designs attach different files under one family name, the typing field uses the one loaded last. What the canvas, captures and exports draw is not affected.
- The font's embedding permission is not checked when a file is attached.
