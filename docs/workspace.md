# Workspace: Home, tabs, drafts and pages

`ink [FILE]... [--pipe NAME] [--demo]`

Without a file, Ink starts on Home. Each file opens in its own tab. A missing `.ink` file is created, and other formats are imported as drafts.

## Home

Under **Start from a copy**, choose **Player** to edit the album cover. **Somna · Booking**, **Somna · Night** and **Somna · Cabin** each open the same night train design with a different screen selected. Each click creates a separate local draft. You can work offline or choose **Connect an agent** to configure your coding tool.

To try the edit from the website, open **Somna · Booking**, select **Book couchette** and change its fill to `#F08F8F`. Play Booking and click through the three screens, or run the recorded prototype test. The [Somna v1 download](../apps/web/public/Somna-v1.ink) includes the same editable layers and test.

Search recent designs and drafts by name or location. Each row includes a preview of the first page. Sort by last opened, last edited, created, name or size, in either direction, or show only drafts. Click a design to open it. Right-click to remove a file from the list or delete a draft. Removing a file from the list never deletes the file.

Files dropped on Home open in tabs.

## Tabs

| Action | How |
| --- | --- |
| New design | Ctrl N, or + beside the tabs |
| Home | Ctrl Shift O |
| Next, previous tab | Ctrl Tab, Ctrl Shift Tab |
| Close | Ctrl W, middle-click or × |
| Reopen the last closed tab | Ctrl Shift T, up to 20 tabs back |
| Reorder | Drag a tab |
| Rename the design and its file | F2, or double-click a tab |

Each tab keeps its own page, view, selection, undo history and connected agents. Agents keep working in tabs that are not on screen. A mark on a tab shows edits that are not saved, a save in progress, a file that changed on disk, or an error.

Opening a file that is already open shows its tab. If two open designs have the same identity, such as a file and a copy made in Explorer, agents reach only the first. The copy becomes available to them when the first one closes.

## Drafts, saving and recovery

**Home → Checkpoints** shows [named revisions](recovery.md#named-checkpoints) and the disk space they use. Deleting a draft keeps its checkpoints here. You can restore each one as a new draft or delete it permanently.

A new or imported design is a draft. It is kept in `%LOCALAPPDATA%\Ink` as you work and needs no saving. Ctrl S gives it a file, and it leaves the drafts.

Designs with a file are saved with Ctrl S. Turn on **Save changes automatically** under **Settings → Files** to save them as you work. It is off at first and never applies to drafts.

Closing a tab or the window asks about designs with unsaved edits. Agents are disconnected before that check, so their last edits count. Discard drops everyone's edits up to the moment you press it, and asks again if more arrive.

If Ink stops unexpectedly, unsaved edits are listed under Recovered work on Home. Restore opens them on the original file without writing to it. If that file is gone or in use, the work comes back as a draft.

When a file changes outside Ink, a bar offers these choices:

- **Reload** takes the version on disk. Unsaved edits move to Recovered work.
- **Save as** keeps your version in a new file.
- **Replace** overwrites the version you were shown. If the file changes again first, Ink asks again.

## Pages

**Pages** sits above layer search in **Layers**. Click **+** to add a page. Click a page to show it, double-click to rename it or drag to reorder. Use **…** on the current page or right-click any page to duplicate, move, export or delete it. Ctrl Page Down and Ctrl Page Up step through pages. When the left panel is closed, click the page name in the upper left corner to reopen the list.

Each page remembers its view. Page edits can be undone, and undoing an edit on another page goes to that page. A design always has at least one page.

A page can be exported as a design of its own, a PNG at 2× or an SVG. A page exported as a design brings the components it uses on a page named Components. Exports never replace an existing file.

## For contributors

`Ink` in `state.rs` holds the window's state and the fields of the tab on screen. The other tabs wait in a `Session`, and `Ink::exchange` swaps one in. Fields under `tab` in the `state!` list travel with the tab. Fields under `window` do not.

- Use `tabs::with(s, tab_id, |s| …)` when background work finishes, since the user may have changed tabs. The closure must not change tabs.
- Identify a tab by `s.tab_id`. Two files can share a document id.
- `s.committed()` and `s.shown()` hold the current page. `s.full()` holds every page.
- `s.show_page(id)` and `s.reveal_layer(id)` navigate. Both return false when they could not.
- Commands are listed in `tabs::ACTIONS` and `tabs_pages::ACTIONS`.
