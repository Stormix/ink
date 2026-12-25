# Product

<!-- impeccable:product-schema 1 -->

Ink is a native desktop editor for Windows and macOS, built with Rust and Rune Kit. This brief covers Home, the canvas, panels, menus and settings. It excludes the website and artwork inside documents.

## Users

Designers work alongside coding agents to create and iterate on interfaces. A designer might ask one agent to explore a second layout while adjusting the original by hand, then borrow a detail from the variation. When priorities compete, favor that shared workflow.

## Product Purpose

Make the distance between asking for a change and judging it as short as possible. The designer should be able to find the result, compare it with the original, edit individual layers and undo the change in the same workspace.

## Positioning

The designer and agents work on the same editable document. Each has a separate cursor, selection and view. A designer can follow an agent to its work or stay where they are while it edits elsewhere. The conversation can happen in any connected coding client.

## Operating Context

- A designer opens a local `.ink` file and connects one or more agents. They choose which agents can edit and which can only review.
- An agent can read layers, leave a comment or make a group of edits. The designer can keep working while this happens. A conflict needs to explain which edit collided and what the designer can do next.
- A designer reviews a variation on the canvas, inspects its layers and properties, then adjusts it directly or asks for another pass. A grouped edit can be undone in one step.

## Capabilities and Constraints

- Use native desktop conventions for keyboard focus, shortcuts, pointer input and window resizing. Impeccable has no desktop preset, so apply its general guidance to Rune controls and check the rendered app.
- Ink works locally without an account or a connected agent. Keep the editor independent of any chat client or model provider.
- A participant’s cursor, reading activity and selection belong to the editor. They stay out of the artwork and exports. Switching the editor theme must leave document styles intact.
- Keep review access, edit access and the identity of the agent acting on a document clear wherever they affect a decision.

## Product Principles

1. **Keep the work in view.** Let designers judge the result on the canvas while they decide what to do next.
2. **Make authorship clear.** A designer should be able to distinguish their own selection from an agent inspecting a layer and another agent changing it.
3. **Protect the designer’s place.** Following an agent is a choice. Activity elsewhere should leave the designer’s focus, selection and view alone.
4. **Keep the result editable.** Make it easy to inspect, refine or reverse an agent’s work with the same tools used to create it.

## Evidence on Hand

The [Player demo](README.md#try-it-with-an-agent) exercises a complete iteration. Duplicate the frame, change the cover and title, inspect the edited layers and undo the variation. [Agent access](docs/agents.md) describes presence, permissions and conflicts. The editor’s [theme](crates/ink-desktop/src/theme.rs) defines the shared controls’ appearance and the colors used to distinguish participants.
