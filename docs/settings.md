# Settings and commands

## First run

On the Welcome screen, open an existing file or continue to compare dark and light. Drag the divider or focus it and use the left and right arrow keys. You can change your choice later under **Settings → Look and canvas**.

Before choosing a theme, you can pick a [shortcut preset](#shortcut-presets). The example shows the keys for Frame, Rectangle and Ellipse. If you skip this step, Ink keeps your current shortcuts.

The Agents step opens a sample design so you can try a connection. **Let new agents edit in this window** sets the [starting permission](agents.md#check-the-connection) for agents that join afterwards. Choose **Do this later** to continue without connecting.

Press Escape to go back one step. **Skip setup** takes you straight to the choice of a new design, the sample, an import or Home. Ink closes the sample if you leave it untouched and choose another starting point.

Ink skips setup when you start it with a file or an option, when `INK_DATA_DIR` is set or when you already have saved preferences or recent designs. To see it again, choose **Run setup again** in the command palette or start Ink with `--setup`.

## Updates

Ink looks for a new version shortly after it starts and once a day after that, unless it was started with an option or with `INK_DATA_DIR` set. It shows **Update** beside the window’s buttons when there is one, and installs nothing until you press it. The portable ZIP and the macOS app open the download page instead. To look now, choose **Ink → Check for updates…** or **Check now** under **Settings → About → Updates**. **Look for new versions** in the same place turns the daily check off. A check sends GitHub an ordinary web request without any details about you.

Updates are signed. See [how Ink checks them](releasing.md#updates).

## What’s new

**Settings → About → What’s new** lists what changed in every version up to the one you have, newest first. **Ink → What’s new** opens it too. The first time a new version starts, Ink says so at the bottom of the window with a **What’s new** button, and leaves your place alone. A first install says nothing.

The notes come with the program, so they need no connection. **All releases** opens the download page.

## About

**Settings → About** has the version, with the commit and its day in a release. **Copy details** copies the version and your system for a report. From there you can open the website, the source code, the licences of what Ink includes and a new issue with your version filled in.

`ink-cli --version`, `ink-mcp --version` and `ink-host --version` print their version. `ink --version` does too where the editor has somewhere to print, such as in Terminal on a Mac or when its output is piped.

## Font downloads

When an import lacks fonts that are on Google Fonts, Ink [downloads them into the design](type.md#downloads-for-imports). To change this, turn **Download fonts for imports** on or off under **Settings → Files**, or press Ctrl K and choose **Turn font downloads for imports on or off**.

## Shortcut presets

Press **?** on the canvas or open **Settings → Shortcuts**. Choose a **Shortcut preset** to use it across all tabs. Ink remembers your choice and any changes you make to each preset on this computer.

These are the starting keys for each preset.

| Preset | Frame | Rectangle | Ellipse | Scale |
| --- | --- | --- | --- | --- |
| Ink | F | R | O | K |
| Figma | F or A | R | O | K |
| Adobe Illustrator | Shift+O | M | L | S |
| Adobe Photoshop | F | U | O | K |
| Pencil | A or F | R | O | K |

Search for a command or key, then switch presets to compare the results. Each preset changes a subset of Ink’s shortcuts. For example, **Shift+R** toggles rulers in Figma and rotates the selection in Ink. With Pencil, **Ctrl+P** opens the command palette and **Ctrl+K** opens Chat.

On macOS, use Command for Ctrl and Option for Alt. The Ink and Photoshop presets also accept **A** for Frame on Mac. See [Mac shortcuts](macos.md#mac-shortcuts) for tab navigation.

### Change one shortcut

1. In **Settings → Shortcuts**, choose a preset and search for a command.
2. Select its keys or **Add shortcut**, then press the combination you want. If Ink names another command that uses those keys, choose a different combination or clear the other command’s shortcut first.
3. Press **Enter** or choose **Save**. **Escape** cancels. The new shortcut replaces all the keys listed for that command.

Ink marks changes as **Custom**. Switch presets and come back to pick up where you left off. Gestures and shortcuts that depend on what you’re editing are read-only. You can always press **?** on the canvas to open the list.

To leave a command without a shortcut, select its keys and choose **Clear**. To restore its original keys, choose **Reset**. If you’ve reassigned one of those keys, free it first. To undo all changes to the current preset, choose **Reset shortcuts** and confirm. Other presets keep their changes.

## Finding things

These are the Ink defaults on Windows. On macOS, Command+P opens the palette.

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
| Look and canvas | [Colour themes](#colour-themes), motion, wide colour, the compact inspector, panel sizes and canvas controls |
| Files | Automatic saving, font downloads for imports and local edit activity |
| Agents | Chat providers, pasted links, agent names, and the way to **Connect a coding tool** and **Agent permissions** |
| Voice | Microphone, what the shortcut does, cleanup, the dictionary and the speech model |
| Shortcuts | Shortcut presets, custom keys and a searchable list of commands and gestures |
| About | Version, website, source code, licences, updates and release notes |

Type in **Find a setting** to search across sections. In a narrow window, the sidebar shows icons. Choose the magnifying glass to open the same search field. Ctrl / opens Shortcuts.

Under **Look and canvas**, choose **More canvas settings** (**Show canvas** in a narrow window) to adjust scrolling, zoom direction, momentum, snapping, the pixel grid and arrow key distances.

**Canvas rulers** show measurements along the top and left edges. They’re off by default. With the Ink shortcut preset, press Alt+R (Option+R on Mac) to show or hide them. You can also right-click an empty area of the canvas and choose **Show or hide rulers**.

Use the arrow beside a changed setting to restore its default. **Reset look** restores the appearance, palette choices, motion, compact inspector and wide colour. Canvas settings have their own **Reset section**, including the ruler switch. Resetting Files changes automatic saving and font downloads. Resetting Agents restores link and naming preferences. Resets keep your programs, dictionary, imported themes and edit activity. If Ink can’t save a change, check that you can write to the preferences folder.

To clear activity, open the design and go to **Files → Privacy → Clear activity…**. Check the design name before you confirm. Ink permanently removes local edit activity for that design and its current recovery copy. Your design, undo history, checkpoints and other designs’ activity stay intact.

Under **Agents**, Ink lists installed copies of Claude Code, Codex and OpenCode alongside your saved programs. You can also [connect your T3 Code accounts](agents.md#use-your-t3-code-accounts). T3 Code manages its models, tools and Scratch threads.

For a standalone program, leave **Model** blank to use its default. All tabs share these settings. Editing or removing a program ends its conversations across tabs. Keep credentials out of the plain-text settings.

To use Ink from a coding tool such as Claude Code, Codex or Cursor, choose **Connect** beside **Connect a coding tool** or search for **Connect an agent** with Ctrl K. Ink shows the file and the lines it will [add or remove](agents.md#let-ink-add-itself). It hides unrelated values and checks the file again before writing. **Defaults and files** controls access for new agents, folders for copies and read access to library files.

For both T3 Code and standalone programs, choose **Chat only**, **Review only** or **Can edit** beside the message field. [Canvas access](agents.md#canvas-tools) starts with **Can edit**. Turn the skills that come with Ink on or off under **Skills that come with Ink**. Sharing a tab with T3 Code saves its summary and tool results in Scratch.

Under **Voice**, choose a microphone, what the shortcut does and how the text is cleaned up. See [Dictate a message](agents.md#dictate-a-message).

Chat **History** belongs to the open tab. Closing the tab clears its conversations and drafts from Ink.

Momentum smooths a notched mouse wheel and lets the canvas coast after a Hand drag. Touchpads use the momentum Windows gives them. Reduced motion turns Ink’s own momentum off, and [motion styles](motion.md#reduced-motion) play their versions for it.

## Colour themes

Ink uses **Ink Dark** and **Ink Light** by default. Choose **System** to follow your computer or **Light** or **Dark** to keep one appearance. Designs keep their own colours.

Open **Settings → Look and canvas → Other colors** or press **Ctrl K** and search for **Other colors**. Pick a palette for each appearance. **Blume Soft** keeps its violet accents and **Ink Classic** its original graphite grey. Ink keeps your existing palette choices and imported themes when you upgrade or switch appearances.

Choose **Wet ink** under **Dark colors**. If the editor is light, choose **Dark** under Appearance to see it. Point at a tool to fill it with ink. While an agent works, the message box takes on its colours. Choose **Canvas → Ink moves → Still** in Settings to turn off the waves.

On Home, drag the corner of **New sheet** to set a custom size. Drag across the day to see earlier versions of a design. Opening a preview leaves the current version intact. To try the first sheet drawing exercise, press **Ctrl K** and choose **Run setup again**.

To use a T3 Code theme, export its JSON or copy the JSON from [T3 Themes](https://t3themes.com) into a local `.json` file. Choose **Import T3 theme…** and select the file. Ink uses it for the appearance on screen, or for the only one it has. A theme with both appearances shows in both rows. While an imported dark theme is in use, **Lift pure black to near-black** softens the darkest surfaces across imported themes. The bin under an imported theme removes it from both rows.

Ink reads version 1 theme files up to 1 MiB. It saves the name and supported colours in its settings, so the file can be moved or deleted. Ink derives missing colours and may adjust contrast for readability. Custom CSS, images, syntax highlighting and terminal colours are ignored.

## For contributors

- **Settings** are drawn by `settings/window.rs`. Each section's rows are in `settings/preferences.rs`: wrap a row in `found` with a title and extra words so that search finds it, give it a `get` and a `put` so that it can go back to its default, and add its field to `restore`.
- **Commands** live in `ACTIONS` lists that `settings/actions.rs` joins. `Action::bindings` checks the current preset’s overrides by command ID, then its preset keys and finally the Ink defaults. An empty override clears the shortcut. A leading `~` in `keys` marks keys handled elsewhere and makes that command read-only.
- **Text** goes through `settings::t`, `tf` for slots and `tn` for counts. The interface is English only. Shared widgets call `t` on their own labels, and `select_names` leaves user content alone.
- **Theme** colours come from `design/ink-ui.tokens.json`. See [Change the theme](../design/README.md#change-the-theme). `theme/roles.rs` maps T3 colours to Rune Kit and Ink canvas tokens. Read `kit()` and `ink()` every frame so live previews take effect.
