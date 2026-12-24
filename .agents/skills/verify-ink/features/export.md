# PNG and SVG export in the shell

Export a saved single-frame page at double raster scale and as a vector file, then check overwrite protection.

## Sub-features

- `export-board` saves a synthetic frame.
- `export-files` creates PNG and SVG from the reopened page.
- `export-existing` refuses to replace an existing PNG.

## How to get to it (user POV)

In ink-cli, enter `.export` with a PNG or SVG filename. Add `--scale 2` to the PNG command. Omitting layer IDs exports the page.

## Driving it with ink-cli

Preconditions: Board.ink and both output files are absent. Use the proof directory for exports.

- **Create.** Run `Invoke-InkLines export-board @('hero = Insert(ink.page, {kind:"frame",name:"Hero",width:320,height:180,fill:"#101828"})','.tree','.save')`. Check the 320 × 180 Hero frame and save acknowledgement.
- **Export.** Run `Invoke-InkLines export-files @('.tree',('.export "{0}/hero.png" --scale 2' -f $proof),('.export "{0}/hero.svg"' -f $proof))`. The fresh tree must still contain Hero. Require two write confirmations. Open the PNG and check the dark rectangle and 640 × 360 dimensions. Inspect `Get-Content -Raw "$proof/hero.svg"` for the vector bounds and fill.
- **Refuse overwrite.** Record `Get-FileHash "$proof/hero.png" | Out-File "$proof/original.txt"`. Run `try { Invoke-InkLines export-existing @(('.export "{0}/hero.png"' -f $proof)) } catch { $_.Exception.Message }`. Require exit 1, an existing-file error mentioning `--force` and an unchanged hash from `Get-FileHash "$proof/hero.png"`. Keep the source with `Copy-Item -LiteralPath $doc -Destination "$proof/hero.ink"`.

## Gotchas

- The second export attempt deliberately omits the scale. An accidental replacement would change the dimensions.
- A nonzero exit alone does not establish overwrite protection. Check the recorded error and original bytes. Never use `--force` in this recipe.
