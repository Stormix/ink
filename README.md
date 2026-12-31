<div align="center">
  <img src="apps/web/public/favicon.svg" alt="" width="68" height="68">
  <h1>Ink</h1>
  <p>A native design editor for you and your coding agents.<br>Draw a screen, ask for a variation, and edit both side by side on the same canvas.</p>

[![Build Ink](https://github.com/stormixlabs/ink/actions/workflows/build.yml/badge.svg)](https://github.com/stormixlabs/ink/actions/workflows/build.yml)
[![License: AGPL v3](https://img.shields.io/badge/license-AGPL--3.0-998cfc)](LICENSE)
[![MCP server](https://img.shields.io/badge/MCP-server-7dd3fc)](docs/agents.md#connect-a-harness)

[Download Ink](#download-ink) · [Run from source](#run-from-source) · [Connect an agent](#try-it-with-an-agent) · [Documentation](#documentation)

</div>

![Ink’s Player demo with the orange album cover selected, its layers on the left and its fill and dimensions on the right](apps/web/public/images/editor-2560.webp)

## Download Ink

- **Windows x64** · [Installer](https://github.com/stormixlabs/ink/releases/latest/download/Ink-Setup-Windows-x64.exe) or [portable ZIP](https://github.com/stormixlabs/ink/releases/latest/download/Ink-Windows-x64.zip). The [installer](docs/installer.md) runs without administrator access. Windows may warn you because the executables are unsigned.
- **Mac with Apple Silicon, macOS 14+** · [Disk image](https://github.com/stormixlabs/ink/releases/latest/download/Ink-macOS-arm64.dmg) or [ZIP](https://github.com/stormixlabs/ink/releases/latest/download/Ink-macOS-arm64.zip). This experimental build is ad hoc signed. See [opening Ink on macOS](docs/macos.md).

[Release notes](https://github.com/stormixlabs/ink/releases/latest) · [SHA-256 checksums](https://github.com/stormixlabs/ink/releases/latest/download/SHA256SUMS.txt) · [Code signing policy](docs/code-signing.md)

To send layers from Figma, [download the Figma plugin ZIP](https://github.com/stormixlabs/ink/releases/latest/download/Ink-Figma-Plugin.zip) and [install it in Figma desktop](docs/pen.md#figma-plugin).

## Try it with an agent

Open the [Player demo](#run-from-source) and look for the message box at the bottom left. **Chat** and **Agents** are in the top right.

**In Ink**, choose [**Chat**](docs/agents.md#chat-in-ink) and pick a T3 Code provider or add a standalone program. New chats default to **Ask to edit** when canvas tools are available. Ask for a new design in its own frame, or select **Cover** in Layers, choose **Ask in Chat** and send “Change the cover fill to lavender (#A99BFF). Keep the black artwork.” Compare drafts on the canvas with **Shift+1**, then **Accept** or **Reject** each one.

**In an external client**, you can also create new layers. Choose **Agents → Connect an agent** in Ink and follow the steps for Claude Code, Codex, Cursor, OpenCode, T3 Code or [another MCP client](docs/agents.md#connect-a-harness). Paste this prompt into a fresh session.

```text
In Ink, duplicate the Player frame. Place the copy on the right with a 32 px gap.
In the copy, change the Cover fill to lavender (#A99BFF) and rename “Parallel Lines”
to “After Hours”. Keep the black artwork and leave the original alone.
```

Open **Layers** and expand the new cover. The artwork is made of 42 ellipses. Move one or change its stroke color. Open **History** in the top bar to undo individual edits. To remove the whole cover, undo any changes you made to it first, then undo the agent’s edit.

## How it works

- **Share a canvas.** You and several agents can work in the same document. Each has a separate cursor, selection and view. Choose **Follow** to see where an agent is working.
- **Keep editing.** If two edits conflict, Ink shows what changed. An agent can group a whole variation into one undo step with [Code Mode](docs/code-mode.md).
- **Choose who can edit.** Open **Agents** and give a connected agent review access to leave comments and take screenshots, or let it edit the design.

Ink runs locally and works without an account or an agent. Connect only clients you trust. Ink’s chat tools are limited to one tab. External clients can see other open Ink documents by default. Both can send content to their model providers.

## Run from source

Build from the repository root with [Rust stable](https://rustup.rs/).

**Windows x64** requires the MSVC build tools and [CMake](https://cmake.org/download/) 4.2 or later for Visual Studio 2026. If an older CMake comes first on your `PATH`, set `CMAKE` to the full path of the newer one. In PowerShell, run

```powershell
cargo build --workspace --locked
.\target\debug\ink.exe --demo
```

**Apple Silicon** requires macOS 14 or later, [Apple’s Command Line Tools and CMake](docs/macos.md#build). In Terminal, run

```sh
cargo build --workspace --locked
./target/debug/ink --demo
```

The demo lives in memory. Choose **Save As** to keep your version as an `.ink` file. Omit `--demo` to open Home, or pass one or more files to open them in tabs.

## Documentation

| I want to… | Guides |
| --- | --- |
| Find a draft or recover work | [Workspace](docs/workspace.md) · [Recovery](docs/recovery.md) · [Settings](docs/settings.md) |
| Draw a screen | [Controls](docs/desktop.md) · [Canvas](docs/canvas.md) · [Shapes](docs/shapes.md) · [Type](docs/type.md) |
| Reuse components and styles | [Design systems](docs/design-systems.md) · [Appearance](docs/appearance.md) |
| Bring in a design or share one | [Figma, SVG and Pen JSON](docs/pen.md) · [Blender](docs/blender.md) · [Export](docs/export.md) · [Slides](docs/slides.md) |
| Click through a design | [Prototypes](docs/prototypes.md) |
| Animate layers | [Motion](docs/motion.md) |
| Automate an edit | [Agent setup and permissions](docs/agents.md) · [Code Mode](docs/code-mode.md) · [Web tools](docs/web-tools.md) · [Scripts and CLI](docs/scripts.md) |

## Development

On Windows with PowerShell 7.4+ and [Blood](tools/inkdev/README.md#set-up), start a private editor for [native Rune hot reload](#native-rune-hot-reload).

```powershell
.\dev.ps1 -Scope Hot -Name "Layout"
```

Save a supported view to update the open window. For work across the rest of the editor, use `.\dev.ps1 -Scope UI -Name "Color picker"` to restart on successful builds. Use the default Full scope for performance checks and final verification.

The window belongs to your checkout and T3 or Codex thread. Run `.\dev.ps1` again to find it. Outside a thread, you get a personal window. Use `-Session sketch` on each command for a named session in any shell. To switch scopes, stop your session and start it again with the new scope.

| Command | What it does |
| --- | --- |
| `.\dev.ps1 -List` | Show running windows across your worktrees. Add `-Json` for full paths, owner IDs, pipes and logs. |
| `.\dev.ps1 -Status` | Show active and queued launcher builds and local Tear runs across worktrees. Add `-Json` for scripts. |
| `.\dev.ps1 -Pin` | Keep this window on its current build during a review. |
| `.\dev.ps1 -Reload` | Rebuild as needed and restart this window, keeping its mode. |
| `.\dev.ps1 -Follow` | Catch up and apply compatible updates on save. New windows start in this mode. |
| `.\dev.ps1 -Previous` | Open the previous successful editor build pinned. In Hot this selects the previous host. |
| `.\dev.ps1 -Stop` | Close this window and keep its work for next time. |
| `.\dev.ps1 -Build -Scope UI` | Return the preview binaries’ directory without opening a window. Use `-Scope Hot` for the native reload host. |
| `.\dev.ps1 -Build` | Build the full workspace and return the debug binaries’ directory. |
| `.\tools\dev\verify.ps1` | [Capture the demo](.agents/skills/verify-ink/SKILL.md) with a private UI build, data folder and pipe. |

Hot and UI build the editor, CLI, MCP adapter and script worker. Both skip setup. Hot also builds the speech worker and shares downloaded speech models with Full, so you can dictate during hot reload. UI skips the speech worker. The editor crate compiles without optimization and links with Rust’s bundled LLD. Rune and rendering dependencies keep their usual optimizations.

One watcher per checkout groups saves and reuses the tools for editor-only edits. Hot swaps the view in place. UI and Full restart following windows after a successful build. Pin all windows in a scope to pause its automatic builds. The watcher exits with the last window. Run `.\dev.ps1` to recover a stopped watcher. A failed build leaves running editors alone. If a close is blocked, finish saving and retry `-Reload`.

The launcher and [Tear](docs/tear.md) share one compiler slot across local Windows worktrees. An automatic build yields to queued manual work. Matching requests in the same checkout share a result. Direct Cargo commands run independently. Use a separate worktree for independent source changes.

The first launch opens Player as a draft. After a restart, Ink restores tabs, active page, canvas view and selection, or Home if you left it open. Unsaved file edits come back through recovery. Undo and redo history stay in the local library. Agent connections start fresh after a restart. Each session has its own drafts, preferences, logs and captures under `.ink-local/dev/sessions/`. See [private agent connections](docs/agents.md#private-dev-windows).

### Native Rune hot reload

Hot keeps the same window, document, selection, zoom, undo history, theme and agent connections. Try changing a panel label in [inspector.rs](crates/ink-desktop/src/inspector.rs) and saving. The watcher builds one native DLL for all following windows on the same host. Rune checks its ABI and host build before installing it.

The [view library](crates/ink-desktop/src/hot.rs) covers these files under `crates/ink-desktop/src/`.

| Area | Files |
| --- | --- |
| Editor chrome, inspector and shared controls | `chrome.rs`, `inspector.rs`, `widgets.rs`, `icons.rs` |
| Layer tree and pages | `layers.rs`, `tabs_pages.rs` |
| Canvas overlays | `overlay.rs`, `overlay/reservations.rs` |
| Drawing toolbar | `settings/toolbar.rs`, `settings/glyphs.rs` |

Only code called by the new view changes in place. Use `.\dev.ps1 -Reload` for host callbacks, startup constants and shared controls used by other panels. Changes to other build inputs, including state, themes and dependencies, show **Reload required** in `.\dev.ps1 -List`. Hot never restarts the editor automatically.

On a build or load failure, keep editing the last good view. Check `BuildLog`, `Log` and `ViewError` in `.\dev.ps1 -List -Json`. `View` is the requested version and `Applied` is the version installed for the next frame. Rune keeps old DLLs mapped so outstanding callbacks remain valid. Restart to release that memory. Use Hot only in a trusted checkout.

### Source map

The [Rust workspace](Cargo.toml) contains the editor and its tools. The [website](apps/web/README.md) has its own [workflow](.github/workflows/web.yml). Changes to only the website or the documentation skip the native build.

<details>
<summary>Explore the crates</summary>

| Crate | What it does |
| --- | --- |
| [ink-desktop](crates/ink-desktop/src/desktop.rs) | Desktop editor built with [Rune](https://github.com/anomalyco/rune) |
| [ink-model](crates/ink-model/src/lib.rs) | Document format, components and validation |
| [ink-engine](crates/ink-engine/src/lib.rs) | Edits, conflicts and undo history |
| [ink-owner](crates/ink-owner/src/lib.rs) | File ownership, shared editing and presence |
| [ink-scene](crates/ink-scene/src/lib.rs) | Layout, text shaping, hit testing and rendering |
| [ink-mesh](crates/ink-mesh/src/lib.rs) | Loads GLB models and draws them as pictures on the GPU |
| [ink-paths](crates/ink-paths/src/lib.rs) | Bézier paths, boolean operations and SVG path data |
| [ink-agent](crates/ink-agent/src/lib.rs) | Local connections, headless host and MCP server |
| [ink-provider](crates/ink-provider/src/lib.rs) | Direct conversations with local provider programs |
| [ink-script](crates/ink-script/src/lib.rs) | JavaScript worker, presets and skills |
| [ink-voice](crates/ink-voice/src/lib.rs) | Recording, speech rules and the connection to the speech worker |
| [ink-voice-worker](crates/ink-voice-worker/src/main.rs) | Speech recognition and cleanup in their own process |
| [ink-pen](crates/ink-pen/src/lib.rs) | Figma, SVG and Pen interchange |
| [ink-cli](crates/ink-cli/src/main.rs) | Interactive shell and file export |
| [ink-setup](crates/ink-setup/src/main.rs) | Windows installer and uninstaller |

</details>

### Builds and releases

[Build Ink](https://github.com/stormixlabs/ink/actions/workflows/build.yml) packages [Windows installers](docs/installer.md), [macOS disk images](docs/macos.md), portable ZIPs, the [Figma plugin](docs/pen.md#figma-plugin) and the [Blender add-on](docs/blender.md) for each release. Download them from [GitHub Releases](https://github.com/stormixlabs/ink/releases).

Add a [changeset](docs/releasing.md#write-a-changeset) with each user-visible change. Preview the next version and notes with `knope prepare --dry-run`. When you [prepare a release](docs/releasing.md#prepare-a-release) and push it to `main`, GitHub tags the tested commit and publishes Windows first, then adds macOS when its build passes. When dependencies change, run `.\tools\inkdev\run.ps1 notices` to [refresh the third-party notices](docs/releasing.md#refresh-third-party-notices) for both platforms.

## Contributing

Read the [contribution guide](CONTRIBUTING.md), [AI policy](AI_POLICY.md) and [code of conduct](CODE_OF_CONDUCT.md). Report vulnerabilities [privately](SECURITY.md).

## License

Copyright © 2026 [Stormix](https://github.com/Stormix) and Ink contributors. Ink is licensed under the [GNU Affero General Public License, version 3 only](LICENSE) (`AGPL-3.0-only`). See [third-party notices](THIRD-PARTY-NOTICES.md) for dependencies, fonts and icons.
