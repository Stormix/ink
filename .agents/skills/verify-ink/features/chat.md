# Chat and canvas drafts

Check a conversation in the right dock while keeping Cover selected. The local stand-in speaks the Claude CLI protocol. For drafts it calls the real Ink adapter over the demo's private pipe.

## Sub-features

- `dock` and `resize` keep an unsent message anchored below the inspector.
- `together` checks two tabs, a pinned comment and the independent widths of Chat and Design system.
- `favorite` and `selected` choose a model and reasoning level for a conversation.
- `ask`, `filter` and `references` add the selection and a nested layer to the same draft.
- `skills` and `skill-sent` find a skill with `/` and send its instructions.
- `steer` and `promote` redirect a running reply directly or from the queue.
- `images`, `dragging`, `images-sent` and `images-queued` drop images on the conversation and send them.
- `queue` and `unqueued` exercise editing a waiting message while the first reply continues.
- `queue-key`, `stop-key` and `tools-key` keep Backspace away from the canvas after chat actions.
- `sequence` and `team` preserve the order of text, calls and assignments.
- `pending`, `accepted` and `declined` review two frames proposed at the same coordinates.

## How to get to it (user POV)

Choose **Chat** in the top bar. Drag the divider above the conversation to change its height and the left edge to change its width. Open the model menu beside Send, search for Sonnet, star it and look in Favorites. Choose High reasoning and **Use model**. While editing a draft, click **Ask in Chat** in the inspector. Type `@groove-41` and press Enter to add Groove 42, then Enter to send. During a reply, press Enter to steer it or Ctrl+Enter to queue a follow-up. Choose **Steer** beside a queued message to send it now or **Edit** to return it to the message box. Turn on **Plan** and start the proposed team. With **Ask to edit**, request two drafts, press Shift+1 and choose **Accept** or **Reject** below each.

## Driving it with Rune

Use Windows, Node.js on PATH, Rust and the default Player size. Run these steps from the checkout after reading [Doctor](../SKILL.md#doctor). The [helper](../chat.ps1) compiles [the stand-in](../chat-provider.rs) in scratch and copies [the draft commands](../drafts.cjs) there. It opens chat before replaying each array. Keep the synthetic Claude Code provider selected. Do not send to an installed provider.

```powershell
.\tools\dev\verify.ps1 -Steps {
    . .\.agents\skills\verify-ink\chat.ps1
    Show-InkChat dock
    Show-InkChat resize '[{"t":0.5,"type":"tap","key":"chat/message"},{"t":0.6,"type":"type","text":"Keep Cover","every":0.01},{"t":0.9,"type":"drag","key":"chat/resize","dy":-75,"dur":0.2}]'
    Show-InkChat favorite '[{"t":0.45,"type":"tap","key":"chat/model-trigger"},{"t":0.65,"type":"type","text":"sonnet","every":0.02},{"t":1,"type":"tap","key":"models/star/0"},{"t":1.3,"type":"tap","key":"models/source/favorites"}]'
    Show-InkChat selected '[{"t":0.45,"type":"tap","key":"chat/model-trigger"},{"t":0.65,"type":"type","text":"sonnet","every":0.02},{"t":1,"type":"tap","key":"models/option/effort/high"},{"t":1.3,"type":"tap","key":"models/apply"},{"t":1.6,"type":"tap","key":"chat/message"},{"t":1.75,"type":"type","text":"Check","every":0.01},{"t":2,"type":"key","name":"Enter"}]' 10
    Show-InkChat ask '[{"t":0.45,"type":"tap","key":"chat/message"},{"t":0.6,"type":"type","text":"Inspect tags","every":0.01},{"t":1,"type":"tap","key":"inspector-ask-agent"}]' 4
    Show-InkChat filter '[{"t":0.45,"type":"tap","key":"chat/message"},{"t":0.6,"type":"type","text":"Inspect tags","every":0.01},{"t":1,"type":"tap","key":"inspector-ask-agent"},{"t":1.35,"type":"type","text":" @groove-41","every":0.01}]' 4
    Show-InkChat references '[{"t":0.45,"type":"tap","key":"chat/message"},{"t":0.6,"type":"type","text":"Inspect tags","every":0.01},{"t":1,"type":"tap","key":"inspector-ask-agent"},{"t":1.35,"type":"type","text":" @groove-41","every":0.01},{"t":1.8,"type":"key","name":"Enter"},{"t":2.2,"type":"key","name":"Enter"}]' 12
    Show-InkChat skills '[{"t":0.45,"type":"tap","key":"chat/message"},{"t":0.6,"type":"type","text":"/design","every":0.01}]' 4
    Show-InkChat skill-sent '[{"t":0.45,"type":"tap","key":"chat/message"},{"t":0.6,"type":"type","text":"/design-r","every":0.01},{"t":1.2,"type":"key","name":"Enter"},{"t":1.4,"type":"type","text":"Check the player","every":0.01},{"t":2.2,"type":"key","name":"Enter"}]' 12
    Show-InkChat steer '[{"t":0.4,"type":"tap","key":"chat/message"},{"t":0.5,"type":"type","text":"Steer reply","every":0.005},{"t":0.8,"type":"key","name":"Enter"},{"t":1.1,"type":"tap","key":"chat/message"},{"t":1.2,"type":"type","text":"Check the spacing","every":0.01},{"t":1.6,"type":"key","name":"Enter"}]' 10
    Show-InkChat promote '[{"t":0.4,"type":"tap","key":"chat/message"},{"t":0.5,"type":"type","text":"Steer reply","every":0.005},{"t":0.8,"type":"key","name":"Enter"},{"t":1.1,"type":"tap","key":"chat/message"},{"t":1.2,"type":"type","text":"Check the spacing","every":0.01},{"t":1.6,"type":"key","name":"Enter","cmd":true},{"t":2,"type":"type","text":"One more draft","every":0.01},{"t":2.6,"type":"tap","key":"chat/queue-steer"}]' 14
    Show-InkChat queue '[{"t":0.4,"type":"tap","key":"chat/message"},{"t":0.5,"type":"type","text":"Hold reply","every":0.005},{"t":0.8,"type":"key","name":"Enter"},{"t":1.1,"type":"tap","key":"chat/message"},{"t":1.2,"type":"type","text":"Check the spacing","every":0.01},{"t":1.6,"type":"key","name":"Enter","cmd":true}]' 3
    Show-InkChat unqueued '[{"t":0.4,"type":"tap","key":"chat/message"},{"t":0.5,"type":"type","text":"Hold reply","every":0.005},{"t":0.8,"type":"key","name":"Enter"},{"t":1.1,"type":"tap","key":"chat/message"},{"t":1.2,"type":"type","text":"Check the spacing","every":0.01},{"t":1.6,"type":"key","name":"Enter","cmd":true},{"t":2.1,"type":"tap","key":"chat/queue-edit"}]' 3
    Show-InkChat queue-key '[{"t":0.4,"type":"tap","key":"chat/message"},{"t":0.5,"type":"type","text":"Hold reply","every":0.005},{"t":0.8,"type":"key","name":"Enter"},{"t":1.1,"type":"tap","key":"chat/message"},{"t":1.2,"type":"type","text":"Check the spacing","every":0.01},{"t":1.6,"type":"key","name":"Enter","cmd":true},{"t":2.5,"type":"key","name":"Backspace"}]' 4
    $images = '"paths":["' + ((,"$($root -replace '\\', '/')/crates/ink-pen/src/import/placeholder.png" * 3) -join '","') + '"],"key":"chat/message"'
    Show-InkChat dragging ('[{"t":0.8,"drag_files":{' + $images + '}}]') 2
    Show-InkChat images ('[{"t":0.8,"drop_files":{' + $images + '}},{"t":1.6,"type":"type","text":"Match the spacing","every":0.01}]') 5
    Show-InkChat images-sent ('[{"t":0.8,"drop_files":{' + $images + '}},{"t":1.6,"type":"type","text":"Match the spacing","every":0.01},{"t":3,"type":"key","name":"Enter"}]') 14
    Show-InkChat images-queued ('[{"t":0.4,"type":"tap","key":"chat/message"},{"t":0.5,"type":"type","text":"Hold reply","every":0.005},{"t":0.8,"type":"key","name":"Enter"},{"t":1.1,"drop_files":{' + $images + '}},{"t":1.7,"type":"type","text":"Match the spacing","every":0.01},{"t":2.1,"type":"key","name":"Enter"}]') 16
    Show-InkChat stop-key '[{"t":0.4,"type":"tap","key":"chat/message"},{"t":0.5,"type":"type","text":"Hold reply","every":0.005},{"t":0.8,"type":"key","name":"Enter"},{"t":1.55,"type":"tap","key":"chat/stop"},{"t":2.5,"type":"key","name":"Backspace"}]' 4
    Show-InkChat tools-key '[{"t":0.4,"type":"tap","key":"chat/message"},{"t":0.48,"type":"type","text":"Show spacing","every":0.004},{"t":0.62,"type":"key","name":"Enter"},{"t":3.6,"type":"tap","key":"chat/tools/2/1"},{"t":4.4,"type":"key","name":"Backspace"}]' 8
    Show-InkChat sequence '[{"t":0.4,"type":"tap","key":"chat/message"},{"t":0.48,"type":"type","text":"Show spacing","every":0.004},{"t":0.62,"type":"key","name":"Enter"}]' 10
    Show-InkChat team '[{"t":0.4,"type":"tap","key":"chat/plan"},{"t":0.48,"type":"type","text":"Plan","every":0.004},{"t":0.62,"type":"key","name":"Enter"},{"t":3,"type":"tap","key":"chat/start/3"}]' 12
    $drafts = '{"t":0.4,"type":"tap","key":"chat/message"},{"t":0.48,"type":"type","text":"Two drafts","every":0.004},{"t":0.62,"type":"key","name":"Enter"},{"t":46,"type":"key","name":"Escape"},{"t":60,"type":"key","name":"1","shift":true}'
    Show-InkChat pending "[$drafts]" 68
    Show-InkChat accepted ('[' + $drafts + ',{"t":65,"type":"tap","x":656,"y":592},{"t":72,"type":"tap","x":873,"y":592}]') 80
    Show-InkChat declined ('[' + $drafts + ',{"t":65,"type":"tap","x":580,"y":592}]') 72
    Show-InkChat together '[{"t":0.45,"type":"tap","key":"chat/message"},{"t":0.55,"type":"type","text":"First draft","every":0.01},{"t":0.95,"type":"tap","key":"chat/new"},{"t":1.25,"type":"tap","key":"comment"},{"t":1.5,"type":"tap","x":600,"y":300},{"t":1.8,"type":"type","text":"Try a lighter cover","every":0.008},{"t":2.1,"type":"tap","key":"comment/save"},{"t":2.45,"type":"tap","key":"comment/share"},{"t":2.9,"type":"drag","key":"chat/resize-width","dx":-65,"dur":0.2},{"t":3.4,"type":"tap","key":"more-tools"},{"t":3.7,"type":"tap","key":"tools/run/design-system"}]' 5
}
```

- **Dock.** Compare `chat-dock` and `chat/message` rectangles. The divider moves up, the bottom edge stays put and “Keep Cover” survives. Check the model and access controls have separate hit areas.
- **Tabs and comments.** In `together`, the first tab still reads “First draft”. The second contains “Try a lighter cover” and the layer location in the unsent message. Require a pin on Cover. With default sizes, Chat should be 485 px wide and Design system should stay 354 px wide. Run this step last because the width persists in scratch.
- **Model.** Favorites shows Test Sonnet from the stand-in’s scratch catalog. The reply echoes `--model=sonnet --effort=high`. A changed button alone does not prove which arguments reached the provider.
- **References.** The inspector appends @Cover to “Inspect tags” without sending. The list shows Groove 42 under Cover. The reply reports “References 2, Cover true, Groove 42 true.” Check that the selected layer is still Cover.
- **Skills.** The menu lists the synthetic `design-review` as Personal beside Ink’s guides. The sent message keeps `/skill:design-review` and the reply reads “Skill text true, header false, folders true.”
- **Steer.** Require “Checking Cover.”, “Check the spacing” and “Steered to spacing.” in order. The stand-in waits for both inputs in the same process. In `promote`, also require “One more draft” in the focused field.
- **Images.** While dragging, the message box has the accent border and Cover stays selected. After the drop it shows three thumbnails, each with **Remove image**. The sent message shows all three and the reply reads “Images 3, text true, names …” with the three names from the message in order. In `images-queued`, require “First reply.” before the three images and the same image count, text and names in the second reply. Nothing is added to the canvas. Tap `chat/image-view/ID` to open one over the window, then Escape and type. The text must land in the same message. In the open image, `viewer/zoom` opens the size menu and `viewer/save` asks where to save a copy. Escape closes the menu before the image.
- **Queue.** The waiting message reads “Check the spacing” above the composer with Edit and a remove button. Edit restores that text to the composer and leaves Stop available.
- **Keyboard focus.** After queueing, stopping or opening the tool group, Backspace must leave Cover selected at 26,63. Require a queued row, a stopped reply and two expanded tool rows respectively.
- **Activity.** Look for “Checking Cover.”, “Capture canvas”, “Measuring margins.”, two calls with one failure, then “Found 32 px.” The team run shows “Check type and color.” above a compact Team row with two completed tasks.
- **Drafts.** Day and Night sit beside Player as independent overlays. Neither belongs in Layers yet. Accept both and require two editable frames, two Applied cards and no preview actions. Reject Day in a fresh replay and require only Night to retain actions. Cover stays selected throughout.

## Gotchas

- The final argument is the capture time in simulated seconds. Rune can advance faster than a child process. If drafts have not arrived, inspect stderr and the chat reply, then allow more replay time before fitting the canvas.
- Proposal IDs change on each launch. Inspect the `preview/accept/` and `preview/reject/` rectangles in the pending tree before relying on coordinates. The points above use 1280 × 820 at scale 1 with the default panels.
- The stand-in verifies the local protocol and Ink’s decisions. Check real discovery separately in a fresh Player run without the stand-in. With an installed, signed-in provider, open chat and the model menu, select its source, then use **Refresh** or **Load models** (`models/refresh`). Require **From provider** and the reported models. A cached label only proves a local catalog read. Check a connected T3 source for its own list. Leave the input empty and never send a prompt.
