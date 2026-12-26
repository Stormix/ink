# Ink UI library

Edit [Ink UI.ink](../../../design/Ink%20UI.ink) in Ink. Keep master IDs stable when renaming controls. Match each master in [components.json](../../../design/components.json) with its containing board, page, desktop source, builder and state. A capture key can contain a parameter such as `page/{id}`. Use `null` if the builder has no reliable key.

Run `node tools/design/library/check.mjs` to check the saved library against the map. This checks references and code locations. Follow the [desktop workflow](../../../design/README.md) to compare actual renders.

The default check also verifies both pages of [Native states.ink](../../../design/Native%20states.ink) and its review records. Pass an explicit library path to check an independent study alone.

## Native state studies

`node tools/design/states/build.mjs all <fresh-directory> <build-directory>` creates a separate editable study through Ink, with one frame per mode and master. Use Node 22.16+ and the local Cargo checkout of the pinned Rune revision. The study embeds Rune’s Inter Regular, Medium and SemiBold under the [SIL Open Font License](../../../THIRD-PARTY-NOTICES.md#fonts). The [state definitions](../states/) contain only authored layers, linked instances and synthetic content. They never read screenshots or capture trees.

Keep the tracked design editable. The study has a fresh document ID and cannot replace the reviewed file. Use the [catalog command](../../../design/README.md#review-the-native-catalog) for verification.

## Reproduce the initial catalog

`create.mjs` builds an independent study through Ink’s script worker. It refuses to overwrite an existing library or map. The study has a fresh document ID and leaves out edits made by hand since the initial catalog. Keep it separate from linked designs.

From the repository root with the desktop binaries already built, use a fresh output folder.

```powershell
$out = New-Item -ItemType Directory -Path ".ink-local/library-$([guid]::NewGuid())"
& .\target\debug\ink.exe --design-tokens design/ink-ui.tokens.json "$out/variables.json" | Out-Null
node tools/design/library/create.mjs "$out/variables.json" "$out/Ink UI.ink" target/debug/ink-cli.exe
node tools/design/library/check.mjs "$out/Ink UI.ink"
```

Keep `ink-script-worker` next to `ink-cli`. Each board is an independent Ink edit. The script checks layout on every page before saving and verifies that the saved variables match the native export.
