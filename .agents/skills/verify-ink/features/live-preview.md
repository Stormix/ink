# Live preview of a streamed program

Check that a design shows on the canvas while Claude Code is still writing its `execute` call, and that only the finished program changes the document. The [stand-in](../chat-provider.rs) writes the call a few characters at a time through [the draft commands](../drafts.cjs) and then runs it on the real adapter.

## Sub-features

- `stream-early` and `stream-late` capture one call while it is written and after it ran.
- `stream-done` and `stream-undone` show the committed frame.
- `stream-fail-late` and `stream-fail-done` write a program that throws on its last line.
- `stream-clash` nudges Cover while the agent writes a program that moves it.

## How to get to it (user POV)

Choose **Can edit** in chat and ask Claude Code for a design with several sections. Watch the canvas beside your work while the reply still says a tool is working.

## Driving it with Rune

Use Windows, Node.js on PATH and the default Player size. The first step chooses **Can edit**, which the later steps rely on.

```powershell
.\tools\dev\verify.ps1 -Steps .agents/skills/verify-ink/features/live-preview.steps
```

- **While writing.** `stream-early` has `preview/live/stream-1` beside Player with the title “Drawing: Landing page, Claude Code” and only Hero in it. Chat shows one call working. Layers has no Landing.
- **After it ran.** `stream-done` replies “Stream committed.” The tree has no `preview/live/` key and Landing is a frame with Hero, Features, Pricing and Footer.
- **A program that fails.** `stream-fail-late` shows all four sections under the same title. `stream-fail-done` replies “Stream script_failed.”, with no picture and no Landing.
- **An edit meanwhile.** `stream-clash` replies “Stream conflict.” Cover is at X 36, ten right of where it started, and there is no Landing.

## Gotchas

- The stand-in writes 12 characters every 80 ms, about 9 seconds for the program. On a slow machine move the capture times, not the writing speed.
- A live picture has no Accept or Reject. If it has them, the program already ran with **Ask to edit** and that is a draft.
- This proves Ink's side. Whether the installed Claude Code sends its arguments as it writes them depends on `CLAUDE_CODE_ENABLE_FINE_GRAINED_TOOL_STREAMING`, which Ink sets when it starts a chat with canvas tools.
