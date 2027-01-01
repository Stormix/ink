## 0.3.5 (2027-01-01)

### Features

- Chat now starts Claude Code and Codex with your own settings, tools, skills and MCP servers, and in the design’s Git repository if you trust it. Claude Code asks in the chat before it does something your settings don’t allow. Its replies no longer start at low reasoning effort.
- Stop a reply, or change the model or canvas access, and Claude Code or Codex still knows the whole conversation. Before, it continued from a short summary.
- Chats now edit the design directly, and **Ask to edit** is gone. Undo any edit in History, or choose **Review only** to keep an agent from editing.
- Turn the skills that come with Ink on or off for chat in Settings → Agents.

### Fixes

- See why Claude Code or Codex could not finish a chat. If your login is missing or expired, Ink now tells you how to sign in again.

## 0.3.4 (2027-01-01)

### Fixes

- See how much context a chat has used in the agent menu. If the provider only reports a quota or token counts, the menu shows those figures instead.
- Get updates on Windows as soon as the Windows version is ready. Ink no longer waits for the Mac version first.

## 0.3.3 (2026-12-31)

### Features

- Drag a prototype link onto empty canvas to create a screen. Try the Ink transition between screens, set the visible height of a scrolling frame, and show calculated totals such as `{48 * count}` in text during playback.
- Pause agent access to the current design in Settings. Resuming keeps your standing permissions and leaves temporary grants expired. If you choose Keep mine during review, Undo brings back the proposal without applying it.
- Press Send to Ink again to update the same design. Ink adds what changed in Figma and keeps your own work. If you both changed the same thing, Ink keeps its version and lets you choose.
- Choose **Wet ink** under **Other colors** for a dark look with animated controls. Draw a sheet to size on Home, scrub through the day’s edits, and compare an agent’s proposal on the canvas. Settings has interactive examples, and Export shows how large each file will be.
- Press B to make an editable button and try its hover and pressed states in playback. Use the tab menu to duplicate a design. When closing a tab, see which edits you and your agents haven’t saved.

### Fixes

- Keep a combined shape on the canvas when its edges fit closely. Some combinations drew nothing or lost an area.

## 0.3.2 (2026-12-31)

### Features

- Include a URL in Chat so the agent can open it in Ink’s browser, inspect the page and take screenshots for that reply.
- Record a design decision and its rationale in Review. Link it to feedback or a variation, add it to Chat, or approve it as guidance for future agents.
- Send selected layers or a whole page from Figma to a new Ink design. [Install the Figma plugin](https://ink.stormix.dev/docs/figma/) and choose **Send to Ink**.
- Select a frame and open History → Frame history to preview earlier edits and checkpoints. Add an editable copy beside the frame or restore it in one undoable edit.
- Find matching groups in Design checks and agent drafts. Select the matches together and turn them into a component with editable text overrides.

### Fixes

- Remove the outline around agent names beside canvas cursors.
- Let agents inspect a selected layer with its containing frame, component and design guidance. Queued messages flag targets that moved or disappeared.
- Include confirmed edits and unfinished checks in the editable chat summary after an interruption or provider change.
- Keep agent reads at one revision and preserve the original result when an edit is retried. T3 Code can now pass a design direction and the revision it inspected.
- Queue a separate review for each proposed design and let teams plan component and accessibility checks together.
- Show which frames an agent checked, which checks remain and when the design has changed since review.
- Canvas rulers are now off by default. Ink keeps your saved setting. Press Alt+R (Option+R on Mac) with the Ink shortcut preset to show or hide them.
- Change Canvas access without leaving the current chat or losing your draft.
- In Changes, click a layer name to see what the agent changed on the canvas. Check the changes you want to undo.

## 0.3.1 (2026-12-30)

### Features

- Find local agents, get sign-in instructions and check available models in Settings → Agents. Ink now detects Gemini CLI and GitHub Copilot CLI and can install a verified private copy of Claude Code on Windows x64 and Apple Silicon.
- Save export settings on layers and export a whole selection as separate PNG, JPEG, WebP, SVG or PDF files. Check names, dimensions and conflicts before writing to a folder.
- Keep styled words, export scales and filename suffixes when you open a Figma file or paste layers from Figma.
- Agents can read a selected frame as text and preview changes to its copy, spacing and variable bindings. The preview includes a PNG and edits you can undo together.
- Press Shift+P to draw freehand with Pencil. Each stroke becomes a path you can reshape or undo separately.
- Choose from ten gradient finishes in the shader picker. Switch between grain, halftone, fluted glass and other finishes while keeping your five colors and gradient placement.
- Keep chats and drafts on this device for each design. Delete one conversation or all of them, and review what to share when you resume a chat or switch models.

## 0.3.0 (2026-12-30)

### Breaking Changes

- Set `INK_PEN_SERVER` before you use `ink-pen active`, `pull` or `push`. It is the path of the server program in the `pencil` entry that Pen adds to your coding tool’s MCP settings.

### Features

- Put your designs on 3D models. Choose a material under **Artwork**, such as a phone screen or a label, and click the frame to show on it. The model follows every edit to the frame, in each view and in exports. Agents can do the same, and find the names of materials with `Materials`.
- Drag a corner bracket to resize a layer. Hold Alt over another layer to measure the gap. Turn rulers off in Canvas settings. Agent pointers show names and activity, and comment pins show message counts. You can resolve conflicting edits beside the layer.
- Drop HTML, SVG, CSS, code, design tokens, Markdown and more image formats on the chat, so an agent can work from your files. Chat now says why it can’t add a file.
- Play the animations in 3D models. Add a clip in the Fill section, hold it at any moment or put it on the timeline with one press, and export it as a video. The camera and light of a model can move on the timeline too. New blur and focus settings keep part of a model sharp. The Blender add-on sends object animations along.
- Preview color vision differences in Compare sizes. Pick two fills or strokes to see how close their colors look across themes and jump to the layers that use them.
- Compare a frame at several widths and themes without changing your design. See which previews have layout problems in **Compare sizes** or ask an agent to check them with `capture`.
- Find variants, properties, and slots just below Place. When selected layers use different themes or variable values, the inspector shows Mixed.
- Keep a sidebar fixed while the rest of a grid grows. Edit pixel and fractional column widths in Auto layout, import them from HTML and export them to CSS or Tailwind. Choose whether to upgrade an existing file to v2 or save a separate copy.
- Choose Review or Edit for an agent in each open design. Changing the default affects new agents. A temporary grant limits edits to the chosen design or assigned variation, then returns the agent to Review.
- Check a selection or page in Review, preview variable bindings across themes and apply them in one undo step. Agents can read the same findings with `lint`, and the CLI supports `.lint --json`. Proposal reviews highlight new and worsened findings across retries. If the design changes, ask for a fresh preview.
- Space selected layers evenly across or down. To set an exact gap, choose a key object in **More actions** beside Align. That layer stays in place.
- Open Player or the Somna night train designs from Home. Each copy is a separate draft you can edit offline.
- Preview local fonts on selected words or frames in Font Studio. Keep the heading while trying body fonts, check wrapping and missing glyphs, then apply the changes in one undo step.
- See who edited a design and when in History, on the canvas and on Home. Preview an earlier version while others keep working, open it as a new draft or bring it back in one undoable step.
- Browse recent designs in a grid or list, start a sized sheet and find chats from open designs on Home. Review unsaved work before restoring it, or open the saved file and leave the recovery copy in place.
- Match an agent’s pointer to its stripe in Chat and Layers, even with two sessions of the same agent. Ink Dark and Ink Light use square controls and Geist. Selection outlines stay visible over light and dark artwork. Choose Blume Soft, Ink Classic or an imported theme under **Settings → Appearance → Other colors**.
- Remove a photo’s background offline. Preview the cutout on the canvas, trim or expand its edges, then apply an editable mask. Hide or discard the mask to see the original photo.
- Ink keeps a local record of who edited each design and when, including undo and redo. You can clear the log without losing undo history.
- Place 3D models in a design. Drop a GLB file from Blender or another 3D app, turn it on the canvas and change its camera, lens, light and shadow. Copies share the file and keep a camera of their own. Agents can place and light models too. Pictures, video, SVG, HTML and PDF include them. Pen copies leave them out.
- Save a named checkpoint in History and restore it as a new draft alongside the original. Home keeps your checkpoints and shows how much space they use, even after you delete the source draft.
- Agents can match numbered screenshots to layer IDs, pick overlapping layers and measure gaps with Review access.
- Drag a fill, stroke or effect by its name to reorder it. Open a row to edit its settings, or use More effects to find masks, texture and adjustments.
- Paste HTML into a new draft or an open design and review the editable layers, blocked resources and missing fonts before adding them. Web imports now reuse compatible color and length variables and show name conflicts before changing the canvas.
- Drag anchors in the Points preview. To position one precisely, select it with the arrow keys and enter its X and Y coordinates. Choosing “Set each corner” for several layers keeps their existing corner radii.
- Preview an editable backing behind hard-to-read text in Review. Ink checks each text style over time and shows the contrast before and after the change.
- Preview a selection at the foot of Properties, choose an export format and stop an image export in progress. Ink shows the pixel dimensions first and measures the file size for images up to four million pixels.
- Edit position, size, rotation and corners together in Place. See how a parent positions a layer, or clear the selection to see the page, document themes, variables and styles. Opacity is now called Strength in the editor and animation timeline.
- Mark frames ready to build, copy a selection summary or export a handoff folder. Use `.compare --handoff` without opening the design, then open the report in Ink to verify the submitted screenshot against the saved frame.
- Review an agent’s changes by layer while keeping chat in view. Drag the divider to compare a proposal with your design, then take the layers you want. For edits already on the canvas, uncheck layers to preview an undo and choose Undo to confirm.
- Inspect a saved design with `ink-cli inspect FILE --json` and review layer changes in Git with `ink-cli textconv FILE`, even while the design is open in Ink.
- Give an agent temporary edit access to one document or an assigned variation. See how much time remains and revoke access from Agents.
- Preview selected fills and strokes in each theme, then replace their colors or link them to a variable in one undoable edit.
- Send models from Blender. With the Ink add-on, connect Blender to a design and press **Send to Ink** to place the selected objects. Send them again to update every view in one undo step. Each view keeps its camera and light. Unlink a view to keep its model as it is.
- Compare light and dark on first launch, connect an agent or skip straight to a design. Settings now groups appearance and canvas controls together. Under Files, you can clear local edit activity for the open design and its current recovery copy.
- Buttons and fields show when you hover, press or focus them. Command search shows icons and shortcuts beside results. The colour picker calls opacity **Strength** and shows the selected stop when you edit a gradient.
- Choose Ink, Figma, Adobe Illustrator, Adobe Photoshop or Pencil shortcuts during setup or in Settings → Shortcuts. Change individual keys, check for conflicts and keep your changes separate for each preset.
- Find layers and chats from command search. See each page’s layout beside its name and ask an agent for changes without leaving the tab you’re using. Open the agent menu to change models, effort or canvas access. Use the plus menu to attach files, mention layers, add skills or plan with a team.
- Drag gaps and padding in Layout or on the canvas. Use the arrow keys to adjust a measurement, or press Escape to cancel a drag. Line up shows the spacing between selected layers.
- Drag Strength in 5% steps or type an exact percentage. You can also add a screen light from the page properties.
- Tidy selected layers into a row, column or grid without grouping them. Drag the gaps on the canvas or enter exact distances in the inspector.
- Preview selected text against its baseline and see the measured line height in the Type section.
- In History, preview the layers in an agent task and undo or redo its edits together. Unrelated edits stay in place. Agents can group batches with `begin_task` and `task_id`.
- Layers and the inspector dock at the window edges. Drawing tools run down the left of the canvas. Open **More tools** for pins that don’t fit. Switch pages and zoom from the bottom corners. Press F6 or Shift+F6 to move between groups of controls and the canvas. Within a group, press Tab to reach a button and Enter to activate it.
- Add WOFF2 files to a design without installing them. Paste HTML uses attached fonts to wrap text in the offline preview and flags missing weights and characters.

### Fixes

- Chat shows proposals on the canvas when the reply arrives. Expand a frame to choose individual layers, or apply the whole proposal in one step. Design checks group repeated warnings by type.
- Use Show layer in a build comparison to select the affected layer or its editable instance. You can also open catalog overlays when the design and app differ in size.
- Pressing Enter on a focused component button in Properties now activates the button. Previously, it could change the selection on the canvas or start editing text.
- Review the full Ink entry before changing a coding tool’s configuration. Ink hides unrelated values and asks you to review the change again if the file changed.
- In Variables and styles, theme menus open next to the control you clicked. You can rename themes and add or rename values without losing focus. Collapsing Document themes in the dialog leaves the sidebar unchanged.
- File alerts keep their actions in reach in narrow windows. The buttons and example previews on an empty Home screen now line up with the design.
- Hide Chats on Home to make room for more of your designs. Show it again to pick up your unsent message.
- Click Home in a narrow window without the tab scroll arrow intercepting the click.
- Ink finishes writing exported images before they appear under the name you chose. If another app saves a file there first, Ink keeps that file intact.
- Press F6 to reach the page picker, then Enter to open it or F6 again to move to History.
- On Windows, grain in imported Pen shaders stays consistent across tiles and captures while the graphics card starts up.

## 0.2.10 (2026-12-28)

### Features

- See your canvas selection in the message box and send it with your message, so you can select a layer and write “make this lighter” without tagging it. Choose × to leave it out.

### Fixes

- **Review** now takes the canvas to the draft and fits it in view. If the chat card is open over the canvas, it folds out of the way.

## 0.2.9 (2026-12-28)

### Features

- Type words to search for, or an `http://` address, when you open a browser on the canvas. While a page has the keyboard, `Ctrl+L` changes its address, `Ctrl+R` reloads it, `Ctrl+[` and `Ctrl+]` go back and forward, `Ctrl+T` adds a page and `Ctrl+W` closes it, each with ⌘ on a Mac. Closing a page that holds something typed asks first.
- Give a browser on the canvas the panel’s bar: Back, Forward, Reload that turns into Stop, and an address field you can type in. The width and the rest of the page’s actions are menus, a line shows that the page is loading, and the words above a page show its title.
- Capture a browser on the canvas the way the panel does: the visible part or the full page, sent to Chat or added beside the page. The capture waits for the page to settle, shows its progress and can be cancelled, and the page stays selected afterwards.
- Keep using a browser on the canvas while it moves between pages. A link, a reload, Back and Forward no longer end page input, and a link that asks for a new window opens in the same page. Escape reaches the page first and leaves it selected. The pointer takes the shape the page asks for, and the wheel scrolls while you pick an element.
- Move the picked element in the browser panel with the arrow keys: up for its parent, down for its first child, and left and right for the elements beside it.
- Find out what happened after a crash. When Ink stops because of a fault of its own, it saves a report on this computer, and the next start says so with **Show report**. Nothing is sent anywhere, and the last ten reports are kept.
- Open `.ink` files with Ink from Finder on a Mac. Double-click a design, or drop it on Ink in the Dock.
- Find every setting in one window. Press Ctrl , or choose **Ink → Settings…** for Appearance, Canvas, Files, Agents, Voice, Shortcuts, Updates, What’s new and About, with the section you last used open. Type in **Search settings** to see matching settings from every section. A setting that differs from its default has an arrow that puts it back, and **Reset section** does the same for a whole section. Chat providers, voice input, keyboard shortcuts and About open here instead of in windows of their own, and font downloads for imports now have a switch under Files.
- Choose colour themes from small pictures of the editor under **Settings → Appearance**, with the dark and light palettes side by side. A click applies the theme at once, and the bin under an imported T3 theme removes it.
- Read what changed in each version under **Settings → What’s new** or **Ink → What’s new**, without a connection. After an update, Ink says which version is installed and offers the notes. **Settings → About** shows the version with its commit, copies it for a report, and opens the website, the source code, the licences and a new issue. `ink`, `ink-cli`, `ink-mcp` and `ink-host` take `--version`, and the Ink menu has **Check for updates…**.

### Fixes

- Keep the address of a browser on the canvas in step with the page. Retry opens the address you asked for, an unloaded page comes back to where a link took it, and Back goes through every earlier address after a page was unloaded.
- Keep a resting browser on the canvas as sharp as a running one, and keep its picture while its width changes.
- Open a browser on the canvas in Ink’s light or dark theme, as the panel does.
- Keep a browser tab you typed into running when many tabs are open, so what you typed is not lost.
- Keep the close button of a message at the bottom inside the message in a narrow window.

## 0.2.8 (2026-12-28)

### Features

- Animate colours, gradient stops, blur, shadows, corners, size, strokes, shader settings and colour adjustments. Agents name the property in a `design.motion` track, such as `fill` or `appearance.adjust.exposure`, and use the same keys, curves and springs as before. A size change leaves the layers inside in place. Designs that use the new properties need this version of Ink to play them.
- Combine shapes and keep editing them. **Union**, **Subtract**, **Intersect** and **Exclude** now make a boolean group that follows every change to its shapes. Switch the operation in the inspector, double-click to edit a shape, even one that was cut away, and choose **Convert to path** when you are done. Agents and scripts can do the same.
- Drag a picked element out of a browser on the canvas and into a frame. A line shows where it lands in a row, a column, a wrapping row or a grid, and one undo removes the import. The arrow keys move the pick to the parent, the first child and the elements beside it.
- Open up to 24 browsers on the canvas of one design. Pages you aren’t using rest as a picture, then freeze and unload, so many stay cheap. The words above each page say whether it is live, still, frozen or unloaded. Reopening a design shows every page’s last picture at once, and selecting one loads it where you left it. A page you typed into is never unloaded by itself.
- Ink now includes nine design skills by Jakub Krehel, covering typography, color, layout, interface polish, copy, motion, accessibility and reviews, and two by Jakub Antalik for choosing and tuning transitions. Type **/** in chat to start one, or let a connected agent open it. Nothing is downloaded.
- Give an agent in Ink's chat **Can edit**, and it works on the open tab directly, like an agent connected from outside. Undo any of its edits in History.
- Agents in Ink's chat now follow Ink's design guide without `/skill:ink-design`. They choose a direction before drawing, and new guides cover web pages, tables and charts.
- Agents in Ink's chat see the drafts they propose and can correct them. A corrected draft replaces the earlier one instead of adding another.
- Drafts from Ink's chat can add, move and remove layers inside existing frames, and bring the variables, styles, components and images they use. Review lists what a draft adds to the design, and Accept adds it all as one undo step.
- Export a frame or selection as code that is laid out like the design: **Copy as HTML and CSS**, **Copy as Tailwind**, **Export as HTML and CSS…** and **Export as Tailwind…**. Rows, columns, wrapping and grids become flex and grid. Variables become custom properties, themes become selectors you can switch, each component is written once, and hover and pressed variants become `:hover` and `:active`. The message after an export says which layers kept a position of their own and which elements were guessed. Agents and `ink-cli` get the same code from `export` with `styles`.
- Adjust exposure, contrast, highlights, shadows, warmth and saturation on any layer, fade it out in one direction or dissolve it into grains. The controls are under **Adjustments** in the inspector, and agents and scripts can set them too.
- Compare a frame with a screenshot of your running app, pixel by pixel. Select the frame, choose **Compare with screenshot** and enter the time the app was held at. Ink draws the frame at that exact moment, shows where the two differ and names the closest layer. It never resizes either picture, reads phone screenshots in Display P3 and keeps them on your computer. Use `.compare` in `ink-cli`, or let an agent call `compare_screenshot` on a folder you share with `--screenshots`.
- Add Ink to your coding tools from **Connect an agent**. Ink finds Claude Code, Codex, Cursor, OpenCode, Gemini CLI, Claude Desktop, Kiro and Zed, shows whether it is in each one's MCP settings, and writes its entry when you press **Connect**, after showing the file and the lines that change. It keeps a backup beside the file, leaves comments, formatting and other servers alone, and **Remove…** puts the file back as it was. `ink-cli connect` does the same from a terminal.
- An agent now states a direction with the first frame of a new design: who it is for, the idea and an outline. Ink records it on the frame, so later turns and other agents keep to it, and shows it in the conversation when a chat asks to edit. Edits inside existing frames go straight through. `read_skill` takes a `task` and returns the guides for that kind of work in one answer.
- The direction an agent states for a design now shows on the canvas as a signpost beside the frame's name. Click it to read who the design is for, the idea, the outline and the system. Frames that follow the same direction get a quieter pin that leads back to it. You can hide the pins, add a direction to chat, or retire it so that agents stop following it.
- Make a layer or background blur change across the layer. Turn on **Progressive** in a blur’s settings, then set its start and end radius, direction and range. Add **Motion blur** to smear a layer along any angle. Agents can set both.
- Give a layer Display P3 colours under **Colour space** in the inspector, or with `appearance.color_space`. PNG, JPEG and WebP exports keep them with a colour profile. Turn on **Wide colour** in Preferences and restart Ink to see them on a screen that supports P3. Elsewhere, Ink shows the nearest sRGB colours.
- Export a shader fill or effect as code for the web, React Native Skia, SwiftUI and Android. Choose **Export code…** under a shader to get a zip with its settings, size and time as parameters, including an Android project that runs. All 41 presets export, with a separate background image for effects such as Liquid glass. Ink says what is in the way when an effect can’t be exported. Agents use `export_effect`, and `ink-cli` has `.effect`.
- Save a layer's fills, stroke, effects, finish and motion together as a recipe and use it on other layers. Open **Recipe** in the inspector. Shaders, images and variables come along. Ink shows when a layer or its recipe has changed, and asks before it replaces your changes. Agents can save, apply, update and refresh recipes, and see which layers use one.
- Split colours along the edge of glass and spread its light further in. Set **Split %** and **Spread %** in a glass effect’s settings. Agents can use `color_split` and `light_spread`. Glass you already have looks the same.
- Add an outer glow, inner glow, bevel or one soft side to a layer from **Glow and edges** in the inspector. Agents can set them in `appearance`.
- Make a layer up to three stops brighter than white under **HDR** in the inspector, or with `appearance.headroom`. It shows on an HDR screen with **Wide colour** on. JPEG exports carry it as a gain map, and apps without HDR show the normal picture.
- Keep rotated and mirrored image crops when importing, editing and exporting Pencil files.
- Get missing fonts automatically when you import a Pen, Figma or SVG design. Ink downloads popular open fonts from Google Fonts and saves them in the design. Turn this off with **Turn font downloads for imports on or off** in the command palette.
- Mask layers with a shape, or with the transparency or brightness of any layer. Select a layer in a frame or group and choose **Use as mask**, or pick the layer under **Mask** in the inspector. It hides parts of the layers above it, which stay editable. Agents set `appearance.mask`.
- Fill or stroke a layer with copies of any other layer. Choose **Pattern** as the kind of paint, then click the layer to repeat. Copies sit in a grid, bricks or hexagons, with their own spacing, offset and size, and follow every edit to the original. Agents can set `pattern` on a paint in `appearance`.
- Add noise in one, two or many colours to any layer, or give it a rough edge. Open **Texture** in the inspector. The pattern stays the same at every zoom and in exported images. Agents can set both with `noise` and `rough_edge` in `appearance`.
- Use Linear Burn and Linear Dodge on layers, fills, strokes and shadows. Ink keeps these blends when importing Pencil and Figma designs.
- Watch a design appear while an agent in Ink's chat is still writing it. With Claude Code, each section shows on the canvas as soon as it is complete and becomes one undo step when the program has run. A program that fails leaves nothing behind, and a change you make to the same layers meanwhile stops it instead of being lost.
- Check layers that move for low contrast, flashing and motion that never stops. Press Alt T, then **Check motion**. Ink measures text against what moves behind it, counts flashes, and finds content that is missing when motion is off. Choose a result to see that moment, why it matters, what to try and the layers involved. Agents get the same results from `check_motion`, and `ink-cli` from `.check`. The checks look at moments and list what they left out, so they don’t replace testing with people.
- Export layers that move as MP4, WebM, GIF or Lottie. Select them, open **Export** and choose a format under **Motion**. Shaders and video fills play in the file too, and a running export can be cancelled. MP4 and WebM need ffmpeg on your computer. Lottie keeps your shapes, keys and easing where it can, and lists the layers that became images. Agents and `ink-cli` can export the same files.
- Share an animation between layers as a motion style. Create one under **Style** beside the timeline, give it to other layers there or from **+**, and change it for all of them at once. Under **Reduced**, choose what plays for people who ask for less motion: the same, no movement, or nothing. Ink follows your motion setting for styles with such a version and can preview both. Agents make and apply motion styles with `Design`, and `capture` takes `reduced_motion`. Older versions of Ink can’t open a design that has motion styles.
- Animate layers on a timeline. Press Alt T, add a property, then drag its keys and the curve between them. Drag the ruler to see any moment, videos included. Turn on Auto-key to make keys by editing layers on the canvas or in the inspector.
- Mix gradient colours in OKLab or OKLCH for cleaner blends, and choose which way OKLCH turns through the hues. Gradients can also repeat, mirror, take a diamond shape or spread from free points you drag on the canvas. **Dither** hides banding. Open a gradient fill or stroke in the inspector to change these. Agents use `style` on a gradient paint. Repeating SVG gradients and Figma diamond gradients now keep their look when imported.
- Morph a path into another shape, draw a stroke from one end to the other, send a layer along a curve and tilt it in real 3D perspective. Choose a path layer under Follow a path in the timeline, or edit points with Auto-key on to change a shape. Agents use the new `path`, `draw`, `along` and `tilt` tracks in `design.motion`. The canvas, captures and MP4, WebM and GIF exports show them alike. Lottie keeps most of them as vectors and turns tilts into images. Designs that use them need this version of Ink to play them.
- Open Pen files that link libraries: Ink copies each library in the file's folder into a page of its own, so its components, variables and themes resolve. Script layers keep their script and inputs for a copy saved for Pen, browser layers become frames with their address, and connections become paths. `ink-pen push`, `pull` and `active` now work with Pen 2.0.6.
- Keep shader fills and effects with linked GLSL files and named textures when importing a Pen design and saving a copy for Pen. Layer translucent shader fills over the paints they sample and apply shader effects to the combined result. Preview simple GLSL and Shadertoy fragments with motion, image channels and alpha masks. Unsupported shaders use a supplied still when available.
- Make layers in a prototype react to hover, press, taps, scrolling, dragging and values, with springs. Let people drag a layer within limits and to snap points, and keep a value in step for sliders and sheets. Find both under **Reactions** in the inspector. Recorded tests repeat drags, and agents can set reactions and drag with `Play`.
- Wrap rows and columns onto new lines, arrange layers in a grid, and give any layer a smallest or largest width and height. Grids can use as many columns as fit, and layers can span several columns or rows. The controls are in the inspector, and agents can set the same properties.
- Select words in a text layer to give them their own font, size, weight, spacing, style or color. **Type details** in the inspector adds lists, paragraph spacing, small caps, OpenType features and variable font axes. Agents can set the same things. Styled words keep their style when the text changes, and Pen export names what it can’t keep.
- Light a whole design from one direction. Turn on **Screen light** for a layer’s shadows, inner shadows, bevel or glass, and they follow one angle, height and strength. Agents set `design.light` and `appearance.light`. Layers that don’t follow it look the same.
- Choose **Write in Chat…** under a shader to describe a look or attach an image and have your agent write it. When Ink can’t preview a shader, the inspector says which line is wrong and **Fix in Chat…** asks for a repair. Agents can check GLSL and see a draft with the new `check_shader` tool and the `ink-shader` guide.
- Choose Shader for a fill or effect and paste GLSL. Adjust numbers, colours, switches and canvas points, choose an alpha mask and add channel images. Ink can now preview bounded loops, branches and helper functions in linked fragments.
- See what each shader fill, stroke and effect costs in the inspector, as an estimate from its code and as time measured on your computer. Choose **Balanced** or **Light** under **Detail** to draw about 1/4 or 1/16 of the pixels on slow devices. Existing shaders stay at full detail. Agents can read the same costs with `list_shader_costs`.
- See a proposed shader over time before you accept it. **Review** now shows the shader on its layer at several moments and says when it doesn’t show, doesn’t move or draws one flat color. Agents get the same frames as a contact sheet from `check_shader` with `layer`, so they can correct a shader before they propose it.
- Choose from 41 original shader presets for fills and effects. Adjust their colours, motion and other settings in the inspector, or use ShaderPreset in Code Mode.
- Link shader numbers, colours, switches and coordinates to variables, so they change with the theme. Type exact X and Y values for shader points. Links stay when you reorder fills and effects or paste new GLSL with the same settings. Agents can bind settings by path. Numbers, colours and `bool` switches keep their variables when you open a Pen file and save a copy for Pen.
- Give rounded corners the continuous curve of a phone. Set a corner radius on a rectangle or frame, then drag **Smoothing** under **Appearance**. Fills, strokes, clipping, clicks and exports all follow the same outline. Agents and scripts can set `shape.smoothing` from 0 to 1.
- Give strokes a changing width, a calligraphy, dry or dotted brush, arrowheads and a wiggle. Open **Stroke shape** in the inspector. The path stays editable, and exports keep the stroke as a vector. Agents can set `width_profile`, `brush`, `start_arrow`, `end_arrow` and `wiggle` in `appearance.stroke`.
- Chat with the Claude and Codex providers you set up in T3 Code without opening or connecting T3 Code. Ink starts their programs itself, so agents see pictures from their tools, Claude can be steered and the limit on tool requests is gone. The model picker says why a provider still goes through T3 Code.
- Set text along a curve or around a circle. Choose **Along a curve** or **Around a circle** under **Path**, or select text with a shape and choose **Put text on path**. Drag the handle to slide the text. The words, font and curve stay editable, and agents and scripts can set them too.
- Fill layers with MP4, MOV or WebM videos, or drop a video on the canvas. A still image shows until you play the page's motion. Saving a copy for Pen keeps the still.
- Web pages now import with real layout. Flex boxes, grids and stacked blocks become rows, columns, wrapping rows and grids that reflow when you resize the frame, with sizes that fit or fill and the page's smallest and largest widths. Paragraphs keep bold words and links as spans of one text layer, and colors and lengths from the page's CSS variables follow document variables of the same name. A whole page is scrolled through first so that lazy sections and images load, entrances are ended, and sticky headers go where they stand on the page. The report lists every frame that kept fixed positions under `layout.fixed`, with the reason.

### Fixes

- Capturing a layer with a single shader keeps fine details sharp when the whole layer fits within Ink's rendering limit. Imported Pen shaders that sample beyond a layer now fade to transparent at its edge.
- Scan lighter menus, choose an export format by name, and see what each canvas access level allows. The Zoom menu groups fixed sizes separately from zoom and fit commands.
- Edit and run scripts faster in large designs. Reading a few layers and changing the look of one no longer resolve every component. After an edit outside components, Ink lays out only the top-level frames that changed.
- Large designs redraw sooner after an edit. Ink reuses the parent links of unchanged layouts, prepares the open page alongside the rest of the design and waits to copy layers on other pages until they are needed.
- Draw shader fills and effects faster by working on many pixels at a time.
- Undo, redo and edit large designs with less waiting. Ink now runs its checks of the whole design side by side.
- On Windows, imported Pen shaders that use sine-based noise can draw on the graphics card. Grain and other fine patterns keep their detail. Ink falls back to software if the graphics card is unavailable or takes too long.
- Line up titles, tabs, rows and fields in every panel and dialog, with one set of text sizes, corners and button heights. Export and import, groups, queued tasks and the panel list now have icons of their own.
- On Windows, imported Pen shaders use the graphics card's pixel coordinates for grain, keeping fine texture steady across still and animated frames. Large photos in linked Pen shaders now use a filtered texture sized for the layer.
- Keep the font, size, weight, spacing, italic, underline and strikethrough of styled words when opening a Pen file that writes a text in parts. A copy saved for Pen has plain text.
- Open a CLI session or list documents faster in large designs. Ink now reads the page list without inspecting every layer and finds component instances in one pass.
- Scripts load large documents in parallel. Read back a font change in a large design without copying the entire document in the script worker. Ink still validates and commits the edit as one undo step.
- A new chat with Claude Code starts faster. It opens at low reasoning effort until the agent first looks at the design, then uses the effort you chose.
- List a page or frame’s immediate children faster in large designs. Scripts that only read layer properties now skip canvas layout.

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
