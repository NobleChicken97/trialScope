/**
 * Static renderer for the prerendered route shells.
 *
 * `scripts/prerender.mjs` imports this module after the two Vite builds and
 * writes the returned markup into `#root` of each shell, so every route paints
 * its real content before the bundle runs. `src/main.tsx` hydrates the same
 * tree, so the markup here and the first client render must be identical.
 *
 * That is why the render runs in a fixed, no-state environment below: no
 * network (every data-driven part shows its loading state), no saved
 * preferences, an empty fragment and a phone-width viewport. The client
 * reproduces that same environment for its hydration render through the fixed
 * server snapshots in `lib/theme.ts`, `lib/resultView.ts`,
 * `lib/mediaQuery.ts`, `lib/fragmentState.ts` and `lib/router.ts`, then
 * switches to the browser's real state after hydration. Only an unknown path
 * renders fresh (`lib/hydration.ts`), because the generic 404 shell cannot
 * name the path that was typed.
 *
 * The pages are imported statically: `renderToString` cannot wait for a
 * `React.lazy` chunk, so the split the client entry relies on is bypassed here
 * and every page is passed to `App` already resolved.
 */
import { renderToString } from 'react-dom/server'
import App from './App'
import type { AppPages } from './App'
import { AboutPage } from './components/AboutPage'
import { GlossaryPage } from './components/GlossaryPage'
import { InfoPage } from './components/InfoPage'
import { MatchPage } from './components/MatchPage'

/** Production origin, used for the absolute URL the app reads at render. */
const ORIGIN = 'https://trialscope.noblechicken.me'

/**
 * Path rendered for the not-found shell.
 *
 * The shell is served for every unknown URL, so it cannot name one: the
 * generic phrase reads correctly at any address ("There is no page at this
 * address"), and the app replaces it with the path that was actually typed as
 * soon as it runs. Unknown paths never hydrate, so the two texts never meet.
 */
export const NOT_FOUND_PATH = 'this address'

/** Every page resolved, so no route renders through a Suspense boundary. */
const STATIC_PAGES: AppPages = {
  MatchPage,
  AboutPage,
  InfoPage,
  GlossaryPage,
}

/**
 * Installs the minimal `window` the page modules read while rendering.
 *
 * The app reads four things from the browser before its first paint: the
 * pathname (`useRoute`), the fragment (search and match state), storage (the
 * saved theme and result layout) and `matchMedia` (the filter rail's width and
 * the palette). This stand-in answers all four the way a dark, phone-width,
 * first-time visit would - the fixed server snapshot the client hooks return
 * during hydration, so the shell stays adoptable in any real visit.
 *
 * Nothing here is a browser: no document, no events, no effects. `renderToString`
 * runs no effect, and the components guard every browser read behind one, so a
 * render never touches the DOM.
 */
function installStaticWindow(pathname: string): void {
  const storage = new Map<string, string>()
  const shim = {
    location: {
      pathname,
      hash: '',
      search: '',
      href: `${ORIGIN}${pathname}`,
      origin: ORIGIN,
    },
    history: { state: null, pushState() {}, replaceState() {} },
    localStorage: {
      getItem: (key: string) => storage.get(key) ?? null,
      setItem: (key: string, value: string) => storage.set(key, value),
      removeItem: (key: string) => storage.delete(key),
    },
    // No media query matches: the palette resolves to dark and the filter
    // rail, whose disclosure is only visible below 1024px, starts collapsed.
    matchMedia: (query: string) => ({
      matches: false,
      media: query,
      onchange: null,
      addListener() {},
      removeListener() {},
      addEventListener() {},
      removeEventListener() {},
      dispatchEvent: () => false,
    }),
    addEventListener() {},
    removeEventListener() {},
    dispatchEvent: () => true,
    setTimeout,
    clearTimeout,
    innerWidth: 390,
    innerHeight: 844,
  }
  ;(globalThis as unknown as { window: typeof shim }).window = shim
}

/** Markup of one route, for the shell at that path. */
export function renderStaticPage(pathname: string): string {
  installStaticWindow(pathname)
  return renderToString(<App pages={STATIC_PAGES} />)
}

/** Markup of the not-found view, for the shell served on unknown paths. */
export function renderNotFoundPage(): string {
  return renderStaticPage(NOT_FOUND_PATH)
}
