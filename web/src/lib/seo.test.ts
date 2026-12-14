import { readFileSync } from 'node:fs'
import { dirname, join } from 'node:path'
import { fileURLToPath } from 'node:url'
import { describe, expect, it } from 'vitest'
import { ROUTE_META } from './meta'
import { INDEX_DOCUMENTS_LABEL } from './siteFacts'

/**
 * Contracts for the static SEO head in `index.html`.
 *
 * The runtime meta tags are covered in `meta.test.ts`; this file guards the
 * document a crawler receives before React runs: title and description,
 * canonical, icon set, social card and valid JSON-LD.
 */

const here = dirname(fileURLToPath(import.meta.url))
// The source document carries the %INDEX_DOCUMENTS% token; the build replaces
// it. Resolve it here so these assertions check what a crawler actually gets.
const html = readFileSync(join(here, '../../index.html'), 'utf8').replace(
  /%INDEX_DOCUMENTS%/g,
  INDEX_DOCUMENTS_LABEL,
)
const sitemap = readFileSync(join(here, '../../public/sitemap.xml'), 'utf8')
const robots = readFileSync(join(here, '../../public/robots.txt'), 'utf8')

const DESCRIPTION = `Search ${INDEX_DOCUMENTS_LABEL} public ClinicalTrials.gov studies and check eligibility criteria against a profile. Free, no sign-up. Educational, not medical advice.`

/** Route paths the app serves and the sitemap has to list. */
const INDEXABLE = [
  '/',
  '/match',
  '/about',
  '/info',
  '/glossary',
]

function jsonLd(): {
  '@context': string
  '@graph': Array<Record<string, unknown>>
} {
  const match = html.match(
    /<script type="application\/ld\+json">([\s\S]*?)<\/script>/,
  )
  expect(match, 'missing JSON-LD').not.toBeNull()
  return JSON.parse(match?.[1] ?? '')
}

describe('static SEO head', () => {
  it('ships the 57-character title and the exact description', () => {
    const title = html.match(/<title>([^<]+)<\/title>/)?.[1] ?? ''
    expect(title).toBe('TrialScope - Search clinical trials and check eligibility')
    expect(title).toHaveLength(57)
    expect(html).toContain(`content="${DESCRIPTION}"`)
  })

  it('declares canonical, robots and the production social URLs', () => {
    expect(html).toContain(
      '<link rel="canonical" href="https://trialscope.noblechicken.me/"',
    )
    expect(html).toContain('<meta name="robots" content="index,follow"')
    expect(html).toContain('property="og:type" content="website"')
    expect(html).toContain('property="og:site_name" content="TrialScope"')
    expect(html).toContain(
      'property="og:url" content="https://trialscope.noblechicken.me/"',
    )
    expect(html).toMatch(
      /property="og:image"\s+content="https:\/\/trialscope\.noblechicken\.me\/og-image\.png"/,
    )
    expect(html).toContain('property="og:image:width" content="1200"')
    expect(html).toContain('property="og:image:height" content="630"')
    expect(html).toContain('property="og:locale" content="en_US"')
    expect(html).toContain('name="twitter:card" content="summary_large_image"')
  })

  it('references the generated icon set and the manifest', () => {
    for (const href of [
      '/favicon.ico',
      '/favicon.svg',
      '/favicon-32.png',
      '/favicon-16.png',
      '/apple-touch-icon.png',
      '/safari-pinned-tab.svg',
      '/site.webmanifest',
    ]) {
      expect(html).toContain(`href="${href}"`)
    }
    expect(html).toContain('color="#ff2d78"')
  })

  it('ships both OS theme colours and keeps the app shell out of noscript', () => {
    expect(html).toContain('content="#0a0a0c"')
    expect(html).toContain('content="#f4f1e9"')
    expect(html).toMatch(
      /<noscript>[\s\S]*https:\/\/clinicaltrials\.gov\/[\s\S]*<\/noscript>/,
    )
    // The root the app mounts into is outside <noscript>.
    expect(html.indexOf('<div id="root"></div>')).toBeGreaterThan(
      html.indexOf('</noscript>'),
    )
  })

  it('emits a valid WebSite + SoftwareApplication graph with no invented claims', () => {
    const data = jsonLd()
    expect(data['@context']).toBe('https://schema.org')

    const types = data['@graph'].map((node) => node['@type'])
    expect(types).toContain('WebSite')
    expect(types).toContain('SoftwareApplication')

    const website = data['@graph'].find((node) => node['@type'] === 'WebSite')
    expect(website).toMatchObject({
      name: 'TrialScope',
      url: 'https://trialscope.noblechicken.me/',
      inLanguage: 'en',
      description: DESCRIPTION,
    })

    const app = data['@graph'].find(
      (node) => node['@type'] === 'SoftwareApplication',
    )
    expect(app).toMatchObject({
      name: 'TrialScope',
      url: 'https://trialscope.noblechicken.me/',
      applicationCategory: 'HealthApplication',
      operatingSystem: 'Web',
      isAccessibleForFree: true,
      offers: { '@type': 'Offer', price: 0, priceCurrency: 'USD' },
      description: DESCRIPTION,
    })

    // No rating, author or publisher is claimed.
    expect(html).not.toContain('aggregateRating')
    expect(html).not.toContain('"publisher"')
    expect(html).not.toContain('"author"')
  })

  it('keeps <title>, og:title and twitter:title on the same string', () => {
    const title = html.match(/<title>([^<]+)<\/title>/)?.[1]
    expect(title).toBe(ROUTE_META.search.title)
    expect(html).toContain(`property="og:title" content="${title}"`)
    expect(html).toContain(`name="twitter:title" content="${title}"`)
  })
})

describe('sitemap.xml', () => {
  const locs = [...sitemap.matchAll(/<loc>([^<]+)<\/loc>/g)].map(
    (match) => match[1],
  )
  const lastmods = [...sitemap.matchAll(/<lastmod>([^<]+)<\/lastmod>/g)].map(
    (match) => match[1],
  )

  it('is well-formed and names every indexable route once', () => {
    expect(sitemap.trimStart().startsWith('<?xml version="1.0" encoding="UTF-8"?>')).toBe(
      true,
    )
    expect(sitemap.match(/<urlset/g)).toHaveLength(1)
    expect((sitemap.match(/<url>/g) ?? []).length).toBe(
      (sitemap.match(/<\/url>/g) ?? []).length,
    )

    expect(locs).toHaveLength(INDEXABLE.length)
    expect(new Set(locs).size).toBe(locs.length)
    for (const path of INDEXABLE) {
      expect(locs).toContain(`https://trialscope.noblechicken.me${path}`)
    }
  })

  it('leaves out the /search alias, which canonicalises to /', () => {
    expect(sitemap).not.toContain('/search')
    expect(ROUTE_META.search.path).toBe('/')
  })

  it('gives every URL an absolute production URL and a real lastmod', () => {
    for (const loc of locs) {
      const url = new URL(loc)
      expect(url.protocol).toBe('https:')
      expect(url.host).toBe('trialscope.noblechicken.me')
      expect(url.hash).toBe('')
    }
    expect(lastmods).toHaveLength(locs.length)
    for (const value of lastmods) {
      expect(value).toMatch(/^\d{4}-\d{2}-\d{2}$/)
      const date = Date.parse(`${value}T00:00:00Z`)
      expect(Number.isNaN(date)).toBe(false)
      // Published routes change after the snapshot; a stale date is a bug.
      expect(date).toBeGreaterThanOrEqual(Date.parse('2026-12-01T00:00:00Z'))
    }
  })
})

describe('robots.txt', () => {
  it('points at the absolute sitemap and allows the interface', () => {
    expect(robots).toContain(
      'Sitemap: https://trialscope.noblechicken.me/sitemap.xml',
    )
    expect(robots).toMatch(/^User-agent: \*$/m)
    expect(robots).toMatch(/^Allow: \/$/m)
  })

  it('disallows exactly the JSON API and no route or asset', () => {
    const disallowed = [...robots.matchAll(/^Disallow:\s*(\S*)/gm)].map(
      (match) => match[1],
    )
    expect(disallowed).toEqual(['/api/'])
    for (const path of [...INDEXABLE, '/assets/', '/favicon.ico', '/og-image.png']) {
      expect(disallowed).not.toContain(path)
    }
  })
})
