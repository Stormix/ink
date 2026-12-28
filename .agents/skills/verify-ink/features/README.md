# Ink verification map

Read [Launch and Doctor](../SKILL.md) before choosing a recipe. This index tracks user paths, not past results.

## Baseline preconditions

- Use the isolated Windows build and empty data folders from Launch. Keep a distinct run ID per verification. Never open a user project.
- Desktop recipes use the in-memory Player demo. Require the selected Cover and both panels visible in `ready.png`.
- Run each recipe’s `.steps` file on its own with `.\tools\dev\verify.ps1 -Steps FILE`. CLI recipes start without a board. Each file session owns a private pipe and releases the file on exit.

## Driving conventions

Use every listed entry point for the chosen feature. Keep the name of each step as its artifact prefix. Desktop calls replay from the beginning. CLI calls retain only saved content between invocations. Use a new tag for a retry.

## Proof and skip reporting

Report the feature ID, entry point, observed values and evidence path. A missing precondition fails that journey. Record the attempted command and reason under Gotchas if the seed lacks required state. Report unrun paths explicitly. A shell export proves the shell path only.

## Features

- [Compare with build](../../pixel-diff/SKILL.md) checks a prepared Ink frame against the native layout and pixels in both themes.

- [Keyboard nudging](nudge.md) moves the selected layer by one or ten units.
- [Find a layer](find-layer.md) searches through a collapsed group, selects a result and clears the query.
- [Bar chart preset](bar-chart.md) previews, generates, undoes, redoes and saves a chart in the shell.
- [PNG and SVG export](export.md) renders a saved board and protects an existing output.
- [Chat and canvas drafts](chat.md) checks its place in the left panel and above the toolbar, conversation tabs, canvas comments, model choices, inline tools, team progress and independent decisions on two previews.
- [Live preview of a streamed program](live-preview.md) shows a design while the agent writes it, and leaves nothing after a failure or a clashing edit.

Keep each feature’s four headings and pair each action with its observable result when changing a recipe.
