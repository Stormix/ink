# Ink desktop

`ink [FILE]... [--pipe NAME] [--demo] [--setup]`

Without a file, Ink starts on [Home](workspace.md). Ctrl+N creates a draft. `--demo` starts with a sample player screen. `--setup` starts with the [first-run setup](settings.md#first-run). A missing `.ink` file is created. Figma, SVG and published Pen schema JSON import into new documents. See [format limits](pen.md) for Pen compatibility.

Ctrl+K searches commands, pages and settings. Use the [shortcut reference](settings.md) on Ctrl+/ for the current tool bindings.

Agents discover windows in the same pipe group, `ink` by default. Give windows different `--pipe` names to keep their sessions separate.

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
| Edit text, a path or a 3D model | Double-click, or Enter |
| Cancel a drag | Escape |

Moving and resizing snap to the parent and the layers beside it. Hold Ctrl to turn snapping off. Dropping a layer on another frame moves it into that frame, and hold Ctrl to keep its parent. In a row or column, dragging reorders.

## Compare with build

Select one frame and choose **Compare with build** in the inspector, context menu or command palette. Open the local `report.json` for that frame and theme. Review the design and app side by side or switch to the overlay. **Show layer** takes you to the affected layer when the report matches the current document revision.

Keep the report beside its `design.png`, `app.png` and `diff.png` files. [Compare with a running app](screenshots.md) explains how `ink-cli` writes them.

## Compare with screenshot

Select one frame and choose **Compare with screenshot** to check it against a picture of your running app at the same moment. See [Compare with a running app](screenshots.md).

## Browser

Choose the globe at the top of the window. The browser opens on the right in place of the inspector. The left panel and its message box stay where they are. Drag the browser’s edge to resize it, or choose **Expand browser** to cover the canvas.

The first time, Ink offers to download a small copy of Chromium: about 106 MB on a Mac with Apple silicon and 130 MB on Windows. It stays in Ink's data folder. If Chrome or Edge is installed, Ink uses that instead.

- **Open** — Enter an address, a localhost port or words to search for. `⌘L` or `Ctrl+L` selects the address, `⌘T` or `Ctrl+T` opens a tab and `⌘W` or `Ctrl+W` closes it while the browser has the keyboard. `⌘[`, `⌘]` and `⌘R`, or the same with `Ctrl`, go back, go forward and reload. Escape in the address field puts the page's address back. `⌘C` or `Ctrl+C` copies what is selected on the page as plain text, but nothing from password fields. A link that asks for a new window opens a tab.
- **From Chat** — Paste a link by itself. The page opens and a picture of it is added to your message. Nothing is sent until you send it. Click a link in a message to open it. Turn this off with **Open pasted links** under **Settings → Agents**, for example if you often paste links that work only once.
- **Page width** — Show the page as wide as a phone, tablet, laptop or desktop. Captures use the width you choose.
- **Capture** — Send the visible part or the full page to Chat, or add it to the canvas at its real size. It is always one image. Unless you chose a page width, it shows the page as on a 1440 × 900 desktop screen, even though the panel is narrower. The panel then goes back to where you were.
- **Pick element** — Click a part of the page. The up arrow selects its parent, the down arrow its first child, and left and right the elements beside it. Send it to Chat as a picture of what is on screen, or choose **Add layers** for an editable copy.

A capture waits for the page to load and for its animations to finish. Animations that never end, and videos, are held still. For a full page, Ink first scrolls to the bottom so that everything appears, and then pictures the parts that hide again one by one. A section that stays in place while you scroll through it is shown once, after its content has appeared. On a long page this takes 10 seconds or more. Choose **Cancel** to stop it. Some effects depend on where you have scrolled to. One tall picture can show those half faded. Scroll to the moment you want and capture the visible part instead.

Every tab starts signed out, in a temporary profile that all tabs share and that is deleted afterwards. Recent sites are kept on this computer without what follows a `?`. **Clear all** removes them. Pages belong to the design they were opened in until you close it, and are not saved with it. Ink closes the tabs you used longest ago when more than six are running, and loads them again when you return. A tab you typed into is never closed this way.

A website can't open addresses on this computer or your local network. A page from this computer can. A public host name that points to a private address is not detected. Downloads, uploads, HTTP authentication and typing into password fields are blocked. Drop-down lists are not drawn, but the arrow keys change them.

## Browser on Canvas

Select a frame and choose **Open browser beside frame**, or choose **Browser on Canvas** in More tools or the command palette. Pasting a URL with nothing selected also offers **Paste as text**. Enter a development address such as `localhost:3000/checkout`, a public address or words to search for. Check the origin before opening it. Each one adds a page, up to 24 in a design. They use the same browser as the [panel](#browser), so signing in on one page also signs in the others.

- **Bar** — The page you selected has a bar above it with Back, Forward, Reload and its address. Reload becomes **Stop loading** while the page loads, and a line runs across the top of the page. Click the address to change it, and press Escape to take back what you typed. Drag the dot at the left of the bar, or the words above a page you aren’t using, to move the page. Those words show the page’s title once it has one.
- **Compare** — The browser matches the selected frame when possible. Choose the width in the bar: phone, tablet, laptop, desktop, **Match frame** or a custom 200–4096 CSS pixels. The page keeps its picture until it has drawn at the new width. Canvas zoom leaves the CSS viewport alone. Use **Fit both** and **Restore view** in the bar’s menu.
- **Interact** — Click once to select, then press Enter, or double-click the page. A green outline marks page input. Scroll, type and click as you would on the live site. These actions have real effects. The page keeps the keyboard when a link takes it to another address, and a link that asks for a new window opens in the same page. Pinch or use Ctrl/Cmd with the wheel to zoom Ink. Escape goes to the page first and then ends page input. The page stays selected, so Enter takes you back in. Press Escape again or click the canvas to deselect it. Use **Open externally** for native browser accessibility and sign-in.
- **Keys** — While a page has the keyboard, `⌘L` or `Ctrl+L` changes its address, `⌘R` or `Ctrl+R` reloads it, and `⌘[` and `⌘]`, or the same with `Ctrl`, go back and forward. `⌘T` or `Ctrl+T` adds a page and `⌘W` or `Ctrl+W` closes this one. Ink asks first when the page holds something typed.
- **Pick** — Point to an element and click to hold it. The up arrow selects its parent, the down arrow its first child, and left and right the elements beside it. Drag it out of the page, or choose **Import as layers**. The wheel still scrolls the page. Escape returns to the previous mode. Complex content may become pictures or be omitted. See [web import limits](web-tools.md#limits).
- **Capture** — The camera sends the visible part or the full page to Chat, or adds it to the canvas beside the page, as in the [panel](#browser). The picture shows the page at the width it has on the canvas. The strip under the page shows how far a capture is, with **Cancel**. For a picked element, choose **Ask an agent** and check the preview for private details. **Add image and open chat** saves the image in the design and tags it in a draft. You decide when to send the message.

### Drag an element into a frame

Drag a held element out of its page. An outline of its size follows the pointer. Over a frame, the frame is outlined, and in a row, a column, a wrapping row or a grid a line shows between which layers it will go. The strip under the page says the same in words, such as **Insert in Plans, before Sloop**. Drop it to import it there. Drop it on the empty canvas to place it freely. Take it back over its page, or press Escape, to cancel.

The import is one step in the history, so one undo removes it. Ink remembers the address and the element each imported layer came from, on this computer.

### Pages that rest

Many pages can stay open because only the ones you need are running. The words above each page say which state it is in.

| State | What it means | Coming back |
| --- | --- | --- |
| **Live** | The page runs and shows what changes. | |
| **Still** | The page runs behind a picture of itself. Its animations and videos are held for the picture. | At once |
| **Frozen** | Its scripts are paused. It keeps its memory. | At once |
| **Unloaded** | The page is closed. Its picture, address, scroll position and earlier addresses are kept. | It loads again and scrolls to where you were |

The page you selected or are using is always live. Other pages stay live while they are on screen and large enough to read, and while the computer has memory for them: between one and six at a time. A page you can read rests after 5 seconds without a turn, and one that is off screen or under 160 pixels wide after 1.5. A still page is frozen after 10 seconds, and a frozen one is unloaded after 5 minutes, or sooner when memory is short. Switching to another design freezes its pages at once.

Select a page to wake it. A page that comes back into view wakes by itself unless it was unloaded, because loading it contacts the site again.

A page you typed into, or whose fields you changed, shows **Unsaved input** and is never unloaded by itself. Choose **Unload now** in the bar’s menu to free its memory. Ink asks first when the page holds something typed. If a page is shorter when it loads again, Ink scrolls as far as it goes and tells you. After a page was unloaded, **Back** still goes through its earlier addresses one by one, and **Forward** starts over.

Reopening a design shows each page’s last picture, unloaded. Nothing loads until you select a page. The pages, their pictures and where imported layers came from are kept in Ink’s data folder on this computer for 30 days after you last opened the design. They are never written to the design file, and agents can’t read them. Closing a browser removes what was kept for it. Artwork you add is saved in the design and visible to connected agents. Chat drafts stay out of the design file. Agent web sessions are separate.

Open only sites you trust. A page can load from any public site, and only a page from this computer can reach this computer. **Blocked requests** in the bar’s menu lists what was not loaded. A public hostname can resolve to a private address. Avoid sensitive data. Pop-ups, downloads, uploads and HTTP authentication are blocked. If the server is offline, start it and choose **Retry**.

### How the two browsers differ

The panel and the pages on the canvas use the same browser and the same controls. Both open pages in Ink’s theme, and a page follows a theme change once it is loaded again. They differ in these ways:

| | Panel | Canvas |
| --- | --- | --- |
| Several pages | Tabs, one on screen | Up to 24 pages side by side |
| First click | Uses the page | Selects the page. Enter or a double-click uses it |
| A link that asks for a new window | Opens a tab | Opens in the same page |
| Kept between sessions | No | Address, place, picture and earlier addresses, on this computer |
| Pages you aren’t using | Stop drawing. The oldest are closed | Rest as a picture, then freeze, then unload |
| Width | One for all tabs, or as wide as the panel | Its own for each page, or the selected frame’s |
| Capture without a chosen width | As on a 1440 × 900 screen | At the page’s own size |
| A picked element | Add layers or send to Chat | Also drag it into a frame |

## Tools

Drawing tools run down the left edge of the canvas. Hold or right-click a tool with a corner mark to see related tools. Choose **More tools** at the bottom of the toolbar to use a tool or pin it. Ink remembers your pins and keeps tools that don’t fit in the menu. Choose **Restore defaults** to reset your pins.

Switch pages at the bottom left and adjust zoom at the bottom right. Press F6 to move between the canvas, bars and panels, or Shift+F6 to go back. Scroll over a floating bar to move the canvas.

You can also pin **Design system**, **Document fonts**, **Scripts** and **Import and interchange** from **More tools**.

V select, H hand, F frame, R rectangle, O ellipse, P pen, Shift+P pencil, T text. Drag to draw a shape, or click for a default size. The image button and dropped files place PNG, JPEG and WebP images, videos and [3D models](appearance.md#3d-models).

**Pen.** Click for a corner, drag for a curve. Click the first anchor to close the path. Enter, Escape or a second click on the last anchor finishes it. Backspace removes the last anchor.

**Pencil.** Hold **Pen** and choose **Pencil**, or press Shift+P. Drag to draw freehand. Press Escape while dragging to discard the stroke. Release to keep it as an [editable path](shapes.md#editing-a-path). Draw another stroke or press Enter to edit the last one. Undo removes one stroke at a time.

**Editing a path.** Drag anchors and handles. Click the line to add an anchor. Double-click or Alt-click an anchor to switch between smooth and corner. Hold Alt while dragging a handle to break the curve. Delete removes the selected anchor. Drawing with the pen while editing adds a contour. The inspector sets exact positions and opens or closes the path. Editing a path inside an instance records an override.

With several shapes selected, the inspector combines them by union, subtract, intersect or exclude. They stay editable in a [boolean group](booleans.md#in-the-editor). Rectangles, ellipses and boolean groups can be converted to paths.

## Panels

The left panel has Chat, Layers, Components and Slides. Alt 1, Alt 2 and Alt 3 show Layers, Components and Slides, and Alt 4 shows Chat. The [message box](agents.md#where-chat-is) stays under every tab. In a narrow panel the tabs are icons. The right panel switches between Design and History. Review appears when the design has open assignments or variations. Ctrl \ shows or hides both panels.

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

**Components** lists reusable components from this design and linked libraries. Hover over a row to preview it. From search, press Down to reach the results, then use Up and Down to browse. Escape dismisses the preview. Click or press Enter to insert, or drag onto the canvas.

Open **Component view** beside search and choose **Previews** to see thumbnails. Turn on **Most used** to sort by the number of instances in this design. The order stays put while you insert components.

**Inspector** fields commit on Enter or when focus leaves, and Escape restores them. Drag a label to change its number, or use the up and down arrows, with Shift for larger steps. Arrow steps show on the canvas at once and become one edit when you leave the field. Fields that differ across the selection show Mixed. Typing sets them all to one value, while dragging the label or using the arrows moves each layer from its own. Padding takes one, two or four numbers.

Press a section's title to fold it. Folded sections are remembered.

Click a colour swatch to open the picker. **Strength** changes how opaque that colour is. For a gradient, click a stop’s swatch. The strip above the picker marks that stop and shows how its colour mixes with its neighbours. Changing Strength affects only that stop. The layer’s opacity stays the same.

## Menus and commands

Right-click a layer on the canvas or in the list for what can be done with it. The menu leaves out what can't run now. Ctrl K lists every command with the reason one is unavailable, starts with the ones you ran last, and can search the layers for what you typed. Tooltips on alignment and shape buttons show their shortcuts.

## Components

Open **Review** and check **Page** or **Selection**. Ink looks for three or more sibling frames or groups with matching layers, layout and styling. Select a suggestion to highlight all the matches and see which text differs. **Create component** uses the first match as the master and keeps each instance’s text. Undo returns the original layers.

Ctrl Alt K makes the selection a component. Changing a layer inside an instance records an override, so later edits to the component still reach everything else. Reset drops overrides, and Ctrl Alt B detaches the instance. Deleting a layer inside an instance hides it.

## The Windows tray icon

Ink's icon in the notification area sums up every open tab. A solid mark means Ink is ready for connections. When an agent edits, the mark briefly takes that session’s two colours. A muted tip calls your attention to an error, a changed or missing file, or a question. A hollow tip means agents can't connect, because no design is open or its connection failed. The icon follows the taskbar's light or dark colour.

Press it to bring Ink to the front. Right-click it for a new design, the agent setup and **Quit Ink**, which asks about unsaved edits as closing the window does. Closing the window still closes Ink.

## History

Select one frame and choose **History → Frame history**. Choose an earlier edit or named checkpoint to preview it. Other people and agents keep working on the live design. Escape returns to it without making a change.

**Add copy beside frame** puts an editable copy on the page and fits both versions in view. **Restore frame** replaces only that frame and its contents. You can undo either action. If someone edits the design during preview, reopen frame history. If a linked component or resource changed, open the full version as a draft to inspect its original resources.

To keep a revision you can open alongside the current design, choose **Checkpoints** in History. [Save a named checkpoint](recovery.md#named-checkpoints) and restore it as a new draft. Choose **Edits** to return to the undo list.

Open **History** in the right panel, click the clock arrow in the top bar or choose **Ink → History**. Ink keeps the last 2,000 edits for each design, newest first. Search by action, layer name, author or revision. Layer names reflect the time of the edit.

Choose **Agents** beside the edit count to see only agent edits. Choose **All** to include your edits again. Both filters keep your search.

Select an edit to see its details. A solid fill change on one layer shows both colors. Use **On canvas** to locate the layer, then **Return to previous view** or Escape to restore the previous page, selection and zoom.

Choose **Undo** beside any edit to reverse just that change. For example, undo a move and keep a later fill change. Choose **Redo** on the same row to bring the move back. If another edit depends on the one you picked, Ink leaves the design intact and shows what blocked the change. Undo the dependent edit first.

Reopen a saved design or draft on this computer to pick up where you left off, including edits you can redo. Ink keeps [history in the local library](recovery.md#edit-history). Sharing the `.ink` file shares only the current design.

## Working with agents

Choose **Copy for agent** on a layer’s context menu to copy its name and Ink reference. A connected agent can read that layer while the document is open. **Reserved by** above a frame tells you which agent is working there. You can still edit it.

Use **Chat** at the top right to [message a provider](agents.md#chat-in-ink). Open **Agents** to connect a client, manage permissions or see each participant’s selection. In a narrow window, look under **More actions** for **Show chat** and **Agents**. **Follow** keeps your view on theirs until you pan or zoom.

Each session gets a pair of colours. Match the stripe in Chat or Layers to the pointer on the canvas, even when two sessions use the same agent. Your own selection has a contrasting outline so you can see it over light and dark artwork. The mark in the document bar follows the last agent that edited, for as long as it is connected. An edit that conflicts with a newer one is not applied. Ink shows what changed, and Apply anyway repeats it on the current document. Typed text, names, inspector fields, colours and drags are all compared with the document as it was when you started. Selecting something else, saving or closing commits what you were typing to the layers you began with.

### Canvas comments

Choose **Comment** on the toolbar or press C. Click a layer or empty canvas, write a note and choose **Comment**. The pin stays in the design file and follows its layer. Click the pin to edit or resolve it. **Canvas comments** in the chat header lists notes across pages, including resolved notes you can reopen.

Choose **Add to chat** on a pin or **Add all open** in the comments list to append notes and their locations to the current draft. Review the message and press Send when ready. Saving a comment alone sends no message. Connected clients with document access can read saved comments.

### Design memory

Select one layer, or clear the selection for a page decision. In **Review → Design memory**, choose **Record decision**. Write down what you chose and why. Use **From feedback or directions** to start with a resolved comment, a design direction or a variation.

Anyone with access to the document can read the saved decision. **Add to chat** puts it into an unsent message. **Use as agent guidance** tells future agents to follow the decision for that layer or page. Editing the decision or choosing **Stop using as guidance** withdraws that approval.

### Design directions

An agent that starts a design [states a direction](agents.md#direction-for-a-new-design) with its first frame. A signpost in the session’s colours appears beside that frame’s name. Point at it to read the idea, or click it for the audience, the outline and the system. Frames that follow the same direction have a signpost without a box, and their card leads back to the frame that states it.

When you zoom out until a frame is less than 64 points wide, a small mark takes the pin’s place. Frames that only follow show nothing at that size.

- **Hide direction pins** in the card hides them all in this window. Agents still follow the directions. To bring the pins back, right-click empty canvas and choose **Show directions**, or search for it with Ctrl+K.
- **Retire** ends a direction for everyone. Its pins go and agents stop following it. Choose **Undo** in the message, or undo “Retire direction” in History, to bring it back.
- **Add to chat** puts the direction in your message, for example to ask for a change.

To write one yourself, leave a comment on a frame that starts with `Direction: ` and the idea. You can add a line that starts with `For: `, numbered lines such as `1. ` for the outline, and one that starts with `System: `.

### Review requests

Open **Review** in the right panel to see assignments and variations across all pages, including work still waiting for an agent. When the inspector is hidden, choose **Review** beside the inspector button. You can also press Ctrl K and search for “Review” or “Requests”.

The newest round appears first. Review and Chat are on opposite sides of the window, so both stay open.

Open a request to read the thread or locate its layer. When Ink can match the replying agent’s latest edit to a request it claimed in this session, you can inspect that change and undo it directly. Reopening the file keeps the thread and edit history but drops this session link.

Choose **Resolve** when you’re done. Resolving the last open request closes **Review** and returns you to **Design**.

### Explore variations

Select a frame and choose **Explore variations…** beside **Ask in Chat** in the inspector, in the frame’s context menu or from the command palette. Ink copies the whole top-level frame. If you select Cover inside Player, choose **Explore Player…** and check the frame name in the dialog. The frame must be visible and unlocked. It can contain component instances but no component definitions.

1. Write what the versions should share. For example, “Keep the cover and track. Make the player easier to read.”
2. Start with **Layout** and **Typography** or write your own directions. You can have one to four. **Draft in Chat** opens an unsent message with the frame, brief and directions. Reopen Explore on the same frame to update that draft. Drafting creates no copies or assignments and leaves access unchanged.
3. To queue work, choose a connected agent or **Any editor** for each direction. Each reviewer can take one assigned copy. Agents who can edit the document can take several in turn. **Add direction** keeps the shared recipient. If the rows have different recipients, choose one for the new row.
4. Choose **Create 2 copies & queue**. The count follows your directions. If the same brief, directions and recipients are already waiting, **View existing** opens that round. Each new round has a number in Layers, Review, Compare and the copied handoff.
5. Ink places editable copies beside or below the original and opens **Review**. **Waiting for pickup** means nobody has claimed the work. Choose **Copy handoff** once per recipient and paste it into their client. Each editor takes one request at a time. **Working** means an editor has claimed the copy. A reply makes it **Ready**.
6. Use the fit button beside the round number to see the set on the canvas. **Return to previous view** restores your selection and zoom. Choose a direction in **Review** or choose **Compare** to start with a ready result. Click a preview or use Tab and Enter. In a narrow window, use the direction menu above the copy. **Edit on canvas** jumps to the frame.

If a recipient has **Review only** access, check the box beside their name and choose **Allow edits & queue**. Ink grants access only after it creates the copy and the recipient claims it. Access ends when the agent replies or disconnects, or when you stop, reassign or undo the request. Canceling leaves access unchanged.

Open **Agents** to see the assignment and remaining time or choose **Revoke**. The access menu offers **Edit this document** and **Edit variation** for 15 minutes, 1 hour, 4 hours or until disconnect. A timed grant starts when you choose it. The agent stays on **Review only** in other documents and after the grant ends.

While waiting, you can **Reassign** or **Stop waiting and keep copy**. For work in progress, **Stop request** withdraws the assignment and leaves the partial design. It cannot stop the external client itself. Once a result is ready, **Keep** leaves a separate frame and closes the request. **Discard…** removes the copy and closes its request. Undo restores both.

Requests and copies survive reopening. Live claims end on disconnect. Reassign a request if its named editor is gone. Older Ink builds that don’t understand variation requests cannot open files containing them.

### Ask in Chat

The message box shows your selection as a chip and [sends it along](agents.md#canvas-tools), so you can select a layer and write. Tag layers when the message has to name them.

Select a layer and press Ctrl Shift A, or right-click it and choose **Ask in Chat…**. Ink tags the selection in your message and puts the cursor there, without changing the open tab. Type **@** to add more layers by name, text or ID, including layers inside collapsed groups. Choose a match with the arrow keys and Enter or Tab, or click it. Escape dismisses the picker. Type **/** to start a [skill](agents.md#canvas-tools) the same way.

Write your message and press Enter to send it. Shift Enter starts a new line. Paste a screenshot, or drop images, SVG, HTML or code files on the chat, to [send them along](agents.md#canvas-tools). With **Chat only**, remove the tags or choose **Review only** or **Ask to edit** before sending.

To review an existing pinned request, click its pin or open **Review**. You can read replies, reassign an unanswered request or resolve it.

## Files

Ctrl N, Ctrl O, Ctrl S and Ctrl Shift S create, open, save and save as. Ink asks before closing or replacing a document with unsaved edits, and asks again if new ones arrive while it is saving or while another file is loading. Text being typed is part of a save. If that text conflicts with a newer edit, the save or close stops. Discard drops everyone's unsaved changes, including edits made while the dialog is open.

The menu exports a Pen schema JSON copy. If the conversion loses information, Ink shows the affected layers before you export. The copy uses the revision shown in that dialog. See [Export](export.md) for PNG, JPEG, WebP, SVG and clipboard options, [Prototypes](prototypes.md#share-a-clickable-file) for a clickable HTML file, and [Slides](slides.md) for deck PDF export.

## Frame timings

Set `INK_FRAME_TIMINGS=1` before starting Ink to log drawn frames to standard error. Rune reports the UI update (events, view, layout and paint) and encoding (including uploads and submission). The canvas threads report the time each tile takes, and how long finding the parts an edit changed took. These stages can overlap. They exclude the wait for the display, so their sum does not measure FPS.

## For contributors

- **Look.** Theme colours come from [ink-ui.tokens.json](../design/ink-ui.tokens.json). See [Change the theme](../design/README.md#change-the-theme), and [Colour themes](settings.md#colour-themes) for what a designer can change. Document colours never come from the theme.
- **Browser.** The panel and the pages on the canvas are built from four files in `crates/ink-desktop/src/browser/`: `page.rs` holds the state of one page, `hand.rs` translates input, `parts.rs` has the pieces of the bar and `rules.rs` has the rules without interface code, which Tear tests. `page.rs` has the only `match` on engine events and no `_` arm, so a new event fails to compile until both surfaces handle it.
- **Traces.** For detailed Rune traces, build with `cargo build --locked -p ink-desktop --features rune/frame-profile` and set `RUNE_FRAME_LOG` to a new file path before launching. Rune writes one JSON record per frame. `RUNE_GPU_LOG=1` identifies the graphics adapter.
