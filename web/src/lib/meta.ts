/**
 * Per-route document metadata (title, description, canonical and social
 * tags). The static tags in `index.html` describe the site; this module
 * re-points them at the current route so a client-side navigation updates
 * the tab title, the shared card and the canonical URL.
 *
 * The canonical and `og:url` values always exclude the fragment: search and
 * match state live behind `#` and must never be indexed or logged.
 */
import { useEffect } from 'react'
import type { Route } from './router'

/** Production origin, used for absolute canonical and Open Graph URLs. */
export const SITE_ORIGIN = 'https://trialscope.noblechicken.me'

/** Static metadata of one route. */
export interface RouteMeta {
  /** Clean path the route is canonically addressable at. */
  path: string
  /** Document title, unique per route. */
  title: string
  /** Meta description, unique per route. */
  description: string
}

/** Title, description and canonical path of every route. */
export const ROUTE_META: Record<Route, RouteMeta> = {
  search: {
    path: '/',
    title: 'TrialScope - Search clinical trials',
    description:
      'Search 9,000 public ClinicalTrials.gov studies and check eligibility criteria against a profile. Free, no sign-up. Educational, not medical advice.',
  },
  match: {
    path: '/match',
    title: 'Check trial eligibility - TrialScope',
    description:
      'Compare a de-identified profile with trial eligibility criteria and see satisfied, violated and unknown criteria. No account required.',
  },
  about: {
    path: '/about',
    title: 'How TrialScope works - TrialScope',
    description:
      'How TrialScope indexes ClinicalTrials.gov, ranks studies with BM25, and parses eligibility criteria. An independent educational project.',
  },
  glossary: {
    path: '/glossary',
    title: 'Glossary of trial and health terms - TrialScope',
    description:
      'Cited definitions of common trial and health terms from NCI and MedlinePlus. General reference, not medical advice.',
  },
}

/** Absolute URL of a site path. */
export function absoluteUrl(path: string): string {
  return `${SITE_ORIGIN}${path}`
}

/** Metadata of a route, with its absolute canonical URL. */
export function pageMeta(route: Route): RouteMeta & { url: string } {
  const meta = ROUTE_META[route]
  return { ...meta, url: absoluteUrl(meta.path) }
}

/** Finds (or creates) a `<meta>` tag keyed by `name` or `property`. */
function metaTag(
  doc: Document,
  attribute: 'name' | 'property',
  key: string,
): HTMLMetaElement {
  const existing = doc.head.querySelector<HTMLMetaElement>(
    `meta[${attribute}="${key}"]`,
  )
  if (existing !== null) return existing
  const meta = doc.createElement('meta')
  meta.setAttribute(attribute, key)
  doc.head.append(meta)
  return meta
}

/** Finds (or creates) the canonical link element. */
function canonicalLink(doc: Document): HTMLLinkElement {
  const existing = doc.head.querySelector<HTMLLinkElement>(
    'link[rel="canonical"]',
  )
  if (existing !== null) return existing
  const link = doc.createElement('link')
  link.rel = 'canonical'
  doc.head.append(link)
  return link
}

/**
 * Applies the route's metadata to a document.
 *
 * Tags are reused when present and created when missing, so the static
 * `index.html` head stays the source of the site-wide values and this
 * function only changes what the route changes.
 */
export function applyPageMeta(route: Route, doc: Document = document): void {
  const meta = pageMeta(route)

  doc.title = meta.title

  metaTag(doc, 'name', 'description').setAttribute('content', meta.description)
  canonicalLink(doc).setAttribute('href', meta.url)

  metaTag(doc, 'property', 'og:title').setAttribute('content', meta.title)
  metaTag(doc, 'property', 'og:description').setAttribute(
    'content',
    meta.description,
  )
  metaTag(doc, 'property', 'og:url').setAttribute('content', meta.url)

  metaTag(doc, 'name', 'twitter:title').setAttribute('content', meta.title)
  metaTag(doc, 'name', 'twitter:description').setAttribute(
    'content',
    meta.description,
  )
}

/** Applies route metadata after every route change. */
export function usePageMeta(route: Route): void {
  useEffect(() => {
    applyPageMeta(route)
  }, [route])
}
