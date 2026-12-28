/**
 * Client entry: adopt the prerendered shell, or render fresh when it cannot.
 *
 * The build writes real markup into `#root` for every route
 * (`scripts/prerender.mjs`), so the first paint does not wait for this module.
 * The shells are rendered in a fixed no-state environment; the pages reproduce
 * that environment for their hydration render and switch to the browser's
 * real palette, fragment state and layout after hydration, so only a dev
 * server's empty shell or the generic not-found shell (which cannot name the
 * typed path) render fresh with `createRoot`. `lib/hydration.ts` holds the
 * rule.
 *
 * The route's split page chunk is resolved *before* hydrating, so a
 * prerendered page is never replaced by the Suspense fallback: React only
 * sees a lazy boundary suspending when an in-app navigation reaches a page
 * whose chunk has not been fetched yet.
 */
import { StrictMode } from 'react'
import { createRoot, hydrateRoot } from 'react-dom/client'
import '@fontsource-variable/archivo'
import '@fontsource-variable/jetbrains-mono'
import './styles/tokens.css'
import './styles/base.css'
import './index.css'
import App from './App.tsx'
import type { AppPages } from './App.tsx'
import { shouldHydrate } from './lib/hydration'
import { parseRoute } from './lib/router'
import type { Route } from './lib/router'

/**
 * One resolved page per split route, so hydration starts with the page the
 * shell already shows. The specifiers match `App.tsx`'s lazy loaders, so Vite
 * emits (and the browser caches) one chunk per page.
 */
const ROUTE_PAGE_IMPORTS: Record<
  Exclude<Route, 'search'>,
  () => Promise<Partial<AppPages>>
> = {
  match: () =>
    import('./components/MatchPage').then((module) => ({
      MatchPage: module.MatchPage,
    })),
  about: () =>
    import('./components/AboutPage').then((module) => ({
      AboutPage: module.AboutPage,
    })),
  info: () =>
    import('./components/InfoPage').then((module) => ({
      InfoPage: module.InfoPage,
    })),
  glossary: () =>
    import('./components/GlossaryPage').then((module) => ({
      GlossaryPage: module.GlossaryPage,
    })),
}

/**
 * Boots the app with a fresh root instead of hydrating.
 *
 * The container is cleared first: a shell the client cannot adopt (the 404
 * shell, which names no typed path) must not be left standing behind the new
 * render.
 */
function renderFresh(container: HTMLElement): void {
  container.replaceChildren()
  createRoot(container).render(
    <StrictMode>
      <App />
    </StrictMode>,
  )
}

async function start(): Promise<void> {
  const container = document.getElementById('root')
  if (container === null) return

  const pathname = window.location.pathname
  const hash = window.location.hash
  const adopt = shouldHydrate({
    hasMarkup: container.childElementCount > 0,
    pathname,
  })

  if (!adopt) {
    renderFresh(container)
    return
  }

  const route = parseRoute(pathname, hash)
  let pages: Partial<AppPages> | undefined
  if (route !== 'search') {
    try {
      pages = await ROUTE_PAGE_IMPORTS[route]()
    } catch {
      // The page's chunk could not be fetched (offline, or a deploy replaced
      // the hashed assets). Boot anyway: the route's Suspense boundary shows
      // its fallback and the import is retried on the next visit.
      renderFresh(container)
      return
    }
  }
  hydrateRoot(
    container,
    <StrictMode>
      <App pages={pages} />
    </StrictMode>,
  )
}

void start()
