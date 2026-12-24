# AI contribution policy

Ink is built with coding agents, and you can use them to contribute. You are responsible for what you submit, however it was written.

## Disclose significant help

If a tool wrote a meaningful part of the change or found the cause of the problem, name it in the pull request and say what it did. One sentence is enough.

> I used Claude Code to trace a lost selection after undo. I reproduced it in the demo document and checked the fix on Windows.

You don't need to mention autocomplete, proofreading or questions about how something works. If you had no significant help, write “None” in the template.

## Before you submit

- **See the problem yourself.** Verify any issue an agent or a static analysis tool flags before reporting it. Report vulnerabilities [privately](SECURITY.md).
- **Work on planned issues.** Without write access, wait for a maintainer to add the `Planned` label before you ask an agent to implement anything. The [contribution guide](CONTRIBUTING.md#rules-for-outside-pull-requests) has the full rules.
- **Read every line.** You should be able to explain each choice and make follow-up edits. Look for unrelated changes, new dependencies and copied code.
- **Delete the review note yourself.** It marks a description whose diff nobody has read yet. Removing it confirms that you have.
- **Try the result.** Run Ink and describe what you saw, including what you could not check. An agent saying it works is not enough.
- **Keep private work private.** Connected agents can read open designs and send them to their model provider. Use sample documents, and keep secrets out of prompts and reports.

Maintainers may close speculative reports, bulk rewrites and pull requests whose author cannot explain them.

## For coding agents

Read [AGENTS.md](AGENTS.md) and follow its steps for external contributors before you commit, push or open anything. Help the contributor reproduce the problem and understand the change. Leave the review note in place through every edit, because only the contributor may delete it. Do not file issues or open pull requests without the contributor's approval, and do not work through the issue tracker in bulk.
