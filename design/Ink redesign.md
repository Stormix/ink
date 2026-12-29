# Ink redesign: handoff

A redesign of Ink’s own interface, by Mohammed Loulou, made in Ink with Claude Code. Nothing here is in the app’s code yet.

| | |
| --- | --- |
| File | [Ink redesign.ink](Ink%20redesign.ink), revision 1305 |
| Themes | Dark and light. Every color is a variable with both values |
| Look to build | The page **Blue ink**. **Screens** has the same layouts from before the blue |
| Try it | Open **Blue ink**, select **Welcome** or **Editor** and press Play. The parts are playable in **Parts**, **Try it** |
| Status | Proposal. The questions under [Decide first](#decide-first) are open |

## The idea

Every control is a small drawing of what it changes. The gap field shows the gap, the export button shows what comes out, and the page row shows how the sheets lie. The chrome is black, white and flat, so the design on the canvas is the brightest thing on screen.

1. **Color means who did it.** White is you, red to yellow is Claude, cyan to green is Codex. Blue is Ink itself, see [Blue ink](#blue-ink). Color never means good, bad or new, so a problem is told with an icon and words.
2. **Lines and hatching show a size or a place.** They never decorate. Sections are kept apart by space.
3. **Corners are square.** No radius and no cut corners on Ink’s own controls.
4. **Bars float.** Tabs, Play and Web, tools, page, history and zoom sit over the canvas: 16 from the panels, 20 from the top, 12 from the foot.
5. **One solid button in a place.** A second one is soft, the rest are plain text.
6. **Export is in the layer’s properties**, with a picture and the expected file size.
7. **Movement answers something you did**, or shows that an agent is working. Choosing a tool and opening search are instant.

## Blue ink

The interface stays black and white. Blue is the light of wet ink: whatever you touch turns wet and blue, then dries back. Work an agent does is wet in that agent’s colors. So blue always means that something is happening now.

It is never one flat blue. Use the steps together, from deep to thin:

| Deep | Night | Navy | Ink | Sky | Mist | Paper |
| --- | --- | --- | --- | --- | --- | --- |
| 000208 | 000B4A | 0016A0 | 0A2BFF | 4F97FF | C2DCFF | F4F8FF |

These frames are only on the page **Blue ink** (`page-blue`). The 13 frames under [Screens](#screens) are there too, with `page-blue.` before the ID.

| Frame | ID | What it settles |
| --- | --- | --- |
| The blue | `bl-blue` | The steps and where they are used |
| Welcome | `bl-welcome` | The horizon. Get started leads into the editor |
| Export at work | `copy-039f17516d40e233` | The export button while it fills |
| How it moves | `bl-how` | Every movement below, drawn before, wet and after |
| In use, a film | `bl-film` | 17 seconds. Alt P plays it on the canvas |

Springs are stiffness, damping, with a mass of 1.

| Movement | Values |
| --- | --- |
| Welcome becomes the editor: the horizon comes down and stays as the line over the ask box | 620 ms, slow at both ends |
| Typing feeds the light over the ask box | spring 200, 26 |
| Send: your blue leaves to the right, Claude’s colors come in from the left | springs 200, 26 and 120, 22 |
| Claude makes room: the first row leads, the others follow | springs 260, 200 and 160 |
| New lines stay wet, then dry | 1100 ms, then spring 90, 19 |
| Dragging a gap: the gap, its number, the ruler and the card’s height follow the hand | at once. The light is spring 500, 38 |
| Dragging the strength | steps of 5 %. The light is spring 200, 26 |
| Export: the button fills, says “On your desktop”, dries to white. A click while it fills stops it | spring 70, 17, then 1500 ms, then 700 ms |
| A design on Home under the pointer gets a blue edge. The artwork keeps its colors | 180 ms |

In the app the fill follows the file being written. The times in the prototype stand in for that. With reduced motion the same colors fade and nothing travels, rolls or zooms.

The light on Welcome is a shader made for this file. It moves on the canvas and in the film, and stands still in Play.

## Screens

All on the page **Screens** (`page-detail`). Sizes are 1440 × 900 unless noted.

| Frame | ID | Theme | What it settles |
| --- | --- | --- | --- |
| Editor | `dx-editor` | Dark | Layout, layers, selection, properties. Drag the gap on the card |
| Editor, light | `dx-light` | Light | The same screen with light values |
| Review an agent’s changes | `dx-review` | Dark | Wipe between versions, take changes one by one |
| Editor, long names and big numbers | `dx-long` | Dark | How names fade out and numbers stay whole |
| Home | `dx-home` | Dark | Chats by design, the last design with its day, New sheet |
| Home, light | `dx-home-light` | Light | The same with light values |
| Home after Ink closed by itself | `dx-home-crash` | Dark | What is not in the file yet, and whose it is |
| Agents | `dx-agents` | Dark | What each agent may do in this design |
| Settings, light | `dx-settings` | Light | Look and canvas, each setting drawn |
| First launch | `dx-first` | Both | Drag the line to compare dark and light |
| Small window | `dx-window` | Dark | 900 × 600, panels closed, ask box over the canvas |
| Playing a design, light | `dx-play` | Light | 900 × 600, only the design and one bar |
| Properties for every kind of layer | `dx-props` | Dark | Text, row, shape, several layers, page, and the motion timeline |

## Parts

All on the page **Parts** (`page-076086f0d8faedf6`). The modules are where the matching code lives today. They are a starting point, not a reviewed mapping, and [components.json](components.json) has no entries for these parts yet.

| Sheet | ID | Masters | Code today |
| --- | --- | --- | --- |
| Foundations | `ds-foundations` | Colors, type, space, sizes, 78 icons | `theme.rs`, `theme/`, `icons.rs`, `ink-ui.tokens.json` |
| Controls | `ds-controls` | `ds-button-*`, `ds-iconbutton-*`, `ds-send-*`, `ds-field-*`, `ds-select-*`, `ds-segments`, `ds-checkbox-*`, `ds-switch-*`, `ds-slider-*`, `ds-swatch-*` | `widgets.rs` (`mini`, `field`, `select`, `choices`) and Rune Kit |
| Bars and tabs | `ds-bars` | `ds-tab-*`, `ds-tool-*`, `ds-sidetab-*`, `ds-pagepicker`, `ds-history`, `ds-zoom` | `chrome.rs`, `tabs.rs`, `widgets.rs` (`bar`, `panel_tab`, `tool_button`) |
| Panels | `ds-panels` | `ds-section-*`, `ds-layer-*`, `ds-chatrow-*`, `ds-paint-*`, `ds-effect-*`, `ds-setting-*`, `ds-motionrow`, `ds-card-*` | `layers.rs`, `tabs_pages.rs`, `inspector.rs`, `appearance/stack.rs`, `chat/conversations.rs` |
| Drawn controls | `ds-drawn` | `dd-pin-*`, `dd-room-*`, `dd-place`, `dd-page-*`, `dd-step-*`, `dd-progress-*`, `dd-callout-*`, `dd-change-*`, `dd-wipe`, `dd-gap`, `dd-export`, `dd-design-*`, `dd-new` | `inspector.rs`, `exports.rs`, `tabs_home.rs`, `chat/change.rs`, `chat/timeline/review.rs` |
| On the canvas | `ds-canvas` | `ds-selection*`, `ds-framelabel-*`, `ds-cursor-*`, `ds-agentframe-*`, `ds-pin-*`, `ds-comment`, `ds-distance`, `ds-guide`, `ds-conflict` | `canvas.rs`, `snap.rs`, `overlay/activity.rs`, `overlay/reservations.rs`, `chat/comments.rs` |
| Agents and chat | `ds-agents` | `ds-who-*`, `ds-message-*`, `ds-edit`, `ds-working-*`, `ds-request`, `ds-versions-*`, `ds-ask-*`, `ds-agent-*` | `chat/panel.rs`, `chat/timeline.rs`, `chat/picker.rs`, `settings/connect.rs` |
| Menus and dialogs | `ds-menus` | `ds-menu-*`, `ds-tooltip`, `ds-notice-*`, `ds-search`, `ds-dialog`, `ds-picker-*` | `overlay.rs`, `appearance/picker.rs`, `appearance/gradients.rs` |
| Empty, saving, loading | `ds-states` | `ds-empty-*`, `ds-save-*`, `ds-loading`, `ds-update`, `ds-step-*` | `files.rs`, `updates.rs`, `onboarding.rs` |
| Try it | `ds-try` | Every part above, playable | |
| Small movements | `ds-film` | Nine loops with their timing | `motion.rs` |

## Colors

`text/off` is only for things that cannot be used. The others reach 4.5:1 on panels, bars, rows and fields.

| Variable | Dark | Light | Closest input today |
| --- | --- | --- | --- |
| `surface/canvas` | 080808 | DCDCDC | `ink.*.canvas` |
| `surface/panel` | 0C0C0C | F6F6F6 | `sidebar`, `chrome` |
| `surface/ask` | 121212 | FFFFFF | new |
| `surface/bar` | 161616 | FFFFFF | `surfaceOverlay` |
| `surface/glass` | 131313, 84% | FFFFFF, 85% | new, with a blur behind |
| `surface/edge` | 1E1E1E | CDCDCD | `border` |
| `surface/line` | 242424 | DCDCDC | `border` |
| `surface/field` | 1B1B1B | EAEAEA | `ink.*.field` |
| `surface/field-hover` | 212121 | E2E2E2 | `hover_alpha` |
| `surface/cell` | 151515 | ECECEC | new |
| `surface/row` | 171717 | EAEAEA | `ink.*.row`, blue today |
| `surface/chip` | 222222 | E2E2E2 | `toolbarControl` |
| `surface/active` | 2B2B2B | D8D8D8 | `toolbarControl` |
| `surface/track` | 3A3A3A | C2C2C2 | `input` |
| `surface/veil` | 000000, 65% | 000000, 35% | new |
| `text/main` | F2F2F2 | 111111 | `text` |
| `text/soft` | C4C4C4 | 3A3A3A | new |
| `text/second` | A0A0A0 | 5A5A5A | `textMuted` |
| `text/dim` | 8A8A8A | 636363 | `placeholder` |
| `text/off` | 6A6A6A | A3A3A3 | new |
| `action/main` | F2F2F2 | 111111 | `accent`, violet or blue today |
| `action/on-main` | 0A0A0A | FFFFFF | `accentForeground` |
| `action/soft` | 1F1F1F | E6E6E6 | `secondary` |
| `who/you` | FFFFFF | 111111 | `ink.*.selection`, blue today |
| `who/claude-1`, `who/claude-2` | F4214F, F2F000 | E01644, F5A800 | `ink.*.presence` |
| `who/codex-1`, `who/codex-2` | 30D8F0, 7BE86A | 0A9FC0, 35A852 | `ink.*.presence` |
| `canvas/grid` | FFFFFF, 14% | 000000, 15% | `ink.*.dot` |
| `canvas/hatch` | FFFFFF, 20% | 000000, 20% | new |
| `canvas/hint` | FFFFFF, 40% | 111111, 35% | new |
| `canvas/tick` | 808080 | 5E5E5E | new |
| `shadow/float` | 000000, 50% | 000000, 14% | `shadow_alpha` |

Hover and pressed values for the buttons are in Foundations.

## Type, sizes and time

- **Type:** Geist for words, Geist Mono for numbers. Page 28/32, Panel 15/20, Name 13/18, Message 13/19, Strong and Label 12/16, Number and Shortcut 11/14.
- **Space:** 4, 6, 8, 16 and 24.
- **Heights:** 26 for buttons in bars, 28 for fields, 32 for bars and rows, 34 for tools.
- **Panels:** 264 at the left. 272 at the right, with 240 for the content.
- **Time:** 100 to 180 ms for hover, 180 ms for selection brackets, 200 ms for panels and menus. With reduced motion, sliding becomes a fade and the working cells stay lit.

## How it behaves

The file holds 26 recorded tests, 13 on **Blue ink** and 13 on the other two pages. All of them pass on this revision. Run them again with **Replay**.

| Frame | Tests |
| --- | --- |
| `dx-editor` | Gap follows: the canvas, the drawing, the number and the ruler move together |
| `page-blue.dx-editor` | Also Claude makes room, Stop Claude, Strength by hand, Export and dry, Stop the export |
| `dx-review` | Take the title too, Wipe |
| `dx-home` | Back to the morning, Pick a tablet |
| `dx-agents` | Codex may edit |
| `dx-settings` | Choose dark |
| `dx-first` | Compare |
| `ds-try` | Ask and stop, Dialog closes, Search by key, Select and let go, Wipe |

## Decide first

These change the app beyond its look. Each has the answer the file assumes.

1. **Font.** The file uses Geist and Geist Mono. The app uses Inter through Rune Kit. Geist would have to be bundled with its license. Keeping Inter also works, but the widths need another look.
2. **Blue is not an accent color.** Selection and main buttons become white in dark and black in light, and today’s violet and blue go away. The new blue only shows what is wet.
3. **Agent colors.** Only Claude and Codex have a pair. Cursor, OpenCode, Gemini and other people need one each. Today there are six single colors.
4. **Themes.** Settings shows Dark, Light and Follow the Mac. Ink Classic and imported themes have no place in it yet.
5. **Warnings without color.** Problems use an icon and words. The app has red and pink roles for them.
6. **Edit a copy.** The Agents screen offers Read, comment; Edit a copy; Edit. Access in the app has only Review and Edit, so the middle one is a new feature.
7. **History.** The strip at the foot, the day on Home and “go back in time” need a record of who changed what and when.
8. **First launch.** **Blue ink** has a Welcome that opens the editor. First launch itself starts at Look, then Agents and Start. How the two join is open.
9. **Names.** “Compare” here means two versions. In the app it means one frame at several sizes.

## Suggested order

Each step is one issue and can ship alone.

1. Theme inputs: colors, square corners, sizes. No layout changes.
2. Floating bars: tabs, Play and Web, tools, page and zoom.
3. Side panel: tabs, page rows, layer rows, ask box.
4. Properties: Place, Layout with the drawn gap, Fill, Stroke, Effects, and Export at the foot.
5. Selection brackets, distances and the agent’s marks on the canvas.
6. Reviewing an agent’s changes.
7. Home, then Home after a crash.
8. Agents, Settings and First launch.
9. History, once its data exists.

The wet light comes with the part it belongs to: the ask box in step 3, gap, strength and Export in step 4, new lines in step 6, Welcome in step 8.

## Not finished

- The wet light is not in **Parts** yet, and only the dark editor plays it. The light editor has the blue but not the movement.
- The blues have no variables yet. They are typed in on the page **Blue ink**.
- The website, the other Settings pages, and steps 2 and 3 of First launch, which would reuse Agents and Home.
- Slides, Parts and Code in the side and properties panels have parts but no full screen.
- Windows and Linux window buttons. Every screen shows a Mac.
- Keyboard focus is drawn for buttons and icon buttons only.
- In the editor screens, the ask box, the properties and the long-name screen are drawn by hand instead of using the shared parts. When they differ, follow the part.
- There are no comparisons with native captures, because nothing is built.

Everything shown is made up for this file. Orsa, Nordlys and the other designs are original, and the nib was rendered in Blender for it.
