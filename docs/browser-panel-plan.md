# Browser panel in Ink

Status: reviewed on 2026-12-27. The review comments are included.

## The idea

Open a website beside your design without leaving Ink. Paste a link in chat and the page opens in a panel on the right, with a screenshot ready to send. Take a picture of the page or one element, or bring it onto the canvas as editable layers.

## What exists today

Ink already has **Browser on Canvas**. It runs a hidden Chromium and can load a page, click, type, scroll, pick an element, capture the viewport and import layers. The panel reuses that engine. Four things stop it from working the way we want:

| Today | Evidence | Change |
| --- | --- | --- |
| It only looks for Edge or Chrome | This Mac has neither, so the browser can't start | Ink gets its own Chromium, as Pen and T3 Code do |
| It blocks every address except the site's own | The Habitline page loaded without its images and fonts | Let a page load from any public site |
| It asks pages to reduce motion | Set in `web/session.rs` | Let pages animate in the panel |
| It draws at 1× | Set in `web/canvas.rs` | Draw at the screen's scale, so Retina is sharp |

With public sites allowed, the same page loaded completely in 2.7 s and was captured in 0.25 s, using the Chromium that Playwright installed on this Mac.

## How it works

### The panel

- A globe button in the top bar opens and closes it. It docks on the right at full height. Drag its edge to resize it.
- The Design panel hides while the browser is open and comes back when it closes. Chat is in the left panel, so the two never share a side.
- It holds many tabs. A tab row shows each page's icon and title, with a + button. ⌘-click or a link that asks for a new window opens a new tab. Tabs can be reordered and closed.
- Each design keeps its own tabs while it is open. Reopening a design never loads pages by itself. Recent sites bring them back.
- Tabs you aren't looking at stop drawing. After a while Ink unloads the oldest ones and reloads them when you return.
- The bar has back, forward, reload, the address, page width, pick element, **Capture**, expand and close.
- When empty, it shows the address field, what you can import, and recent sites with **Clear all**. Recent sites are stored on this computer.

### Links in chat

- Paste a message that is only a link: the page opens in a new tab, or switches to the tab that already has it. The link stays in your message and the cursor stays in the message box.
- Paste text that contains a link: nothing opens by itself. Click the link to open it.
- Click a link in any sent message or reply: it opens in the panel.
- When a pasted link finishes loading, its screenshot is added to the draft. You can remove it. Nothing is sent until you press Send.
- A preference turns off opening links on paste. Some links, such as sign-in links, work only once.

### Capture

| Choice | Result |
| --- | --- |
| Send to chat | An image in the draft. This is the default. |
| Place on canvas | An image layer |
| Full page | The whole page instead of the visible part, for either of the above |
| Pick an element | That element as an image, or as editable layers |

### Waiting for animated pages

The panel plays animations as normal. A capture waits for the page first:

1. **Load.** Wait for the network to go quiet, the fonts to load and the images to be ready.
2. **Scroll through (full page only).** Go down the whole page, so sections that appear on scroll and images that load late are shown. Then return to where you were.
3. **Settle.** Let entrance animations and transitions finish. Loops such as marquees and videos never finish, so hold them still for the shot.
4. **Check and capture.** Take the picture once two frames in a row match.

The Capture button shows progress and can be cancelled. Each wait has a limit, so a page that never settles is still captured, with a note that it was still moving. The first screenshot from a pasted link shows the visible part and skips the scroll.

Tested on the Habitline page at 1280 px, with animations on:

| Full-page capture | Text blocks still hidden | Total time |
| --- | --- | --- |
| Right after load | 275 of 290 | 3.7 s |
| After scrolling through and settling | 7 of 333 | 10.6 s |

One section above the footer was still blank after scrolling. So Ink also has to look for text that is still hidden, go back to that section, and capture it while it is on screen to fill the gap. This part is not tested yet.

Limits: some pages hide a section again when you scroll away, or tie motion to the scroll position. One tall picture can't show every state of those. For them, scroll to the moment you want and capture the visible part.

## Decisions

- **Two browsers, two buttons.** The globe in the top bar opens the panel. Browser on Canvas gets its own button in the drawing toolbar. Both are also commands. A panel tab can be moved onto the canvas from its menu.
- **Ink's own Chromium.** See below.
- **Safety.** A public page can't reach localhost or your local network by address. A localhost page can load public fonts and scripts. Each session starts with an empty profile, so you are signed out everywhere. Password fields stay blocked, with **Open externally** for those pages.
- **Known gap.** A public host name that points to a private address is not detected. `docs/web-tools.md` already lists this limit for `*`.
- **Look.** Ink's own controls and theme. Pen is a reference for behavior, not for artwork.
- **Base.** Built on the chat images branch (PR #4), because screenshots use its attachments. It merges after that PR.

## Which browser runs it

Pen and T3 Code are Electron apps, so each ships a full Chromium inside. Ink is native and does not. It will download a small Chromium the first time you open the browser:

- Ink asks first and shows the size: 106 MB on a Mac, 130 MB on Windows. It is Google's published `chrome-headless-shell`.
- Each Ink release names one tested version and its checksum. A new version arrives with an Ink update.
- If Chrome or Edge is installed, Ink uses that and downloads nothing.

Tested on this Mac with three sites open at once, as 640 px pages drawn at 2×: scrolling ran at 60 fps. Memory read 1.1 GB, which counts shared memory more than once, so real use is lower.

## Steps

1. **Design.** Draw the panel in `design/Browser panel.ink` (chat’s place is in `design/Chat sidebar.ink`): empty, first download, loading, page, many tabs, picking, capture menu, error and narrow window, in light and dark.
2. **Engine.** Download and check Chromium, many tabs in one browser, public sites, motion, screen scale, full-page capture and waiting for animated pages. Measure scrolling inside Ink at 2×, and use JPEG if PNG lags.
3. **Panel.** Layout, tabs, both buttons, bar, empty page, recent sites and keyboard input.
4. **Chat.** Open links, attach captures and add the preference.
5. **Check.** Compare the build with the design in both themes. Test the full path on this Mac with a localhost page and several animated public sites. Add a Tear test for links, layout and drafts. Write the docs and changeset, and add before and after shots to the case study.

Later, as a separate change: let the chat agent ask for a capture of the open page itself.
