# Keyboard nudging

Move a selected layer precisely with arrow keys while the canvas has focus.

## Sub-features

- `nudge-right` moves the selection by the small increment.
- `nudge-down` uses the large increment and leaves the horizontal position unchanged.

## How to get to it (user POV)

In Player, select Cover in Layers. Press Right for a small move or Shift+Down for a large move. The demo already selects Cover.

## Driving it with Rune

Preconditions: Doctor shows Cover at X 26, Y 63 with the default nudge distances and no field focused.

- **Right.** Run `Show-InkStep nudge-right '[{"t":0.2,"type":"key","name":"Right"}]'`. The selected artwork moves one unit right. Layout reads X 27, Y 63.
- **Shift+Down.** Run `Show-InkStep nudge-down '[{"t":0.2,"type":"key","name":"Down","shift":true}]'`. The artwork moves ten units down from the original position. Layout reads X 26, Y 73.
- **Proof.** Open both PNGs and compare the artwork and selection handles with `ready.png`. Look for the unsaved dot on the Player tab and the **Move** notification with **Undo**. Read the paired trees with the following command. Require settled frames and the same selected name in both.

```powershell
Get-ChildItem "$proof/nudge-*.tree.json" | ForEach-Object {
    $_.Name
    $state = Get-Content -Raw $_.FullName | ConvertFrom-Json -AsHashtable
    $state.settle
    $state.elements | Where-Object { $_.key -in 'field/name','field/x','field/y' } | Select-Object key,text
}
```

## Gotchas

- The second capture starts from the original demo. X should be 26 again.
- Distances are document units. The canvas zoom may be below 100%.
- Arrow keys can move a caret or reorder children of an auto-layout container. Keep the original free-positioned Cover selected. The demo has no save destination.
