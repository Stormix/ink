# What Ink can borrow from Napkin Canvas

**Start with requests pinned to layers.** Select a heading, choose **Ask an agent**, and write “Keep this on two lines.” The agent gets the exact layer, replies on the pin, and leaves the result for you to review. A second agent can see who took the request.

This is a source review of [Napkin Canvas at `540dd757`](https://github.com/rassul-red/napkin-canvas/tree/540dd75773fc2e11c77b47d7dc47c6c49dc617ca) and the local Ink checkout. I did not run the Mac app. The Ink changes below are suggestions.

## Best fits for Ink

### 1. Send a request from the selection

Napkin [pins a note to an element](https://github.com/rassul-red/napkin-canvas/blob/540dd75773fc2e11c77b47d7dc47c6c49dc617ca/pkg/app/board_commands.blood#L263-L285). A connected agent can [wait for a mention](https://github.com/rassul-red/napkin-canvas/blob/540dd75773fc2e11c77b47d7dc47c6c49dc617ca/pkg/server/ops_agents.blood#L273-L303) and [reply beside the note](https://github.com/rassul-red/napkin-canvas/blob/540dd75773fc2e11c77b47d7dc47c6c49dc617ca/pkg/model/store.blood#L320-L343). Its [pickup code](https://github.com/rassul-red/napkin-canvas/blob/540dd75773fc2e11c77b47d7dc47c6c49dc617ca/pkg/model/mentions.blood#L144-L175) takes every available generic request in one call.

Ink already has [comments that follow a layer and support replies](../crates/ink-model/src/comments.rs). Its [sent sticky notes](../crates/ink-agent/src/notes.rs) are separate. They suggest up to 12 nearby layers within 48 units, and every eligible session can see an unassigned note.

Give pinned comments an explicit **Send** action with a named recipient or **Any available agent**. Let one session take one request at a time. Keep reading separate from accepting, allow reassignment after disconnect, and preserve [review-only access](agents.md#permission-to-edit). A mention alone should never authorize an edit.

**Smallest useful change** — Add **Copy for agent** beside [Copy layer ID](../crates/ink-desktop/src/layers.rs#L1162). Copy the layer name and `ink://document/ID/layer/NODE` for a connected agent to [read while the document is open](agents.md#references). This gives Ink the equivalent of Napkin’s [copy source location](https://github.com/rassul-red/napkin-canvas/blob/540dd75773fc2e11c77b47d7dc47c6c49dc617ca/pkg/app/input.blood#L163-L166).

### 2. Compare one frame at multiple widths

Napkin’s [`show` tool](https://github.com/rassul-red/napkin-canvas/blob/540dd75773fc2e11c77b47d7dc47c6c49dc617ca/pkg/server/ops_show.blood#L133-L186) renders a local HTML file at several sizes at a common scale. Each view [gets a short code](https://github.com/rassul-red/napkin-canvas/blob/540dd75773fc2e11c77b47d7dc47c6c49dc617ca/pkg/server/ops_show.blood#L228-L254) so a reviewer can say “fix 1B.”

For an Ink [auto-layout frame](canvas.md#auto-layout), show temporary previews at 390, 768 and 1440 px, for example. Label each width and flag text overflow under the affected preview. Reuse [dry-run previews](code-mode.md) and [layout checks](../crates/ink-script/src/layout.rs). Keep the original frame untouched. A fixed-position design may simply clip when narrowed, so describe this as a resize preview.

### 3. Include layout problems with a screenshot

Napkin can [capture the selected element](https://github.com/rassul-red/napkin-canvas/blob/540dd75773fc2e11c77b47d7dc47c6c49dc617ca/pkg/server/ops_agents.blood#L11-L54) and [report failed loads and overflow with a screenshot](https://github.com/rassul-red/napkin-canvas/blob/540dd75773fc2e11c77b47d7dc47c6c49dc617ca/pkg/server/outputs.blood#L57-L72). Its [overflow report](https://github.com/rassul-red/napkin-canvas/blob/540dd75773fc2e11c77b47d7dc47c6c49dc617ca/pkg/doc/diagnostics.blood#L23-L45) names the affected edges and excess pixels.

Ink already exposes [the human selection](../crates/ink-agent/src/code_mode/state.rs#L87-L105), [PNG captures](../crates/ink-agent/src/read.rs#L499-L557) and [`Check()`](../crates/ink-script/src/api.rs#L86). Offer an optional selection capture with the crop, node IDs and warnings from the same revision. A message like “Price extends 8 px past Card’s right edge” gives the agent a specific fix to verify.

## Other ideas worth keeping

- **Temporary frame reservations.** Napkin [rejects competing claims](https://github.com/rassul-red/napkin-canvas/blob/540dd75773fc2e11c77b47d7dc47c6c49dc617ca/pkg/server/ops_agents.blood#L131-L181) but [warns on a competing patch](https://github.com/rassul-red/napkin-canvas/blob/540dd75773fc2e11c77b47d7dc47c6c49dc617ca/pkg/server/ops_artboard.blood#L307-L318). Show “Codex is editing Checkout” on the frame until release or timeout. Keep human editing available and retain Ink’s [field-level conflict checks](agents.md#conflicts).
- **Watch linked images.** Napkin [tracks which artboards use a changed file](https://github.com/rassul-red/napkin-canvas/blob/540dd75773fc2e11c77b47d7dc47c6c49dc617ca/pkg/watcher/watcher.blood#L32-L40) and [refreshes affected views](https://github.com/rassul-red/napkin-canvas/blob/540dd75773fc2e11c77b47d7dc47c6c49dc617ca/pkg/app/board.blood#L275-L300). Ink could flag changed local images and offer one-click refresh while keeping [offline copies and file access checks](appearance.md#linked-images).
- **Searchable slide PDFs.** Napkin [embeds font subsets and Unicode mappings](https://github.com/rassul-red/napkin-canvas/blob/540dd75773fc2e11c77b47d7dc47c6c49dc617ca/pkg/pdfw/font.blood#L670-L750). Ink [outlines text](slides.md#pdf), so readers cannot search or copy it. Offer selectable text where font permissions and rendering allow, with outlines as a fallback.

## What to leave out

Napkin [patches HTML in place](https://github.com/rassul-red/napkin-canvas/blob/540dd75773fc2e11c77b47d7dc47c6c49dc617ca/pkg/src/patch.blood#L358-L372). Ink’s [web importer](web-tools.md#import) can split text into several layers and flatten complex elements into images. Writing those edits back to HTML would be ambiguous. Keep the native document and borrow the review interactions.

Napkin uses the [MIT license](https://github.com/rassul-red/napkin-canvas/blob/540dd75773fc2e11c77b47d7dc47c6c49dc617ca/LICENSE) with [separate third-party notices](https://github.com/rassul-red/napkin-canvas/blob/540dd75773fc2e11c77b47d7dc47c6c49dc617ca/THIRD-PARTY-NOTICES.md). These suggestions need no upstream code or artwork.
