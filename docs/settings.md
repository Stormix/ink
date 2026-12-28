# Settings and commands

## First run

The first time Ink starts, it offers a short setup: colours, an agent to connect and a place to start. Every step can be skipped and changes ordinary preferences. To see it again, press Ctrl K and choose **Run setup again**, or start Ink with `--setup`.

It doesn’t show when Ink is started with a file or an option, when `INK_DATA_DIR` is set, or once there are saved preferences or recent designs. The Connect step opens the sample design, because agents can only connect while a design is open. Leaving the setup closes the sample unless someone edited it.

## Updates

Ink looks for a new version shortly after it starts and once a day after that, unless it was started with an option or with `INK_DATA_DIR` set. It shows **Update** beside the window’s buttons when there is one, and installs nothing until you press it. The portable ZIP and the macOS app open the download page instead. To look now, choose **Ink → Check for updates…** or **Check now** under **Settings → Updates**. **Look for new versions** in the same place turns the daily check off. A check sends GitHub an ordinary web request without any details about you.

Checks find nothing until Ink’s releases are public. See [Releasing Ink](releasing.md#updates).

## What’s new

**Settings → What’s new** lists what changed in every version up to the one you have, newest first. **Ink → What’s new** opens it too. The first time a new version starts, Ink says so at the bottom of the window with a **What’s new** button, and leaves your place alone. A first install says nothing.

The notes come with the program, so they need no connection. **All releases** opens the download page.

## About

**Settings → About** has the version, with the commit and its day in a release. **Copy details** copies the version and your system for a report. From there you can open the website, the source code, the licences of what Ink includes and a new issue with your version filled in.

`ink-cli --version`, `ink-mcp --version` and `ink-host --version` print their version. `ink --version` does too where the editor has somewhere to print, such as in Terminal on a Mac or when its output is piped.

## Font downloads

When an import lacks fonts that are on Google Fonts, Ink [downloads them into the design](type.md#downloads-for-imports). To change this, turn **Download fonts for imports** on or off under **Settings → Files**, or press Ctrl K and choose **Turn font downloads for imports on or off**.

## Finding things

On macOS, use [Mac shortcuts](macos.md#mac-shortcuts). Command+P opens the palette.

| To | Press |
| --- | --- |
| Search commands, settings and pages | Ctrl K |
| Find a layer by name, text or ID | Ctrl F, then Enter and Shift Enter to step |
| Step through matches from the canvas | F3 and Shift F3 |
| See and search every shortcut | Ctrl / or ? |
| Open settings | Ctrl , |

A command that can’t run now stays in the palette with the reason beside it. Pages appear once you type.

Layer search covers the current page, including layers inside instances and closed groups. The list shows the matches and the layers they are in. A match outside the name shows the text or ID that matched.

## Panels

Drag the inner edge of a side panel to resize it. Double-click the edge for the usual width. Ctrl Shift I switches the inspector between its full and compact views. Compact shows position, size and fill. Press an inspector section’s title to fold it. Export starts folded. Ink remembers panel sizes and which sections you open. Right-click a single layer and choose **Copy layer ID** to copy its identifier.

## Numbers

Number fields take sums with `+ - * /` and brackets, such as `(100-8)/2`. A decimal comma works too. Padding takes one, two or four values, and each can be a sum. Text that isn’t a number is reported and the field goes back to its value.

## Settings

Press Ctrl , or choose **Ink → Settings…**. The sections are on the left and Ink opens the one you last looked at. A change applies at once and is shared by every tab. An Ink process that is already running reads it when it next starts. Settings are saved in `%APPDATA%\dev.ink.editor\prefs.json`.

| Section | What it has |
| --- | --- |
| Appearance | Theme, motion, [colour themes](#colour-themes), the compact inspector, a reset for panel sizes and wide colour |
| Canvas | Wheel behaviour, zoom direction, scroll speed, momentum, snapping, the pixel grid and nudge distances |
| Files | Automatic saving and font downloads for imports |
| Agents | Chat providers, pasted links, agent names, and the way to **Connect a coding tool** and **Agent permissions** |
| Voice | Microphone, what the shortcut does, cleanup, the dictionary and the speech model |
| Shortcuts | Every command and gesture with its keys |
| Updates | Your version, **Check now** and the daily check |
| What’s new | Release notes |
| About | Version, website, source code and licences |

- **Search.** Type in **Search settings** to see matching settings from every section, with their controls. A match that is a whole section, such as **Voice input**, has **Show**. In a narrow window the sections are icons and the search button opens the command palette.
- **Defaults.** A setting that differs from its default has a small arrow beside its control that puts it back. **Reset section** at the top does the same for a whole section. Chat providers, the dictionary and imported themes are yours, so neither removes them.
- **Shortcuts.** Ctrl / opens Shortcuts. The keys that open a section work inside the window too.

Under **Agents**, Ink lists installed copies of Claude Code, Codex and OpenCode alongside your saved programs. You can also [connect your T3 Code accounts](agents.md#use-your-t3-code-accounts). T3 Code manages its models, tools and Scratch threads.

For a standalone program, leave **Model** blank to use its default. All tabs share these settings. Editing or removing a program ends its conversations across tabs. Keep credentials out of the plain-text settings.

To use Ink from a coding tool of your own, such as Claude Code, Codex or Cursor, choose **Connect a coding tool** or search for **Connect an agent** with Ctrl K. Ink shows which clients are on this computer and whether it is in each one’s MCP settings. It can [add or remove its entry](agents.md#let-ink-add-itself) after showing you the file and the lines that change. It keeps what it wrote in `agent-clients.json` in its data folder, to put a file back exactly on **Remove…**.

For both T3 Code and standalone programs, choose **Chat only**, **Review only** or **Ask to edit** beside the message field. [Canvas access](agents.md#canvas-tools) starts off. Sharing a tab with T3 Code saves its summary and tool results in Scratch.

Under **Voice**, choose a microphone, what the shortcut does and how the text is cleaned up. See [Dictate a message](agents.md#dictate-a-message).

Chat **History** belongs to the open tab. Closing the tab clears its conversations and drafts from Ink.

Momentum smooths a notched mouse wheel and lets the canvas coast after a Hand drag. Touchpads use the momentum Windows gives them. Reduced motion turns Ink’s own momentum off, and [motion styles](motion.md#reduced-motion) play their versions for it.

## Colour themes

Open **Settings → Appearance**, or press **Ctrl K** and search for **Colour themes**. **Dark colours** and **Light colours** each show their palettes as small pictures of the editor. Click one to use it. The change applies at once, and your **System**, **Light** or **Dark** setting still decides which of the two is on screen. Designs keep their own colours.

**Blume Soft** is the default dark palette, with a near-black canvas and violet accents. Select **Ink Classic** for the original graphite grey. **Ink Light** is the default light palette.

To use a T3 Code theme, export its JSON or copy the JSON from [T3 Themes](https://t3themes.com) into a local `.json` file. Choose **Import T3 theme…** and select the file. Ink uses it for the appearance on screen, or for the only one it has. A theme with both appearances shows in both rows. While an imported dark theme is in use, **Lift pure black to near-black** softens the darkest surfaces across imported themes. The bin under an imported theme removes it from both rows.

Ink reads version 1 theme files up to 1 MiB. It saves the name and supported colours in its settings, so the file can be moved or deleted. Ink derives missing colours and may adjust contrast for readability. Custom CSS, images, syntax highlighting and terminal colours are ignored.

## For contributors

- **Settings** are drawn by `settings/window.rs`. Each section's rows are in `settings/preferences.rs`: wrap a row in `found` with a title and extra words so that search finds it, give it a `get` and a `put` so that it can go back to its default, and add its field to `restore`.
- **Commands** live in `ACTIONS` lists that `settings/actions.rs` joins. One entry supplies the palette, the shortcut reference and the key press. A leading `~` in `keys` marks keys handled elsewhere.
- **Text** goes through `settings::t`, `tf` for slots and `tn` for counts. The interface is English only. Shared widgets call `t` on their own labels, and `select_names` leaves user content alone.
- **Theme** colours live in `theme.rs`. Tune `BLUME_SOFT` for the default dark palette and `seed` for Classic and Light. `theme/roles.rs` maps T3 colours to Rune Kit and Ink canvas tokens. Read `kit()` and `ink()` every frame so live previews take effect.
