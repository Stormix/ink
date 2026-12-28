# PNG and SVG export in the shell

Export a saved single-frame page at double raster scale and as a vector file, then check overwrite protection.

## Sub-features

- `export-board` saves a synthetic frame.
- `export-files` creates PNG and SVG from the reopened page.
- `export-existing` refuses to replace an existing PNG.

## How to get to it (user POV)

In ink-cli, enter `.export` with a PNG or SVG filename. Add `--scale 2` to the PNG command. Omitting layer IDs exports the page.

## Driving it with ink-cli

Run [the steps](export.steps).

```powershell
.\tools\dev\verify.ps1 -Steps .agents/skills/verify-ink/features/export.steps
```

Preconditions: Board.ink and both output files are absent.

- **Create.** In `export-board`, check the 320 × 180 Hero frame and save acknowledgement.
- **Export.** In `export-files`, the fresh tree must still contain Hero. Require two write confirmations. Open `hero.png` and check the dark rectangle and 640 × 360 dimensions. Inspect `hero.svg` for the vector bounds and fill.
- **Refuse overwrite.** `export-existing` expects a nonzero exit. Require an existing-file error mentioning `--force`, and the same hash in `original.txt` and `kept.txt`. `hero.ink` keeps the source.

## Gotchas

- The second export attempt deliberately omits the scale. An accidental replacement would change the dimensions.
- A nonzero exit alone does not establish overwrite protection. Check the recorded error and original bytes. Never use `--force` in this recipe.
