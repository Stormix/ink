# Code signing policy

Ink’s Windows programs aren’t signed yet, so Windows may warn you when you open them. We are asking SignPath Foundation to sign them. Once it does: free code signing provided by [SignPath.io](https://signpath.io), certificate by [SignPath Foundation](https://signpath.org).

This policy covers the Windows installer and the programs in the portable ZIP. See [opening Ink on macOS](macos.md) for the Mac app.

## Who does what

- Committers and reviewers: [Stormix](https://github.com/Stormix), [Maadlou](https://github.com/Maadlou) and [PanaCea20](https://github.com/PanaCea20)
- Approver: [Stormix](https://github.com/Stormix)

A committer reviews every pull request from someone without write access before it is merged. The approver confirms each release before it is signed.

## What gets signed

Only files that the [release workflow](../.github/workflows/build.yml) builds on GitHub’s own runners from a commit on `main` in [stormixlabs/ink](https://github.com/stormixlabs/ink) are sent for signing. Ink’s updates also carry [their own signature](releasing.md#updates), which the editor checks before it installs one.

## Privacy

Ink has no account, and saves your designs on your computer. It connects to other services for these things:

- **Updates.** Ink asks GitHub for the latest version shortly after it starts and once a day. Turn off **Look for new versions** under **Settings → About → Updates** to stop this.
- **Fonts.** When you import a design that lacks fonts, Ink downloads them from the Google Fonts repository on GitHub. GitHub can see which ones. Turn off **Download fonts for imports** under **Settings → Files** to stop this.
- **Agents and chat.** Your messages, and what an agent reads from your designs, go to the provider you chose. Its own privacy policy applies. See [agent access](agents.md).
- **Web pages.** Pages you open in Ink’s browser, or let an agent open, load from their own sites.
- **Optional downloads.** Speech models come from Hugging Face and GitHub, the background removal model from GitHub and a private copy of Claude Code from Anthropic. Each one downloads only when you ask for it. Dictation and background removal then run on your computer.

Report a signed file that breaks this policy to [hello@stormix.co](mailto:hello@stormix.co) or [support@signpath.io](mailto:support@signpath.io).
