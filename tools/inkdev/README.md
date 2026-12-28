# Ink's tools

One [Blood](https://github.com/anomalyco/blood) program builds Ink for development, captures it, compares it with its designs and runs its checks. The scripts in the repository only start it.

| Command | Script | What it does |
| --- | --- | --- |
| `dev` | `.\dev.ps1` | [Private windows, builds and hot reload](../../README.md#development) |
| `design` | `.\design.ps1` | [Library sync, targets and the native catalog](../../design/README.md#commands) |
| `verify` | `.\tools\dev\verify.ps1` | [Disposable captures from a steps file](../../.agents/skills/verify-ink/SKILL.md) |
| `tear` | `pwsh -File tools/tear/run.ps1` | [Behavior checks](../../docs/tear.md) |

The [Sync skills](../../.github/workflows/sync-skills.yml) workflow runs `inkdev skills AUTHOR` every week to update the [skills by other authors](../../skills/third-party/) and open a pull request.

Run the rest with `.\tools\inkdev\run.ps1 COMMAND`. Without a command it lists all of them.

## Set up

Install Blood 0.0.22 with its [installer](https://github.com/anomalyco/blood#install) and check `blood --version`. On Windows it also needs Clang 16 or newer, the MSVC build tools and the Windows SDK.

The first run compiles the tools into `.ink-local/inkdev`. Later runs notice changed sources and rebuild. If they don't compile, you see the errors and the last working version runs, so an unfinished edit doesn't stop other agents in the checkout.

## Change a tool

Run `blood check`, `blood test` and `blood lint` in this folder. `dev/` has builds, windows and the watcher. `verify/` takes captures. `design/` compares them. `boards/` draws the component library and the native-state studies.

Launchers in other worktrees share `%LOCALAPPDATA%\InkDev`. Keep the record names in [records.blood](dev/records.blood) and hold lock files open while you use them, because older PowerShell launchers rely on both.
