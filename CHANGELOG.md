## 0.2.7 (2026-12-28)

### Features

- Open websites beside your design. Choose the globe at the top for a browser with tabs, an address bar and page widths. Paste a link into Chat and the page opens with a picture of it in your message, or click a link in a message. **Capture** sends the visible part, the full page or one element to Chat, or adds it to the canvas. A capture is one image of the page as it looks on a desktop screen, unless you choose another page width. The agent gets a long page in readable parts. A full-page picture scrolls through first and waits for animations, so sections that appear on scroll are in it. The first time, Ink offers to download a small copy of Chromium unless Chrome or Edge is installed. Browser on Canvas uses it too, loads what a page needs from other public sites, and has a button in the toolbar.
- Chat now lives in the left panel, in a tab beside Layers, Components and Slides. The message box stays under every tab, so you can write to an agent while you look through your layers. Hide the panel and chat becomes one line above the toolbar that opens into a conversation. The browser and the inspector have the right side to themselves. **Alt 4** shows Chat. Ink no longer opens a dialog when it finds no provider.
- Run scripts of any length. The 256 KiB limit on a script’s source is gone from Scripts, `ink-cli` and the agent tools.

## 0.2.6 (2026-12-27)

### Features

- Add images to a Chat message. Paste a screenshot or a copied image, drop image files on the chat, or choose **Add images**. Send up to eight with or without text. Each image’s name appears where you are typing, so you can say which one you mean. Click an image to see it full size, zoom in or save a copy. They go to Claude Code, Codex, T3 Code and ACP agents that read images, and stay out of your design.
- Type `@` in Chat to find a layer by the text it shows, as well as by its name or ID.

### Fixes

- Draw negative values below the zero line in the Bar chart preset.

## 0.2.5 (2026-12-27)

### Features

- Steer an active T3 Code or Claude Code reply from Ink chat. Press Enter to send a correction now or Ctrl+Enter (⌘Enter on macOS) to queue it for later.

## 0.2.4 (2026-12-26)

### Features

- Type `/` in Chat to find a skill and start it with `/skill:name`. Ink lists its own guides, skills in the design's project and the ones installed for Claude Code, Codex, OpenCode or in `~/.agents/skills`. It works with every provider.
- Animate the position, rotation, scale and opacity of layers with looping or one-off keyframes, all in one frame. Ask an agent to add motion, then play and pause it on the canvas with Alt+P while you keep editing. Agents can check any moment with `at_ms` in `capture`. Designs with motion don’t open in Ink 0.2.3 or older.

### Fixes

- Chat tabs and controls now share one row, leaving more room for messages. Choose **+** beside the tabs to start a new chat.

## 0.2.3 (2026-12-26)

### Features

- Open a live browser beside a frame, try the page at different widths, and bring selected elements into Ink as editable layers. Capture a viewport or review an image before pinning a request for an agent.
- Pin comments to layers or empty canvas with the Comment tool (C). Edit, resolve and reopen them in your design. Add one or all open comments to a chat and review the message before sending.
- Compare agent drafts on the canvas and accept or reject each one. Accepting one new frame keeps other independent drafts available. New chats with canvas tools start in Ask to edit.
- Type @ in chat to find and tag layers by name or ID, including layers inside collapsed groups. **Ask in Chat** opens the same chat with your selection tagged and keeps your unsent text.
- Attach a layer in chat, review a team’s plan and follow each agent’s work. Compare proposed edits with the original, apply or decline each change and restore an edit without losing unrelated work.
- Keep several chats open in each design. Switch tabs without losing drafts or interrupting replies, and reopen closed chats from History.
- Open **Chat** from the title bar to message Codex, Claude Code or a local ACP agent directly from Ink. Turn on canvas tools to let the provider work in the current tab while other MCP clients stay connected.
- Import a folder of SVGs as a searchable icon family. Use the icons in the picker, scripts and agent tools. Placed icons stay editable when you update or remove the family.
- Choose **Ask to edit** in a T3 Code or standalone chat to preview a new design with editable layers. Use **Review only** for feedback on the current tab. Chat now formats Markdown replies and keeps your messages as typed.
- Switch pages directly above the layer tree. Long page lists scroll independently, and the current page’s **…** menu holds its actions.
- Find Design system by name in the command palette or open it from Variables in the inspector. Search for presets by name or category, such as Bar chart or Patterns. Choosing a preset or opening a script file shows its inputs in Scripts. The script runs only when you choose Run script.
- Open **More tools** from the three vertical dots on the canvas toolbar to pin or unpin tools and restore the defaults. Ink remembers your pins and keeps tools that don't fit available in the menu.
- Export a prototype as one HTML file that anyone can click through in a browser, without Ink.
- Show a Hover or Pressed variant while you play a prototype. Make one from a component in a single step, or connect the ones a set already has. Agents can hover and press in `Play` too.
- Link layers to screens and play the design beside the canvas while you and your agents keep editing. Agents can wire a flow and test it with `Play` before committing. Designs with links don’t open in Ink 0.2.2 or older.
- Move layers to their new places between screens, variants and states with the **Move layers** transition. The inspector lists which layers belong together, and you can correct it.
- Open menus, dialogs and sheets on top of a screen, scroll long screens under a pinned header, and use keys, delays and the pointer as triggers while you play a prototype. Name starting points and see a screen with auto layout at other widths.
- Draw how layers look on hover, on press or while tests pass by editing the layers themselves, without a component or a second frame. Record a click-through in the player as a test, and Ink repeats it after edits and tells you when it stops working. Agents run the same tests with `Replay`.
- Type into fields, check boxes and make buttons depend on what someone entered while you play a prototype. Values belong to a screen or component, and the player can list them. Agents can fill in a form with `Play` to test it.
- Change a component’s variant on click, so toggles, checkboxes and tabs work while you play a prototype. Each instance keeps its own state.
- Choose your existing T3 Code providers and models in **Chat**. Connect Ink to send messages using T3’s sign-ins and see replies in Ink.
- Dictate chat messages with the microphone button or **Ctrl+Shift+D**. Ink downloads English speech models once and transcribes on your computer. It leaves out ums and false starts, and a dictionary teaches it names it gets wrong. Optional AI cleanup has the chat’s provider tidy the text first.

### Fixes

- Open Chat directly from the title bar. In Agents, choose a role for each connection or let it follow the window default. Manage shared permissions under Defaults & files. Pin the design system, fonts, scripts and imports from **More tools** on the toolbar.
- Give chat drafts more room and show context and provider limits beside the message only when the provider reports usage.
- Agent chat keeps your place as you read. Jump to the latest reply, copy an answer, or queue a follow-up while the agent works. Review team assignments, retry a failed task from its chat, and accept or reject a draft without scrolling past the preview.
- Choose a provider, model and supported reasoning or speed settings in one searchable chat menu. Refresh the model list from your local program, star favorites and switch models without losing your draft or changing other chats.
- Choose installed Claude Code, Codex and OpenCode alongside T3 Code in chat. Switch between agents in tabs, inspect tool calls and context usage, and compare proposed edits before applying them.
- Chat shows when agent permissions limit a conversation to review. Draft in Chat puts your brief first, reopens it in its original tab and asks for written feedback when previews are unavailable.
- Start with layers collapsed so you can see the top-level frames when you open a document.
- Select a frame and choose **Compare with build** to open a local comparison report. View the design and build side by side, overlay the differences or jump to an affected layer.
- Preview a component on hover or keyboard focus. Choose Previews beside search to browse thumbnails, or sort by Most used.
- Find local and linked components in the Components tab between Layers and Slides. Search for “assets” in the command palette to open it.
- Chat sits below the inspector on the right and keeps the message box at the bottom.
- Explore variations from a frame or a nested frame. Draft the brief in Chat or queue copies for connected editors. Review shows which copies are waiting, in progress or ready, with one handoff per recipient. You can change access without losing the brief and fit the whole set on the canvas.
- Explore variations now asks before granting a reviewer edit access across the window. Canceling leaves access unchanged. New directions keep the shared recipient or ask you to choose one.
- Select a frame to compare screen widths from **Position & size**. In **History**, switch between **All** and **Agents** beside the edit count without clearing your search.
- Edit Ink’s built-in theme in the shared Ink UI library or its token file. Sync propagates changes in either direction and lets you choose which value to keep if both sides changed. Sync on Save is opt-in and limited to the configured library.
- Follow tool calls, plans and subagents between messages as they happen. Open a teammate’s chat for their own tool history.
- Switch presets while a script runs without losing your inputs or seeing another script’s errors. Reopen the result in Scripts and return to your draft.
- Inspect affected layers and return to library review with your choices and canvas position intact. Ink asks you to choose again only for conflicts that changed.
- Ink disables Create component when a selected layer or its parent is locked. The inspector, menus and keyboard shortcut follow the same rule.
- Tab into Pages or Layers to see keyboard focus. Use Up and Down to move between rows, Enter to select, and Left or Right to collapse or expand a layer.
- Export clickable HTML from the Export menu or beside Play in the inspector. Both start on the same screen as Play. Record a frame’s first test directly from Tests in the inspector.
- See which screen a prototype starts on and choose one when the selection is unclear. Record another test above the saved tests or search for Record a test in the command palette.
- Drag the left or top edge of chat to resize it independently of the inspector. Ink remembers both sizes. Double-click either edge to reset it. Voice controls stay within reach in narrow chats.
- Review keeps progress and handoff actions in reach above Chat. In short windows, switch between the queue and your draft without losing your place.
- Show Review in the inspector while assignments or variations are open on any page. Return to Design after the last resolution. Find Review by searching for “Review” or “Requests” in the command palette.
- Search every layer that uses a variable or style. After inspecting one, press Esc to return to the same filtered row, page, zoom and selection.
- Read the lead’s reply first, then expand a single progress row to inspect assignments, open agent chats or retry failed tasks.
- When Ink UI token sync is enabled and a value changed in both places, Save shows the last synced value and lets you choose Code or Ink for each conflict. Choose Later to keep the design saved and defer syncing.
- Identify each round of variations in Layers, Review, Compare and copied handoffs. Open an identical waiting round from Explore, or copy a handoff and compare directions from the top of each round in Review.

## 0.2.2 (2026-12-25)

### Features

- Open Pen designs with Phosphor Regular, Bold and Fill and Material Symbols Rounded icons. Insert or replace them in the icon picker and keep their names and weights when saving for Pen.

## 0.2.1 (2026-12-25)

### Features

- Choose a naming style or a custom list in Preferences, rename connected agents in the Agents menu and decide whether agents can choose their own names.

### Fixes

- Keep the editor responsive when switching between Recovered work and a large design while agents edit other pages.
- Drag images more smoothly on pages in large multi-page designs.

## 0.2.0 (2026-12-25)

### Breaking Changes

- Agents with edit access must add new layers on the canvas. For previews of new layers, switch the agent to review access.
- Ink’s interface is now English only. Setup and Preferences no longer offer a language, and custom translations no longer load.

### Features

- Copy a layer reference for an agent and see which frames agents have reserved.
- Compare a frame at three widths and see where text or layers overflow.
- Manage variables, styles and themes together and share them through linked libraries.
- Undo individual edits and redo them even after reopening a design.
- Find commands in redesigned editor menus with new icons.
- The editor has a new layout. Drawing tools and zoom sit in a bar at the bottom, and Design, Requests and History share one panel on the right. Home opens with a sample you can try with an agent. Spacing, alignment and hover states are consistent throughout, in light and dark.
- Get a prompt to refresh linked images when their files change.
- On Apple Silicon, Ink can now download and install updates from GitHub Releases. Keep Ink.app in Applications and choose Update when a new version is available.
- Read MCP setup commands and JSON with syntax highlighting.
- Explore two to four versions of a frame with connected agents. Compare their work beside your current original, keep editable copies and discard individual versions.
- Pin a request to a layer, assign it to an agent and read replies on the canvas.
- Reuse a committed script with new inputs to create design variants.
- Search and copy supported text in exported PDFs.

### Fixes

- Choose an agent beside each direction and open a variation directly from Requests. Compare frames at the same scale, then keep, edit or discard the selected version.
- Renaming a design, page, variable or component property selects the old name, so typing replaces it. Search does the same when you press Ctrl+F again.
- Escape closes an open menu or list before it changes your selection. Cancelling a drag with Escape also puts the numbers in the inspector back.
- Keep imported files that have only variables or pages, even if you close them before editing.
- Keep frame sizes consistent in nested layouts and when padding exceeds a fixed size.
- The mouse wheel and trackpad scroll Layers, Design and Requests again. In a small window, setup, long request cards and lists of variables scroll too.
- Keep boards with empty pages when recovering them as drafts without undo history.
- Setup explains what a connected agent can read and send, and works from the keyboard.
