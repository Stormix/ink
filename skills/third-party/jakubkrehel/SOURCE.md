# Skills by Jakub Krehel

These nine skills come from [jakubkrehel/skills](https://github.com/jakubkrehel/skills) under the [MIT license](LICENSE), at commit [`0c1a632`](https://github.com/jakubkrehel/skills/tree/0c1a63218beb7600046ab5e8b5bd6b6518468a36) of 2026-12-26. Ink compiles them in and serves them as `ink:better-ui` and so on.

Every Markdown file is an exact copy, so don't edit them here. `agents/openai.yaml` is left out because only a harness reads it. What Ink says about a skill when it serves one is in [skills.rs](../../../crates/ink-script/src/skills.rs).

## Update

Every Monday the [Sync skills](../../../.github/workflows/sync-skills.yml) workflow opens a pull request when these files changed upstream. To do the same here, run `.\tools\inkdev\run.ps1 skills jakubkrehel`. It updates the files, their list in [skills.rs](../../../crates/ink-script/src/skills.rs), the notices and the commit above.

Agents follow this text, so read the whole diff before you merge. Look for new commands, installs and network access. If a skill now relies on one that Ink doesn't include, decide whether to add it.
