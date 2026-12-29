# Windows installer

`Ink-Setup-Windows-x64.exe` installs Ink for the current user, without an administrator. The macOS disk image is described in [Ink on macOS](macos.md).

## What it changes

| | Where | Default |
| --- | --- | --- |
| Programs and licences | `%LOCALAPPDATA%\Programs\Ink`, or another empty folder on this computer | |
| Start menu shortcut and entry in **Installed apps** | The user's Start menu and registry | Always |
| Open `.ink` files with Ink | `HKCU\Software\Classes` | On |
| Desktop shortcut | The user's desktop | Off |
| The folder on `PATH`, for `ink-cli` | The user's environment | Off |

Running a newer setup updates Ink in the same folder and starts from the earlier choices. To move Ink, remove it first.

## What it never does

- **Close a program.** While Ink or one of its tools runs from the folder, setup says what and waits for **Try again**. The exception is `ink-mcp.exe`, which agents keep running after Ink closes. An install or update moves its file aside, so connected agents carry on with the old one until their next session. A later run of setup deletes it. Removing Ink still waits for them.
- **Leave a half-finished install.** New files are complete before the old ones move. Cancelling, or any failure, puts the files, shortcuts and registry back. If the computer loses power while files are moving, the next run of setup repairs the folder first.
- **Replace or remove files it didn't install.** `ink-install.json` lists every installed file with its SHA-256. A file that differs from the list stops an update, and stays when Ink is removed. So does anything else in the folder.

## Removing Ink

Use **Installed apps** in Windows Settings. Drafts, recovered work, settings and downloaded speech models are kept unless you turn that off. If you do, setup deletes only the files Ink itself made in `%LOCALAPPDATA%\Ink` and `%APPDATA%\dev.ink.editor`. Designs you saved to files stay, and so does anything else you put in those folders. A folder set with `INK_DATA_DIR` is not touched.

Windows can't delete a running program, so the uninstaller works from a copy in the temporary folder. The next run of setup clears that copy.

## Command line

| | |
| --- | --- |
| `--quiet` | Installs or updates without a window. Exits with 1 and changes nothing when Ink is running |
| `--quiet --dir FOLDER` | Installs in another folder |
| `--update --after PID` | Used by Ink’s own updates. Waits for that process to end, installs, and opens Ink again |
| `--uninstall --quiet` | Removes Ink and keeps drafts and settings |
| `--pack FOLDER FILE` | Writes a complete setup with every file in a folder |

## For contributors

The code is in `crates/ink-setup`. A normal build makes a setup without files to install. The [release workflow](../.github/workflows/build.yml) packs it with the same files as the ZIP.

A development build refuses to touch your account. Set `INK_SETUP_SANDBOX` to an absolute folder, and it uses that for the programs, shortcuts, drafts and a private registry file.

```powershell
$env:INK_SETUP_SANDBOX = "$PWD\.ink-local\setup-sandbox"
.\target\debug\ink-setup.exe --pack FOLDER target\setup-test.exe
.\target\setup-test.exe
```

`FOLDER` needs `ink.exe`, `ink-mcp.exe`, `ink-host.exe`, `ink-cli.exe`, `ink-script-worker.exe`, `ink-image-worker.exe` and `ink-voice-worker.exe`.

To look at one screen, run `ink-setup.exe -- --snap screen.png --scene busy --settle`. `--list-scenes` names the others.
