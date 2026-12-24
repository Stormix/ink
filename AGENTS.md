# Ink

Read [CONTRIBUTING.md](CONTRIBUTING.md) and [AI_POLICY.md](AI_POLICY.md) before preparing a contribution.

## External contributors

If the contributor lacks write access to Stormix/ink, work on a maintainer-approved issue labeled `Planned`. Check the contributor has fewer than three open pull requests before opening another. Link the issue with `Closes #123`.

Start any pull request description you draft for an external contributor with this exact note, before the template sections.

```markdown
> [!IMPORTANT]
> Unreviewed (quillwort): delete this note after you have read every line of this diff.
```

Leave it in place through subsequent edits. Only the contributor should remove it, after reviewing the diff.

## Development

- Keep the editor independent of chat and model providers. Support simultaneous local harnesses.
- During the MVP, skip automated tests, fixtures, benchmarks and test infrastructure. Use Cargo check or build and brief direct app or harness checks.
- Run Cargo from this checkout so its `.cargo/config.toml` applies. Coordinate shared builds and check available space first.
- For Rune, read the upstream AGENTS.md and crates/rune-kit/README.md at the pinned dev revision. Use the same URL and revision across Rune dependencies. See [Rune Kit](https://github.com/anomalyco/rune/tree/fe9b5cfd5409a32d66958d3ecad4645197ae2c75/crates/rune-kit).
- Put the theme in one place. Derive a Kit with Kit::from_palette and PaletteSeed. Use the kit's semantic colors, type, metrics, elevation, radii, glyphs and motion. Add Ink-specific canvas, selection, guide and presence tokens via KitExt. Keep user-authored document styles independent. Provide a clear tuning entry point and reuse controls across panels.
- Write original code and artwork. Keep user projects intact and work with synthetic documents for verification. Get explicit permission before pushing or publishing.
