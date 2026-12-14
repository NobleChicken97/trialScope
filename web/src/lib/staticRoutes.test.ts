import { describe, expect, it } from 'vitest'
import staticRoutes from './staticRoutes.json'
import { ROUTE_META, isKnownPath } from './meta'
import type { Route } from './router'

/**
 * `staticRoutes.json` is the single source of the prerendered head: the
 * post-build script turns each entry into `dist/<name>/index.html`, and
 * `meta.ts` serves the same values to the running app.
 *
 * The regression these tests exist for: `/match` was listed in the sitemap but
 * had no shell, so a crawler or a social unfurl of `/match` received the home
 * page's title and a canonical pointing at `/`.
 */

const entries = Object.entries(staticRoutes) as Array<
  [Exclude<Route, 'search'>, { path: string; title: string; description: string }]
>

describe('staticRoutes.json', () => {
  it('covers the matcher, the long-read pages and nothing else', () => {
    expect(Object.keys(staticRoutes).sort()).toEqual(
      ['about', 'glossary', 'info', 'match'].sort(),
    )
    // The home page is the build's own shell; a shell for `/` would only
    // rewrite dist/index.html in place.
    for (const [, route] of entries) expect(route.path).not.toBe('/')
  })

  it('gives every prerendered route a known path and a complete head', () => {
    for (const [, route] of entries) {
      expect(isKnownPath(route.path)).toBe(true)
      expect(route.title.length).toBeGreaterThan(20)
      expect(route.title.length).toBeLessThanOrEqual(60)
      expect(route.description.length).toBeGreaterThan(80)
      expect(route.description.length).toBeLessThanOrEqual(160)
    }
  })

  it('is the same object the running app uses for those routes', () => {
    for (const [name, route] of entries) {
      expect(ROUTE_META[name]).toBe(route)
    }
  })

  it('prerenders /match so its canonical is not the home page', () => {
    expect(staticRoutes.match.path).toBe('/match')
    expect(ROUTE_META.match.path).toBe('/match')
  })
})
