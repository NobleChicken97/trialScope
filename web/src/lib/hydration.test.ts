import { describe, expect, it } from 'vitest'
import { shouldHydrate } from './hydration'
import type { ShellState } from './hydration'

/**
 * A visit with a prerendered shell at a known path.
 *
 * The shell is rendered in a fixed, state-free environment and the pages use
 * hydration-safe snapshots for the palette, fragment state, filter rail and
 * result view, so those values no longer enter this decision. The light,
 * fragment-state and compact-layout visits are covered end to end in
 * `entry-server.test.tsx`.
 */
const SHELL_VISIT: ShellState = {
  hasMarkup: true,
  pathname: '/',
}

describe('shouldHydrate', () => {
  it('adopts a prerendered shell on every known path', () => {
    expect(shouldHydrate(SHELL_VISIT)).toBe(true)
    expect(shouldHydrate({ ...SHELL_VISIT, pathname: '/search' })).toBe(true)
    expect(shouldHydrate({ ...SHELL_VISIT, pathname: '/match' })).toBe(true)
    expect(shouldHydrate({ ...SHELL_VISIT, pathname: '/about' })).toBe(true)
    expect(shouldHydrate({ ...SHELL_VISIT, pathname: '/info' })).toBe(true)
    expect(shouldHydrate({ ...SHELL_VISIT, pathname: '/glossary' })).toBe(true)
    // Directory routes are served with a trailing slash too.
    expect(shouldHydrate({ ...SHELL_VISIT, pathname: '/about/' })).toBe(true)
  })

  it('renders fresh when there is no prerendered markup', () => {
    // The dev server and a build without the prerender step both ship an
    // empty container; hydrating it would blank the page.
    expect(shouldHydrate({ ...SHELL_VISIT, hasMarkup: false })).toBe(false)
  })

  it('renders fresh on a path the app does not serve', () => {
    // The 404 shell is one file for every unknown URL, so it names no path;
    // the app names the one that was typed.
    expect(shouldHydrate({ ...SHELL_VISIT, pathname: '/nope' })).toBe(false)
    expect(shouldHydrate({ ...SHELL_VISIT, pathname: '/match/extra' })).toBe(
      false,
    )
  })
})
