# Find a layer

Find a nested layer by name or ID without opening its parent first.

## Sub-features

- `find-field` and `find-retry` reveal a match inside the collapsed Cover.
- `find-design` jumps to a matching layer directly from the command palette.
- `find-select` selects a layer by ID.
- `find-palette` opens layer search from the command palette.
- `find-none` and `find-clear` distinguish an empty result from a cleared filter.

## How to get to it (user POV)

Click the magnifier beside Layers, press Ctrl+F or press Ctrl+K and choose **Find a layer**. Press Enter to select a match. Escape clears the filter and returns focus to the magnifier. To search all pages, type a layer name directly in the command palette.

## Driving it with Rune

Run [the steps](find-layer.steps).

```powershell
.\tools\dev\verify.ps1 -Steps .agents/skills/verify-ink/features/find-layer.steps
```

Preconditions: Player is open, Layers is visible and Cover is collapsed.

- **Field.** `find-field` captures it. Look for Groove 42 under Cover and no unrelated Progress row.
- **Shortcut.** `find-select` captures it. Require 1 of 1, the selected ellipse and Groove 42 in the inspector.
- **Palette.** `find-palette` captures it. The palette closes and `find-layer` has focus.
- **Miss.** `find-none` shows “Nothing called “zzzz404”” and **Clear search**. In `find-retry`, check that typing after clearing the search finds Groove 42.
- **Clear.** In `find-clear`, check that the magnifier has focus, the normal layer list returns and Cover is still selected.
- **Design.** In `find-design`, check that the palette closes and Groove 42 is selected.

## Gotchas

- IDs start at zero. The visible name Groove 42 corresponds to `groove-41`.
- Text goes to the focused control. Inspect the input’s `focused` and `text` fields if the tree is unfiltered.
