/**
 * Tiny path router.
 *
 * Pages have clean URLs (`/`, `/search`, `/match`, `/about`) so a crawler
 * and a shared link both address the page itself. Page state (query,
 * filters, match profile) stays in the URL fragment — `/search#q=diabetes` —
 * because a fragment is never sent to the server and the project's privacy
 * rule forbids profile or health text in request logs.
 *
 * Old hash links (`#/match`, `#/search?q=...`) are still accepted: the
 * router resolves them and replaces the history entry with the clean URL,
 * moving any state into the fragment. `replaceState` fires no event, so the
 * migration cannot loop.
 */
import { useEffect, useSyncExternalStore } from 'react'

/** Top-level pages of the web app. */
export type Route = 'search' | 'match' | 'about' | 'info' | 'glossary'

/** Routes in navigation order. The glossary is not a nav item. */
export const ROUTES = ['search', 'match', 'about', 'info'] as const

/** Navigation label of each route. */
export const ROUTE_LABELS: Record<Route, string> = {
  search: 'Search',
  match: 'Match',
  about: 'About',
  info: 'Info',
  glossary: 'Glossary',
}

/** Clean path of each route; the search page is the site root. */
const ROUTE_PATHS: Record<Route, string> = {
  search: '/',
  match: '/match',
  about: '/about',
  info: '/info',
  glossary: '/glossary',
}

/** Paths that resolve to a route, including the `/search` state alias. */
const PATH_ROUTES: Record<string, Route> = {
  '/': 'search',
  '/search': 'search',
  '/match': 'match',
  '/about': 'about',
  '/info': 'info',
  '/glossary': 'glossary',
}

/** Event dispatched after an in-app navigation, so `useRoute` can sync. */
export const NAVIGATE_EVENT = 'trialscope:navigate'

/** Clean href of a route. */
export function routeHref(route: Route): string {
  return ROUTE_PATHS[route]
}

/** Pushes (or replaces) a same-origin path and notifies `useRoute`. */
export function navigate(
  href: string,
  options: { replace?: boolean } = {},
): void {
  if (options.replace) {
    window.history.replaceState(null, '', href)
  } else {
    window.history.pushState(null, '', href)
  }
  window.dispatchEvent(new Event(NAVIGATE_EVENT))
}

/** Maps a pathname to a route; unknown paths fall back to search. */
export function routeFromPath(pathname: string): Route {
  const path = pathname.replace(/\/+$/, '') || '/'
  return PATH_ROUTES[path] ?? 'search'
}

/**
 * Route named by a legacy `#/match` hash, or `null` when the hash is page
 * state (`#q=...`, `#p=...`) rather than a route.
 */
export function legacyRouteFromHash(hash: string): Route | null {
  if (!hash.startsWith('#/')) return null
  const name = hash.slice(2).split(/[/?]/)[0]
  return (ROUTES as readonly string[]).includes(name) ? (name as Route) : null
}

/**
 * Resolves a route from the pathname, accepting a legacy route hash when the
 * pathname is the site root (where every pre-clean-URL link pointed).
 */
export function parseRoute(pathname: string, hash = ''): Route {
  const legacy = legacyRouteFromHash(hash)
  if (legacy !== null && (pathname === '/' || pathname === '/search')) {
    return legacy
  }
  return routeFromPath(pathname)
}

/**
 * The clean URL that a legacy hash route should become, or `null` when the
 * current URL needs no migration. State parameters keep their position
 * behind the fragment: `#/search?q=x` -> `/search#q=x`.
 */
export function legacyCleanUrl(
  pathname: string,
  hash: string,
): string | null {
  const route = legacyRouteFromHash(hash)
  if (route === null) return null
  if (pathname !== '/' && pathname !== '/search') return null
  const question = hash.indexOf('?')
  const state = question === -1 ? '' : hash.slice(question + 1)
  const path = route === 'search' ? '/search' : ROUTE_PATHS[route]
  return state === '' ? path : `${path}#${state}`
}

/** Route of the current document, before any legacy migration. */
function currentRoute(): Route {
  return parseRoute(window.location.pathname, window.location.hash)
}

/** Rewrites a legacy `#/match` style address to its clean path in place. */
function migrateLegacyUrl(): void {
  const clean = legacyCleanUrl(window.location.pathname, window.location.hash)
  if (clean !== null) {
    window.history.replaceState(null, '', clean)
  }
}

function subscribeToRoute(onStoreChange: () => void): () => void {
  function sync(): void {
    migrateLegacyUrl()
    onStoreChange()
  }
  window.addEventListener('popstate', sync)
  window.addEventListener('hashchange', sync)
  window.addEventListener(NAVIGATE_EVENT, sync)
  return () => {
    window.removeEventListener('popstate', sync)
    window.removeEventListener('hashchange', sync)
    window.removeEventListener(NAVIGATE_EVENT, sync)
  }
}

function getClientRoute(): Route {
  return currentRoute()
}

/**
 * Route the prerendered shell was rendered with.
 *
 * `entry-server.tsx` installs an empty fragment, so the hydration render
 * resolves the route from the path alone. A legacy hash route (`/#/match`)
 * adopts the shell as the search route and switches after hydration, once the
 * URL has migrated to its clean path.
 */
function getServerRoute(): Route {
  if (typeof window === 'undefined') return 'search'
  return routeFromPath(window.location.pathname)
}

/**
 * Current route, kept in sync with back/forward navigation and with the
 * app's own `navigate` helper.
 *
 * A `hashchange` that only edits page state does not change the route and so
 * does not re-render the page; a legacy route hash is migrated in place.
 * The hydration render uses the shell's path-only route, then the client
 * snapshot resolves the fragment the same way it always has.
 */
export function useRoute(): Route {
  const route = useSyncExternalStore(
    subscribeToRoute,
    getClientRoute,
    getServerRoute,
  )

  // Normalise a legacy link on first load, before any shared state is read.
  useEffect(() => {
    migrateLegacyUrl()
  }, [])

  return route
}
