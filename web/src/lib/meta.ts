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
import { NAVIGATE_EVENT } from './router'
import type { Route } from './router'
import staticRoutes from './staticRoutes.json'
import { INDEX_DOCUMENTS_LABEL } from './siteFacts'

/** Production origin, used for absolute canonical and Open Graph URLs. */
export const SITE_ORIGIN = 'https://trialscope.noblechicken.me'

/**
 * Paths the app serves a page for. `/search` is an alias of `/` kept for
 * legacy links; every page in `staticRoutes.json` is a known path by
 * construction, so adding a route there cannot leave it out of the hydration
 * decision. Everything else is a 404.
 */
export const KNOWN_PATHS: readonly string[] = [
  '/',
  '/search',
  ...Object.values(staticRoutes).map((route) => route.path),
]

/** Path without trailing slashes, so `/about/` and `/about` compare equal. */
export function normalisePath(pathname: string): string {
  const path = pathname.split(/[?#]/)[0].replace(/\/+$/, '')
  return path === '' ? '/' : path
}

/** True when the path names a page the app renders. */
export function isKnownPath(pathname: string): boolean {
  return KNOWN_PATHS.includes(normalisePath(pathname))
}

/** Static metadata of one route. */
export interface RouteMeta {
  /** Clean path the route is canonically addressable at. */
  path: string
  /** Document title, unique per route. */
  title: string
  /** Meta description, unique per route. */
  description: string
}

/**
 * Title, description and canonical path of every route.
 *
 * The title of `/` is the same 57-character string the static `index.html`
 * ships, so the tab does not rename itself once React mounts. Every other
 * route reads `staticRoutes.json`, which `scripts/prerender.mjs` also uses to
 * write the route's own shell: one source, so the head a crawler gets and the
 * head a browser ends up with cannot drift.
 */
export const ROUTE_META: Record<Route, RouteMeta> = {
  search: {
    path: '/',
    title: 'TrialScope - Search clinical trials and check eligibility',
    description:
      `Search ${INDEX_DOCUMENTS_LABEL} public ClinicalTrials.gov studies and check eligibility criteria against a profile. Free, no sign-up. Educational, not medical advice.`,
  },
  match: staticRoutes.match,
  about: staticRoutes.about,
  info: staticRoutes.info,
  glossary: staticRoutes.glossary,
}

/**
 * Metadata of a path the app does not serve.
 *
 * The hosting answers every path with the app shell and a 200, so this head is
 * the only 404 signal a crawler gets: a distinct title, and `noindex` set by
 * `applyPageMeta`. The canonical is the requested URL rather than `/`, so an
 * unknown path is never consolidated into the home page.
 */
export const NOT_FOUND_META: RouteMeta = {
  path: '/',
  title: 'Page not found - TrialScope',
  description:
    'There is no page at this address. Search the ClinicalTrials.gov index from the TrialScope home page.',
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
 *
 * Pass `pathname` when the document may be an address the app does not serve
 * (the hosting answers 200 for every path): the head then describes a
 * not-found page and asks not to be indexed. Omit it for a known route, which
 * is what the tests and the static shells do.
 */
export function applyPageMeta(
  route: Route,
  doc: Document = document,
  pathname?: string,
): void {
  const found = pathname === undefined || isKnownPath(pathname)
  const meta = found
    ? pageMeta(route)
    : { ...NOT_FOUND_META, url: absoluteUrl(normalisePath(pathname ?? '/')) }

  doc.title = meta.title

  metaTag(doc, 'name', 'description').setAttribute('content', meta.description)
  canonicalLink(doc).setAttribute('href', meta.url)
  metaTag(doc, 'name', 'robots').setAttribute(
    'content',
    found ? 'index,follow' : 'noindex,follow',
  )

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

/**
 * Applies the current document's metadata, now and after every in-app
 * navigation or history move.
 *
 * A route change re-renders React and re-runs this effect anyway; the
 * listeners exist for the case where the path changes but the route does not -
 * an unknown path back to `/` stays on the search route, and the not-found
 * head must still be replaced.
 */
export function usePageMeta(route: Route): void {
  useEffect(() => {
    function apply() {
      applyPageMeta(route, document, window.location.pathname)
    }
    apply()
    window.addEventListener('popstate', apply)
    window.addEventListener(NAVIGATE_EVENT, apply)
    return () => {
      window.removeEventListener('popstate', apply)
      window.removeEventListener(NAVIGATE_EVENT, apply)
    }
  }, [route])
}
