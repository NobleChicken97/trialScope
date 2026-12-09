import { defineConfig } from 'vitest/config'
import react from '@vitejs/plugin-react'

// https://vite.dev/config/
export default defineConfig({
  plugins: [react()],
  build: {
    // Never inline font binaries into the stylesheet. Vite inlines assets
    // under 4 kB as base64, which put the two smallest, unused woff2 subsets
    // into the render-blocking CSS; separate files keep that request small
    // and let the unicode-range gate do its job.
    assetsInlineLimit: 0,
  },
  test: {
    environment: 'jsdom',
    globals: true,
    setupFiles: './src/test/setup.ts',
    css: false,
  },
})
