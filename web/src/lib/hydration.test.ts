import { describe, expect, it } from 'vitest'
import { hashCarriesPageState, shouldHydrate } from './hydration'
import type { ShellState } from './hydration'

/** A visit that can adopt the prerendered search shell as-is. */
const CLEAN_VISIT: ShellState = {
  hasMarkup: true,
  pathname: '/',
  hash: '',
  theme: 'dark',
  storedResultView: null,
}

describe('shouldHydrate', () => {
  it('adopts a shell whose values the client reproduces', () => {
    expect(shouldHydrate(CLEAN_VISIT)).toBe(true)
    expect(shouldHydrate({ ...CLEAN_VISIT, pathname: '/about' })).toBe(true)
    expect(shouldHydrate({ ...CLEAN_VISIT, pathname: '/match' })).toBe(true)
  })

  it('renders fresh when there is no prerendered markup', () => {
    // The dev server and a build without the prerender step both ship an
    // empty container; hydrating it would blank the page.
    expect(shouldHydrate({ ...CLEAN_VISIT, hasMarkup: false })).toBe(false)
  })

  it('renders fresh on a path the app does not serve', () => {
    // The 404 shell is one file for every unknown URL, so it names no path;
    // the app names the one that was typed.
    expect(shouldHydrate({ ...CLEAN_VISIT, pathname: '/nope' })).toBe(false)
    expect(shouldHydrate({ ...CLEAN_VISIT, pathname: '/match/extra' })).toBe(false)
  })

  it('renders fresh when the resolved palette is light', () => {
    // The header toggle is labelled with the theme it switches to, and the
    // shell is rendered dark.
    expect(shouldHydrate({ ...CLEAN_VISIT, theme: 'light' })).toBe(false)
    expect(shouldHydrate({ ...CLEAN_VISIT, theme: undefined })).toBe(false)
  })

  it('renders fresh when the fragment seeds page state', () => {
    expect(
      shouldHydrate({ ...CLEAN_VISIT, pathname: '/', hash: '#q=diabetes' }),
    ).toBe(false)
    expect(
      shouldHydrate({
        ...CLEAN_VISIT,
        pathname: '/match',
        hash: '#p=%7B%22a%22%3A50%7D',
      }),
    ).toBe(false)
  })

  it('renders fresh when the compact result layout is saved', () => {
    expect(shouldHydrate({ ...CLEAN_VISIT, storedResultView: 'compact' })).toBe(
      false,
    )
    expect(shouldHydrate({ ...CLEAN_VISIT, storedResultView: 'brief' })).toBe(true)
  })
})

describe('hashCarriesPageState', () => {
  it('ignores an empty fragment and plain in-page anchors', () => {
    expect(hashCarriesPageState('/', '')).toBe(false)
    expect(hashCarriesPageState('/glossary', '#glossary-letter-a')).toBe(false)
  })

  it('ignores a legacy route hash, which is a route rather than state', () => {
    expect(hashCarriesPageState('/', '#/match')).toBe(false)
  })

  it('recognises search state the search page reads on the first render', () => {
    expect(hashCarriesPageState('/', '#q=diabetes')).toBe(true)
    expect(hashCarriesPageState('/search', '#q=diabetes&k=20')).toBe(true)
    expect(hashCarriesPageState('/', '#phase=PHASE2')).toBe(true)
  })

  it('recognises match state the matcher reads on the first render', () => {
    expect(hashCarriesPageState('/match', '#p=%7B%22a%22%3A50%7D')).toBe(true)
  })

  it('ignores state that belongs to a different route', () => {
    // `/about#q=diabetes` addresses the about page; its first render ignores
    // the fragment, so it can still adopt the shell.
    expect(hashCarriesPageState('/about', '#q=diabetes')).toBe(false)
  })
})
