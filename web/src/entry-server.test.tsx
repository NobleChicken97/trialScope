import { act } from '@testing-library/react'
import { hydrateRoot } from 'react-dom/client'
import type { Root } from 'react-dom/client'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import App from './App'
import type { AppPages } from './App'
import { AboutPage } from './components/AboutPage'
import { GlossaryPage } from './components/GlossaryPage'
import { InfoPage } from './components/InfoPage'
import { MatchPage } from './components/MatchPage'
import { renderNotFoundPage, renderStaticPage } from './entry-server'

/**
 * The prerendered shells are only worth having if the browser can adopt them.
 *
 * `scripts/prerender.mjs` writes `renderStaticPage(path)` into `#root`, and
 * `src/main.tsx` hydrates that markup. These tests reproduce both steps in
 * jsdom with React's *development* build, which is the only place a hydration
 * mismatch actually reports itself: a text, element or attribute React cannot
 * reconcile logs a warning, and any of those would ship as a silently patched
 * page. `shouldHydrate` decides the visits that skip hydration; the ones below
 * are exactly the visits that do not.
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
function stubMatchMedia(): void {
  vi.stubGlobal('matchMedia', (query: string) => ({
    matches: false,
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
function stubPendingFetch(): void {
  vi.stubGlobal(
    'fetch',
    () => new Promise<Response>(() => {}),
  )
}

/**
 * The markup the shell ships, rendered in the same fixed environment the
 * build uses. `renderStaticPage` installs its own stand-in `window`, so the
 * jsdom window is put back before the test touches the document.
 */
function shellMarkup(path: string): string {
  const browserWindow = Object.getOwnPropertyDescriptor(globalThis, 'window')
  try {
    return renderStaticPage(path)
  } finally {
    if (browserWindow !== undefined) {
      Object.defineProperty(globalThis, 'window', browserWindow)
    }
  }
}

describe('prerendered shells', () => {
  let root: Root | null = null

  beforeEach(() => {
    stubMatchMedia()
    stubPendingFetch()
  })

  afterEach(() => {
    vi.unstubAllGlobals()
  })

  it.each(HYDRATED)(
    'hydrates the %s shell without a mismatch',
    async (path, heading) => {
      window.history.replaceState(null, '', path)
      // The page state a reload of this URL starts from: dark, no fragment.
      const container = document.createElement('div')
      container.innerHTML = shellMarkup(path)
      document.body.append(container)
      const shellNode = container.firstElementChild

      const errors = vi.spyOn(console, 'error').mockImplementation(() => {})

      await act(async () => {
        root = hydrateRoot(
          container,
          <App pages={PAGES} />,
        )
      })

      // The markup was adopted, not replaced: hydration keeps the nodes the
      // browser parsed, a client render would have thrown them away.
      expect(container.firstElementChild).toBe(shellNode)
      expect(
        container.querySelector('h1')?.textContent?.trim(),
      ).toBe(heading)
      expect(errors).not.toHaveBeenCalled()

      await act(async () => {
        root?.unmount()
        root = null
      })
      container.remove()
    },
  )

  it('renders a not-found shell for a path the app does not serve', () => {
    const markup = renderNotFoundPage()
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
