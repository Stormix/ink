# Contributing to Ink

You can help by reproducing a bug, trying an open pull request, improving the docs or changing the code. Read the [code of conduct](CODE_OF_CONDUCT.md) and the [AI contribution policy](AI_POLICY.md) first.

## Before you start

- **Security problems** go in a [private report](SECURITY.md), never a public issue.
- **Bugs** start with something you saw happen. Search [issues](https://github.com/stormixlabs/ink/issues) and [pull requests](https://github.com/stormixlabs/ink/pulls), and add your findings there if someone has already reported it. Otherwise use the [bug report form](https://github.com/stormixlabs/ink/issues/new?template=bug-report.yml).
- **New behavior** starts with a [feature request](https://github.com/stormixlabs/ink/issues/new?template=feature-request.yml). Wait for a maintainer to agree before you build a feature, a broad refactor or a dependency change.

Ink is an early MVP, so file formats, tools and priorities can still change.

## Rules for outside pull requests

These apply if you don't have write access. A [check](.github/workflows/external-pr-gate.yml) enforces them.

1. **Planned issue.** The pull request must close an issue in this repository that a maintainer has labeled `Planned`. Put `Closes #123` in the description. Maintainers add the label once they agree on the bug or feature.
2. **Three at a time.** You can have three pull requests open. Newer ones fail the check until an older one is merged or closed.
3. **Review note.** Coding agents that follow [AGENTS.md](AGENTS.md) start the description with a note saying the change is unreviewed. Read every line of the diff, then delete the note yourself. A pull request that still has it after seven days is closed.

The check runs again when you edit the description or push. Edit the description after an issue gets its label or an older pull request closes.

## Triage

None of this needs a pull request.

- **Duplicates.** Comment with a link to the original.
- **Fixed bugs.** If an open issue no longer happens on the latest release or `main`, say so and give the version or commit.
- **Open pull requests.** Try one and describe what you saw instead of opening a second one for the same problem.

## Setup

Ink builds on Windows x64 with the MSVC build tools and on Apple Silicon with macOS 14 or later. Install stable Rust, then follow [Run from source](README.md#run-from-source) or [Build on macOS](docs/macos.md#build). The [source map](README.md#source-map) says what each crate does.

Run Cargo from the repository root so that its [Cargo settings](.cargo/config.toml) apply. The [website](apps/web/README.md) has its own setup and needs no Rust build.

## Make a change

- Solve one problem in each pull request, along with the docs it affects. Leave unrelated cleanup out.
- Follow the code around your change. Read [AGENTS.md](AGENTS.md) for the project's conventions, including where theme values live.
- Keep the editor independent of chat clients and model providers.
- Keep every Rune dependency on the same repository URL and revision.
- Include a [changeset](docs/releasing.md#write-a-changeset) for each user-visible change to Ink or its tools. Website, documentation and internal changes can skip it. All you need is a Markdown file.
- When you change an agent tool or a script function, update [agent access](docs/agents.md), [Code Mode](docs/code-mode.md) and the affected [skills](skills).
- Submit code, artwork and fonts only if you wrote them or their license allows it. Name the source and license of anything you didn't write, and include its notices.

## Check your work

Build with the locked dependencies.

```sh
cargo build --workspace --locked
```

For website changes, run `pnpm install --frozen-lockfile` and `pnpm web:check` from the repository root.

For automated checks of native Ink behavior, use [Tear](docs/tear.md). Extend a model for sequences of edits or a property for generated inputs. With [Blood](tools/inkdev/README.md#set-up) installed, run `pwsh -File tools/tear/run.ps1` from the checkout for changes it covers. Include the failing sequence and replay token when reporting a failure. Skip other test infrastructure, fixtures and benchmarks during the MVP.

Run the app and try the behavior you changed. For a bug, reproduce it before the fix and repeat the same steps after it. For agent changes, connect a client and use the affected tool. Work on sample designs or `--demo`, not files you care about.

Say which platform you used. If you could not try the other one, say that too.

## Open the pull request

Use a [Conventional Commits](https://www.conventionalcommits.org/) title with a crate or area as the scope, such as `fix(desktop): keep the selection after undo`. Write a lowercase imperative subject of at most 72 characters with no final period.

Target `main` and use the template to describe the problem, your change, what you tried and what happened. Add before and after screenshots for visual changes and a short recording for motion. Disclose significant [AI assistance](AI_POLICY.md). A few sentences are enough for a small change.

## License

Ink is licensed under the [GNU Affero General Public License, version 3 only](LICENSE) (`AGPL-3.0-only`). By opening a pull request, you agree to license your contribution under the same terms. Third-party code and assets keep [their own licenses](THIRD-PARTY-NOTICES.md).
