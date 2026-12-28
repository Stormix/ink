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

Run [the steps](bar-chart.steps).

```powershell
.\tools\dev\verify.ps1 -Steps .agents/skills/verify-ink/features/bar-chart.steps
```

Preconditions: The private Board.ink is absent and the worker is beside the CLI.

- **Discover.** `chart-inputs` lists the values and color inputs. `before.txt` has the saved baseline's hash.
- **Preview.** In `chart-preview`, require proposed edits, the same empty tree before and after, and no committed change. The hash in `after.txt` must match `before.txt`.
- **Edit.** In `chart-edit`, Mon through Fri appear together, disappear together and return. Look for the save acknowledgement.
- **Reopen.** In `chart-reopen`, verify five labelled groups and open `chart.png`. Thursday is tallest at 24 and Wednesday shortest at 9. `chart.ink` keeps the design.

## Gotchas

- A file hash alone cannot detect an unsaved preview mutation. Compare the trees inside the preview session.
- A new process loses undo history. Keep the edit and both history commands together.
