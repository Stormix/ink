# Testing Ink with Tear

Use Tear to check native editing behavior. A model generates sequences of actions against real Ink code. A property generates inputs for a rule that should hold for each input. Keep [Rune replay and direct app checks](../.agents/skills/verify-ink/SKILL.md) for what users see.

## Run the suite

From the checkout, with stable Rust, PowerShell 7.3 or newer and `tar` on Windows x64 or Apple Silicon macOS, run

```powershell
pwsh -File tools/tear/run.ps1
```

The [runner](../tools/tear/run.ps1) downloads [Tear v0.4.0](https://github.com/anomalyco/tear/releases/tag/v0.4.0), verifies the published SHA-256 and uses the [standalone lockfile](../tools/tear/Cargo.lock). It keeps the CLI, build output and model reports under `.ink-local/`. No global install or running editor is needed. The default seed is 42, with 100 trials per model, up to 32 actions each and 100 generated cases per property. The full suite gives `ink-recovery` a third of the trials and `ink-mcp` a tenth, because they start processes and wait for disk writes.

| Target | What it checks |
| --- | --- |
| [ink-edits](../tools/tear/src/pages.rs) | Two agents rename pages, retry lost replies and target edits for undo or redo. Receipts, live state and history must agree with the sequence. |
| [ink-fields](../tools/tear/src/fields.rs) | Concurrent readers change X, Y or both on one layer. Independent stale writes must merge. Conflicting batches and changed payloads under an existing request ID must leave no effects. |
| [ink-layers](../tools/tear/src/layers.rs) | Create, reorder, reparent and delete nested frames. Check exact sibling order, subtree restoration, undo, redo and rollback when a move would form a cycle. |
| [ink-components](../tools/tear/src/components.rs) | Change a master’s child width, override or reset one instance, detach it and try deleting a master still in use. Check both expanded instances. |
| [ink-owner](../tools/tear/src/owner.rs) | Two subscribers see exactly one event per commit. Compare live and saved documents through retries, failed edits, saves, reopen and outside writes in a private temporary directory. A second outside change invalidates prior overwrite approval. |
| [ink-recovery](../tools/tear/src/recovery.rs) | A helper process edits a board and is killed after its autosave or recovery copy reaches disk. Restore, discard and reopen must keep the edits when the original is unchanged, changed, moved or open elsewhere, and when undo history was not written. |
| [ink-mcp](../tools/tear/src/mcp.rs) | Two real stdio bridges share one owner on a private pipe. Competing writes commit once. Stale edits, retries, undo and review-only access must agree across both clients and the live document. |
| [layout](../tools/tear/tests/layout.rs) | Generated rows, columns and free frames follow the [sizing rules](../skills/ink-design/references/layout.md). Swapping axes transposes the result, and hidden or absolute layers never move the rest. |
| [paths](../tools/tear/tests/paths.rs) | Generated cubic curves retain their shape when split or reversed. Anchor moves carry handles, translations round-trip and invalid edits leave geometry intact. |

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

Path and layout properties use [tear-pbt](https://github.com/anomalyco/tear/blob/v0.4.0/crates/tear-pbt/README.md) under Cargo. They replay a single case and keep failing examples in `tools/tear/.tear-failures/`.

To check the harness itself, this known failure should exit 1 with `retry-receipt`. The host deliberately changes a retry’s request ID. The engine correctly treats it as a new stale edit.

```powershell
pwsh -File tools/tear/run.ps1 -Model ink-edits -PlantBug -Replay tpbt1_VFBCVAEBKF0RD4F5daIDAAMGAAAAAAAACwAAAAAACAoAAAAAFLJlhA
```

## Known bugs

These defects are confirmed and not fixed yet. The suite stays green while they exist.

| Case | What happens |
| --- | --- |
| `draft-lost` in `ink-recovery` | Restoring a board that has pages but no layers, without its undo history and with the original moved or open elsewhere, deletes the recovery copy without saving a draft. [`create_draft`](../crates/ink-owner/src/library.rs) treats the board as blank. |
| `known_bug_fit_frame_evens_out_filling_children` | On the page or in a free frame, a `fit` row gives its `fill` children equal widths. Children of 40 and 160 become 100 each. Inside another row they keep 40 and 160. |
| `known_bug_nested_fill_shrinks_in_a_fit_frame` | A `fill` row or column inside a `fit` row shrinks to its content instead of keeping its width. |
| `known_bug_padding_grows_a_nested_fixed_frame` | A `fixed` frame narrower than its own padding grows when it sits in a row or column. On the page it keeps its size. |

```powershell
pwsh -File tools/tear/run.ps1 -Model ink-recovery -Replay tpbt1_VFBCVAEBlPcXRC6UARcDAAEDAAAAAAAFBgAAAAAAAQUAAAAAUkVVUw
pwsh -File tools/tear/run.ps1 -Model layout -Property known_bug_nested_fill_shrinks_in_a_fit_frame
```

The replay exits 1 while the bug exists. A `known_bug_` property passes and prints the smallest case it found, then fails once the bug is fixed. After a fix, drop the `known_bug` branch or the `should_panic` attribute so the case guards against a regression.

## Extend coverage

Start with the model that owns the behavior. Offer an action only when its preconditions hold, including specific invalid actions where rejection is the contract. Compare public results against an independent expectation. For example, a retried edit can return revision 1 while the document remains at revision 2. Check both.

For a new sequence, implement [Scenario](../tools/tear/src/scenario.rs), register it in [main.rs](../tools/tear/src/main.rs) and add its ID to the runner. Return a label for each outcome and inspect the report’s label counts to confirm the run reached it. Keep choices in stable order and omit random IDs and temporary paths from recorded state. Use [the shared helpers](../tools/tear/src/support.rs) for atomic commits and rejections. For a rule about one input, add a `#[tear_pbt::test]` property instead.

## CI and scope

The [Tear workflow](../.github/workflows/tear.yml) runs the defaults on Windows for pull requests touching covered crates or the suite. A manual dispatch uses the workflow run ID as seed, 1,000 trials per model and 64 steps, plus 1,000 cases per property. Reports are retained for 14 days.

The models vary the order of public operations, not native thread scheduling, so a rare race can still escape them. Layout properties leave out text, strokes and fallback sizes. GPU rendering and OS dialogs remain outside this suite.
