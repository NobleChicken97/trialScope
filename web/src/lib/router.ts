/**
 * Tiny hash-based router.
 *
 * Hash URLs (`#/match`) need no server rewrite rules, work from a static
 * file host and keep back/forward working, so no router dependency is
 * needed for three pages.
 */
import { useEffect, useState } from 'react'

/** Top-level pages of the web app. */
export type Route = 'search' | 'match' | 'about'

/** Routes in navigation order. */
export const ROUTES = ['search', 'match', 'about'] as const

/** Navigation label of each route. */
export const ROUTE_LABELS: Record<Route, string> = {
  search: 'Search',
  match: 'Match',
  about: 'About',
}

/** Hash href of a route. */
export function routeHref(route: Route): string {
  return `#/${route}`
}

/**
 * Maps a location hash to a route.
 *
 * Accepts `#/match`, `#match` and `#/match/anything`; an empty or unknown
 * hash falls back to the search page.
 */
export function parseRoute(hash: string): Route {
  const name = hash.replace(/^#\/?/, '').split(/[/?]/)[0]
  return (ROUTES as readonly string[]).includes(name)
    ? (name as Route)
    : 'search'
}

/** Current hash route, kept in sync with back/forward navigation. */
export function useRoute(): Route {
  const [route, setRoute] = useState<Route>(() =>
    parseRoute(window.location.hash),
  )

  useEffect(() => {
    function handleHashChange() {
      setRoute(parseRoute(window.location.hash))
    }
    window.addEventListener('hashchange', handleHashChange)
    return () => window.removeEventListener('hashchange', handleHashChange)
  }, [])

  return route
}
