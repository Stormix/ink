# Ink website

Astro builds the [Ink homepage](https://ink.stormix.dev), [documentation](https://ink.stormix.dev/docs/) and custom 404 into `dist/`. The `ink-site` Cloudflare Worker serves those files as static assets.

## Local development

Use Node 24 and the pnpm version pinned in the [root package](../../package.json). Run these commands from the repository root.

| Command | Effect |
| --- | --- |
| `pnpm install --frozen-lockfile` | Install the workspace dependencies |
| `pnpm web:dev` | Start the Astro development server |
| `pnpm web:build` | Generate `apps/web/dist/` |
| `pnpm --filter @ink/web run preview` | Serve the last build locally with Wrangler, including Cloudflare headers and 404 handling |
| `pnpm web:check` | Type-check the Astro and TypeScript sources, build the site and run a Wrangler deployment dry run |

The [website workflow](../../.github/workflows/web.yml) checks the website and workspace files on pull requests and on `main`. Cloudflare builds and publishes each push to `main` to the domain in [wrangler.jsonc](wrangler.jsonc). The site has no workers.dev or preview address. Publishing stops if the repository moves to another owner. To restore it, install the Cloudflare Workers and Pages GitHub app for the new owner, then disconnect and reconnect the repository in the `ink-site` build settings.

## Writing documentation

Run `pnpm web:dev` and open `/docs/`. Add an MDX file in [content/docs](content/docs) with a title, description and icon name from [icons.svg](public/docs-art/icons.svg). Add the filename without its extension to [meta.json](content/docs/meta.json) under a section. Use level-two headings for the page outline and link to other pages with paths such as `/docs/layout`.

[Fumadocs for Astro](https://www.fumadocs.dev/docs/astro) supplies the page tree, headings and searchable text. Astro renders the pages at build time. Search runs locally, and Copy Markdown uses the article source. In the connection guide each level-three heading introduces a client and its instructions.

## Editing the site

Knope updates the version in this directory’s `package.json` when preparing an Ink release. The homepage and download dialog link to that version’s release notes.

The homepage follows the desktop and phone frames on the Blue ink page of `Ink landing.ink`. The nib and horizon come from the Welcome designs. The [ink scenes](src/components/InkScene.astro) load the [WebGL 2 renderer](src/scripts/ink.js) after first paint. The build example and footer keep their themed images until the first draw and show them again on context loss. Reduced motion draws a still frame and updates it when the theme or viewport changes.

- [index.astro](src/pages/index.astro) assembles the landing page. The homepage and 404 share [Layout.astro](src/layouts/Layout.astro). Change page colours and shadows in [tokens.css](src/styles/tokens.css). The illustration palettes live with the artwork in [landing.css](src/styles/landing.css).
- [theme.ts](src/scripts/theme.ts) follows the system until the visitor chooses a theme. The [theme endpoint](src/pages/theme.js.ts) emits a blocking external script so the saved theme applies before paint under [the site’s security policy](public/_headers).
- [demo.ts](src/scripts/demo.ts) drives the three-step booking example in [Hero.astro](src/components/Hero.astro). The individual Kettle Hour, Night Swim and Somna illustrations in [Prompts.astro](src/components/Prompts.astro) are WebP exports of the desktop example layers. Keep the prompts, captions and code as text.
- [Editor.astro](src/components/Editor.astro) pairs each feature with light and dark screenshots of Ink at 2560 × 1640. The examples use the built-in Player demo, a Somna ticket prototype and an animated Orbit poster.
- [agents.ts](src/agents.ts) supplies the Windows examples for [the setup selector](src/components/Connect.astro). Keep them in sync with [connect.rs](../../crates/ink-desktop/src/settings/connect.rs).
- [downloads.ts](src/downloads.ts) holds the direct installer links. Keep those and the ZIP links in [DownloadDialog.astro](src/components/DownloadDialog.astro) in sync with GitHub Releases. The header opens the picker and falls back to the latest release without JavaScript. The hero and footer link directly to the installers.
- Astro copies `public/` into the build. Keep drafts out of it. The [font endpoint](src/pages/licences.txt.ts) builds `/licences.txt` from the artwork and website credits and shared font license in [THIRD-PARTY-NOTICES.md](../../THIRD-PARTY-NOTICES.md#fonts). Files ending in `-sample.woff2` cover only the letters in the illustrations and demo.
