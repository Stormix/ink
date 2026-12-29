# Ink redesign: handoff

A redesign of Ink’s own interface, by Mohammed Loulou, made in Ink with Claude Code. The editable reference is ready for implementation.

| | |
| --- | --- |
| File | [Ink redesign.ink](Ink%20redesign.ink), revision 1309 |
| Themes | Dark and light. Artwork keeps its own colors |
| Look to build | The page **Blue ink**. **Screens** has the same layouts from before the blue |
| Try it | Open **Blue ink**, select **Welcome** or **Editor** and press Play. The parts are playable in **Parts**, **Try it** |
| Status | Approved scope and [prototype exceptions](#prototype-exceptions) |

## The idea

Every control is a small drawing of what it changes. The gap field shows the gap, the export button shows what comes out, and the page row shows how the sheets lie. The chrome is black, white and flat, so the design on the canvas is the brightest thing on screen.

1. **Color means who did it.** White in dark mode and near-black in light mode mark your work. Each session gets a [color pair](#sessions). Blue is Ink itself, see [Blue ink](#blue-ink). Problems use icons and words. Text differences and permanent deletion may also use color.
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

The seven variables are `blue/deep` through `blue/paper`. The Welcome shader and the swatches use the same ramp. These studies are on **Blue ink** (`page-blue`). Append `-light` to each ID for the light version.

| Frame | ID | What it settles |
| --- | --- | --- |
| Sessions | `bl-sessions` | Six session pairs, named pointers and your selection on four backgrounds |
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
| Export: the button fills, says “Saved”, returns to the main button color. A click while it fills stops it | spring 70, 17, then 1500 ms, then 700 ms |
| A design on Home under the pointer gets a blue edge. The artwork keeps its colors | 180 ms |

In the app the fill follows the file being written. The times in the prototype stand in for that. With reduced motion the same colors fade and nothing travels, rolls or zooms.

The light on Welcome is a shader made for this file. It moves on the canvas and in the film, and stands still in Play.

## Screens

Use **Blue ink** for comparisons. The earlier **Screens** page (`page-detail`) keeps the original prototypes. An opposite-theme instance follows its source frame. Edit the source and check both renders. The two sides of the appearance comparison deliberately keep their own themes.

| Target | Dark | Light | Pixels at 1× |
| --- | --- | --- | --- |
| [Editor](targets/blue-editor.json) | `page-blue.dx-editor` | `page-blue.dx-light` | 1440 × 900 |
| [Long names and large numbers](targets/blue-long.json) | `page-blue.dx-long` | `page-blue.dx-long-light` | 1440 × 900 |
| [Panels closed](targets/blue-window.json) | `page-blue.dx-window` | `page-blue.dx-window-light` | 900 × 600 |
| [Changes](targets/blue-review.json) | `page-blue.dx-review` | `page-blue.dx-review-light` | 1440 × 900 |
| [Properties and timeline](targets/blue-props.json) | `page-blue.dx-props` | `page-blue.dx-props-light` | 1600 × 1408 |
| [Export at 73%](targets/blue-export.json) | `copy-039f17516d40e233` | `copy-039f17516d40e233-light` | 1440 × 900 |
| [Home](targets/blue-home.json) | `page-blue.dx-home` | `page-blue.dx-home-light` | 1440 × 900 |
| [Recovery](targets/blue-home-crash.json) | `page-blue.dx-home-crash` | `page-blue.dx-home-crash-light` | 1440 × 900 |
| [Agents](targets/blue-agents.json) | `page-blue.dx-agents` | `page-blue.dx-agents-light` | 1440 × 900 |
| [Settings](targets/blue-settings.json) | `page-blue.dx-settings-dark` | `page-blue.dx-settings` | 1440 × 900 |
| [Welcome](targets/blue-welcome.json) | `bl-welcome` | `bl-welcome-light` | 1440 × 900 |
| [Compare appearances](targets/blue-first.json) | `page-blue.dx-first` | `page-blue.dx-first-light` | 1440 × 900 |
| [Player](targets/blue-play.json) | `page-blue.dx-play-dark` | `page-blue.dx-play` | 900 × 600 |

Run `.\design.ps1 prepare blue-editor` from the checkout, substituting the target filename without `.json`. Inspect the PNG and expanded tree for each mode. The `state` field describes the scene to reproduce in a disposable session. These targets prepare references. Their input events alone cannot turn the Player demo into Orsa, connect the agents or reproduce recovery, setup and export progress. Capture those states manually until each flow has a native replay. Properties is a sheet of five panels and a timeline. Compare each example separately.

The supporting sheets on **Parts** have a light instance named by appending `-light` to the sheet ID. Use the original frame for playback and the instance to check paint and layout.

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

`text/off` is only for things that cannot be used. On selected rows use `text/main` or `text/soft` for legible labels.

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
| `surface/row` | 303030 | D0D0D0 | Selected row |
| `surface/hover` | 171717 | EAEAEA | Row under the pointer |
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
| `who/edge` | 111111 | FFFFFF | Opposite edge on canvas marks |
| `canvas/grid` | FFFFFF, 14% | 000000, 15% | `ink.*.dot` |
| `canvas/hatch` | FFFFFF, 20% | 000000, 20% | new |
| `canvas/hint` | FFFFFF, 40% | 111111, 35% | new |
| `canvas/tick` | 808080 | 5E5E5E | new |
| `shadow/float` | 000000, 50% | 000000, 14% | `shadow_alpha` |

Hover and pressed values for the buttons are in Foundations.

## Sessions

Assign pairs in connection order. Use the same slot for the cursor, chat, layer row, tray and history entry. After six sessions, reuse a pair. Show the session name beside the color or on hover in a tight row. Hatch the mark until the agent connects.

| Slot | Dark start → end | Light start → end |
| --- | --- | --- |
| 0 | F4214F → F2F000 | E01644 → F5A800 |
| 1 | 30D8F0 → 7BE86A | 0A9FC0 → 35A852 |
| 2 | 9875FF → FF88D7 | 6738CC → CE348D |
| 3 | FF963F → FFD5A0 | D05B00 → AE7825 |
| 4 | 27D9A6 → 91BEFF | 008965 → 4166BF |
| 5 | D6EE54 → 37C1AC | 7F9800 → 007E83 |

The variables run from `who/session-0-start` and `who/session-0-end` through slot 5. The Sessions sheet numbers its examples from 1 to 6.

The 1 px line above the ask box has five evenly spaced stops. Fade from transparent Ink to Ink, then `ask/center` (8FBCFF dark, 0A2BFF light), back to Ink and transparent Ink. Below it, `ask/glow-0` through `ask/glow-4` cover 64 px. Dark uses 0A2BFF with hex alpha 80, 4A, 20, 09, 00. Light uses 4F97FF with 66, 3A, 18, 07, 00.

## Type, sizes and time

The document embeds both upright variable fonts from [Google Fonts at d50d12f](https://github.com/google/fonts/tree/d50d12f162efc7bde4ce60f64b03949c56c9f317/ofl), under OFL-1.1. The [Ink font catalog](../crates/ink-pen/src/fonts/catalog.tsv) pins the bytes.

| File | Bytes | SHA-256 |
| --- | ---: | --- |
| `geist/Geist[wght].ttf` | 169056 | `73894e0448cae90a92b6c2f8732b7bb9acb7b94c418bff559dad4a18e1de9659` |
| `geistmono/GeistMono[wght].ttf` | 171948 | `d00e590b8eb3a59acc329b2d044fd143ae935090b7da33199ebee27cc7de8196` |

- **Selection** uses 12 px arms, 5 px outside the layer, with a 2 px stroke over a 4 px opposite stroke. Center the size below the selection.
- **Section headings** use a leading chevron for folding. A separate plus at the right adds an item. Empty sections offer only the plus.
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

## Prototype exceptions

The recorded interactions preserve the design studies. Use these decisions when implementing them.

- Keep current shortcuts. C adds a comment, N creates a sticky note, Shift R rotates and Command Shift A opens Ask in Chat. The dots under Tools open More tools. Command K opens search.
- Keep Components, including where a drawing says Parts. The review screen is Changes. Home uses Recent, Drafts, Checkpoints and Examples.
- The permission choices are Review and Edit. Edit a copy, agent access requests, editable pins and the Cut, Measure, Line and Curve tools remain studies. Omit the offline saving example. Ink saves locally.
- Keep Classic, Blume Soft and imported themes under Other colors. Windows caption controls use a separate reference. These screens show macOS.
- Keep the save dialog. Say “Saved” on success, including where a still image in the motion sheet shows a desktop destination. The motion sheet uses dark example pictures in both themes. The light editor illustrates the ask light at rest. Use the dark prototype to check the timing.
- The website, the rest of Settings and the later setup steps need their own references. Focus states in this file cover buttons and icon buttons. Check the other controls with the keyboard in their native builds.

Everything shown is made up for this file. Orsa, Nordlys and the other designs are original, and the nib was rendered in Blender for it.
