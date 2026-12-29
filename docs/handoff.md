# Ready to build

Select a frame and choose **Ready to build** in the inspector, context menu or command palette. You can read the selection summary and copy it for someone who has no access to the design. Ink sends nothing automatically.

## Freeze a frame

1. Set **Scale** to the number of screenshot pixels per design unit. For a 390-unit frame on a phone that captures 1170 pixels across, enter `3`.
2. Set **Time (ms)** to the moment the app will show. Start with **Tolerance** at `0` for an exact match.
3. If a clock changes between screenshots, enter its rectangle in **Ignore areas**. Use `x, y, width, height` in screenshot pixels from the top left. Separate multiple rectangles with a semicolon. Leave the field empty to compare every pixel.
4. Choose **Mark ready**. Ink saves the reference, comparison settings and frame details locally. **Mark again** lets you change settings and create a new handoff.

Choose a frame under **Ready on this page** to select it on the canvas. The command palette also has **Previous ready frame** and **Next ready frame**. **Unmark** removes a frame from the list and keeps its history. Copies and **Save As** start with their own empty lists.

## Send a handoff

Choose **Export folder…** and select a parent folder. Ink creates a new folder for the handoff. Review the files before sharing them.

- `reference.png` shows the frame at the chosen moment on a white background.
- `handoff.json` records the theme, size, settings, layers, tokens, fonts, export limitations and lint coverage.
- `assets.json` maps embedded artwork to its exported files. Check that you can share the original media, including anything cropped out of view. Font files stay on your computer.

Send the folder to the developer. They can [compare a screenshot without opening the design](screenshots.md#compare-an-exported-handoff) and return the proof folder. It includes the original screenshot, even in areas you ignored.

## Review a proof

Select the original frame, choose **Compare with build** and open `report.json`. Keep the other files beside it. Ink saves the submitted screenshot locally and compares it with its own reference. **View proof** reopens the latest submission for that handoff.

| State | Meaning |
| --- | --- |
| Ready | The current handoff has no proof yet. |
| Differences found | At least one pixel exceeds the tolerance. Choose **Overlay** to see where, then **Show layer** to inspect the nearest layer. |
| Verified | Ink compared at least one pixel and every compared pixel fell within tolerance. This applies only to the submitted image. |
| Design changed | The frame or a dependency changed. Mark it again when the new design is ready. |

An earlier handoff keeps its own proofs. Opening a report from that handoff cannot verify a later one. Live comparisons and older reports remain viewable.
