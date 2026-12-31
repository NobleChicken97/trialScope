import { act, within } from '@testing-library/react'
import { StrictMode } from 'react'
import { createRoot, hydrateRoot } from 'react-dom/client'
import type { Root } from 'react-dom/client'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import App from './App'
import type { AppPages } from './App'
import { AboutPage } from './components/AboutPage'
import { GlossaryPage } from './components/GlossaryPage'
import { InfoPage } from './components/InfoPage'
import { MatchPage } from './components/MatchPage'
import { renderNotFoundPage, renderStaticPage } from './entry-server'
import { shouldHydrate } from './lib/hydration'
import { THEME_STORAGE_KEY } from './lib/theme'
import { jsonResponse, searchResponse } from './test/helpers'

/**
 * The prerendered shells are only worth having if the browser can adopt them.
 *
 * `scripts/prerender.mjs` writes `renderStaticPage(path)` into `#root`, and
 * `src/main.tsx` hydrates that markup. These tests reproduce both steps in
 * jsdom with React's *development* build, which is the only place a hydration
 * mismatch actually reports itself: a text, element or attribute React cannot
 * reconcile logs a warning, and any of those would ship as a silently patched
 * page. The shells are rendered dark, empty and phone-width; every other visit
 * adopts the shell through the hydration-safe snapshots and switches to the
 * browser state after hydration, with no mismatch. The not-found shell is the
 * one route that still renders fresh.
 */

/** Every page resolved, as `entry-server.tsx` and `main.tsx` pass them. */
const PAGES: AppPages = { MatchPage, AboutPage, InfoPage, GlossaryPage }

/** Paths a browser can hydrate, with the heading its page must show. */
const HYDRATED: ReadonlyArray<readonly [string, string]> = [
  ['/', 'Search clinical trials'],
  ['/match', 'Match a profile to trials'],
  ['/about', 'About TrialScope'],
  ['/info', 'Data and statistics'],
  ['/glossary', 'Glossary of trial and health terms'],
]

/** No media query matches: dark palette, phone-width filter rail. */
function stubMatchMedia(
  matches: (query: string) => boolean = () => false,
): void {
  vi.stubGlobal('matchMedia', (query: string) => ({
    matches: matches(query),
    media: query,
    onchange: null,
    addListener() {},
    removeListener() {},
    addEventListener() {},
    removeEventListener() {},
    dispatchEvent: () => false,
  }))
}

/** A request that never settles: no page may finish a fetch mid-test. */
function stubPendingFetch() {
  const fetchMock = vi.fn<
    (input: RequestInfo | URL, init?: RequestInit) => Promise<Response>
  >(() => new Promise<Response>(() => {}))
  vi.stubGlobal('fetch', fetchMock)
  return fetchMock
}

/**
 * Renders shell markup in the fixed environment the build uses.
 * `renderStaticPage` installs its own stand-in `window`, so the jsdom window
 * is put back before the test touches the document.
 */
function withJsdomWindow<T>(render: () => T): T {
  const browserWindow = Object.getOwnPropertyDescriptor(globalThis, 'window')
  try {
    return render()
  } finally {
    if (browserWindow !== undefined) {
      Object.defineProperty(globalThis, 'window', browserWindow)
    }
  }
}

function shellMarkup(path: string): string {
  return withJsdomWindow(() => renderStaticPage(path))
}

function notFoundMarkup(): string {
  return withJsdomWindow(() => renderNotFoundPage())
}

let root: Root | null = null
let container: HTMLDivElement | null = null

/** Puts a real shell into the document and returns its nodes. */
function placeShell(path: string): {
  container: HTMLDivElement
  shellNode: Element | null
} {
  const element = document.createElement('div')
  element.innerHTML = shellMarkup(path)
  document.body.append(element)
  container = element
  return { container: element, shellNode: element.firstElementChild }
}

async function hydrateShell(element: HTMLDivElement): Promise<void> {
  // `main.tsx` boots the app inside StrictMode; hydrate the same way so the
  // development double-render is covered too.
  await act(async () => {
    root = hydrateRoot(
      element,
      <StrictMode>
        <App pages={PAGES} />
      </StrictMode>,
    )
  })
}

describe('prerendered shells', () => {
  beforeEach(() => {
    stubMatchMedia()
    stubPendingFetch()
  })

  afterEach(async () => {
    await act(async () => {
      root?.unmount()
      root = null
    })
    container?.remove()
    container = null
    window.localStorage.clear()
    delete document.documentElement.dataset.theme
    document.documentElement.style.colorScheme = ''
    document.head
      .querySelectorAll('meta[name="theme-color"]')
      .forEach((meta) => meta.remove())
    vi.restoreAllMocks()
    vi.unstubAllGlobals()
  })

  it.each(HYDRATED)(
    'hydrates the %s shell without a mismatch',
    async (path, heading) => {
      window.history.replaceState(null, '', path)
      // The page state a reload of this URL starts from: dark, no fragment.
      const { container: element, shellNode } = placeShell(path)
      const errors = vi.spyOn(console, 'error').mockImplementation(() => {})

      await hydrateShell(element)

      // The markup was adopted, not replaced: hydration keeps the nodes the
      // browser parsed, a client render would have thrown them away.
      expect(element.firstElementChild).toBe(shellNode)
      expect(element.querySelector('h1')?.textContent?.trim()).toBe(heading)
      expect(errors).not.toHaveBeenCalled()
    },
  )

  it.each(HYDRATED)(
    'hydrates the %s shell on a light-palette visit and shows the light toggle',
    async (path, heading) => {
      window.localStorage.setItem(THEME_STORAGE_KEY, 'light')
      // public/theme.js resolves the palette before first paint.
      document.documentElement.dataset.theme = 'light'
      window.history.replaceState(null, '', path)
      const { container: element, shellNode } = placeShell(path)

      const recorded: string[] = []
      const observer = new MutationObserver((records) => {
        for (const record of records) {
          if (record.attributeName === 'data-theme') {
            recorded.push(document.documentElement.dataset.theme ?? '')
          }
        }
      })
      observer.observe(document.documentElement, {
        attributes: true,
        attributeFilter: ['data-theme'],
      })
      const errors = vi.spyOn(console, 'error').mockImplementation(() => {})

      await hydrateShell(element)
      await Promise.resolve()
      observer.disconnect()

      expect(element.firstElementChild).toBe(shellNode)
      expect(element.querySelector('h1')?.textContent?.trim()).toBe(heading)
      // The dark shell was adopted, then the live palette took over; the
      // document never flipped to dark in between (no flash).
      expect(document.documentElement.dataset.theme).toBe('light')
      expect(recorded).not.toContain('dark')
      const toggle = within(element).getByRole('button', {
        name: /switch to dark theme/i,
      })
      expect(toggle).toHaveTextContent('Dark')
      expect(errors).not.toHaveBeenCalled()
    },
  )

  it('hydrates /search#q=diabetes and runs the query after hydration', async () => {
    const fetchMock = stubPendingFetch()
    window.history.replaceState(null, '', '/search#q=diabetes')
    const { container: element, shellNode } = placeShell('/search')
    const errors = vi.spyOn(console, 'error').mockImplementation(() => {})

    await hydrateShell(element)

    expect(element.firstElementChild).toBe(shellNode)
    // The shell painted its empty search state; the fragment state arrived
    // after hydration without a mismatch.
    expect(
      within(element).getByLabelText('Search clinical trials'),
    ).toHaveValue('diabetes')
    const searchCalls = fetchMock.mock.calls
      .map(([input]) => String(input))
      .filter((url) => url.includes('/api/v1/search'))
    expect(searchCalls.length).toBeGreaterThan(0)
    const last = new URL(searchCalls[searchCalls.length - 1])
    expect(last.searchParams.get('q')).toBe('diabetes')
    expect(errors).not.toHaveBeenCalled()
  })

  it('hydrates /search#q=diabetes&c=… and shows the comparison only after the results land', async () => {
    const first = searchResponse.results[0]
    const twoResults = {
      ...searchResponse,
      results: [
        first,
        { ...first, nct_id: 'NCT02345678', title: 'Second compare trial' },
      ],
    }
    vi.stubGlobal(
      'fetch',
      vi.fn(async () => jsonResponse(twoResults)),
    )
    window.history.replaceState(
      null,
      '',
      '/search#q=diabetes&c=NCT01234567,NCT02345678',
    )
    const { container: element, shellNode } = placeShell('/search')
    // The prerendered shell carries no comparison state: the selection
    // arrives with the fragment after hydration and resolves against the
    // search results, so the shell markup stays byte-identical.
    expect(element.querySelector('.compare-bar')).toBeNull()
    const errors = vi.spyOn(console, 'error').mockImplementation(() => {})

    await hydrateShell(element)

    expect(element.firstElementChild).toBe(shellNode)
    expect(
      await within(element).findByText('Compare (2/3)'),
    ).toBeInTheDocument()
    expect(
      within(element).getByRole('checkbox', { name: 'Compare NCT01234567' }),
    ).toBeChecked()
    expect(errors).not.toHaveBeenCalled()
  })

  it('hydrates /match with a profile fragment and seeds the form', async () => {
    const profile = { a: 45, s: 'female', c: ['diabetes'] }
    window.history.replaceState(
      null,
      '',
      `/match#p=${encodeURIComponent(JSON.stringify(profile))}`,
    )
    const { container: element, shellNode } = placeShell('/match')
    const errors = vi.spyOn(console, 'error').mockImplementation(() => {})

    await hydrateShell(element)

    expect(element.firstElementChild).toBe(shellNode)
    expect(within(element).getByLabelText('Age (years)')).toHaveValue(45)
    expect(within(element).getByLabelText('Sex')).toHaveValue('female')
    expect(within(element).getByLabelText('Conditions')).toHaveValue(
      'diabetes',
    )
    expect(errors).not.toHaveBeenCalled()
  })

  it('hydrates the search shell with the compact result layout saved', async () => {
    window.localStorage.setItem('trialscope-result-view', 'compact')
    window.history.replaceState(null, '', '/')
    const { container: element, shellNode } = placeShell('/')
    const errors = vi.spyOn(console, 'error').mockImplementation(() => {})

    await hydrateShell(element)

    expect(element.firstElementChild).toBe(shellNode)
    expect(within(element).getByRole('button', { name: 'Compact' })).toHaveAttribute(
      'aria-pressed',
      'true',
    )
    expect(within(element).getByRole('button', { name: 'Brief' })).toHaveAttribute(
      'aria-pressed',
      'false',
    )
    expect(errors).not.toHaveBeenCalled()
  })

  it('hydrates the search shell with saved searches on this device', async () => {
    window.localStorage.setItem(
      'trialscope-saved-searches',
      JSON.stringify([
        {
          id: 'seed-1',
          name: 'diabetes',
          params: 'q=diabetes&status=RECRUITING',
          savedAt: Date.UTC(2025, 0, 1),
        },
      ]),
    )
    window.history.replaceState(null, '', '/')
    const { container: element, shellNode } = placeShell('/')
    const errors = vi.spyOn(console, 'error').mockImplementation(() => {})

    await hydrateShell(element)

    // The shell (rendered with the empty server snapshot) is adopted, then
    // the device's saved list replaces the count after hydration.
    expect(element.firstElementChild).toBe(shellNode)
    expect(
      await within(element).findByText(/Saved searches \(1\)/),
    ).toBeInTheDocument()
    const row = element.querySelector('.saved-searches__row')
    expect(row?.textContent).toContain('diabetes')
    expect(row?.textContent).toContain('1 filter')
    expect(row?.textContent).toContain('2025-01-01')
    expect(errors).not.toHaveBeenCalled()
  })

  it('hydrates a desktop-width visit and opens the filter rail after hydration', async () => {
    stubMatchMedia((query) => query === '(min-width: 1024px)')
    window.history.replaceState(null, '', '/')
    const { container: element, shellNode } = placeShell('/')
    const errors = vi.spyOn(console, 'error').mockImplementation(() => {})

    await hydrateShell(element)

    expect(element.firstElementChild).toBe(shellNode)
    const toggle = within(element).getByRole('button', {
      name: /^Filters No filters active$/,
    })
    expect(toggle).toHaveAttribute('aria-expanded', 'true')
    expect(element.querySelector('.filter-rail')).toHaveAttribute(
      'data-open',
      'true',
    )
    expect(errors).not.toHaveBeenCalled()
  })

  it('hydrates a legacy hash route and switches to its clean path', async () => {
    const profile = encodeURIComponent(JSON.stringify({ a: 45 }))
    window.history.replaceState(null, '', `/#/match?p=${profile}`)
    const { container: element, shellNode } = placeShell('/')
    const errors = vi.spyOn(console, 'error').mockImplementation(() => {})

    await hydrateShell(element)

    expect(element.firstElementChild).toBe(shellNode)
    expect(
      await within(element).findByRole('heading', {
        name: 'Match a profile to trials',
      }),
    ).toBeInTheDocument()
    expect(window.location.pathname).toBe('/match')
    expect(window.location.hash).toBe(`#p=${profile}`)
    expect(within(element).getByLabelText('Age (years)')).toHaveValue(45)
    expect(errors).not.toHaveBeenCalled()
  })

  it('renders an unknown path fresh, naming the path that was typed', async () => {
    window.history.replaceState(null, '', '/nope')
    const element = document.createElement('div')
    element.innerHTML = notFoundMarkup()
    document.body.append(element)
    container = element
    const shellNode = element.firstElementChild

    // The generic 404 shell cannot name the typed path, so the client renders
    // fresh instead of hydrating it.
    expect(shouldHydrate({ hasMarkup: true, pathname: '/nope' })).toBe(false)
    expect(element.textContent).toContain('this address')

    const errors = vi.spyOn(console, 'error').mockImplementation(() => {})
    // What main.tsx's renderFresh does for a path that cannot hydrate.
    element.replaceChildren()
    await act(async () => {
      root = createRoot(element)
      root.render(
        <StrictMode>
          <App />
        </StrictMode>,
      )
    })

    expect(element.firstElementChild).not.toBe(shellNode)
    expect(element.querySelector('h1')?.textContent?.trim()).toBe(
      'Page not found',
    )
    expect(element.textContent).toContain('/nope')
    expect(errors).not.toHaveBeenCalled()
  })

  it('renders a not-found shell for a path the app does not serve', () => {
    const markup = notFoundMarkup()
    expect(markup).toContain('Page not found')
    // The shell is served for every unknown URL, so it names none of them;
    // the app replaces the phrase with the path that was typed.
    expect(markup).toContain('this address')
  })

  it('carries the safety statement in the shell of every page', () => {
    for (const [path] of HYDRATED) {
      expect(shellMarkup(path)).toContain(
        'Not a medical device and not medical advice.',
      )
    }
  })
})
