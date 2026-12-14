import { defineConfig } from 'vitest/config'
import react from '@vitejs/plugin-react'
import siteFacts from './src/lib/siteFacts.json'

/**
 * Replaces the corpus-size token in `index.html`.
 *
 * The HTML cannot import `siteFacts.ts`, and a second literal `9,000` in the
 * head is exactly how the visible copy and the metadata drift apart. A token
 * left unreplaced fails the build instead of shipping a `%…%` string.
 */
function siteFactsHtml() {
  return {
    name: 'site-facts-html',
    transformIndexHtml(html: string) {
      const label = siteFacts.indexDocuments.toLocaleString('en-US')
      const out = html.replaceAll('%INDEX_DOCUMENTS%', label)
      if (out.includes('%INDEX_DOCUMENTS%')) {
        throw new Error('site-facts-html: unreplaced %INDEX_DOCUMENTS% in index.html')
      }
      return out
    },
  }
}

// https://vite.dev/config/
export default defineConfig(({ isSsrBuild }) => ({
  plugins: [react(), siteFactsHtml()],
  // The prerender build only renders markup: it must not copy `public/` into
  // its own output directory, which would ship a second copy of the icons,
  // sitemap and theme initialiser.
  publicDir: isSsrBuild ? false : 'public',
  build: {
    // Never inline font binaries into the stylesheet. Vite inlines assets
    // under 4 kB as base64, which put the two smallest, unused woff2 subsets
    // into the render-blocking CSS; separate files keep that request small
    // and let the unicode-range gate do its job.
    assetsInlineLimit: 0,
    // `vite build --ssr src/entry-server.tsx` builds the static renderer into
    // `node_modules/.tmp/prerender`, which `scripts/prerender.mjs` imports to
    // fill `#root` of every shell. It lives under `node_modules` because it is
    // a build by-product, not a shipped artefact (the same place TypeScript
    // keeps its build info), and because lint and git ignore that directory.
    ...(isSsrBuild
      ? {
          outDir: 'node_modules/.tmp/prerender',
          emptyOutDir: true,
          // `.mjs` so Node loads the renderer (and the chunks it imports) as
          // ES modules whatever package.json sits above a `node_modules`
          // directory.
          rollupOptions: {
            output: {
              entryFileNames: '[name].mjs',
              chunkFileNames: '[name].mjs',
            },
          },
        }
      : {}),
  },
  test: {
    environment: 'jsdom',
    globals: true,
    setupFiles: './src/test/setup.ts',
    css: false,
  },
}))
