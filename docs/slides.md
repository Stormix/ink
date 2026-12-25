# Slides

Any frame can be a slide. The deck is part of the document, so its order is saved, undone and shared with agents like any other edit.

## The deck

`Document.slides` lists frame IDs in order. Frames can come from any page. While the list is empty, every frame at the top level of a page is a slide, in page order and then layer order.

Reordering, adding or removing a slide writes the whole list with one `set_document` command:

```json
{ "op": "set_document", "patch": { "slides": ["intro", "pricing", "thanks"] } }
```

After that, new frames don't join the deck by themselves. Select them on the canvas and choose **Add 1 frame**, or choose **Use every frame** to go back to the automatic order.

Hidden frames keep their place in the list but are left out of the show and the PDF.

## The slide list

| Action | How |
| --- | --- |
| Go to a slide's frame, on any page | Click |
| Pick several | Ctrl click, Shift click, Ctrl A |
| Reorder | Drag, or Alt ↑ and Alt ↓ |
| Remove from the deck, keeping the frame | Delete |
| Present from a slide | Double-click, or Enter |

## Presenting

F5 presents from the first slide. Shift F5 starts from the picked slide, or from the one that holds the canvas selection. Edits made by agents show up while you present.

| Key | Action |
| --- | --- |
| → ↓ Page Down Space Enter N, or click | Next slide |
| ← ↑ Page Up Shift Space Backspace P, or right-click | Previous slide |
| Home, End | First or last slide |
| A number, then Enter | Go to that slide |
| Z | Switch between fit and actual size |
| Ctrl 1, Ctrl 0 | Fit, actual size |
| Esc, F5 | End the show |

Actual size shows one document unit per point, the same as 100% on the canvas. When a slide is larger than the screen, drag it, scroll, or use ↑ and ↓ to move around. Move the pointer to see the controls.

## PDF

**Export PDF** writes the whole deck. With slides picked, the export button above the list writes only those. Pages are always in deck order.

- Each page has the size of its frame, at 96 units to the inch. Content outside the frame is cut off.
- Shapes, gradients and glyphs stay vectors. Text is drawn as outlines, so it looks the same everywhere.
- Text can be selected, copied and searched. The PDF holds an invisible copy of it over the outlines, with the parts of its fonts that it uses. Text comes in layer order, back to front.
- Text stays an outline only when its font's license forbids embedding, or when the font is a color font or can't be embedded. Emoji, characters missing from the font and blurred text can't be selected either. The export message says which.
- Hidden layers and text entirely outside the clipping bounds are omitted. Text behind other layers and near rounded or rotated clip edges can still be searchable. Remove private text before sharing.
- Shadows, blurs and other effects PDF can't express become images. The export message says which.
- Frames without a fill are on white, in the show and in the PDF.
- The PDF outline lists the slides by name.
- Exporting never replaces an existing file.
