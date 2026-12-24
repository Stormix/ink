# Find a layer

Find a nested layer by name or ID without opening its parent first.

## Sub-features

- `find-field` reveals a match inside the collapsed Cover.
- `find-select` selects a layer by ID.
- `find-palette` opens layer search from the command palette.
- `find-none` and `find-clear` distinguish an empty result from a cleared filter.

## How to get to it (user POV)

Click the search box in Layers, press Ctrl+F or press Ctrl+K and choose **Find a layer**. Press Enter to select a match. Escape clears the filter.

## Driving it with Rune

Preconditions: Player is open, Layers is visible and Cover is collapsed.

- **Field.** Run `Show-InkStep find-field '[{"t":0.1,"type":"tap","key":"find-layer"},{"t":0.4,"type":"type","text":"Groove 42"}]'`. Look for Groove 42 under Cover and no unrelated Progress row.
- **Shortcut.** Run `Show-InkStep find-select '[{"t":0.1,"type":"key","name":"f","cmd":true},{"t":0.3,"type":"type","text":"groove-41"},{"t":0.9,"type":"key","name":"Enter"}]'`. Require 1 of 1, the selected ellipse and Groove 42 in the inspector.
- **Palette.** Run `Show-InkStep find-palette '[{"t":0.1,"type":"key","name":"k","cmd":true},{"t":0.3,"type":"type","text":"Find a layer","every":0.02},{"t":0.8,"type":"key","name":"Enter"}]'`. The palette closes and `find-layer` has focus.
- **Miss.** Run `Show-InkStep find-none '[{"t":0.1,"type":"key","name":"f","cmd":true},{"t":0.3,"type":"type","text":"zzzz404"}]'`. Require **No layer on this page matches**.
- **Clear.** Run `Show-InkStep find-clear '[{"t":0.1,"type":"key","name":"f","cmd":true},{"t":0.3,"type":"type","text":"zzzz404"},{"t":1,"type":"key","name":"Escape"}]'`. Check that the input is empty, the normal layer list returns and Cover is still selected.

## Gotchas

- IDs start at zero. The visible name Groove 42 corresponds to `groove-41`.
- Text goes to the focused control. Inspect the input’s `focused` and `text` fields if the tree is unfiltered.
