# Releasing Ink

Pushing a version tag builds and publishes a release. See [Builds and releases](../README.md#builds-and-releases).

## Updates

An installed Ink on Windows can update itself from the [GitHub Releases](https://github.com/Stormix/ink/releases) of this repository. **This works only while the repository is public.** Until then, the daily check finds nothing and **Check for updates** reports an error.

Ink reads `latest.json` from the newest release. It holds the version and the installer's size and SHA-256, signed with an Ed25519 key. Ink refuses the update unless the signature, size and checksum all match and the version is higher than its own. The code is in `crates/ink-desktop/src/updates.rs`.

### Set it up for another repository

This repository already has its key and secret. A fork needs its own, or an empty `PAGE` in `updates.rs` to switch updates off.

1. Choose where releases are published. The repository must be public. To keep the source private, publish to a separate one. The **Publish** step then needs its name in `GH_REPO` and a token that can write only to that repository. It also needs `--verify-tag` removed, since the tag is in the source repository.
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

A development build reads the address and key from `INK_UPDATE_PAGE` and `INK_UPDATE_KEY`, and accepts `http://` there. `packaging/windows/latest.sh` writes `latest.json`:

```sh
INK_UPDATE_KEY="$(cat ink-update.pem)" packaging/windows/latest.sh 9.9.9 Ink-Setup-Windows-x64.exe > latest.json
```

Use a setup made by a development build, with `INK_SETUP_SANDBOX` set, so that your own account is left alone. See [Windows installer](installer.md#for-contributors).
