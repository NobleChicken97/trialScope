/**
 * Whether the client may adopt a prerendered shell, or must render fresh.
 *
 * `scripts/prerender.mjs` writes real markup into `#root` for every route, so
 * the browser paints before the bundle runs. `src/main.tsx` then has two ways
 * to start React: `hydrateRoot` reuses that markup, `createRoot` replaces it.
 * Hydration is only safe when the markup *is* what the first client render
 * would produce, and the shell was rendered in a fixed, state-free
 * environment: dark theme, no fragment state, collapsed filter rail, default
 * result view, a known path.
 *
 * Any visit where the browser resolves one of those differently is listed
 * here, and gets a fresh render instead. That is not a fallback for a bug: a
 * shared `/search#q=diabetes` link, a light-preference OS or the saved compact
 * layout genuinely describes a different tree, and patching the shell's tree
 * into it would either log a hydration error or leave the DOM half-updated.
 * The static markup still paints in every one of those cases - only the way
 * React takes over changes.
 */
import { isKnownPath } from './meta'
import { parseRoute } from './router'
import type { Route } from './router'
import {
  hashParams,
  matchStateFromParams,
  matchStateToParams,
  searchStateFromParams,
  searchStateToParams,
} from './urlstate'

/** The browser state the decision depends on, read by `main.tsx`. */
export interface ShellState {
  /** True when `#root` already holds prerendered children. */
  hasMarkup: boolean
  /** `window.location.pathname`. */
  pathname: string
  /** `window.location.hash`, including the leading `#`. */
  hash: string
  /** Resolved palette (`document.documentElement.dataset.theme`). */
  theme: string | undefined
  /** Saved result layout (`localStorage`), or `null` when none is saved. */
  storedResultView: string | null
}

/**
 * True when the fragment carries page state for the route it addresses.
 *
 * Search and match state lives in the fragment (`#q=...`, `#p=...`), and the
 * pages seed their form state from it during the first render, so a shell
 * written with empty state cannot match. A plain anchor (`#glossary-letter-a`)
 * and a legacy route hash (`#/match`) carry no state and hydrate normally.
 */
export function hashCarriesPageState(pathname: string, hash: string): boolean {
  const route: Route = parseRoute(pathname, hash)
  const params = hashParams(hash)
  if (route === 'search') {
    return searchStateToParams(searchStateFromParams(params)).toString() !== ''
  }
  if (route === 'match') {
    return matchStateToParams(matchStateFromParams(params)).toString() !== ''
  }
  return false
}

/**
 * True when the client should hydrate `#root` rather than render into it.
 *
 * Each rejected case is a value the static render could not know:
 *
 * - no markup: the dev server, or a shell built without the prerender step.
 * - an unknown path: `/404` shell names the path generically because it is
 *   served for every unknown URL, while the app names the one that was typed.
 * - a light palette: the header toggle is labelled with the theme it switches
 *   to, which the dark-rendered shell gets wrong in a light-preference visit.
 * - fragment state: search and match forms are seeded from the fragment.
 * - the compact result layout: the view toggle's pressed state would disagree.
 */
export function shouldHydrate(state: ShellState): boolean {
  if (!state.hasMarkup) return false
  if (!isKnownPath(state.pathname)) return false
  if (state.theme !== 'dark') return false
  if (hashCarriesPageState(state.pathname, state.hash)) return false
  if (state.storedResultView === 'compact') return false
  return true
}
