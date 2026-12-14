import { beforeEach, describe, expect, it } from 'vitest'
import {
  ROUTE_META,
  absoluteUrl,
  applyPageMeta,
  pageMeta,
} from './meta'
import type { Route } from './router'

beforeEach(() => {
  document.head.innerHTML = ''
  document.title = ''
})

describe('route metadata', () => {
  it('gives every route a unique title, description and canonical path', () => {
    const routes: Route[] = ['search', 'match', 'about', 'info', 'glossary']
    const titles = routes.map((route) => ROUTE_META[route].title)
    const descriptions = routes.map((route) => ROUTE_META[route].description)

    expect(new Set(titles).size).toBe(routes.length)
    expect(new Set(descriptions).size).toBe(routes.length)
    for (const title of titles) expect(title.length).toBeGreaterThan(20)
    for (const description of descriptions) {
      expect(description.length).toBeGreaterThan(80)
    }

    expect(ROUTE_META.search.path).toBe('/')
    expect(ROUTE_META.match.path).toBe('/match')
    expect(ROUTE_META.about.path).toBe('/about')
    expect(ROUTE_META.info.path).toBe('/info')
    expect(ROUTE_META.glossary.path).toBe('/glossary')
  })

  it('describes the glossary as cited general reference', () => {
    expect(ROUTE_META.glossary.description).toBe(
      'Cited definitions of common trial and health terms from NCI and MedlinePlus. General reference, not medical advice.',
    )
  })

  it('describes the info page with its measured numbers', () => {
    expect(ROUTE_META.info.path).toBe('/info')
    expect(ROUTE_META.info.title).toBe('Data and statistics - TrialScope')
    expect(ROUTE_META.info.description).toBe(
      'Index size, latency and aggregate search demand for TrialScope, with the query pipeline and the measured numbers behind it.',
    )
  })

  it('builds absolute URLs without fragment state', () => {
    expect(absoluteUrl('/')).toBe('https://trialscope.noblechicken.me/')
    expect(absoluteUrl('/match')).toBe(
      'https://trialscope.noblechicken.me/match',
    )
    expect(absoluteUrl('/info')).toBe(
      'https://trialscope.noblechicken.me/info',
    )
    expect(absoluteUrl('/glossary')).toBe(
      'https://trialscope.noblechicken.me/glossary',
    )
    for (const route of ['search', 'match', 'about', 'info', 'glossary'] as const) {
      expect(pageMeta(route).url).not.toContain('#')
    }
  })

  it.each([
    ['search', '/', 'TrialScope - Search clinical trials'],
    ['match', '/match', 'Check trial eligibility - TrialScope'],
    ['about', '/about', 'How TrialScope works - TrialScope'],
    ['info', '/info', 'Data and statistics - TrialScope'],
    [
      'glossary',
      '/glossary',
      'Glossary of trial and health terms - TrialScope',
    ],
  ] as const)('applies the %s route title, description and canonical', (route, path, title) => {
    applyPageMeta(route)

    expect(document.title).toBe(title)
    expect(
      document.querySelector('meta[name="description"]')?.getAttribute('content'),
    ).toBe(ROUTE_META[route].description)
    expect(
      document.querySelector('link[rel="canonical"]')?.getAttribute('href'),
    ).toBe(`https://trialscope.noblechicken.me${path}`)
    expect(
      document.querySelector('meta[property="og:title"]')?.getAttribute('content'),
    ).toBe(title)
    expect(
      document
        .querySelector('meta[property="og:description"]')
        ?.getAttribute('content'),
    ).toBe(ROUTE_META[route].description)
    expect(
      document.querySelector('meta[name="twitter:title"]')?.getAttribute('content'),
    ).toBe(title)
  })

  it('reuses existing head tags instead of duplicating them', () => {
    document.head.innerHTML = [
      '<meta name="description" content="old" />',
      '<meta property="og:title" content="old" />',
      '<link rel="canonical" href="https://example.com/" />',
    ].join('')

    applyPageMeta('match')

    expect(
      document.head.querySelectorAll('meta[name="description"]'),
    ).toHaveLength(1)
    expect(document.head.querySelectorAll('meta[property="og:title"]')).toHaveLength(
      1,
    )
    expect(document.head.querySelectorAll('link[rel="canonical"]')).toHaveLength(1)
  })
})
