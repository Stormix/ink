# Security policy

## Report a vulnerability privately

Email [hello@stormix.co](mailto:hello@stormix.co) with “Ink security” in the subject. If the [Security tab](https://github.com/stormixlabs/ink/security) shows **Report a vulnerability**, you can use that form instead.

Keep the details out of public issues and pull requests until you and the maintainer have agreed on disclosure. Include what you can of the following.

- The Ink version from About, or the commit you built.
- Your operating system, and the agent client if one is involved.
- What an attacker needs and what they gain.
- Steps to reproduce with a sample document, and logs with private data removed.

Don't send live credentials or private designs. If a secret leaked, revoke it before you report.

## Supported versions

Fixes go into the latest release and `main`. Older releases do not get separate updates.

## What Ink trusts

These are the boundaries Ink intends to keep. A way around one of them is worth reporting.

- **Local connections.** Agents connect through Windows named pipes or macOS sockets, and only the current user's programs are accepted. Any program you run as that user can connect. A `--pipe` group separates sessions but is not access control.
- **Agents.** A connected agent can read open designs and, by default, edit them. It can send what it reads to its model provider. Review-only access stops edits through Ink, not reading, and a program that starts a new session gets the default permission. Folders for copies, Git repositories, references and web pages need your permission first. See [Agent access](docs/agents.md).
- **Scripts.** Each script runs in a separate worker without file, network or process access, and with time and memory limits. See [Scripts](docs/scripts.md#limits).
- **Web pages.** In a chat with canvas access, the agent can open links from your message in Ink’s browser for one reply. It can read and capture the full page, including signed-in content. External clients use a separate browser limited to addresses you allow. See [Web tools](docs/web-tools.md).
- **Voice.** Ink records only while the chat or a **Stop** button in the corner shows it. A separate process on this computer transcribes the sound, which is never saved or uploaded. The models come from Hugging Face and GitHub and are checked against fixed SHA-256 values. AI cleanup is off by default. It sends the text and part of the message around it to the chat’s provider. On macOS, programs that Ink starts for chat may share its microphone permission.
- **Documents and imports.** Designs, comments, imported files and web pages can contain text written to steer an agent. Review what your agent proposes after it reads something from another person.

## Downloads

Get Ink from [GitHub Releases](https://github.com/stormixlabs/ink/releases) and compare the file with `SHA256SUMS.txt`. The Windows programs are unsigned, and the macOS app is ad hoc signed without notarization, so a system warning is expected. The checksums detect a damaged or altered download, but they do not prove who built it.
