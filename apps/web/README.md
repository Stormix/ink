# Ink website

The landing page at <https://ink.stormix.dev>. It is plain HTML, CSS and JavaScript in `public/`, served by the `ink-site` Cloudflare Worker as static assets. There is no build step and no server code.

Run these from this directory with Node 22 or later:

| Command | Effect |
| --- | --- |
| `npm ci` | Install the pinned Wrangler |
| `npm run dev` | Serve the site locally |
| `npm run check` | Check the Worker configuration and files without uploading |
| `npm run deploy` | Publish to ink.stormix.dev. Needs `npx wrangler login` |

`npm run deploy` publishes everything in `public/`, so keep drafts out of it. [wrangler.jsonc](wrangler.jsonc) holds the domain. The site has no workers.dev or preview address.

The [website workflow](../../.github/workflows/web.yml) checks these files on pull requests and on `main`. It does not deploy. Changes confined to this directory and that workflow skip the Windows and macOS builds.

## Keeping it true

- Setup instructions in `public/app.js` and the default one in `public/index.html` copy [connect.rs](../../crates/ink-desktop/src/settings/connect.rs).
- The download buttons use the installer links in the picker in `public/index.html`. Keep the filenames in sync with GitHub Releases. The links follow the latest stable release.
- `public/app.js` suggests Windows or macOS from the browser’s platform. Browsers can hide CPU details, so the page spells out x64 and Apple Silicon. Mobile and unknown platforms get the picker. Without JavaScript, the buttons open the release page.
- `public/images/editor-*.webp` show the built-in Player demo, captured from the app at 2× and 1×.
- `public/licences.txt` holds the notices for the fonts in `public/fonts`.
