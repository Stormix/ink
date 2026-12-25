import { defineConfig } from 'astro/config';

export default defineConfig({
  site: 'https://ink.stormix.dev',
  // Cloudflare's Content-Security-Policy allows only external styles and scripts.
  build: { inlineStylesheets: 'never' },
  vite: { build: { assetsInlineLimit: 0 } },
});
