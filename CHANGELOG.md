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
