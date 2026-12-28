# Settings and commands

## First run

The first time Ink starts, it offers a short setup: colours, an agent to connect and a place to start. Every step can be skipped and changes ordinary preferences. To see it again, press Ctrl K and choose **Run setup again**, or start Ink with `--setup`.

It doesn’t show when Ink is started with a file or an option, when `INK_DATA_DIR` is set, or once there are saved preferences or recent designs. The Connect step opens the sample design, because agents can only connect while a design is open. Leaving the setup closes the sample unless someone edited it.

## Updates

Ink looks for a new version shortly after it starts and once a day after that, unless it was started with an option or with `INK_DATA_DIR` set. It shows **Update** beside the window’s buttons when there is one, and installs nothing until you press it. The portable ZIP and the macOS app open the download page instead. To look now, press Ctrl K and choose **Check for updates**. **Preferences → Look for new versions** turns the daily check off. A check sends GitHub an ordinary web request without any details about you.

Checks find nothing until Ink’s releases are public. See [Releasing Ink](releasing.md#updates).

## Font downloads

When an import lacks fonts that are on Google Fonts, Ink [downloads them into the design](type.md#downloads-for-imports). To change this, press Ctrl K and choose **Turn font downloads for imports on or off**.

## Finding things

On macOS, use [Mac shortcuts](macos.md#mac-shortcuts). Command+P opens the palette.

| To | Press |
| --- | --- |
| Search commands, settings and pages | Ctrl K |
| Find a layer by name, text or ID | Ctrl F, then Enter and Shift Enter to step |
| Step through matches from the canvas | F3 and Shift F3 |
| See and search every shortcut | Ctrl / or ? |
| Open preferences | Ctrl , |

A command that can’t run now stays in the palette with the reason beside it. Pages appear once you type.

Layer search covers the current page, including layers inside instances and closed groups. The list shows the matches and the layers they are in. A match outside the name shows the text or ID that matched.

## Panels

Drag the inner edge of a side panel to resize it. Double-click the edge for the usual width. Ctrl Shift I switches the inspector between its full and compact views. Compact shows position, size and fill. Press an inspector section’s title to fold it. Export starts folded. Ink remembers panel sizes and which sections you open. Right-click a single layer and choose **Copy layer ID** to copy its identifier.

## Numbers

Number fields take sums with `+ - * /` and brackets, such as `(100-8)/2`. A decimal comma works too. Padding takes one, two or four values, and each can be a sum. Text that isn’t a number is reported and the field goes back to its value.

## Preferences

Under **Agents → Chat providers**, Ink lists installed copies of Claude Code, Codex and OpenCode alongside your saved programs. You can also [connect your T3 Code accounts](agents.md#use-your-t3-code-accounts). T3 Code manages its models, tools and Scratch threads.

For a standalone program, leave **Model** blank to use its default. All tabs share these settings. Editing or removing a program ends its conversations across tabs. Keep credentials out of the plain-text settings.

To use Ink from a coding tool of your own, such as Claude Code, Codex or Cursor, search for **Connect an agent** with Ctrl K. Ink shows which clients are on this computer and whether it is in each one’s MCP settings. It can [add or remove its entry](agents.md#let-ink-add-itself) after showing you the file and the lines that change. It keeps what it wrote in `agent-clients.json` in its data folder, to put a file back exactly on **Remove…**.

For both T3 Code and standalone programs, choose **Chat only**, **Review only** or **Ask to edit** beside the message field. [Canvas access](agents.md#canvas-tools) starts off. Sharing a tab with T3 Code saves its summary and tool results in Scratch.

Under **Agents → Voice input**, choose a microphone, what the shortcut does and how the text is cleaned up. See [Dictate a message](agents.md#dictate-a-message).

**History** belongs to the open tab. Closing the tab clears its conversations and drafts from Ink.

Theme, motion, wheel behaviour, scroll speed, zoom direction, momentum, snapping, pixel grid, nudge distances and autosave. They are saved in `%APPDATA%\dev.ink.editor\prefs.json` and shared by every tab. An Ink process that is already running reads them when it next starts.

Momentum smooths a notched mouse wheel and lets the canvas coast after a Hand drag. Touchpads use the momentum Windows gives them. Reduced motion turns Ink’s own momentum off, and [motion styles](motion.md#reduced-motion) play their versions for it.

## Colour themes

Press **Ctrl K** and search for **Colour themes**, or open **Preferences → Colour themes → Choose or import…**. Pick a palette for **Dark** and **Light** separately. The preview changes the entire editor. **Save** keeps both choices and **Cancel** restores the previous colours. Your **System**, **Light** or **Dark** setting still determines which palette is active. Designs keep their own colours.

**Blume Soft** is the default dark palette, with a near-black canvas and violet accents. Select **Ink Classic** for the original graphite grey. **Ink Light** is the default light palette.

To use a T3 Code theme, export its JSON or copy the JSON from [T3 Themes](https://t3themes.com) into a local `.json` file. Choose **Import T3 theme…** and select the file. If it has both appearances, select it in each mode you want to use. For dark imports, **Lift pure black to near-black** softens the darkest surfaces across imported themes. To remove an import, select it, choose **Remove imported theme** or **Remove from both appearances**, then save.

Ink reads version 1 theme files up to 1 MiB. It saves the name and supported colours in preferences, so the file can be moved or deleted. Ink derives missing colours and may adjust contrast for readability. Custom CSS, images, syntax highlighting and terminal colours are ignored.

## For contributors

- **Commands** live in `ACTIONS` lists that `settings/actions.rs` joins. One entry supplies the palette, the shortcut reference and the key press. A leading `~` in `keys` marks keys handled elsewhere.
- **Text** goes through `settings::t`, `tf` for slots and `tn` for counts. The interface is English only. Shared widgets call `t` on their own labels, and `select_names` leaves user content alone.
- **Theme** colours live in `theme.rs`. Tune `BLUME_SOFT` for the default dark palette and `seed` for Classic and Light. `theme/roles.rs` maps T3 colours to Rune Kit and Ink canvas tokens. Read `kit()` and `ink()` every frame so live previews take effect.
