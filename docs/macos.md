# Building on macOS

Download `Ink-macOS-arm64.dmg` from [GitHub Releases](https://github.com/Stormix/ink/releases), open it and drag Ink into Applications. `Ink-macOS-arm64.zip` has the same `Ink.app`. It requires Apple Silicon and macOS 14 or newer.

The app is ad hoc signed for development. It has no Developer ID signature or Apple notarization, so Gatekeeper may require approval. Its command-line tools live in `Ink.app/Contents/MacOS`. Leave both workers beside the editor.

## Updates

Keep the app named `Ink.app` in `/Applications` or `~/Applications`. You need write access to the app and its containing folder. If you run Ink from a disk image or another location, the update button opens the release page. Drag the new copy into Applications.

Choose **Update** to download the Apple Silicon ZIP. Ink verifies the signed release information, ZIP size and checksum, then checks the app identifier, version and code signature before closing. Rune replaces the whole bundle, including the command-line tools. It keeps the old copy until the replacement starts and rolls back if launch fails. Apple may still ask you to approve an ad hoc signed build, and macOS asks for the microphone again after an update.

## Build

You need an Apple Silicon Mac, [Rust](https://rustup.rs) stable 1.100 or later, Apple's Command Line Tools (`xcode-select --install`) and [CMake](https://cmake.org/download/), which builds the speech engine. The first build downloads the locked dependencies.

Copy the source checkout to the Mac, excluding `target/` and `.ink-local/`. From its root, run

```sh
cargo build --workspace --locked
INK_DATA_DIR="$PWD/.ink-local/mac" ./target/debug/ink --demo
```

`INK_DATA_DIR` keeps this first run away from your real designs. The programs are `ink`, `ink-mcp`, `ink-host`, `ink-cli`, `ink-script-worker` and `ink-voice-worker`, all in `target/debug`. Keep them together, because scripts and voice input need their workers beside the program that starts it.

The local Cargo command produces bare executables. The workflow packages them together with `ink-pen`. It also makes the disk image with [dmgbuild](https://dmgbuild.readthedocs.io), from the layout in `packaging/macos/dmg`. The `.ink` file association is not set up.

## What differs from Windows

| Area | On macOS |
| --- | --- |
| Agent connections | Unix domain sockets in an `ink` folder inside the user's system cache folder. The folder must belong to the user and be closed to everyone else, or Ink refuses to use it. Both ends also check that the other runs as the same user. Nothing listens on the network |
| Data | `~/Library/Application Support/Ink`, or `INK_DATA_DIR` |
| Settings | `~/Library/Application Support/dev.ink.editor`, also when `INK_DATA_DIR` is set |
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
7. Dictation asks for the microphone, transcribes on the GPU, and says so clearly after access is denied.
8. Double-clicking an `.ink` file in Finder opens it in Ink, in a new tab when Ink is already running. The packaged app declares the file type in `Info.plist`, which has not been tried on a Mac yet.
