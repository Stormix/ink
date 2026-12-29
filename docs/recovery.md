# Drafts, saving and recovery

Ink keeps your files, drafts, recovery copies and named checkpoints separate. The storage code is in `crates/ink-owner`.

| | Where | Written | Removed |
| --- | --- | --- | --- |
| Your `.ink` file | Where you saved it | When you save, or after edits with autosave on | Never |
| Draft | `drafts\<id>.ink` in the library | After edits to an untitled or imported design | When you save it as a file or delete it |
| Recovery copy | `recovery\<id>.recovery` in the library | After edits to a file that are not saved yet | When you save, choose not to save, or discard it |
| Named checkpoint | `checkpoints\<id>.snapshot` in the library | When you choose **Save checkpoint** | Only when you delete that checkpoint |

The library is `%LOCALAPPDATA%\Ink`. Set `INK_DATA_DIR` to use another folder for a disposable session. Several Ink windows can share it.

## Opening

Designs open in the background. A busy tab shows the name until the design is ready, and the rest of Ink stays usable. Closing that tab cancels it. Tabs keep the order you asked for, and opening the same file twice does nothing more.

Ink has to create a lock file beside a design, so one in a folder it can't write to has to be copied elsewhere first. A damaged file, or one made by a newer version, is left as it is.

## Saving

- **A save is all or nothing.** Ink writes and flushes a complete file beside the original, then swaps it in. Files are limited to 256 MiB.
- **Changes made outside Ink are not overwritten.** Ink remembers the contents it last read or wrote. If the file now differs or is gone, saving stops and you choose: reload, overwrite or save elsewhere. Overwriting covers only the version you were shown. A file whose date changed but whose contents did not is fine.
- **Reloading keeps your unsaved edits** as a recovery copy. Undo history starts over, and agents have to read the document again.
- **A failed save says why**, such as a full disk, a file in use, refused access or a disconnected drive. Your edits stay open and go into a recovery copy.
- **One owner writes at a time.** An open document holds `<name>.ink.lock`, as in earlier versions. The empty lock file stays beside the document. Windows releases the lock if Ink crashes.
- **Save As and Save Copy never replace a file.** A copy gets its own document id.

## Local edit times

Ink records the time, revision and author of each edit, including undo and redo. For agents it also keeps the color assigned to that session. The log counts layers added, changed or removed and notes changes to pages, comments and the design name. Undo and redo entries list the revisions they affected.

The log stays in the library’s `activity` folder. Ink writes it when it saves a file, draft or recovery copy. A crash can lose the latest entries. The log stays out of `.ink` files, exports, crash reports and agent tools. Undo history has its own file and size limit.

Save As, rename and recovery keep the log. **Save Copy** and drafts opened from checkpoints start with an empty log. If you reload a file, unsaved edits stay with the recovery copy. If you discard them, they disappear from the log.

Ink keeps up to 90 days per design. It drops the oldest entries sooner if the log exceeds 20,000 edits or 100,000 undo and redo targets. Ink removes expired entries when it opens the library or saves the design.

To clear edit times for all designs, quit Ink and stop any Ink hosts using the library. Delete only the `activity` folder inside `%LOCALAPPDATA%\Ink` on Windows or `~/Library/Application Support/Ink` on macOS. If you set `INK_DATA_DIR`, delete only `activity` inside that folder. This leaves your designs, undo history, recovery copies and checkpoints intact. Ink starts a new log with your next edit.

## Named checkpoints

Open **History → Checkpoints**, enter a name, add an optional note and choose **Save checkpoint**. Ink captures the current revision, including unsaved edits. You and your agents can keep editing while Ink writes the snapshot. Later edits stay out of it. Wait for **Checkpoint saved** before quitting Ink.

Choose **Restore as draft** to open that revision in a new tab. Each restore creates a separate draft named after the checkpoint. It keeps the layers, images, attached fonts, variables and prototype links. It starts at revision zero with no undo history, agent assignments, document grants or handoff proofs. The original and its recovery copy stay untouched.

**Home → Checkpoints** lists every checkpoint on this computer, including those from deleted drafts. Each row shows the date in UTC, revision and snapshot size. The total covers the whole library. Choose **Delete** and confirm **Delete checkpoint** to free space. Drafts you already restored stay in the library.

Checkpoints follow a draft when you first save it and a design when you rename it in Ink. Copies and forks start with their own empty checkpoint list. Sharing a design file leaves its checkpoints on this computer. Each snapshot can hold up to 256 MiB. If the disk fills up, earlier checkpoints stay available. Free some space before trying again.

## Edit history

Ink stores up to 2,000 edits per design under `history\` in the local library. A save, autosave or draft update records which edits you can undo and redo. **Save As** carries the history forward, as does renaming a file in Ink. **Save Copy** starts a separate design with empty history. Recovery copies keep their own history under `recovery\`, so discarding unsaved edits leaves the saved history intact.

Ink matches history to the file path, document ID, revision and file contents. Moving a file outside Ink or changing it in another app can start a new history. If the history is missing, damaged or larger than 256 MiB, the design still opens and saves. Ink cannot reconstruct edits from before it began saving history.

History can contain deleted text and images. It stays out of the `.ink` file and can remain on this computer after you delete a file outside Ink. To clear all saved undo and redo history, close Ink and remove the `history` folder and any `.history` files in `recovery`. Leave the `.recovery` files in place to keep unsaved work.

## Autosave

Autosave is off by default and applies only to existing files. It saves after a pause of about a second, or about every five seconds during steady editing. Large documents are written less often. It stops while there is an outside change to resolve. After a failed save it tries again, at first within seconds and later once a minute. Work restored after a crash is not autosaved until you save it once.

## After a crash

Ink writes a draft or recovery copy on the same schedule as autosave, whether autosave is on or not. A crash can lose the last few seconds of edits.

Only copies from sessions that have ended are offered. While any wait, **Recovered work** beside the Home button leads to them. Restoring one opens its original file with the work unsaved and does not write the file. If the original is gone or open elsewhere, the work comes back as a new draft. If the original changed since, Ink says so before you can save over it.

Closing a window without choosing also leaves the copy available.

When Ink stops because of a fault of its own, it writes what happened to `crashes\crash-<time>.txt` in the library: the version, your system and where in the program it failed. The next time it starts, **Ink stopped unexpectedly last time** appears at the bottom with **Show report**, which opens the folder. Nothing is sent anywhere. Attach the file when you [report a problem](settings.md#about). Ink keeps the last ten reports.

## Closing

Closing a tab or window brings the draft, recovery copy and thumbnail up to date first. Ink asks if edits would be lost, including those in a draft that could not be written. If you edit while it is closing, it checks again.

## Renaming

Renaming changes the design's name and its file. Characters that Windows does not allow become `-` in the file name. An existing file is never replaced. Undo restores the design's name, but not the file name.

## Recent designs

Home lists up to 200 recent files and every draft. Thumbnails show the first page as last saved. They are drawn after a save, at most every 20 seconds, and on close. A file that has not changed since its thumbnail was drawn is not drawn again. Removing a file from the list does not delete it. Deleting a draft is permanent.

Files on a disconnected drive are shown as missing. Recovered work is listed without waiting for slow drives in the recent list.

## Limits

- Very large designs are protected less often, up to 30 seconds apart, so a crash can lose more of them.
- Another program that replaces the whole file in the instant between Ink's last check and its swap can still be overwritten. Programs that write into the file are held off during that time.
- On network or FAT drives that cannot replace an open file, Ink checks again and swaps without that hold.
- `ink-host` works on one file without the library, so it has no recovery copies. It saves about once a second.
