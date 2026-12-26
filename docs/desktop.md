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

## Compare with build

Select one frame and choose **Compare with build** in the inspector, context menu or command palette. Open the local `report.json` for that frame and theme. Review the design and app side by side or switch to the overlay. **Show layer** takes you to the affected layer when the report matches the current document revision.

Keep the report beside its `design.png`, `app.png` and `diff.png` files. The [desktop design workflow](../design/README.md) explains how to prepare a reference and capture the running editor.

## Browser on Canvas

Select a frame and choose **Open browser beside frame**, or choose **Browser on Canvas** in More tools or the command palette. Pasting a URL with nothing selected also offers **Paste as text**. Enter a development address such as `localhost:3000/checkout` or a public HTTPS URL. Check the origin before opening it. Ink looks for Microsoft Edge, then Google Chrome, in their usual install locations.

- **Compare** — The browser matches the selected frame when possible. Drag its address to move it. Choose the width to set 390, 768, 1440 or a custom 200–4096 CSS pixels. Canvas zoom leaves the CSS viewport alone. Use **Fit both** and **Restore view** in the browser menu.
- **Interact** — Click once to select, then press Enter, or double-click the page. A green outline marks page input. Scroll, type and click as you would on the live site. These actions have real effects. Pinch or use Ctrl/Cmd with the wheel to zoom Ink. Escape or click the canvas to leave. Use **Open externally** for native browser accessibility and sign-in.
- **Pick** — Point to an element, click to hold it, and use the up arrow to select its parent. Drag it onto the canvas or choose **Import as layers**. Escape returns to the previous mode. The import uses fixed positions. Complex content may become pictures or be omitted. See [web import limits](web-tools.md#limits).
- **Capture** — The camera adds the visible viewport as an image. For a picked element, choose **Ask an agent** and check the preview for private details. **Add image and open chat** saves the image in the design and tags it in a draft. You decide when to send the message.

Each tab has one temporary browser on the page where you opened it. Closing the browser, page or tab ends that session. Navigating away pauses the stream. Reopening a design never launches the page. Artwork you add is saved in the design and visible to connected agents. Chat drafts stay out of the design file. Agent web sessions are separate.

Open only sites you trust. Ink checks page requests against the approved origin. The browser menu lists blocked dependencies. WebSockets and workers can reach other ports on the same host, and a public hostname can resolve to a private address. Avoid sensitive data. Pop-ups, downloads, uploads and HTTP authentication are blocked. If the server is offline, start it and choose **Retry**. **Still** means streaming is unavailable. Use Refresh to update that view.

## Tools

The drawing toolbar floats at the bottom of the canvas, beside the zoom menu. Click the three vertical dots to open **More tools** for Polygon, Sticky note, Icons and the command palette.

V select, H hand, F frame, R rectangle, O ellipse, P pen, T text. Drag to draw, or click for a default size. The image button and dropped files place PNG, JPEG and WebP images.

**Pen.** Click for a corner, drag for a curve. Click the first anchor to close the path. Enter, Escape or a second click on the last anchor finishes it. Backspace removes the last anchor.

**Editing a path.** Drag anchors and handles. Click the line to add an anchor. Double-click or Alt-click an anchor to switch between smooth and corner. Hold Alt while dragging a handle to break the curve. Delete removes the selected anchor. Drawing with the pen while editing adds a contour. The inspector sets exact positions and opens or closes the path. Editing a path inside an instance records an override.

With several shapes selected, the inspector combines them by union, subtract, intersect or exclude. Rectangles and ellipses can be converted to paths.

## Panels

Alt 1, Alt 2 and Alt 3 show Layers, Assets and Slides. The right panel switches between Design, Requests and History. Ctrl \ shows or hides both panels.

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

**Assets** lists reusable components: press one to insert it, or drag it onto the canvas.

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

Open **History** in the right panel, click the clock arrow in the top bar or choose **Ink → History**. Ink keeps the last 2,000 edits for each design, newest first. Search by action, layer name, author or revision. Layer names reflect the time of the edit.

Choose **Agents** beside the edit count to see only agent edits. Choose **All** to include your edits again. Both filters keep your search.

Select an edit to see its details. A solid fill change on one layer shows both colors. Use **On canvas** to locate the layer, then **Return to previous view** or Escape to restore the previous page, selection and zoom.

Choose **Undo** beside any edit to reverse just that change. For example, undo a move and keep a later fill change. Choose **Redo** on the same row to bring the move back. If another edit depends on the one you picked, Ink leaves the design intact and shows what blocked the change. Undo the dependent edit first.

Reopen a saved design or draft on this computer to pick up where you left off, including edits you can redo. Ink keeps [history in the local library](recovery.md#edit-history). Sharing the `.ink` file shares only the current design.

## Working with agents

Choose **Copy for agent** on a layer’s context menu to copy its name and Ink reference. A connected agent can read that layer while the document is open. **Reserved by** above a frame tells you which agent is working there. You can still edit it.

Use **Chat** in the title bar to [message a provider](agents.md#chat-in-ink). Open **Agents** or the agent count beside it to connect a client, manage permissions or see each participant’s selection. **Follow** keeps your view on theirs until you pan or zoom.

Each participant's selection has their colour on the canvas and in the layer tree. Their pointer is Ink's mark with its tip in that colour. The mark in the document bar follows the last agent that edited, for as long as it is connected. An edit that conflicts with a newer one is not applied. Ink shows what changed, and Apply anyway repeats it on the current document. Typed text, names, inspector fields, colours and drags are all compared with the document as it was when you started. Selecting something else, saving or closing commits what you were typing to the layers you began with.

### Canvas comments

Choose **Comment** on the toolbar or press C. Click a layer or empty canvas, write a note and choose **Comment**. The pin stays in the design file and follows its layer. Click the pin to edit or resolve it. **Canvas comments** in the chat header lists notes across pages, including resolved notes you can reopen.

Choose **Add to chat** on a pin or **Add all open** in the comments list to append notes and their locations to the current draft. Review the message and press Send when ready. Saving a comment alone sends no message. Connected clients with document access can read saved comments.

### Review requests

**Requests** groups unresolved requests by status across the design. **Review** in the top bar counts those with a reply. Open a request to read the thread or locate its layer. When Ink can match the replying agent’s latest edit to a request it claimed in this session, you can inspect that change and undo it directly. Reopening the file keeps the thread and edit history but drops this session link.

Use **Resolve** when you’re done reviewing.

### Explore variations

Select one visible, unlocked frame at the top level of a page and choose **Explore variations…** from its context menu or the command palette. Frames can contain component instances. Use a frame without component definitions so edits stay local to the copy.

1. Write what the versions should share. For example, “Keep the cover and track. Make the player easier to read.”
2. Give each version a direction, such as “Move the controls above the track” or “Try larger type.” Choose two to four directions. Open the **Agent** menu beside a direction to see who is available. Choose an editor or leave it to **Any editor**. One editor can take one request at a time.
3. Choose **Create variations**. Ink places editable copies together beside or below the original and opens **Requests**. You can keep editing the original. Creating the set is one undo step until later edits depend on it.
4. **Waiting** means no agent has taken the request. Use **Copy prompt** in the agent’s client if it isn’t watching for work. Use the message button beside a direction to read the thread or reassign a waiting request. **Working** means an agent has claimed it. A reply makes the version ready to review.
5. Select a direction in **Requests** to compare it with the current original, or choose **View variations** to start with a ready version. Click a preview or use Tab and Enter to select it. The outline shows which frame the actions apply to. In a narrow window, use the direction menu above the copy to switch versions. Escape returns to your view. **Edit on canvas** jumps to a frame so you can copy individual layers.
6. **Keep** leaves a separate frame and closes its request. **Discard…** removes just that copy and closes its request together. Undo restores both. **Stop request** withdraws an active assignment and keeps the partial design. It cannot stop the external client itself.

Requests and copies survive reopening. Live claims end on disconnect. Reassign a request if its named editor is gone. Older Ink builds that don’t understand variation requests cannot open files containing them.

### Ask in Chat

Select a layer and press Ctrl Shift A, or right-click it and choose **Ask in Chat…**. Ink opens chat with the selection tagged in your draft. Type **@** to add more layers by name or ID, including layers inside collapsed groups. Choose a match with the arrow keys and Enter or Tab, or click it. Escape dismisses the picker.

Write your message and press Enter to send it. Shift Enter starts a new line. With **Chat only**, remove the tags or choose **Review only** or **Ask to edit** before sending.

To review an existing pinned request, click its pin or open **Requests**. You can read replies, reassign an unanswered request or resolve it.

## Files

Ctrl N, Ctrl O, Ctrl S and Ctrl Shift S create, open, save and save as. Ink asks before closing or replacing a document with unsaved edits, and asks again if new ones arrive while it is saving or while another file is loading. Text being typed is part of a save. If that text conflicts with a newer edit, the save or close stops. Discard drops everyone's unsaved changes, including edits made while the dialog is open.

The menu exports a Pen schema JSON copy. If the conversion loses information, Ink shows the affected layers before you export. The copy uses the revision shown in that dialog. See [Export](export.md) for PNG, JPEG, WebP, SVG and clipboard options, [Prototypes](prototypes.md#share-a-clickable-file) for a clickable HTML file, and [Slides](slides.md) for deck PDF export.

## Changing the look

Edit `crates/ink-desktop/src/theme.rs`. `seed()` holds the three colours the kit is derived from, `kit()` adjusts type, radii and elevation, and `Ink` holds the canvas, selection, guide and participant tokens. Shared controls are in `widgets.rs`. Document colours never come from the theme.

`brand.rs` draws the mark, the illustrations, the splash and About. The artwork is in `crates/ink-desktop/assets/brand` and is drawn for dark surfaces. `ON_LIGHT` maps its colours for light themes, so a new colour in the artwork needs a line there. Violet marks the tip only and is never a background. Headlines in the brand's own voice use Familjen Grotesk Bold, under the SIL Open Font License beside it in `assets/fonts`. Everything else stays in the interface type. `build.rs` puts `ink.ico` and the version in the Windows executable.
