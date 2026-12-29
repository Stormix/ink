# Design Ink in Ink

Use this workflow for the desktop editor. A plan describes the work. The editable frame specifies what to build.

Open [Ink UI.ink](Ink%20UI.ink). **Foundations** shows Ink Dark, Ink Light, Blume Soft, Ink Classic, type, icons and metrics. **Controls** contains reusable masters and variants. **Workflows** shows compositions and a playable preferences example. [components.json](components.json) maps each master to its page, board, Rune builder, properties, state and capture key where available.

[Native states.ink](Native%20states.ink) shows each mapped example with the content, surrounding paint and dimensions of its desktop replay. It keeps the original library examples intact. Look for `dark-<master>` on **Ink Dark** (`page-1`) or `light-<master>` on **Ink Light** (`light`). For example, `dark-button-disabled` shows Create component with Cover locked. Use the linked library for reusable parts and the matching state for visual review.

## Commands

Run [design.ps1](../design.ps1) from the checkout in PowerShell 7.4+ on Windows. The launcher selects the current build. It needs [Blood](../tools/inkdev/README.md#set-up).

| Command | Result |
| --- | --- |
| `.\design.ps1 link 'design/My feature.ink'` | Create or refresh a feature file with relative links to Ink UI. Use `ui.layers-panel` for the Layers master and `ui/editor/color/bg_base` for a semantic fill. |
| `.\design.ps1 prepare layers` | Export both frames and expanded trees of the left panel from [Chat sidebar.ink](Chat%20sidebar.ink). Open the images before coding. |
| `.\design.ps1 compare layers` | Verify the prepared reference and compare it with native captures. Open a frame’s **Compare with build** action and choose its `report.json`. |
| `.\design.ps1 catalog -Scope Full` | Replay every mapped state at 1× in light and dark. Open `catalog/coverage.json` and the individual frame reports. |
| `.\design.ps1 edit` | Open the library with token sync on manual Save in a private Ink process. |
| `.\design.ps1 sync` | Merge edits between the closed library and the theme inputs. |
| `.\design.ps1 check` | Check token drift and component mappings without writing the design. |

For the [drawing toolbar](Drawing%20tools.ink), use `prepare tools` and `compare tools`. The [target definitions](targets/) show panels and a full viewport. Keep each run’s light and dark reports, screenshots, trees and raw differences in the printed local proof folder.

For a standalone panel like [Design checks](targets/lint.json), set `frameOrigin` to the expected top-left corner of the frame in viewport pixels. It defaults to `[0, 0]`. The comparison checks the panel and its controls at that fixed position in both themes.

## Before coding

1. **Find the target.** Start with the file and frame the user or designer named. For a new surface, look through the tracked designs here for related work. Check which frames are alternatives. When taking over, reopen the chosen frame yourself.
2. **Design the change.** Use [Ink's design guide](../skills/ink-design/SKILL.md) in a [private dev session](../docs/agents.md#private-dev-windows) or use `ink-cli` on a dedicated file. Save new work under `design/` in a feature file with synthetic content. Give parallel tasks separate files or reserve separate frames. Keep existing concepts and user projects intact.
3. **Reuse controls.** Link Ink UI and choose [components, variables and styles](../skills/ink-design/references/components.md) by role. For missing parts, check [Ink's theme](../crates/ink-desktop/src/theme.rs) and [shared controls](../crates/ink-desktop/src/widgets.rs). Build editable layers with bindings. Show the affected states, including narrow layouts where relevant. Wire a [prototype](../skills/ink-design/references/prototypes.md) for changes to a flow.
4. **Read and look.** Follow [Ink's handoff guide](../skills/ink-handoff/SKILL.md). Inspect expanded instances, bindings, layout and type. Render the target, open the image and fix layout issues. Keep the file, page ID, frame ID, revision, theme, dimensions and state with the task. Pass them to every implementer. If the requested frame is unavailable, report the gap before guessing at the UI.

Use the existing target directly for a fix that restores its appearance. A copy edit or behavior fix with unchanged layout needs no new frame. Honor any explicit request to design in Ink or wait for feedback.

For a new comparison, follow [pixel-diff](../.agents/skills/pixel-diff/SKILL.md) and add a [target](targets/layers.json). Earlier studies such as [Ink pages](Ink%20pages.ink) predate the library. Reconcile outdated states with the requested design when touching those surfaces.

## During implementation

Keep the reference open. Map the inspected roles to Rune Kit and Ink controls. Whenever a detail is unclear, inspect that layer again. If the design changes, check the affected nodes and recapture them. Keep intentional design changes separate from implementation fixes. Never redraw a target just to make a comparison pass.

## Before handoff

Use [verify-ink](../.agents/skills/verify-ink/SKILL.md) with the same synthetic content, selection, scroll position, window size, theme and scale. Export the enclosing design frame at the capture scale. Compare the whole layout first, then each affected panel against the Rune tree and screenshot. Check bounds, gaps, type, color, radii and one-pixel strokes in both themes. Try keyboard focus, resizing and the changed interaction in the editor.

Fix mismatches and recheck the affected areas. Include the frame reference, paths to the design render and app captures, and any remaining difference with its cause. Mark missing comparisons as unverified. Keep captures in the run's local proof directory.

## Review the native catalog

The [replays](../tools/inkdev/design/replays.blood) use disposable documents, two local participants, a 1280 × 820 window and a taller 1280 × 1760 window for replies. Each `catalog/<mode>/<master>/` contains the frame export, app crop, raw differences, overlay and `report.json`. Open the report from **Compare with build** on that exact frame. The parent proof folder contains the full screenshots, Rune trees and build identity.

If the crops differ in size, inspect the originals in `frame.png` and `native.png`. For the overlay, Ink adds transparent space to the right or bottom of `design.png` and `app.png` as needed. Missing pixels count as differences and the size check still fails.

A catalog pass means the native bounds and signed per-pixel differences match the [reviewed measurements](catalog-review.json), or the images match exactly at the reviewed bounds. Ink exports and Rune can render identical type settings with visibly different weight, especially in dark mode. Fractional origins, curves, shadows, gradients and translucent fills also leave differences. The review records a SHA-256 digest of the signed RGB differences at every pixel. No pixel is masked. A renderer or font change can require inspection even with unchanged UI code.

When a case fails, inspect the specific frame, full native capture, state and raw differences. Fix drift in the implementation. For an intentional change, edit the reference in Ink first, follow the feature comparison workflow and explain any remaining difference. Only then copy the reviewed `rect` and affected theme’s `deltaSha256` from that frame’s report into its record. Never bulk-accept a run. Refresh the link after changing Ink UI with `.\design.ps1 link 'design/Native states.ink'` on a closed file.

## Spacing, corners and sizes

Distances and control heights are in [space.rs](../crates/ink-desktop/src/theme/space.rs). **Spacing and corners** in Ink UI shows them. Bind frames to `ink/space` and `ink/size`.

- Text in a panel or dialog starts `EDGE` from its edge. A row starts `ROW` from the edge and pads by `ROW`, so its label is on the same line as the headings.
- Give buttons a `ControlSize` and let the kit set their height, padding and corner. In a panel use `Large`, which is as tall as a field.
- Keep surfaces and controls square. Draw canvas marks with a contrasting outer edge. These settings apply to the editor only.
- A filled tab or row is the current one. Borders separate surfaces and sections.
- Use Geist for interface text and Geist Mono for measurements and code. Ink bundles both families and keeps Inter as a fallback. Use `title` for a dialog, drawer or section, `reading` for sentences and `display` for the name of a screen.
- Draw icons with [icons::icon](../crates/ink-desktop/src/icons.rs), which keeps their lines equally thick. Use 12 for arrows, 20 for the toolbar and large rows, and 16 elsewhere. Give each meaning its own picture. Out goes up and in comes down.

## Change the theme

Use one writer for the shared library. In the opt-in editor, open **Manage variables**. For example, select the dark cell of `editor/color/bg_accent` to jump to `input/standard/dark/action`. Edit the input’s single value and save. Only the exact library configured by `INK_UI_SYNC_DIR` can write the token file. Regular projects and linked feature copies stay independent.

For code edits, change an authored `$value` in [ink-ui.tokens.json](ink-ui.tokens.json) and run `sync`. Rust reads those inputs at build time. Rebuild to see changes in the running editor. The same [resolver](../crates/ink-desktop/src/theme/export.rs) calculates editor, menu, tab and canvas values after Rune Kit transforms. Bind semantic roles in designs. Computed values are read-only during sync. Inputs support opaque sRGB, px, unitless numbers and compatible aliases.

Keep the library, token source and [last synced values](ink-ui.sync.json) together. Disjoint edits merge. On a conflict, use `edit` and Save to review the previous, Ink and code values. **Later** keeps both edits pending. Retry interrupted sync after saving and closing the library. Do not delete the baseline. Refresh affected feature files with `link` and use library review if overrides conflict. Preserve master IDs and update the [component map](components.json) when editing shared controls. The [board tools](../tools/inkdev/boards/README.md) create separate studies only.

## Brand artwork

[brand.rs](../crates/ink-desktop/src/brand.rs) draws the mark, the illustrations, the splash and About. The artwork is in `crates/ink-desktop/assets/brand` and is drawn for dark surfaces. `on_surface` maps the artwork to each theme. An agent’s mark uses both session colours, bound to `ink/presence/N` and `ink/presence_end/N` for the same slot. Headlines in the brand's own voice use Familjen Grotesk Bold, under the SIL Open Font License beside it in `assets/fonts`. Everything else stays in the interface type. `build.rs` puts `ink.ico` and the version in the Windows executable.
