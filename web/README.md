# TrialScope web frontend

React + TypeScript (Vite) frontend for the TrialScope clinical trial search
and match API. Pages: Search, Match and About, with hash-based routing and
no router dependency. See `docs/logs/CP18-web.md` for the v1 search scope and
`docs/logs/CP18.md` for match mode and the About page.

## Design system

Design tokens live in `src/styles/tokens.css`; the element-level base layer
(reset, focus ring, selection, scrollbars, reduced motion, editorial
utilities) lives in `src/styles/base.css`. Both are imported in `main.tsx`
before `index.css`.

- Dark is the default. `:root` holds the dark palette,
  `:root[data-theme="light"]` the light one, and a
  `prefers-color-scheme: light` block covers the first visit. The header
  ThemeToggle persists the choice in `localStorage` under
  `trialscope-theme`; an inline script in `index.html` applies it before
  first paint.
- Type: **Archivo Variable** for display and body - a tight grotesk with a
  high x-height that holds at poster sizes and stays neutral in prose - and
  **JetBrains Mono Variable** for metadata labels, IDs and numbers, with a
  slashed zero and tabular figures. Both are self-hosted through
  `@fontsource-variable` (bundled by Vite, `font-display: swap`); no Google
  Fonts request is made.
- Radii: cards 0, controls 4px, pills 999px. Cards are flat editorial
  sheets; hairline rules carry structure instead of heavy borders.
- Contrast: `src/styles/tokens.test.ts` computes WCAG ratios from the token
  hex values and fails under 4.5:1 for every text/background pair in both
  themes.

## Run

```sh
npm install
npm run dev      # http://localhost:5173
```

The API base URL defaults to `http://localhost:8080` and can be overridden
with `VITE_API_BASE` (read at dev/build time):

```sh
VITE_API_BASE=https://api.example.org npm run dev
```

## Checks

```sh
npm run lint
npm test
npm run build
```
