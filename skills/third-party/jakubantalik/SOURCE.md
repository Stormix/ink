# Skills by Jakub Antalik

`transitions-dev` and `transitions-polish` come from [Jakubantalik/transitions.dev](https://github.com/Jakubantalik/transitions.dev) at commit [`cc33d35`](https://github.com/Jakubantalik/transitions.dev/tree/cc33d357f8b58122b30d722fd08468a16ca30716) of 2026-12-27. Every file is an exact copy, so don't edit them here.

## Permission is pending

These are not open source. [Their license](transitions-dev/LICENSE.txt) lets people use the transitions in projects and run the skills in a coding agent. It forbids publishing the collection as a competing library or kit, and doesn't say whether another app may include it. The author has been asked. **Don't push or release Ink with this folder until they agree in writing**, then replace this section with what they allowed and when.

If they decline, delete this folder, its group in [skills.rs](../../../crates/ink-script/src/skills.rs), its section in [THIRD-PARTY-NOTICES.md](../../../THIRD-PARTY-NOTICES.md) its mentions in the [docs](../../../docs/agents.md#transition-skills-by-jakub-antalik) and changeset, and `jakubantalik` in the [Sync skills](../../../.github/workflows/sync-skills.yml) workflow.

## Update

Every Monday the [Sync skills](../../../.github/workflows/sync-skills.yml) workflow opens a pull request when these files changed upstream. To do the same here, run `.\tools\inkdev\run.ps1 skills jakubantalik`. It updates the files, their list in [skills.rs](../../../crates/ink-script/src/skills.rs), the notices and the commit above.

Agents follow this text, so read the whole diff before you merge. Look for new commands, installs and network access, and for anything from the paid plans. If a skill now relies on one that Ink doesn't include, decide whether to add it.
