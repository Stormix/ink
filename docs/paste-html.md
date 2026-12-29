# Paste HTML

On Home, choose **Paste HTML** to start a new draft. In an open design, press **Ctrl+K** on Windows or **⌘K** on Mac and search for **Paste HTML** to add layers to the current page. Your usual paste shortcut still works as before.

1. Paste markup into the field, or choose **Paste from clipboard** after copying part of a web page. Include any CSS the fragment needs in a `<style>` block or inline. Ink supplies [local defaults for common Tailwind classes](paste-html-utilities.md).
2. Choose **Preview**. Check the destination, the layer count and what Ink had to change. **Back** lets you edit the markup. Closing the preview leaves the document alone.
3. Choose **Create draft** or **Add layers**. Ink selects the imported frame. Undo once to remove the import, including its new assets and variables.

Ink lays out the fragment at 1280 × 800 px. One element becomes the import root. Several elements share one enclosing frame. Ink checks rows, columns and grids against the positions Chromium measured. When a layout would shift, for example in a grid with unequal column widths, Ink keeps the children at their measured positions.

## Read the preview

The picture shows the sanitized HTML in Chromium. The list below it identifies rasterized elements, missing fonts, blocked resources, skipped styles and classes without local defaults. Your own CSS can still style those classes.

Ink links colors and lengths to variables when it can verify that the property follows a CSS variable on `:root`. Other values stay literal. If `--ink` matches an existing variable named `ink`, Ink can reuse it. If the values differ, the preview shows the new name, such as `ink 2`. Browser on Canvas and the Browser panel also ask you to review name conflicts before importing layers.

If the page changes while you review it, go back and preview again. Switching documents closes the dialog.

## What stays local

Ink uses Chrome or Edge if installed. If neither is available, the dialog offers to download Chromium. Each preview runs in a separate offline browser context. Pasted HTML cannot run scripts, navigate, open files or load remote resources. For JSX or a component that needs JavaScript, copy its rendered HTML or open the running app in **Browser on Canvas**.

Paste up to 2 MiB of markup, including at most 256 KiB of CSS. A fragment can contain up to 4,096 elements nested at most 64 levels deep. A preview can produce up to 1,500 layers. If Chromium takes longer than 20 seconds, try a smaller section.
