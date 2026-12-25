# Ink desktop

`ink [FILE]... [--pipe NAME] [--demo] [--setup]`

Without a file, Ink starts on [Home](workspace.md). Ctrl+N creates a draft. `--demo` starts with a sample player screen. `--setup` starts with the [first-run setup](settings.md#first-run). A missing `.ink` file is created. Figma, SVG and published Pen schema JSON import into new documents. See [format limits](pen.md) for Pen compatibility.

Ctrl+K searches commands, pages and preferences. Use the [shortcut reference](settings.md) on Ctrl+/ for the current tool bindings.

Agents discover windows in the same pipe group, `ink` by default. Give windows different `--pipe` names to keep their sessions separate.

## Frame timings

Set `INK_FRAME_TIMINGS=1` before starting Ink to log drawn frames to standard error. Rune reports the UI update (events, view, layout and paint) and encoding (including uploads and submission). The canvas threads report the time each tile takes, and how long finding the parts an edit changed took. These stages can overlap. They exclude the wait for the display, so their sum does not measure FPS.

For detailed Rune traces, build with `cargo build --locked -p ink-desktop --features rune/frame-profile` and set `RUNE_FRAME_LOG` to a new file path before launching. Rune writes one JSON record per frame. `RUNE_GPU_LOG=1` identifies the graphics adapter.

## Canvas

| Action | How |
| --- | --- |
| Pan | Scroll, middle-button drag, Space and drag, or the Hand tool |
| Zoom at the pointer | Ctrl and scroll, or pinch |
| Zoom in, out, actual size | Ctrl = , Ctrl − , Ctrl 0. The zoom menu also has 200% |
| Fit everything, fit selection | Shift 1, Shift 2 |
| Select | Click. Groups and instances select as one |
| Go inside a group or instance | Double-click, or hold Ctrl and click |
| Select several | Shift-click, or drag a box from empty space or across a frame |
| Move | Drag. A frame with layers moves by its title, or from anywhere once selected |
| Resize | Drag an edge or corner. Shift keeps proportions, Alt resizes from the centre |
| Rotate | Drag just outside a corner. Shift turns in steps of 15° |
| Duplicate | Alt-drag, or Ctrl D |
| Nudge | Arrow keys, 10 units with Shift |
| Edit text or a path | Double-click, or Enter |
| Cancel a drag | Escape |

Moving and resizing snap to the parent and the layers beside it. Hold Ctrl to turn snapping off. Dropping a layer on another frame moves it into that frame, and hold Ctrl to keep its parent. In a row or column, dragging reorders.

## Tools

V select, H hand, F frame, R rectangle, O ellipse, P pen, T text. Drag to draw, or click for a default size. The image button and dropped files place PNG, JPEG and WebP images.

**Pen.** Click for a corner, drag for a curve. Click the first anchor to close the path. Enter, Escape or a second click on the last anchor finishes it. Backspace removes the last anchor.

**Editing a path.** Drag anchors and handles. Click the line to add an anchor. Double-click or Alt-click an anchor to switch between smooth and corner. Hold Alt while dragging a handle to break the curve. Delete removes the selected anchor. Drawing with the pen while editing adds a contour. The inspector sets exact positions and opens or closes the path. Editing a path inside an instance records an override.

With several shapes selected, the inspector combines them by union, subtract, intersect or exclude. Rectangles and ellipses can be converted to paths.

## Panels

Alt 1, Alt 2 and Alt 3 show layers, components and slides. Ctrl \ shows or hides both panels.

**Layers** lists the front layer first.

| Action | How |
| --- | --- |
| Reorder or move into a frame or group | Drag. Rest on a closed layer to open it, or drop just under an open one to put the layer at its front |
| Rename | F2 with one layer selected, or double-click its name. Tab and Shift Tab go on to the next and previous row |
| Open or close a layer and everything inside it | Alt-click its arrow |
| Close every layer | Alt L |
| Find by name, text or ID | Ctrl F. The list shows matches and the layers they are in. Enter and Shift Enter step through them, and Escape returns to the full list |
| Hide or lock | The buttons on a row. On a selected row they change the whole selection |

A new selection is shown in the list wherever it came from: the canvas, a command or undo. The list then stays where you scroll it, and a layer you close stays closed until you select something else.

F2 renames the design when no single layer is selected.

**Components** lists reusable layers: press one to insert it, or drag it onto the canvas.

**Inspector** fields commit on Enter or when focus leaves, and Escape restores them. Drag a label to change its number, or use the up and down arrows, with Shift for larger steps. Arrow steps show on the canvas at once and become one edit when you leave the field. Fields that differ across the selection show Mixed. Typing sets them all to one value, while dragging the label or using the arrows moves each layer from its own. Padding takes one, two or four numbers.

Press a section's title to fold it. Folded sections are remembered.

## Menus and commands

Right-click a layer on the canvas or in the list for what can be done with it. The menu leaves out what can't run now. Ctrl K lists every command with the reason one is unavailable, starts with the ones you ran last, and can search the layers for what you typed. Tooltips on alignment and shape buttons show their shortcuts.

## Components

Ctrl Alt K makes the selection a component. Changing a layer inside an instance records an override, so later edits to the component still reach everything else. Reset drops overrides, and Ctrl Alt B detaches the instance. Deleting a layer inside an instance hides it.

## The Windows tray icon

Ink's icon in the notification area sums up every open tab. Its tip is violet when Ink is ready for connections, takes an agent's colour for a moment when that agent edits, and is coral when Ink needs you: an error, a file that changed or disappeared, or a question waiting for an answer. A hollow tip means agents can't connect, because no design is open or its connection failed. The icon follows the taskbar's light or dark colour.

Press it to bring Ink to the front. Right-click it for a new design, the agent setup and **Quit Ink**, which asks about unsaved edits as closing the window does. Closing the window still closes Ink.

## History

Click the clock arrow in the top bar or choose **Ink → History**. Ink keeps the last 2,000 edits for each design, newest first. Search by action, layer name, author or revision. Layer names reflect the time of the edit.

Choose **Undo** beside any edit to reverse just that change. For example, undo a move and keep a later fill change. Choose **Redo** on the same row to bring the move back. If another edit depends on the one you picked, Ink leaves the design intact and shows what blocked the change. Undo the dependent edit first.

Reopen a saved design or draft on this computer to pick up where you left off, including edits you can redo. Ink keeps [history in the local library](recovery.md#edit-history). Sharing the `.ink` file shares only the current design.

## Working with agents

Choose **Copy for agent** on a layer’s context menu to copy its name and Ink reference. A connected agent can read that layer while the document is open. **Reserved by** above a frame tells you which agent is working there. You can still edit it.

The agent count at the top right shows who is connected, each participant's selection and the pipe name. Follow keeps your view on theirs until you pan or zoom.

Each participant's selection has their colour on the canvas and in the layer tree. Their pointer is Ink's mark with its tip in that colour. The mark in the document bar follows the last agent that edited, for as long as it is connected. An edit that conflicts with a newer one is not applied. Ink shows what changed, and Apply anyway repeats it on the current document. Typed text, names, inspector fields, colours and drags are all compared with the document as it was when you started. Selecting something else, saving or closing commits what you were typing to the layers you began with.

### Ask an agent

Select one layer and press Ctrl Shift A, or right-click it and choose **Ask an agent…**. Write the request, choose **Any agent** or a connected agent under **Send to**, and press Enter. Shift Enter starts a new line. Escape discards the request.

The pin follows the layer and shows who took the request or how many replies arrived. Click it to read replies or reassign an unanswered request. If its layer is deleted, look in the top left corner of the canvas. Choose **Resolve** after reviewing the work. Sending, reassigning and resolving are saved with the design and can each be undone.

## Files

Ctrl N, Ctrl O, Ctrl S and Ctrl Shift S create, open, save and save as. Ink asks before closing or replacing a document with unsaved edits, and asks again if new ones arrive while it is saving or while another file is loading. Text being typed is part of a save. If that text conflicts with a newer edit, the save or close stops. Discard drops everyone's unsaved changes, including edits made while the dialog is open.

The menu exports a Pen schema JSON copy. If the conversion loses information, Ink shows the affected layers before you export. The copy uses the revision shown in that dialog. See [Export](export.md) for PNG, JPEG, WebP, SVG and clipboard options, and [Slides](slides.md) for deck PDF export.

## Changing the look

Edit `crates/ink-desktop/src/theme.rs`. `seed()` holds the three colours the kit is derived from, `kit()` adjusts type, radii and elevation, and `Ink` holds the canvas, selection, guide and participant tokens. Shared controls are in `widgets.rs`. Document colours never come from the theme.

`brand.rs` draws the mark, the illustrations, the splash and About. The artwork is in `crates/ink-desktop/assets/brand` and is drawn for dark surfaces. `ON_LIGHT` maps its colours for light themes, so a new colour in the artwork needs a line there. Violet marks the tip only and is never a background. Headlines in the brand's own voice use Familjen Grotesk Bold, under the SIL Open Font License beside it in `assets/fonts`. Everything else stays in the interface type. `build.rs` puts `ink.ico` and the version in the Windows executable.
