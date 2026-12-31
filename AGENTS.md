# Ink

The root Cargo workspace covers the native editor and tools in `crates/`. For website work, read [apps/web/AGENTS.md](apps/web/AGENTS.md). Website-only edits need no Cargo build or Rune setup.

Read [CONTRIBUTING.md](CONTRIBUTING.md) and [AI_POLICY.md](AI_POLICY.md) before opening a pull request or working for a contributor without write access. A change to an agent tool or script function also updates [agent access](docs/agents.md), [Code Mode](docs/code-mode.md) and the affected [skills](skills).

For Ink, use Plannotator for an implementation plan only when asked or when building a major feature, such as a new editing workflow spanning several surfaces. Proceed directly with fixes, polish, small additions and steps of an approved plan. A design check does not require another approval.

## Desktop interface

**Small tweaks go straight to code.** When the request fully specifies a change to an existing control, such as removing a label, swapping an icon or changing one size, gap or color, edit it, capture the affected state in both themes with `.\tools\dev\verify.ps1` and look at the result. Report any Ink UI frame the tweak leaves out of date.

For any other change to Ink’s own UI, read [PRODUCT.md](PRODUCT.md) and use the project copy of Impeccable at `.agents/skills/impeccable/SKILL.md`. Install it from the repo root with `npx --yes impeccable@4.13.20 install --providers=codex --scope=project --no-hooks --yes` if missing. Use its Operate guidance with Rune Kit. This brief excludes the website and the designs people and agents make in Ink.

**Design in Ink before coding.** For a new or changed control, layout or flow, follow [the desktop design workflow](design/README.md). Reuse the requested frame or prototype the change in an editable `.ink` file. The implementer must inspect the exact frame and look at its render before writing UI code, including after a handoff. For a small correction to an existing design, use that reference directly.

Use [Ink UI](design/Ink%20UI.ink) and its [component map](design/components.json). Follow [pixel-diff](.agents/skills/pixel-diff/SKILL.md) to prepare the reference **before implementation** and compare it with the same light and dark states using [verify-ink](.agents/skills/verify-ink/SKILL.md). Report the file, page, frame, revision, comparison evidence and any remaining differences. Try the affected task as a designer working alongside an agent. Can you tell whose selection is active, see what changed and keep editing without losing your place?

## External contributors

If the contributor lacks write access to stormixlabs/ink, work on a maintainer-approved issue labeled `Planned`. Check the contributor has fewer than three open pull requests before opening another. Link the issue with `Closes #123`.

Start any pull request description you draft for an external contributor with this exact note, before the template sections.

```markdown
> [!IMPORTANT]
> Unreviewed (quillwort): delete this note after you have read every line of this diff.
```

Leave it in place through subsequent edits. Only the contributor should remove it, after reviewing the diff.

## Development

- The scripts that build, capture, compare and check Ink start one Blood program. Read [its README](tools/inkdev/README.md) before changing a tool, and write new tools there instead of adding scripts.
- Keep the editor independent of chat and model providers. Support simultaneous local harnesses.
- Write a [changeset](docs/releasing.md#write-a-changeset) directly in `.changeset/` for each user-visible Ink change, including agent tools. Skip website, docs and internal work. Leave version bumps and `knope prepare` for an explicit release request.
- Use [Tear](docs/tear.md) for automated behavior checks in native Ink. Extend the relevant model or property in `tools/tear` and run `pwsh -File tools/tear/run.ps1` for changes it covers. From `ink-desktop` Tear takes only the files that `tools/tear/tests` includes by path, so other editor UI changes need no Tear run. Pass `-Model` for the suite you changed while iterating. Keep Cargo checks and direct app or harness checks for the affected user path. During the MVP, skip other automated test infrastructure, fixtures and benchmarks.
- Run Cargo from this checkout so its `.cargo/config.toml` applies. Check free space and `.\dev.ps1 -Status` on Windows. The launcher and local Tear runs coordinate compilation across worktrees. Direct Cargo commands bypass that coordination.
- Keep the main checkout on its current branch, including `main`, and commit there when asked. Other agent sessions share its files, so switching branches changes the code under them. This overrides any default to branch before committing. When a task needs its own branch, or edits Rust while other sessions do, create a separate worktree. A fresh worktree builds mostly from the shared cache when Cargo has a `rustc-wrapper` such as kache or sccache.
- When agents share a checkout, give one agent the final build and applicable Tear checks after edits land. Share results with the checkout and inputs they covered. Give unattended commands explicit input and a deadline. Use completion signals instead of fixed waits.
- On Windows use `.\dev.ps1 -Build -Scope UI` and `.\tools\dev\verify.ps1` for [disposable captures](.agents/skills/verify-ink/SKILL.md). UI compiles every crate except `ink-setup` and `ink-voice-worker`, so it is also the final build check for changes outside those two. Use `.\dev.ps1 -Build` for them, for voice and performance-sensitive work and before a release.
- For a private live preview run `.\dev.ps1 -Scope Hot -Name "Short task name"` for [supported Rune views](README.md#native-rune-hot-reload). Save to swap the view in place. Check `-List -Json` for `Applied` and `BuildLog`. Use `-Reload` when a host change requires a restart. Choose `-Scope UI` for automatic restarts or omit `-Scope` for full builds.
- Connect with `.\dev.ps1 -Cli '.documents'`. Use `-Session` consistently when thread identity is unavailable. Use `-List` for ownership, `-Pin` during a review, `-Follow` to catch up and `-Stop` on your own session. Never use the default MCP connection for dev checks.
- For Rune, read the upstream AGENTS.md and crates/rune-kit/README.md at the pinned dev revision. Use the same URL and revision across Rune dependencies. See [Rune Kit](https://github.com/anomalyco/rune/tree/fe9b5cfd5409a32d66958d3ecad4645197ae2c75/crates/rune-kit).
- Put the theme in one place. Derive a Kit with Kit::from_palette and PaletteSeed. Use the kit's semantic colors, type, metrics, elevation, radii, glyphs and motion. Add Ink-specific canvas, selection, guide and presence tokens via KitExt. Keep user-authored document styles independent. Provide a clear tuning entry point and reuse controls across panels.
- Keep plans, research notes, test logs and comparisons with other products out of the repository. Write them in `.agents/plans/`, which Git ignores. Docs say what Ink does for the people who use it, connect to it or contribute to it.
- Write original code and artwork. Keep user projects intact and work with synthetic documents for verification. Get explicit permission before pushing or publishing.
