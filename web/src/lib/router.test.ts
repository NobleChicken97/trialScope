import { describe, expect, it } from 'vitest'
import { parseRoute, routeHref } from './router'

describe('parseRoute', () => {
  it('maps known hashes to routes', () => {
    expect(parseRoute('#/search')).toBe('search')
    expect(parseRoute('#/match')).toBe('match')
    expect(parseRoute('#/about')).toBe('about')
  })

  it('accepts hashes without a slash or with a suffix', () => {
    expect(parseRoute('#match')).toBe('match')
    expect(parseRoute('#/match?k=5')).toBe('match')
    expect(parseRoute('#/about/team')).toBe('about')
  })

  it('falls back to search for empty or unknown hashes', () => {
    expect(parseRoute('')).toBe('search')
    expect(parseRoute('#')).toBe('search')
    expect(parseRoute('#/nope')).toBe('search')
  })

  it('round-trips routeHref', () => {
    expect(parseRoute(routeHref('match'))).toBe('match')
    expect(parseRoute(routeHref('about'))).toBe('about')
  })
})
