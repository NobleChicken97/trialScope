import { readFileSync } from 'node:fs'
import { dirname, join } from 'node:path'
import { fileURLToPath } from 'node:url'
import { describe, expect, it } from 'vitest'

/**
 * Contracts for the static SEO head in `index.html`.
 *
 * The runtime meta tags are covered in `meta.test.ts`; this file guards the
 * document a crawler receives before React runs: title and description,
 * canonical, icon set, social card and valid JSON-LD.
 */

const here = dirname(fileURLToPath(import.meta.url))
const html = readFileSync(join(here, '../../index.html'), 'utf8')

const DESCRIPTION =
  'Search 9,000 public ClinicalTrials.gov studies and check eligibility criteria against a profile. Free, no sign-up. Educational, not medical advice.'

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
})
