# Building on macOS

For a packaged build, open `Ink-macOS-arm64.dmg` and drag Ink into Applications. `Ink-macOS-arm64.zip` has the same `Ink.app`. It requires Apple Silicon and macOS 14 or newer. For a development build, choose **Run workflow** in [Build Ink](https://github.com/Stormix/ink/actions/workflows/build.yml) and download either one from the completed run within 14 days.

The app is ad hoc signed for development. It has no Developer ID signature or Apple notarization, so Gatekeeper may require approval. Its command-line tools live in `Ink.app/Contents/MacOS`. Leave the script worker beside the editor.

## Build

You need an Apple Silicon Mac, [Rust](https://rustup.rs) stable 1.100 or later, and Apple's Command Line Tools (`xcode-select --install`). The first build downloads the locked dependencies.

Copy the source checkout to the Mac, excluding `target/` and `.ink-local/`. From its root, run

```sh
cargo build --workspace --locked
INK_DATA_DIR="$PWD/.ink-local/mac" ./target/debug/ink --demo
```

`INK_DATA_DIR` keeps this first run away from your real designs. The programs are `ink`, `ink-mcp`, `ink-host`, `ink-cli` and `ink-script-worker`, all in `target/debug`. Keep them together, because scripts need the worker beside the program that starts it.

The local Cargo command produces bare executables. The workflow packages them together with `ink-pen`. It also makes the disk image with [dmgbuild](https://dmgbuild.readthedocs.io), from the layout in `packaging/macos/dmg`. The `.ink` file association is not set up.

## What differs from Windows

| Area | On macOS |
| --- | --- |
| Agent connections | Unix domain sockets in an `ink` folder inside the user's system cache folder. The folder must belong to the user and be closed to everyone else, or Ink refuses to use it. Both ends also check that the other runs as the same user. Nothing listens on the network |
| Data | `~/Library/Application Support/Ink`, or `INK_DATA_DIR` |
| Preferences | `~/Library/Application Support/dev.ink.editor`, also when `INK_DATA_DIR` is set |
| Open files | The lock works between Ink programs only. Another program can still write to an open design. Ink checks for that just before it replaces the file, which leaves a very short gap |
| Web tools | `--browser chrome` and `edge` look in `/Applications` and `~/Applications`. A helper shell ends the browser's process group when `ink-mcp` stops or crashes. A process that leaves the group is not covered. Chromium can leave small folders in the temporary folder |
| Images from the web | Downloaded with `/usr/bin/curl`, with the same limits. It does not use the proxy from System Settings |
| Shortcuts | Use Command for editor commands and Option for Alt. Press ? on the canvas to search the [Mac shortcuts](#mac-shortcuts) |
| Screen color picker | Not available, so its button is hidden |
| Pen connection | The Pen app is not found automatically. Importing and exporting files does not need it |

## Mac shortcuts

Home has its own shortcut. Document tabs are numbered from 1, starting on the left.

| Action | Keys |
| --- | --- |
| Search commands or find a layer | ⌘P or ⌘F |
| Home or new design | ⌘N or ⌘⇧N |
| Previous or next design | ⌘⇧[ or ⌘⇧] |
| Select a design by position or jump to the last | ⌘1 through ⌘8 or ⌘9 |
| Move the active tab left or right | Control+Shift+Page Up or Page Down |
| Frame tool or cut path while editing points | A or F for a frame, X to cut |
| Clear selection or select the parent | Escape or ⇧Return |
| Ungroup | ⌘⌫ or ⌘⇧G |
| Add or remove auto layout | ⇧A or ⌥⇧A |
| Create a component or turn it back into a layer | ⌘⌥K |
| Detach an instance | ⌘⌥X |
| Copy as HTML | ⌘⌥C |
| Align text left, centre, right or justified | ⌘⌥L, ⌘⌥T, ⌘⌥R or ⌘⌥J |
| Toggle the pixel grid or pixel snapping | ⌘' or ⌘⇧' |
| Zoom at the pointer | ⌘ and scroll |
| Present slides | ⌘Return |

⌘K still opens the command palette. Control+Tab and Control+Shift+Tab still switch designs. macOS uses ⌘Tab to switch apps.

## Checked so far

On Windows, `cargo check --locked --workspace --target aarch64-apple-darwin` passed with Clang, llvm-ar and Zig 0.14.1’s macOS C headers for QuickJS.

A type check does not link or run anything.

## Check first on a Mac

1. The build finishes, `ink --demo` draws a window, Command+P opens the palette and Command+S opens the save dialog.
2. `ink-mcp` finds the open design, also from a harness that runs commands in a sandbox. A sandbox may block the socket folder.
3. After force-quitting Ink, the next start removes the old socket.
4. A script runs.
5. Saving, renaming, and renaming only the case of a file name work.
6. A web page opens, and no browser process remains after `ink-mcp` is killed.
