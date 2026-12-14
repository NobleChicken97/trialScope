/**
 * Client entry: adopt the prerendered shell when it matches, otherwise render.
 *
 * The build writes real markup into `#root` for every route
 * (`scripts/prerender.mjs`), so the first paint does not wait for this module.
 * When that markup is what the first client render would produce, React takes
 * it over with `hydrateRoot`; when it is not - a dev server's empty shell, a
 * shared search link, a light palette, the not-found view - the container is
 * rendered fresh with `createRoot` instead. `lib/hydration.ts` holds the rule
 * and the reason for each case.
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

/** Result layout saved by the search page (`SearchPage`'s storage key). */
const RESULT_VIEW_KEY = 'trialscope-result-view'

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

/** The saved result layout, if the browser allows reading it. */
function storedResultView(): string | null {
  try {
    return window.localStorage.getItem(RESULT_VIEW_KEY)
  } catch {
    return null
  }
}

/**
 * Boots the app with a fresh root instead of hydrating.
 *
 * The container is cleared first: a shell the client cannot adopt (a light
 * palette, a shared link) must not be left standing behind the new render.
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
    hash,
    theme: document.documentElement.dataset.theme,
    storedResultView: storedResultView(),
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
