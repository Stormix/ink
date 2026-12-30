import { defineConfig } from 'astro/config';
import fumadocs from '@fumadocs/astro';

export default defineConfig({
  site: 'https://ink.stormix.dev',
  integrations: [
    fumadocs({
      rehypeCodeOptions: {
        addLanguageClass: true,
        icon: false,
        theme: { name: 'ink', appearance: 'light', style: {}, cssVariables: true },
        cssVariablePrefix: '--ink-',
        // The site's CSP blocks inline styles. Keep the token scopes for docs.css.
        transformers: [{
          name: 'ink-token-scopes',
          pre(node) {
            delete node.properties.style;
          },
          span(node, _line, _column, _lineNode, token) {
            delete node.properties.style;
            const scope = token.color?.match(/^var\(--ink-([\w-]+)\)$/)?.[1];
            if (scope) node.properties['data-token'] = scope;
          },
        }],
      },
    }),
  ],
  // Cloudflare's Content-Security-Policy allows only external styles and scripts.
  build: { inlineStylesheets: 'never' },
  vite: { build: { assetsInlineLimit: 0 } },
});
