import { describe, expect, it } from 'vitest'
import {
  ROUTES,
  ROUTE_LABELS,
  legacyCleanUrl,
  legacyRouteFromHash,
  parseRoute,
  routeFromPath,
  routeHref,
} from './router'

describe('main navigation', () => {
  it('keeps the glossary out of the nav while labelling it for metadata', () => {
    expect(ROUTES).toEqual(['search', 'match', 'about', 'info'])
    expect(ROUTE_LABELS.info).toBe('Info')
    expect(ROUTE_LABELS.glossary).toBe('Glossary')
  })
})

describe('routeHref', () => {
  it('uses clean paths, with the search page at the site root', () => {
    expect(routeHref('search')).toBe('/')
    expect(routeHref('match')).toBe('/match')
    expect(routeHref('about')).toBe('/about')
    expect(routeHref('info')).toBe('/info')
    expect(routeHref('glossary')).toBe('/glossary')
  })
})

describe('routeFromPath', () => {
  it('maps every clean path, including the /search state alias', () => {
    expect(routeFromPath('/')).toBe('search')
    expect(routeFromPath('/search')).toBe('search')
    expect(routeFromPath('/match')).toBe('match')
    expect(routeFromPath('/about')).toBe('about')
    expect(routeFromPath('/info')).toBe('info')
    expect(routeFromPath('/glossary')).toBe('glossary')
  })

  it('accepts a trailing slash', () => {
    expect(routeFromPath('/match/')).toBe('match')
    expect(routeFromPath('/about//')).toBe('about')
    expect(routeFromPath('/info/')).toBe('info')
    expect(routeFromPath('/search/')).toBe('search')
    expect(routeFromPath('/glossary/')).toBe('glossary')
  })

  it('falls back to search for an unknown path', () => {
    expect(routeFromPath('/nope')).toBe('search')
    expect(routeFromPath('')).toBe('search')
  })
})

describe('parseRoute', () => {
  it('reads the pathname', () => {
    expect(parseRoute('/')).toBe('search')
    expect(parseRoute('/search')).toBe('search')
    expect(parseRoute('/match')).toBe('match')
    expect(parseRoute('/about')).toBe('about')
    expect(parseRoute('/info')).toBe('info')
    expect(parseRoute('/glossary')).toBe('glossary')
  })

  it('resolves a legacy route hash at the root', () => {
    expect(parseRoute('/', '#/search')).toBe('search')
    expect(parseRoute('/', '#/match')).toBe('match')
    expect(parseRoute('/', '#/about')).toBe('about')
    expect(parseRoute('/', '#/about/team')).toBe('about')
    expect(parseRoute('/', '#/info')).toBe('info')
    expect(parseRoute('/search', '#/match?p=%7B%7D')).toBe('match')
  })

  it('never lets a state-only hash change the route', () => {
    expect(parseRoute('/search', '#q=diabetes')).toBe('search')
    expect(parseRoute('/match', '#p=%7B%22a%22%3A45%7D')).toBe('match')
    expect(parseRoute('/', '#q=diabetes')).toBe('search')
  })

  it('prefers a real path over a legacy hash on a non-root page', () => {
    expect(parseRoute('/about', '#/match')).toBe('about')
    expect(parseRoute('/match', '#/about')).toBe('match')
  })

  it('falls back to search for an unknown legacy hash', () => {
    expect(parseRoute('/', '#/nope')).toBe('search')
    expect(parseRoute('/', '#')).toBe('search')
  })
})

describe('legacy hash migration', () => {
  it('recognises only route-shaped legacy hashes', () => {
    expect(legacyRouteFromHash('#/match')).toBe('match')
    expect(legacyRouteFromHash('#/search?q=x')).toBe('search')
    expect(legacyRouteFromHash('#/info')).toBe('info')
    expect(legacyRouteFromHash('#q=x')).toBeNull()
    expect(legacyRouteFromHash('#p=%7B%7D')).toBeNull()
    expect(legacyRouteFromHash('')).toBeNull()
  })

  it('moves route and state to the clean path and fragment', () => {
    expect(legacyCleanUrl('/', '#/match')).toBe('/match')
    expect(legacyCleanUrl('/', '#/about')).toBe('/about')
    expect(legacyCleanUrl('/', '#/info')).toBe('/info')
    expect(legacyCleanUrl('/', '#/search?q=diabetes&status=RECRUITING')).toBe(
      '/search#q=diabetes&status=RECRUITING',
    )
    expect(legacyCleanUrl('/', '#/match?p=%7B%22a%22%3A45%7D')).toBe(
      '/match#p=%7B%22a%22%3A45%7D',
    )
  })

  it('does nothing for state-only hashes or a non-root path', () => {
    expect(legacyCleanUrl('/search', '#q=diabetes')).toBeNull()
    expect(legacyCleanUrl('/about', '#/match')).toBeNull()
  })
})
