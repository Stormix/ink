# Releasing Ink

Ink ships the editor and its tools together. All crates inherit the version in [Cargo.toml](../Cargo.toml). The website deploys separately.

## Write a changeset

For each change a designer or agent will notice, add a short Markdown file with the code. Give it a unique, descriptive name such as `.changeset/restore-selection.md`. Write what the reader can do or what now works. No CLI is needed.

```markdown
---
default: patch
---

Keep the selected layer in view after undoing a move.
```

Use the literal key `default` for all of Ink. Choose the change type by its effect on users. While Ink is on [0.x](https://knope.tech/reference/concepts/semantic-versioning/#0x-versions), the largest change in the batch determines the next version.

| Type | When to use it | From 0.1.1 |
| --- | --- | --- |
| `patch` | Fix a bug or improve performance | 0.1.2 |
| `minor` | Add a feature or a compatible tool option | 0.1.2 |
| `major` | Break compatibility, for example by requiring a script change. Include the migration step. | 0.2.0 |

Skip website changes, docs, tests, build tooling and refactors with no user impact. Commit titles don't affect release notes. Check that the summary appears in the preview if you have Knope installed.

## Refresh third-party notices

Run `.\tools\inkdev\run.ps1 notices` from the checkout with Cargo and [Blood](../tools/inkdev/README.md#set-up).
Review the changes to [THIRD-PARTY-NOTICES.md](../THIRD-PARTY-NOTICES.md) alongside
the lockfile. The command refreshes the Cargo section for Windows x64 and Apple
Silicon. Check for additional notices in bundled code and assets when updating
dependencies, including Rune.

Some published crates omit upstream notices. For each missing notice, copy the
text from the matching upstream revision into the Cargo section using the
existing separator and an `Upstream: name version` line followed by a blank line.
If the text already exists, add the label to that block. Run the command again
to group identical notices. Keep icon and font credits above the Cargo section.

## Prepare a release

Install [Knope 0.24.0](https://github.com/knope-dev/knope/releases/tag/knope/v0.24.0) once, from the release binaries on your PATH or with `cargo install knope --version 0.24.0 --locked`. Start on `main` with a clean working tree. Earlier local commits can go in the same push.

1. Run `knope prepare --dry-run`. Compare the proposed notes with the changes since the last tag. Correct the Markdown files before proceeding.
2. Run `knope prepare`. This stages the workspace version, the website version in `apps/web/package.json`, both Cargo lockfiles, the new section of `CHANGELOG.md` and removal of the consumed changesets. It creates no commit or tag.
3. Check `git diff --cached`, `cargo pkgid --locked -p ink-desktop` and `cargo pkgid --locked --manifest-path tools/tear/Cargo.toml -p ink-agent`. Both packages should report the proposed version.
4. Commit the staged release, for example with `git commit -m "chore(release): prepare Ink 0.2.0"`. Use the version from the preview.
5. **Run `git push origin main` to ship.** GitHub builds the tip of that push. Push one release at a time. GitHub creates the tag for you.

When workspace membership or Tear's dependencies change, update [knope.toml](../knope.toml) with the Ink crates present in each lockfile. Tear has its own version and only its Ink dependencies move with the editor.

## What happens after the push

[Build Ink](../.github/workflows/build.yml) watches pushes to `main` that change the root `Cargo.toml`. A Linux job compares the workspace version before and after the push. If the version is unchanged, the workflow stops there. Force pushes and pull requests skip the release check.

The Windows and macOS builds start only when the push raises the version to a stable `X.Y.Z` and adds matching notes at the top of `CHANGELOG.md`. After both packages pass their checks, the publishing job rechecks the release against the latest tags.

GitHub creates `vX.Y.Z` at the commit it built and publishes those same [packages](../README.md#builds-and-releases), their checksums, the matching release notes and the signed update manifest when configured. A later push cannot change which commit that run tags.

Once GitHub publishes the release, [deploy the website](../apps/web/README.md#local-development) so the version beside the downloads matches the installers.

### If a release fails

- For a temporary build or upload failure, rerun the failed jobs on the original push in Actions. A new push with the same version skips publication. A successful release stays untouched on retry.
- If an upload left a draft, check it in GitHub Releases. Delete only the incomplete draft before retrying. Keep any matching tag. A tag pointing at another commit stops publication.
- If the code or notes need a fix, prepare a higher version with corrected notes and push it to `main`.

## Updates

Ink checks [GitHub Releases](https://github.com/Stormix/ink/releases) on startup and daily while open. The repository must be public. Turn off **Look for new versions** to check only when you choose **Check for updates**. Downloads start when you choose **Update**. Ink asks about unsaved designs before it closes and reopens.

Ink verifies the Ed25519 signature on `latest.json` and accepts only a newer version. The signed text keeps the Windows setup file’s size and SHA-256 at the top level for older clients. The `macos_arm64` object gives the size and SHA-256 of `Ink-macOS-arm64.zip`. Ink checks both values before running setup or unpacking the ZIP.

Ink updates in place when installed with Windows setup or kept in a writable [Applications folder on Mac](macos.md#updates). Other copies open the release page. Mac users need to install the first build with this updater by hand. The next release can update it in place.

### Set it up for another repository

This repository already has its key and secret. A fork needs its own, or an empty `PAGE` in `updates.rs` to switch updates off.

1. Choose where releases are published. The update repository must be public. To keep the source private, publish to a separate repository. Adapt the **Publish** step to use that repository's `GH_REPO`, a token scoped to it, and a tag target that exists there. Check for existing tags in that repository too.
2. Make a key outside the checkout, and back it up somewhere safe:

   ```sh
   openssl genpkey -algorithm ed25519 -out ink-update.pem
   ```

3. Add the whole content of `ink-update.pem` as the Actions secret `INK_UPDATE_KEY`. From then on each release includes `latest.json`.
4. Print the public half:

   ```sh
   openssl pkey -in ink-update.pem -pubout -outform DER | tail -c 32 | od -An -tx1 | tr -d ' \n'
   ```

5. In `updates.rs`, set `KEY` to that text and `PAGE` to the address of the releases, such as `https://github.com/OWNER/REPOSITORY/releases`.
6. Publish a release. People install that one by hand, and every later release reaches them as an update.

Each release needs a higher version than the last. Drafts and prereleases are not offered.

### The key

Never commit the private key. Anyone who has it and can publish a release can install programs on people's computers.

If it is lost, installed copies can't be updated any more, and everyone has to install the next version by hand. If it leaks, make a new key, release a version signed with the **old** key that contains the new `KEY`, and then replace the secret.

### Try it locally

A development build reads the address and public key from `INK_UPDATE_PAGE` and `INK_UPDATE_KEY`, and accepts `http://` there. To make a test manifest with a disposable signing key, use both packages from the same build and their actual version.

```sh
INK_UPDATE_KEY="$(cat ink-update.pem)" bash packaging/latest.sh "$VERSION" Ink-Setup-Windows-x64.exe Ink-macOS-arm64.zip > latest.json
```

Use a setup made by a development build, with `INK_SETUP_SANDBOX` set, so that your own account is left alone. See [Windows installer](installer.md#for-contributors).
