---
name: pixel-diff
description: Design and verify Ink’s desktop UI. Use before implementing a visible change, after an Ink handoff, or when comparing an editable .ink frame with the native Rune editor in both themes.
---

# Compare Ink with the build

## Prepare before coding

Read the [desktop workflow](../../../design/README.md). Find the exact file, page, frame and state. Reopen the reference yourself after a handoff. Reuse linked instances from [Ink UI](../../../design/Ink%20UI.ink) and check their native builders in [components.json](../../../design/components.json).

For an existing control, look up its light and dark frames in [Native states](../../../design/Native%20states.ink) using the master ID. Keep the requested feature frame as the reference for the overall layout.

On Windows with PowerShell 7.4+, [Blood](../../../tools/inkdev/README.md#set-up) and the desktop toolchain, run `.\design.ps1 prepare layers` for the [Layers target](../../../design/targets/layers.json). Substitute the current target name. **Open both PNGs and inspect both JSON trees** before editing UI code. Record frame IDs, resolution, revision, surface bounds, content, fonts and bindings. Keep the references open. If a target is missing, add one as described below or capture the exact frame manually for an unsupported flow.

## Compare after coding

1. Run `.\design.ps1 compare layers`. The two commands share a local reference by thread. Supply the same `-Session name` to both outside T3 or Codex. Use `-Scope Full` for an optimized or voice build.
2. Open the full app screenshots, both crops, `diff.png` and `report.json` in the printed proof folder. Inspect errors and [Doctor](../verify-ink/SKILL.md#doctor) warnings. In Ink, select the matching frame, choose **Compare with build** and open its report. Toggle the overlay and use **Show layer** on a difference.
3. Check every unexplained region, including single-pixel lines and small color shifts. Raw counts include rasterization differences. The comparator checks matched text and icon runs, bounds, style and paint before allowing local rasterization differences. Inspect these too, especially glyph shape, clipping and weight. Try keyboard focus, resizing and the actual interaction with [verify-ink](../verify-ink/SKILL.md).
4. Fix implementation drift. If the agreed design changed, inspect the change and prepare again. Never replace the reference with an app capture, lower sensitivity or widen an exception to make a run pass. Report the exact target, revision, build, both report paths and any remaining or unverified differences.

For changes to shared controls, also run `.\design.ps1 catalog -Scope Full`. Follow [catalog review](../../../design/README.md#review-the-native-catalog) for any changed states. A matching fingerprint preserves previously reviewed rendering differences. Report those separately from exact pixel matches.

## Add a target

Copy [layers.json](../../../design/targets/layers.json) to `design/targets/<name>.json`. Use a feature file linked to Ink UI. Each enclosing frame sets its own mode and uses the same coordinate origin as the viewport. The panel can be the frame itself or an instance on whole pixels within it. Supply the actual Rune root key, state and complete input event array for each theme. The default capture is the Player demo at 1× and 1.5 seconds.

Map stable Ink layer IDs to Rune keys inside the panel. If the light and dark frames have different IDs, put `anchors` in each mode. Use a parent key plus a child path for repeated rows. List composite icon groups under `glyphGroups`. Check the first capture against the selected state by eye. For flows requiring native dialogs, agents or different content, inspect and export the enclosing frame with [ink-handoff](../../../skills/ink-handoff/SKILL.md), reproduce the same state in a disposable session and document the manual comparison. Report missing evidence explicitly.
