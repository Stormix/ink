# Compare with a running app

Ink can draw a layer at one exact moment and compare it with a screenshot of your app, pixel by pixel. Use it to check that a phone, simulator or browser shows the design at the same time in its motion.

Ink does not talk to devices. You take the screenshot and give Ink the file. The comparison runs on your computer and changes nothing in the design.

## Take the screenshot

1. **Hold the app at one moment.** Give its motion a fixed time in milliseconds since it began, such as 1500, and wait until that frame is on screen. A screenshot of motion that is still running shows an unknown time.
2. **Match the size.** Make the frame in Ink as large as the app’s view, in the same units: points on iOS, dp on Android and CSS pixels in a browser.
3. **Save a PNG** straight from the device. Messaging apps often resize or recompress pictures. JPEG and WebP work too, but JPEG changes colors.

Use the same content, theme, fonts and text size in both. Turn off anything that tints the picture itself.

## In Ink

Select the frame and choose **Compare with screenshot** in the inspector, context menu or command palette. Then choose the file.

| Field | Meaning |
| --- | --- |
| Time | Milliseconds since the motion began. It starts at the playhead. Empty shows the frame at rest, which only works when nothing in it moves |
| Scale | Screenshot pixels per unit. Empty fits the width of the screenshot |
| Left, Top | Where the frame starts in a larger screenshot, in its pixels |
| Tolerance | How far a colour channel may be off, from 0 to 255. 0 is exact |

Press Enter or leave a field to compare again. The result also follows edits to the design. **Overlay** puts the differences on the screenshot. **Show layer** goes to the layer that is closest to a difference.

## From the command line

```text
ink-cli Walk.ink -c ".compare phone.png walk-card --at 1500"
ink-cli Walk.ink -c ".compare phone.png walk-card --at 1500 --scale 3 --left 0 --top 177 --ignore 0,0,1179,177 --out proof"
```

For a live comparison, omit `Walk.ink` to use the document open in Ink. `--out` writes `design.png`, `app.png`, `diff.png`, `heatmap.png` and `report.json` to a folder. It keeps existing files unless you add `--force`. Select the same frame in Ink and choose **Compare with build** to open the report.

The command succeeds even when pixels differ. For a script, read `status` in the report (`pass` or `fail`). Version 1 records the resolved theme axes in `theme` and the motion time in `at_ms`. A time of `null` means the frame was at rest.

### Compare an exported handoff

If a designer sent you a [handoff folder](handoff.md), you can compare a build without opening Ink or having the design file. Keep `handoff.json` and `reference.png` together. Match the app’s viewport, theme, scale and motion time to the handoff before taking the screenshot.

```text
ink-cli -c ".compare --handoff handoff phone.png --out proof"
```

The command uses the frozen reference and settings, including tolerance and ignored areas. You can omit `--out proof` to see the result without saving files. To change the settings, ask for a new handoff.

**Check the full screenshot before sharing the proof folder.** The folder also contains `screenshot.bin`, an exact copy of the original file. It includes ignored areas, anything outside the crop and any metadata the device saved.

Open `proof/report.json` with **Compare with build** on the original frame. Ink checks the handoff ID and settings, then compares the submitted screenshot with the locally stored reference. Changing `status` in the report cannot verify an image. **Verified** means at least one pixel was compared and none exceeded the tolerance for the current handoff. It covers only that screenshot. Older reports and live comparisons remain available for review.

## From an agent

An agent with a shell can use `ink-cli`. Otherwise share one folder with the harness by adding `--screenshots DIR` to the `ink-mcp` command. The agent can then name files directly in that folder, and nothing else.

```js
return Call("compare_screenshot", { node_id: "walk-card", file: "phone.png", at_ms: 1500 });
```

`data` takes the file as base64 instead of `file`. `left`, `top`, `scale`, `tolerance`, `background` and `ignore` work as above. The tool compares the live design. This excerpt shows a difference in the Marker layer.

```json
{
  "version": 1, "handoff_id": null, "theme": { "mode": "dark" },
  "matches": false, "at_ms": 1500, "width": 780, "height": 480, "scale": 3,
  "metrics": {
    "compared_pixels": 374400, "ignored_pixels": 0, "different_pixels": 4212,
    "different_percent": 1.125, "inexact_pixels": 4212, "largest": 187, "mean": 0.92, "rms": 9.8
  },
  "regions": [
    { "area": { "x": 348, "y": 312, "width": 108, "height": 72 }, "different_pixels": 4212, "largest": 187, "node_id": "marker", "name": "Marker" }
  ],
  "regions_omitted": 0, "warnings": []
}
```

A workflow that converges:

1. Freeze the app at a time and take the screenshot. Compare with the same `at_ms`.
2. Look at the first regions. Fix the size, position or time before colors.
3. Take a new screenshot after each fix. Repeat at two or three other times, because motion can match at one moment and be wrong at the next.

| Error | What to do |
| --- | --- |
| `time_required` | The layer moves. Pass the time the app was held at |
| `size_mismatch` | `details` has both sizes. Take the screenshot at the size of the layer, or pass `scale`, `left` and `top` |
| `not_allowed` | No folder is shared, or the harness is Ink’s chat, which can’t compare screenshots |

## What stays on your computer

Ink reads the screenshot into memory. It does not add it to the design or upload it. An agent gets numbers, areas and layer names. It gets the pictures only with `pictures: true`, which sends them to its model. Files you write with `--out` stay until you delete them.

## How pixels are compared

- **Nothing is resized, moved or blurred to fit.** A size that is off by one pixel is refused with both sizes.
- **The same input gives the same result.** The time, scale and background are fixed, there is no pointer, and each pixel is compared once.
- A pixel is different when its red, green or blue is further off than the tolerance. `inexact_pixels` counts every difference, also within the tolerance.
- `mean` and `rms` are over all channels of the compared pixels, from 0 to 255. `largest` is the worst channel.
- Differences near each other become one region. Up to 20 are listed, the ones with the most pixels first. The layer is the one whose painted area is most like the region, so treat it as a hint.
- In the heatmap, amber is a small difference and red a large one. Blue is within the tolerance and gray was ignored.
- Clear areas of both pictures are on white, or on `background`.
- The comparison is in sRGB, or in Display P3 when the design uses it. A Display P3 screenshot of an sRGB design is converted, which can move a channel by 1.

A screenshot can have 32 million pixels, 16,384 on a side and 24 MiB. Saved previews and pictures returned to agents can have up to 16,777,216 pixels each.

## Expect some differences

Ink and a phone draw text, curves, shadows and blurs with different code, so edges rarely match exactly. Start with tolerance 0 to see everything. Raise it to separate rounding from real drift, and say which value you used.

- Layers are drawn alone. What is behind the frame in the app is not in the design picture, so give it an opaque fill or set `background`.
- Video fills show their still picture, not the frame at that time.
- The status bar, home indicator, keyboard and rounded screen corners belong to the phone. Leave them out with `ignore` or **Ignore areas** in **Ready to build**. Ink counts ignored pixels separately.
- HEIC and HDR screenshots are not read. Save a PNG in standard range.
- A color profile other than sRGB or Display P3 counts as sRGB, with a warning.

## For contributors

[`screenshot.rs` in ink-scene](../crates/ink-scene/src/screenshot.rs) draws and compares. [`compare.rs` in ink-agent](../crates/ink-agent/src/compare.rs) is the tool, and [`compare.rs` in ink-cli](../crates/ink-cli/src/compare.rs) writes the folder. The dialog is [`compare/screenshot.rs`](../crates/ink-desktop/src/compare/screenshot.rs) and its design is [Compare with screenshot.ink](../design/Compare%20with%20screenshot.ink). The `screenshots` tests are in [Tear](../tools/tear/tests/screenshots.rs).
