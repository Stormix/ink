<div align="center">
  <img src="apps/web/public/favicon.svg" alt="" width="68" height="68">
  <h1>Ink</h1>
  <p>A native design editor for you and your coding agents.<br>Draw a screen, ask for a variation, and edit both side by side on the same canvas.</p>

[![Build Ink](https://github.com/Stormix/ink/actions/workflows/build.yml/badge.svg)](https://github.com/Stormix/ink/actions/workflows/build.yml)
[![License: AGPL v3](https://img.shields.io/badge/license-AGPL--3.0-998cfc)](LICENSE)
[![MCP server](https://img.shields.io/badge/MCP-server-7dd3fc)](docs/agents.md#connect-a-harness)

[Download Ink](#download-ink) · [Run from source](#run-from-source) · [Connect an agent](#try-it-with-an-agent) · [Documentation](#documentation)

</div>

![Ink’s Player demo with the orange album cover selected, its layers on the left and its fill and dimensions on the right](apps/web/public/images/editor-2560.webp)

## Download Ink

- **Windows x64** · [Installer](https://github.com/Stormix/ink/releases/latest/download/Ink-Setup-Windows-x64.exe) or [portable ZIP](https://github.com/Stormix/ink/releases/latest/download/Ink-Windows-x64.zip). The [installer](docs/installer.md) runs without administrator access. Windows may warn you because the executables are unsigned.
- **Mac with Apple Silicon, macOS 14+** · [Disk image](https://github.com/Stormix/ink/releases/latest/download/Ink-macOS-arm64.dmg) or [ZIP](https://github.com/Stormix/ink/releases/latest/download/Ink-macOS-arm64.zip). This experimental build is ad hoc signed. See [opening Ink on macOS](docs/macos.md).

[Release notes](https://github.com/Stormix/ink/releases/latest) · [SHA-256 checksums](https://github.com/Stormix/ink/releases/latest/download/SHA256SUMS.txt)

## Try it with an agent

Open the [Player demo](#run-from-source) and click **No agents** in the top right.

**In Ink**, choose [**Chat**](docs/agents.md#chat-in-ink), pick a T3 Code provider or add a standalone program and select **Ask to edit**. Ask for a new design in its own frame, or select **Cover** in Layers, click **Attach selection** and send “Change the cover fill to lavender (#A99BFF). Keep the black artwork.” Compare **Original** and **Proposed**, then choose **Apply** or **Decline**.

**In an external client**, you can also create new layers. Choose **Connect an agent** in Ink and follow the steps for Claude Code, Codex, Cursor, OpenCode, T3 Code or [another MCP client](docs/agents.md#connect-a-harness). Paste this prompt into a fresh session.

```text
In Ink, duplicate the Player frame. Place the copy on the right with a 32 px gap.
In the copy, change the Cover fill to lavender (#A99BFF) and rename “Parallel Lines”
to “After Hours”. Keep the black artwork and leave the original alone.
```

Open **Layers** and expand the new cover. The artwork is made of 42 ellipses. Move one or change its stroke color. Open **History** in the top bar to undo individual edits. To remove the whole cover, undo any changes you made to it first, then undo the agent’s edit.

## How it works

- **Share a canvas.** You and several agents can work in the same document. Each has a separate cursor, selection and view. Choose **Follow** to see where an agent is working.
- **Keep editing.** If two edits conflict, Ink shows what changed. An agent can group a whole variation into one undo step with [Code Mode](docs/code-mode.md).
- **Choose who can edit.** Under **Permissions**, give an agent review access to leave comments and take screenshots, or let it edit the design.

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
| Bring in a design or share one | [Figma, SVG and Pen JSON](docs/pen.md) · [Export](docs/export.md) · [Slides](docs/slides.md) |
| Click through a design | [Prototypes](docs/prototypes.md) |
| Automate an edit | [Agent setup and permissions](docs/agents.md) · [Code Mode](docs/code-mode.md) · [Web tools](docs/web-tools.md) · [Scripts and CLI](docs/scripts.md) |

## Development

On Windows with PowerShell 7.4+, run `.\dev.ps1 -Name "Color picker"` to open a private editor for this thread. Run `.\dev.ps1` again to find it. The launcher uses the checkout and your T3 or Codex thread ID. Outside a thread, you get a personal window. Use `-Session sketch` on each command for a named session in any shell.

| Command | What it does |
| --- | --- |
| `.\dev.ps1 -List` | Show running windows across your worktrees. Add `-Json` for full paths, owner IDs, pipes and logs. |
| `.\dev.ps1 -Pin` | Keep this window on its current build during a review. |
| `.\dev.ps1 -Reload` | Refresh this window now, keeping its mode. |
| `.\dev.ps1 -Follow` | Catch up and reload after successful builds. New windows start in this mode. |
| `.\dev.ps1 -Previous` | Open the previous successful build pinned if the newest one won't start. |
| `.\dev.ps1 -Stop` | Close this window and keep its work for next time. |
| `.\dev.ps1 -Build` | Return the current debug binaries' directory without opening a window. |

One background watcher per checkout builds all on-disk changes together. Pinning freezes your running editor. Use a separate worktree for independent source changes. The watcher exits after the last window closes. Run `.\dev.ps1` to recover a stopped watcher. A failed build leaves running editors alone. If a close is blocked, finish saving and retry `-Reload`.

The first launch opens Player as a draft. Ink restores tabs, active page, canvas view and selection, or Home if you left it open. Unsaved file edits come back through recovery. Undo and redo history stay in the local library. Agent connections start fresh. Each session has its own drafts, preferences, logs and captures under `.ink-local/dev/sessions/`. See [private agent connections](docs/agents.md#private-dev-windows).

If upgrading from `cargo-watch`, stop the old watcher with Ctrl+C in its terminal. Its window and `.ink-local/dev/data` stay separate from the new sessions.

### Source map

The [Rust workspace](Cargo.toml) contains the editor and its tools. The [website](apps/web/README.md) has its own [workflow](.github/workflows/web.yml). Changes to only the website or the documentation skip the native build.

<details>
<summary>Explore the crates</summary>

| Crate | What it does |
| --- | --- |
| [ink-desktop](crates/ink-desktop/src/main.rs) | Desktop editor built with [Rune](https://github.com/anomalyco/rune) |
| [ink-model](crates/ink-model/src/lib.rs) | Document format, components and validation |
| [ink-engine](crates/ink-engine/src/lib.rs) | Edits, conflicts and undo history |
| [ink-owner](crates/ink-owner/src/lib.rs) | File ownership, shared editing and presence |
| [ink-scene](crates/ink-scene/src/lib.rs) | Layout, text shaping, hit testing and rendering |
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

[Build Ink](https://github.com/Stormix/ink/actions/workflows/build.yml) produces [Windows installers](docs/installer.md), [macOS disk images](docs/macos.md) and portable ZIPs only for prepared releases. Download them from [GitHub Releases](https://github.com/Stormix/ink/releases).

Add a [changeset](docs/releasing.md#write-a-changeset) with each user-visible change. Preview the next version and notes with `knope prepare --dry-run`. When you [prepare a release](docs/releasing.md#prepare-a-release) and push it to `main`, GitHub tags the tested commit and publishes the packages after both builds pass. When dependencies change, run `node tools/notices.ts` to [refresh the third-party notices](docs/releasing.md#refresh-third-party-notices) for both platforms.

## Contributing

Read the [contribution guide](CONTRIBUTING.md), [AI policy](AI_POLICY.md) and [code of conduct](CODE_OF_CONDUCT.md). Report vulnerabilities [privately](SECURITY.md).

## License

Copyright © 2026 [Stormix](https://github.com/Stormix) and Ink contributors. Ink is licensed under the [GNU Affero General Public License, version 3 only](LICENSE) (`AGPL-3.0-only`). See [third-party notices](THIRD-PARTY-NOTICES.md) for dependencies, fonts and icons.
