# Testing Ink with Tear

Use Tear to check native editing behavior. A model generates sequences of actions against real Ink code. A property generates inputs for a rule that should hold for each input. Keep [Rune replay and direct app checks](../.agents/skills/verify-ink/SKILL.md) for what users see.

## Run the suite

From the checkout, with stable Rust, [Blood](../tools/inkdev/README.md#set-up), PowerShell 7.3 or newer and `tar` on Windows x64 or Apple Silicon macOS, run

```powershell
pwsh -File tools/tear/run.ps1
```

The [runner](../tools/inkdev/tear.blood) downloads [Tear v0.4.0](https://github.com/anomalyco/tear/releases/tag/v0.4.0), verifies the published SHA-256 and uses the [standalone lockfile](../tools/tear/Cargo.lock). It keeps the CLI, build output and model reports under `.ink-local/`. No global install or running editor is needed. The default seed is 42, with 100 trials per model, up to 32 actions each and 100 generated cases per property. The full suite gives `ink-recovery` a third of the trials and `ink-mcp` a tenth, because they start processes and wait for disk writes.

On local Windows checkouts, `.\dev.ps1 -Status` shows which worktree is building or testing. Tear shares the compiler with the launcher and releases it before running the standalone models. Runs in the same checkout take turns writing reports. An overlapping request can reuse a successful run only when its model, property, seed, runs, steps and source inputs match. A later request always runs again. Replays, planted bugs and CI runs never reuse a result.

| Target | What it checks |
| --- | --- |
| [ink-edits](../tools/tear/src/pages.rs) | Two agents rename pages, retry lost replies and target edits for undo or redo. Receipts, live state and history must agree with the sequence. |
| [ink-fields](../tools/tear/src/fields.rs) | Concurrent readers change X, Y or both on one layer. Independent stale writes must merge. Conflicting batches and changed payloads under an existing request ID must leave no effects. |
| [ink-layers](../tools/tear/src/layers.rs) | Create, reorder, reparent and delete nested frames. Check exact sibling order, subtree restoration, undo, redo and rollback when a move would form a cycle. |
| [ink-components](../tools/tear/src/components.rs) | Change a master’s child width, override or reset one instance, detach it and try deleting a master still in use. Check both expanded instances. |
| [ink-prototypes](../tools/tear/src/prototypes.rs) | Two agents link, copy, delete and restore screens while someone plays them. Copies must link to each other, a rival edit to the same click must conflict, instances must follow their component, and the player must agree with a list of visited screens. |
| [ink-owner](../tools/tear/src/owner.rs) | Two subscribers see exactly one event per commit. Compare live and saved documents through retries, failed edits, saves, reopen and outside writes in a private temporary directory. A second outside change invalidates prior overwrite approval. |
| [ink-recovery](../tools/tear/src/recovery.rs) | A helper process edits a board and is killed after its autosave or recovery copy reaches disk. Restore, discard and reopen must keep the edits when the original is unchanged, changed, moved or open elsewhere, and when undo history was not written. |
| [ink-mcp](../tools/tear/src/mcp.rs) | Check document isolation, concurrent writes, retries and permissions through real stdio bridges. A reviewer sees the chat preview while an external client edits the live design. Approval and targeted undo preserve unrelated edits. Stale, duplicate, declined, replaced or revoked approvals cannot write. A draft can add shared variables with its frame but never change existing ones, and undo removes both together. A chat that can edit commits at once, undoes its own work and loses access when it stops. A new top-level frame needs a direction, which is pinned to the frame at once or on approval, can be followed by later frames and stops counting when its frame is gone. |
| [team](../tools/tear/tests/team.rs) | Check plan parsing, approval, concurrent starts, dependencies and cancellation without launching providers. Retrying a failed or stopped task preserves completed results. Changed providers or access require fresh approval. |
| [figma_sync](../tools/tear/tests/figma_sync.rs) | Layers from the Figma plugin land where Figma had them, with the same IDs every time. Wrapping rows, grids, size limits, styled words and nested lists are kept. |
| [fonts](../tools/tear/tests/fonts.rs) | Imported text requests only missing families in the font catalog and retains embedded fonts. |
| [images](../tools/tear/tests/images.rs) | A pasted image of any size reaches the provider within its limits, with its shape kept. A tall one arrives in parts that cover all of it in order. Text copied from a document stays text even when a picture of it is on the clipboard too, while copied images and files attach. No two images in a conversation share a name. |
| [image_export](../tools/tear/tests/image_export.rs) | Compare measured bytes with saved images. Check thumbnail limits, stale previews, cancellation during each export step and files created by another app during a save. |
| [selection](../tools/tear/tests/selection.rs) | A canvas selection left out of a message stays out until something else is selected, and then goes along again. The agent gets every name as data, and the number of layers that a long selection leaves unnamed. |
| [sources](../tools/tear/tests/sources.rs) | A text file attached to a message reaches the agent as it was written, without embedded fonts and images. Binary files are refused. Nothing in a file can end its block and pass for the message around it. |
| [links](../tools/tear/tests/links.rs) | Web addresses in a message are found whole, without the punctuation around them. Only an address pasted by itself opens. What someone types in the browser leads to a website or a search, never to a file, a script or the local network. |
| [browser_life](../tools/tear/tests/browser_life.rs) | A page on the canvas that someone uses always runs. Pages rest one step at a time and fit the memory that is free. What someone typed is never unloaded, and only its user loads a page again. |
| [browser_page](../tools/tear/tests/browser_page.rs) | Back goes through every earlier address of a page in turn, however often the page was unloaded on the way. The list of earlier addresses stays short and never leads to the address on screen. Recent sites keep nothing that follows a `?` or a `#`, and a page is never narrower or wider than a browser can draw. |
| [place](../tools/tear/tests/place.rs) | Checks exact rectangles from `design/Ink window layouts.ink` and generates window sizes from 760 × 480 up. Covers docked and hidden panels, browser, caption buttons, floating bars, tool overflow, chat, timeline and canvas insets. |
| [live_preview](../tools/tear/tests/live_preview.rs) | A program that stops anywhere shows its complete statements and the complete items of an open list, never less than a shorter text and nothing from a tool call on. The arguments of a tool call read the same before all of them have arrived. |
| [models](../tools/tear/tests/models.rs) | A damaged 3D model is refused or read, and never crashes Ink. Views of one model keep a camera and light of their own through edits, undo and saving. A new file from Blender reaches every linked view in one undo step and no unlinked copy. A model redraws when a layer on it changes and not when that layer moves, and one that would hold itself never hangs. Motion plays clips and moves the camera without changing how the layer rests. |
| [large_files](../tools/tear/tests/large_files.rs) | Incremental edits and undo match full validation and layout. [Layer selection](../tools/tear/tests/large_files/changes.rs) checks that selecting all layers matches the whole edit or task. Undoing a subset restores the exact design, including edits made in the meantime. |
| [script_worker](../tools/tear/tests/script_worker.rs) | Direct layer reads in the script worker match expanded content. A donut chart draws one slice for each value above zero and refuses values it can't show. |
| [glass_light](../tools/tear/tests/glass_light.rs) | Glass colour separation and light spread across layers and tiles. |
| [shader_authoring](../tools/tear/tests/shader_authoring.rs) | Shader drafts from instructions and images, including validation and diagnostics. |
| [shader_variables](../tools/tear/tests/shader_variables.rs) | Shader settings resolve through variable and theme changes. |
| [gradients](../tools/tear/tests/gradients.rs) | Perceptual colour interpolation, dither, repeat, diamond and free-point fills. |
| [masks](../tools/tear/tests/masks.rs) | Shape, alpha and brightness masking across paint, hit testing and export. |
| [motion_properties](../tools/tear/tests/motion_properties.rs) | Property tracks and interpolation for animated appearance settings. |
| [patterns](../tools/tear/tests/patterns.rs) | Live tiles, offsets, clipping and cyclic references. |
| [stroke_shapes](../tools/tear/tests/stroke_shapes.rs) | Stroke widths, brush geometry, arrows and wiggle. |
| [shader_tiles](../tools/tear/tests/shader_tiles.rs) | Shader sampling across tile boundaries, linked fragment coordinates and alpha, and replacement of named image inputs. |
| [reactions](../tools/tear/tests/reactions.rs) | Triggers, finger-driven motion, snap points and playback of recorded drags. |
| [film](../tools/tear/tests/film.rs) | Motion exports to MP4, WebM, GIF and Lottie. |
| [timeline](../tools/tear/tests/timeline.rs) | Keyframe editing, automatic recording and curve adjustments. |
| [screenshots](../tools/tear/tests/screenshots.rs) | Compare a screenshot with a frame of the design at a specified time. |
| [effect_recipes](../tools/tear/tests/effect_recipes.rs) | Reuse fills, shader settings and motion across layers and resolve conflicts. |
| [screen_light](../tools/tear/tests/screen_light.rs) | Shadows, bevels and glass follow the same light when their layers turn. |
| [shader_costs](../tools/tear/tests/shader_costs.rs) | Estimate and measure shader work at full and reduced detail. |
| [shader_proof](../tools/tear/tests/shader_proof.rs) | Compare a proposed edit with its draft on the target layer across multiple frames. |
| [motion_styles](../tools/tear/tests/motion_styles.rs) | Shared animation edits, detaching and reduced motion variants. |
| [motion_checks](../tools/tear/tests/motion_checks.rs) | Contrast, flashes and sustained motion across sampled frames. |
| [path_motion](../tools/tear/tests/path_motion.rs) | Path morphing, stroke trim, motion along paths and perspective tilt. |
| [effect_code](../tools/tear/tests/effect_code.rs) | Generate web, React Native, iOS and Android code and explain unsupported shader inputs. |
| [texture](../tools/tear/tests/texture.rs) | Seeded noise and rough edges follow the layer at different positions and zoom levels. |
| [glow_edges](../tools/tear/tests/glow_edges.rs) | Glows, bevel and one-sided soft edges respect masks, opacity and layer bounds. |
| [layer_finish](../tools/tear/tests/layer_finish.rs) | Photo adjustments, fade and dissolve preserve alpha and use layer-local coordinates. |
| [smooth_corners](../tools/tear/tests/smooth_corners.rs) | Smoothed shapes share one outline for painting, clipping, hit testing and export. |
| [responsive](../tools/tear/tests/responsive.rs) | Wrapping, grid spans and size limits respect frame dimensions. |
| [layout](../tools/tear/tests/layout.rs) | Generated rows, columns and free frames follow the [sizing rules](../skills/ink-design/references/layout.md). Swapping axes transposes the result, and hidden or absolute layers never move the rest. |
| [rich_text](../tools/tear/tests/rich_text.rs) | Styled words keep their style when text around them changes, also past characters that take two JavaScript units, and undo brings it back. Colors never move a glyph, paragraph spacing adds only space, and a nested list leaves the outer count alone. Restyling words or changing a list touches nothing around them, and the caret is found where it shows. Spans, lists and OpenType settings survive saving, and plain text is stored as before. |
| [text_paths](../tools/tear/tests/text_paths.rs) | Text on a level path has the shape it has in a box. On a circle it stays on its side of the curve, and moving it only turns it. An open path cuts text at its end and reports it as overflow. The letters can be clicked. Words, curve and settings survive edits, a resize and reopening, and exports keep the curve. |
| [drafts](../tools/tear/tests/drafts.rs) | Pen imports with only variables, and designs with only pages, are kept as drafts without an edit. A new design takes no space. |
| [tokens](../tools/tear/tests/tokens.rs) | Edit colors and dimensions in code and Ink, rename a variable and interrupt sync after either write. A retry preserves bindings, aliases and unrelated layers. Repeated sync and read-only checks leave matching files unchanged. Conflicts and edits to computed values leave all three files untouched. |
| [prototypes](../tools/tear/tests/prototypes.rs) | Interactions from a newer Ink survive being opened and saved, and an author can't write them. A run clicks a button where it shows and names what covers it. A screen laid out on its own matches the canvas pixel for pixel, a variant change matches the editor's swap, and each instance keeps its own state. Whatever order the pointer hovers, presses, clicks and leaves in, what was held ends and what was switched stays. A held variant borrows what the resting one does, and a set's hover variants pair up with their own size. Frames on top decide who gets a click outside them, menus stay on the screen, long screens scroll under a pinned bar, delays run once, and a form leads where its values say. |
| [prototype_states](../tools/tear/tests/prototype_states.rs) | A state changes only what it says about its layers, in a frame, an instance or a nested one, and leaves nothing behind. The nearest layer with the state decides, press wins over hover and hover over tests, and a layer that shrinks away from the pointer doesn’t flicker. Drawing a state on the canvas matches playing it. Recorded tests pass on the form they were made for, name the step that an edit broke, and follow a copied page. Layers pair at most once, and a move begins and ends on the exact pictures. A clickable file holds the screens someone can reach, and no text in a design becomes markup. |
| [motion](../tools/tear/tests/motion.rs) | A moved layer is drawn exactly as if it were laid out there, and the resting scene stays as it was. Rounds repeat without a jump, a layer’s place depends only on the time, and an animation that ends keeps its last key. Instances move like their component, and can replace or remove one animation without touching the others. Motion from a newer Ink survives being opened and saved, and an author can’t write what this version doesn’t play. |
| [paths](../tools/tear/tests/paths.rs) | Generated cubic curves retain their shape when split or reversed. Anchor moves carry handles, translations round-trip and invalid edits leave geometry intact. Pen icons survive export and reimport. Local SVG families keep their geometry across reloads, replacement and removal. |
| [headroom](../tools/tear/tests/headroom.rs) | Brightness above white never changes the SDR picture. The gain map follows parents, covers and blends, a JPEG holds both pictures where its index says, and setting it can be undone. |
| [color_space](../tools/tear/tests/color_space.rs) | A Display P3 color reaches a wide canvas and an export unclipped, an sRGB canvas gets the nearest color, and sRGB layers keep every pixel. Files name their color space, and setting it can be undone and saved. |
| [booleans](../tools/tear/tests/booleans.rs) | A boolean group covers what its operation says while its shapes move and the operation changes. Undo, saving and reopening keep the shapes, flattening keeps the picture, and a change reports every pixel it touches. |
| [voice](../tools/tear/tests/voice.rs) | In generated recordings, the speech model hears all speech once and in order. Passages never exceed 40 seconds, and giving up the live stream partway loses nothing. Model downloads that are cut off or damaged continue or start over, and never leave a broken file in place. Dictation never replaces what was typed meanwhile, and the dictionary never changes its own words. |

To focus on one area or explore a different sequence, use

```powershell
pwsh -File tools/tear/run.ps1 -Model ink-layers -Seed 2412 -Runs 150 -Steps 40
pwsh -File tools/tear/run.ps1 -Model paths -Property splitting_preserves_the_curve
```

## Reproduce a failure

Save the model or property name, seed, minimized actions or input, token and Ink revision. Check the first mismatched value. An incorrect expectation can fail just as an engine defect can.

For a model, find its `tpbt1_` token in the output or `.ink-local/tear-reports/<model>.json` (`all.json` for the whole suite). The next run of the same target replaces that report. A model replay uses `--twice` to compare both runs. Check `identical`, `reproducedFailure` and `staleToken`. A stale token needs a fresh search.

```powershell
pwsh -File tools/tear/run.ps1 -Model ink-owner -Replay '<tpbt1_token>'
pwsh -File tools/tear/run.ps1 -Model paths -Property reverse_preserves_geometry -Replay '<tpbt2_token>'
```

Properties use [tear-pbt](https://github.com/anomalyco/tear/blob/v0.4.0/crates/tear-pbt/README.md) under Cargo. They replay a single case and keep failing examples in `tools/tear/.tear-failures/`.

To check the harness itself, this known failure should exit 1 with `retry-receipt`. The host deliberately changes a retry’s request ID. The engine correctly treats it as a new stale edit.

```powershell
pwsh -File tools/tear/run.ps1 -Model ink-edits -PlantBug -Replay tpbt1_VFBCVAEBKF0RD4F5daIDAAMGAAAAAAAACwAAAAAACAoAAAAAFLJlhA
```

## Mark a known bug

When a confirmed defect can't be fixed yet, keep its case without turning the suite red. In a model return `Failure::known_bug("name")`, which only a replay reports. For a property add `#[should_panic(expected = "Minimal counterexample")]` and `failure_dir = "none"`. It fails once the defect is fixed, so remove the marker then and let the case guard against a regression.

## Extend coverage

Start with the model that owns the behavior. Offer an action only when its preconditions hold, including specific invalid actions where rejection is the contract. Compare public results against an independent expectation. For example, a retried edit can return revision 1 while the document remains at revision 2. Check both.

For a new sequence, implement [Scenario](../tools/tear/src/scenario.rs), register it in [main.rs](../tools/tear/src/main.rs) and add its ID to the runner. Return a label for each outcome and inspect the report’s label counts to confirm the run reached it. Keep choices in stable order and omit random IDs and temporary paths from recorded state. Use [the shared helpers](../tools/tear/src/support.rs) for atomic commits and rejections. For a rule about one input, add a `#[tear_pbt::test]` property instead.

## CI and scope

The [Tear workflow](../.github/workflows/tear.yml) runs the defaults on Windows for pull requests and pushes to `main` that touch covered crates or the suite. Four jobs share the work with `-Part`: `models` runs the models and the script worker suite, and `1/3`, `2/3` and `3/3` split the other property suites. A failing suite or model doesn’t stop the rest, so one run lists every failure. These repeat seed 42, so they guard against regressions. Every night at 03:17 UTC, and on a manual dispatch, a deep search uses the workflow run ID as seed, `-Runs 1000` and 64 steps to look for new failures. Reports are retained for 14 days.

The models vary the order of public operations, not native thread scheduling, so a rare race can still escape them. Layout properties leave out text, strokes and fallback sizes. GPU rendering and OS dialogs remain outside this suite.
