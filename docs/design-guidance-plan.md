# Better design guidance for agents in Ink

Status: approved on 2026-12-28, all five steps. [Agents](agents.md#canvas-tools) describes how it works for users.

## The short version

Ink teaches agents how to edit safely. Pen also teaches them how to make a design worth looking at, and puts that guidance in every chat. The largest gap is in Ink's own chat: it never mentions our design skill, and an agent can't see the design it just proposed.

Fix those two first, then improve the guides. All wording and examples will be our own.

## Comparison

| Area | Pen | Ink today | Verdict |
| --- | --- | --- | --- |
| Guidance in the built-in chat | Its main skill is in the system prompt of every chat | Only when the user types `/skill:ink-design`. The chat prompt says "make reasonable design choices" | **Pen, by far** |
| Seeing the result | Screenshots the finished design, then a detail, then repairs | A proposal returns an ID and a status. Captures leave out pending proposals | **Pen, by far** |
| Direction before drawing | The first tool call requires a visual direction and an outline | Four bullets in section 2 of `ink-design` | **Pen** |
| Guides by type of work | Landing page, web app, mobile, slides, tables, charts, logo, composition | Screens, slides, layout, components, prototypes, motion, diagrams | **Pen** for marketing pages, data and logos. **Ink** for prototypes and motion |
| Shaders | About when each one means something | About 40 presets and a strong guide to writing them, little on when to use one | Even |
| Variations | Separate prompts for same style, new style and breaking a rule | One sentence: "Propose a separate editable copy for each direction." | **Pen** |
| Styles | 63 style prompts | None | Pen, though a fixed list can make work look alike |
| Images | Generates images, cutouts and vectors | None. Chat proposals can't add images either | Pen, but this is a product feature |
| Layout, states, theme checks | Brief | Sizing rules, state table, second-width check, `Check` | **Ink** |
| Working beside people | Re-read if something changed | Revisions, conflicts, reservations, review access | **Ink, by far** |

Leave alone: our layout, components, prototypes, motion and shared-editing guidance.

## 1. Give Ink's chat the design guide

- In [chat.rs](../crates/ink-desktop/src/chat.rs), add `ink-design` to the first message of a conversation with **Ask to edit**. Its other files stay on demand through `read_skill`. It is about 8 KB. Skip it if the user already started that skill.
- Replace "make reasonable design choices" with a short instruction to choose a direction first and follow the guide. For a small edit, the agent goes straight to the edit.
- Mention `read_skill` in `CHAT_INSTRUCTIONS` in [mcp.rs](../crates/ink-agent/src/mcp.rs).
- In the [T3 relay](../crates/ink-provider/src/t3/relay.rs), `read_skill` is described as only for skills the user started, and its result says so too. Allow Ink's built-in guides as well. Project and personal skills keep the current rule.
- Add an "In Ink's chat" row to the tools table in [SKILL.md](../skills/ink-design/SKILL.md): stage proposals, no `After`, no reservations. The current text assumes direct edits and would contradict the chat.

## 2. Let the agent see its proposal

[`stage`](../crates/ink-agent/src/server/chat.rs) already renders the proposed design for the user, then returns only an ID, targets and a status.

- Return that picture to the agent with the proposal. Layout issues are already in the result.
- Let a proposal replace an earlier pending one from the same chat, with `replaces: "<proposal id>"`. Without this, each correction leaves another draft on the canvas and counts toward the limit of eight.
- If the user accepted or rejected the earlier proposal meanwhile, refuse the replacement and say what happened.
- Tell the agent to look once, repair what it finds, then stop.

The T3 relay passes text only. There the agent gets the layout issues and must say it hasn't seen the result.

## 3. Teach direction, then check for it

Rewrite sections 2 and 4 of `ink-design/SKILL.md`, and add `references/direction.md`.

**Before drawing a new design,** the agent writes down:

1. who it is for and the one thing they should remember
2. two or three different compositions, and which one it chose
3. what the viewer sees in each section or screen
4. how the opening idea returns later with a new job

**`direction.md`** covers composition, color roles, type, imagery, specific copy, and when a shader earns its place. It names the habits to avoid unless the brief asks for them, such as purple gradients, glowing edges, beige with a serif headline, and rows of identical cards.

**The check** becomes three looks:

1. **Whole:** is the direction visible without reading the words? Is any section only a heading and a picture?
2. **Detail:** small labels, selected states, large lettering, and numbers that agree with each other.
3. **Repair:** fix, then capture only what changed.

An edit inside an existing design follows that design and skips the direction step.

## 4. Fill the missing guides

| File in `skills/ink-design/references/` | Covers |
| --- | --- |
| `web-pages.md` (new) | Landing and promotional pages: the opening, evidence, section order, the main action |
| `data.md` (new) | Tables, dashboards and charts, starting from our `bar-chart` and `line-chart` presets |
| `screens.md` | Add: give the thing people work on the most space, show it in use, and keep a set of screens one product |
| `slides.md` | Add: choose each layout from what the slide says, so a deck isn't title and text throughout |

In [ink-research](../skills/ink-research/SKILL.md), add one rule: prices, dates and other changing facts need a source opened in this session, or are marked unknown.

Register new files in [skills.rs](../crates/ink-script/src/skills.rs). Keep each guide under about 6 KB.

## 5. Make variations differ

In [mentions.rs](../crates/ink-desktop/src/chat/mentions.rs), the sentence shown to the user is also the agent's instruction. Separate them. The button and its help stay as they are.

The agent's version asks each direction to change the composition or the main interaction, keep the brief and the real content, and name its idea in the label. Changing only colors or fonts doesn't count.

## 6. Stop limiting Ink's chat

Added on 2026-12-28 after review.

- **Can edit** gives the chat the same tools and permissions as an outside agent, in the open tab only. It ends when the conversation stops. Ink remembers which of the two editing roles you chose last.
- **Ask to edit** no longer has a list of allowed commands. [reach.rs](../crates/ink-agent/src/server/reach.rs) compares the design before and after. Anything on one page is fine, and so are new variables, styles, recipes, components and images. Changing shared ones that exist, or deleting top-level layers, needs **Can edit**, because the picture under review would not show the effect.
- Review lists what a draft adds. The design is [Chat access.ink](../design/Chat%20access.ink).
- The guide creates variables and styles from the plan before drawing.
- A T3 Code message can use 40 canvas requests instead of eight.

## Not in this plan

- **Image generation.** It needs a provider, cost controls and image support in proposals. It is probably the next largest gap in visual quality and deserves its own plan.
- **A style library.** Decide after seeing what steps 1 to 3 change.
- **A creativity control, example prompts and a logo guide.** The first two change Ink's UI and need a design in Ink first.

## Order and checks

Ship 1 and 2 together, then 3, then 4 and 5. Each can be released alone.

- Built in the main checkout beside other uncommitted work, as decided after approval.
- Update [agents.md](agents.md) and [code-mode.md](code-mode.md), and write a changeset for each release.
- Run `cargo check` on the crates changed, then `.\dev.ps1 -Build -Scope UI` once at the end. Check whether Tear's `team`, `drafts` or `place` suites cover the proposal change, and extend the matching one.
- In a private dev session with synthetic documents, run three briefs through Ink's chat: a landing page, a phone flow and a small edit to an existing screen. Confirm that the agent reads the right guide, sees and repairs its proposal, and leaves one draft. The small edit should skip the direction step.
- Repeat the landing page through T3.

## Decisions

- Ink's chat includes the design guide in the first message.
- An agent may replace its own pending draft.
- All five steps are built together.
