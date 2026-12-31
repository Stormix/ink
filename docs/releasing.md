# Releasing Ink

Ink ships the editor and its tools together. All crates inherit the version in [Cargo.toml](../Cargo.toml). The website [publishes itself](../apps/web/README.md#local-development) from the same push.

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

The Windows, macOS and Figma plugin builds start only when the push raises the version to a stable `X.Y.Z` and adds matching notes at the top of `CHANGELOG.md`. Windows and macOS are then published separately, because GitHub can take a long time to find a free Mac.

1. Windows goes out once its build and the Figma plugin pass. The job rechecks the release against the latest tags and packages the Blender add-on. GitHub creates `vX.Y.Z` at the commit it built, with the release notes and these files, but doesn't mark it as the latest release yet. Installed Windows copies find it through `latest-windows.json`, which the job also puts in the current latest release.
2. macOS follows when its build passes. The job adds the Mac files, `latest.json` and `SHA256SUMS.txt`, then marks the release as the latest, unless a newer one already is.

The latest release therefore always has both platforms, and so do the download links on the website and in the README. Until macOS is out, they give the previous version and Mac copies of Ink say they are up to date. Windows copies from 0.3.2 and earlier only read `latest.json`, so they get the update with macOS.

A later push cannot change which commit a run tags.

Keep these jobs on GitHub's own runners. [SignPath](https://docs.signpath.io/trusted-build-systems/github) requires that to sign an open source project.

### Try a build

Run [Package Ink](../.github/workflows/package.yml) from Actions and choose a branch and a platform. It builds, checks and uploads the packages to that run, and never publishes them.

### If a release fails

- For a temporary build or upload failure, rerun the failed jobs on the original push in Actions. A new push with the same version skips publication. Files that are already published stay untouched on retry.
- If GitHub finds no free Mac within 15 minutes, it cancels the macOS job. Windows is still published. Rerun the failed jobs to add macOS.
- If the macOS build can't be fixed by a retry, leave the release as it is. Windows copies have it, and everyone else stays on the previous version until a higher one is out.
- If an upload left a draft, check it in GitHub Releases. Delete only the incomplete draft before retrying. Keep any matching tag. A tag pointing at another commit stops publication.
- If the code or notes need a fix, prepare a higher version with corrected notes and push it to `main`.

## Updates

Ink checks [GitHub Releases](https://github.com/stormixlabs/ink/releases) on startup and daily while open. Turn off **Look for new versions** to check only when you choose **Check for updates**. Downloads start when you choose **Update**. Ink asks about unsaved designs before it closes and reopens.

Ink reads `latest-windows.json` on Windows and `latest.json` on Mac, both from the latest release. It verifies the Ed25519 signature and accepts only a newer version. The signed text keeps the Windows setup file’s size and SHA-256 at the top level for older clients. The `macos_arm64` object gives the size and SHA-256 of `Ink-macOS-arm64.zip`. Ink checks both values before running setup or unpacking the ZIP.

Ink updates in place when installed with Windows setup or kept in a writable [Applications folder on Mac](macos.md#updates). Other copies open the release page. Mac copies older than 0.2.0 have no updater and need one install by hand.

### Set it up for another repository

This repository already has its key and secret. A fork needs its own, or an empty `PAGE` in `updates.rs` to switch updates off.

1. Choose where releases are published. The update repository must be public. To keep the source private, publish to a separate repository. Adapt the **Publish** step to use that repository's `GH_REPO`, a token scoped to it, and a tag target that exists there. Check for existing tags in that repository too.
2. Make a key outside the checkout, and back it up somewhere safe:

   ```sh
   openssl genpkey -algorithm ed25519 -out ink-update.pem
   ```

3. Add the whole content of `ink-update.pem` as the Actions secret `INK_UPDATE_KEY`. From then on each release includes both lists.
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

For `latest-windows.json`, leave out the Mac ZIP. Serve the lists under `latest/download/` and the packages under `download/vVERSION/`.

Use a setup made by a development build, with `INK_SETUP_SANDBOX` set, so that your own account is left alone. See [Windows installer](installer.md#for-contributors).
