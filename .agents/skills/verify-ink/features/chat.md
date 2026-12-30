# Chat and canvas drafts

Check a conversation in the left panel while keeping Cover selected. The local stand-in speaks the Claude CLI protocol. For drafts it calls the real Ink adapter over the demo's private pipe.

## Sub-features

- `panel` and `resize` keep an unsent message when chat moves from the left panel to the floating card.
- `elsewhere` sends from Layers and stays there. `chats` opens the conversation list.
- `agent` shows the current model, effort and access. `plus` opens the draft menu. `draft-focus` closes it with Escape and keeps typing.
- `together` checks two tabs, a pinned comment and the independent widths of the left panel and Design system.
- `favorite` and `selected` choose a model and reasoning level for a conversation.
- `t3-direct`, `t3-routed` and `t3-moved` list providers from T3 Code and say which ones go through it. `t3-claude` and `t3-codex` start such a program without T3 Code.
- `selection`, `selection-left`, `selection-sent` and `selection-queued` show the canvas selection beside the message and send it.
- `ask`, `filter` and `references` add the selection and a nested layer to the same draft.
- `skills` and `skill-sent` find a skill with `/` and send its instructions.
- `bundled` and `bundled-sent` do the same with a skill Ink includes from another author.
- `steer`, `promote` and `promote-button` redirect a running reply directly or from the queue.
- `images`, `dragging`, `images-sent` and `images-queued` drop images on the conversation and send them.
- `files` and `file-refused` drop text files, which are sent, and a design, which is not.
- `queue` and `unqueued` exercise editing a waiting message while the first reply continues.
- `queue-key`, `stop-key` and `tools-key` keep Backspace away from the canvas after chat actions.
- `sequence` and `team` preserve the order of text, calls and assignments.
- `dark-player`, `player-layers` and `player-checks` review a new frame and a color change to the original in one proposal.
- `pending`, `accepted` and `declined` review two frames proposed at the same coordinates.
- `review` and `review-folded` take the canvas to a draft, with the left panel and with the folded chat card.
- `roles` opens the access menu, `additions` reviews a draft that brings variables and a style, and `direct` edits the canvas with **Can edit**.
- `replaced` corrects a pending draft, and `guide` checks that a new chat gets Ink's design guide.

## How to get to it (user POV)

Write in the message box under the left panel, or choose **Chat** in the top bar. Drag the panel’s right edge to change its width. Hide the panel to float the message box at the foot of the canvas. Open the conversation and drag its top edge to change its height. Open the agent menu beside Send and choose **Model**. Search for Sonnet, star it and look in Favorites. Open the model, choose High effort and select **Use model**. While editing a draft, click **Ask in Chat** in the inspector. Type `@groove-41` and press Enter to add Groove 42, then Enter to send. During a reply, press Enter to steer it or Ctrl+Enter to queue a follow-up. Choose **Steer** beside a queued message to send it now or **Edit** to return it to the message box. Open **+**, choose **Plan with a team** and start the proposed team. With **Ask to edit**, request a dark player. Wait for the comparison to appear on the canvas. Expand **Update Player** to inspect the original, or choose **Apply changes** to accept the proposal in one step.

## Driving it with Rune

Use Windows, Node.js on PATH, Rust and the default Player size. Run these steps from the checkout after reading [Doctor](../SKILL.md#doctor). The [steps](chat.steps) compile [the stand-in](../chat-provider.rs) in scratch and copy [the draft commands](../drafts.cjs) there. A `chat` step opens chat before replaying its array. Keep the synthetic Claude Code provider selected. Do not send to an installed provider.

```powershell
.\tools\dev\verify.ps1 -Steps .agents/skills/verify-ink/features/chat.steps
```

- **Placement.** In `panel`, `layers` is at (0, 0) and measures 264 × 820. `chat/composer` fills the bottom 112 px. Nothing of chat is on the right. In `resize`, `chat-card` is 315 px high, its bottom edge stays 12 px above the window edge and “Keep Cover” survives. In `agent`, open Model and Access separately. `elsewhere` ends on Layers with the keyboard in the message. Check that `draft-focus` contains “Keep typing” and that `chats` still has a composer.
- **Tabs and comments.** In `together`, the first tab still reads “First draft”. The second contains “Try a lighter cover” and the layer location in the unsent message. Require a pin on Cover. With default sizes, the left panel should be 329 px wide and Design system should stay 354 px wide. Run this step and `resize` last because the sizes and the hidden panel persist in scratch.
- **Model.** Favorites shows Test Sonnet from the stand-in’s scratch catalog. The reply echoes `--model=sonnet {"effortLevel":"low"}`, because a new chat on a canvas opens at low effort and Ink sends the chosen High with the first tool call. A second message in the same chat would echo `--effort=high`. A changed button alone does not prove which arguments reached the provider.
- **T3 Code providers.** No T3 Code runs in these steps. The picker lists Moved Codex, OpenCode, Proxy Claude and Proxy Codex under T3 Code, and leaves out the provider that is off. `t3-routed` and `t3-moved` explain why messages go through T3 Code, and `t3-direct` has no such note. The replies in `t3-claude` and `t3-codex` read “Program claude.exe, home t3-claude, address true, login true, in arguments false, personal settings false.” and the same for `codex.exe` and `t3-codex`. There is no **Connect T3 Code** button. The stand-in reports only what Ink passes to it. Search the run’s stderr and trees for `synthetic-` too. Nothing should match.
- **Selection.** Compare the chip with [Chat selection.ink](../../../../design/Chat%20selection.ink). In `selection` it reads “2 layers” and `chat/composer` is 112 px high. In `selection-left` there is no `chat/selection`, and Cover stays selected. The sent message shows Cover and the reply reads “Selected Cover, tags 0.” In `selection-queued` the second reply still names Cover, although Parallel Lines is selected by then.
- **References.** The inspector appends @Cover to “Inspect tags” without sending. The list shows Groove 42 under Cover. The reply reports “References 2, Cover true, Groove 42 true.” Check that the selected layer is still Cover.
- **Skills.** The menu lists the synthetic `design-review` as Personal beside Ink’s guides. The sent message keeps `/skill:design-review` and the reply reads “Skill text true, header false, folders true.”
- **Bundled skills.** The menu lists the eight `better-` skills as Ink, each crediting Jakub Krehel. The reply reads “Bundled text true, note true.”
- **Steer.** Require “Checking Cover.”, “Check the spacing” and “Steered to spacing.” in order. The stand-in waits for both inputs in the same process. In `promote` (Ctrl+Enter) and `promote-button` (Queue), also require “One more draft” in the focused field.
- **Images.** While dragging, the message box has the accent border and Cover stays selected. After the drop it shows three thumbnails, each with **Remove file**. The sent message shows all three and the reply reads “Images 3, text true, names …” with the three names from the message in order. In `images-queued`, require “First reply.” before the three images and the same image count, text and names in the second reply. Nothing is added to the canvas. Tap `chat/image-view/ID` to open one over the window, then Escape and type. The text must land in the same message. In the open image, `viewer/zoom` opens the size menu and `viewer/save` asks where to save a copy. Escape closes the menu before the image.
- **Files.** Compare the tiles with **HTML attached** in [Chat images.ink](../../../../design/Chat%20images.ink). The reply to `files` starts with “Images 0.” and names all three files with the last line of each. In `file-refused` nothing is attached, and a message says to drop the design on the canvas.
- **Queue.** The waiting message reads “Check the spacing” above the composer with Edit and a remove button. Edit restores that text to the composer and leaves Stop available.
- **Keyboard focus.** After queueing, stopping or opening the tool group, Backspace must leave Cover selected at 26,63. Require a queued row, a stopped reply and two expanded tool rows respectively.
- **Activity.** Look for “Checking Cover.”, “Capture canvas”, “Measuring margins.”, two calls with one failure, then “Found 32 px.” The team run shows “Check type and color.” above a compact Team row with two completed tasks.
- **Guide.** The reply reads “Guides 1, direction true.”
- **Access.** `roles` lists Can edit, Ask to edit, Review only and Chat only, each with its detail apart from the label. `additions` lists color/ground, color/ink and Display under “Also adds to this design”. `direct` replies “Committed true, seen true.” Direct is in Layers and there is nothing to accept.
- **Dark player.** Without clicking **See changes**, check that both players fit between the panels. The two frame rows start collapsed. Expand **Update Player** to see the fill linked to `color/background`. Open the warning and suggestion counts. Repeated findings share a row under **Design checks**. **Apply changes** stays available.
- **Review.** In `review`, Night starts out of sight and ends centered between the panels, whole, with its buttons above the bottom controls and its details in the left panel. In `review-folded`, Day does the same and the chat card stays folded.
- **Replacing.** Require “Pictures true true true, same true, refused true.” One dark draft named Night sits beside Player with one card in the chat. No draft named Day is left.
- **Drafts.** Day and Night sit beside Player as independent overlays. Neither belongs in Layers yet. Accept both and require two editable frames, two Applied cards and no preview actions. Reject Day in a fresh replay and require only Night to retain actions. Cover stays selected throughout.

## Gotchas

- `--at` is the capture time in seconds. Without `--realtime` they are simulated, and Rune advances faster than a child process can answer. If drafts have not arrived, inspect stderr and the chat reply, then allow more time before fitting the canvas. The whole recipe takes about six minutes.
- Proposal IDs change on each launch. Inspect the `preview/accept/` and `preview/reject/` rectangles in the pending tree before relying on coordinates. The points above use 1280 × 820 at scale 1 with the default panels.
- The stand-in verifies the local protocol and Ink’s decisions. Check real discovery separately in a fresh Player run without the stand-in. With an installed, signed-in provider, open chat and the model menu, select its source, then use **Refresh** or **Load models** (`models/refresh`). Require **From provider** and the reported models. A cached label only proves a local catalog read. Check a connected T3 source for its own list. Leave the input empty and never send a prompt.
