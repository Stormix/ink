# Bar chart preset in the shell

Preview a chart without committing changes, then add five labelled bars as one undoable edit and reopen the saved design.

## Sub-features

- `chart-inputs` discovers the preset and its inputs.
- `chart-preview` runs without changing the document.
- `chart-edit` commits the chart, undoes and redoes it, then saves.
- `chart-reopen` checks persistence.

## How to get to it (user POV)

Open a blank file with ink-cli. Choose `bar-chart` from `.presets` and run it using `.run`. Add `--dry` to preview.

## Driving it with ink-cli

Preconditions: The private Board.ink is absent and the worker is beside the CLI.

- **Discover.** Run `Invoke-InkLines chart-inputs @('.presets','.inputs bar-chart','.save')`. Look for the values and color inputs. Record the saved baseline with `Get-FileHash $doc | Out-File "$proof/before.txt"`.
- **Preview.** Run `Invoke-InkLines chart-preview @('.tree','.run bar-chart color=#2A9D8F --dry','.tree','.changes')`. Require proposed edits, the same empty tree before and after, and no committed change. Run `Get-FileHash $doc | Out-File "$proof/after.txt"` and check both hashes match.
- **Edit.** Run `Invoke-InkLines chart-edit @('.run bar-chart color=#2A9D8F','.tree','.undo','.tree','.redo','.tree','.changes','.save')`. Mon through Fri appear together, disappear together and return. Look for the save acknowledgement.
- **Reopen.** Run `Invoke-InkLines chart-reopen @('.tree',('.export "{0}/chart.png"' -f $proof))` and `Copy-Item -LiteralPath $doc -Destination "$proof/chart.ink"`. Verify five labelled groups and open the PNG. Thursday is tallest at 24 and Wednesday shortest at 9.

## Gotchas

- A file hash alone cannot detect an unsaved preview mutation. Compare the trees inside the preview session.
- A new process loses undo history. Keep the edit and both history commands together.
