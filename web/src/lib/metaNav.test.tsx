import { render } from '@testing-library/react'
import { describe, expect, it } from 'vitest'
import { usePageMeta } from './meta'
import { navigate } from './router'

/**
 * The head has to follow the address, not only the route.
 *
 * `useRoute` maps every unknown path to the search route, so moving from
 * `/nope` back to `/` changes the pathname but not the route: without these
 * listeners the not-found title and `noindex` would stay on the home page.
 */

function Head({ route }: { route: 'search' }) {
  usePageMeta(route)
  return null
}

describe('usePageMeta', () => {
  it('applies the not-found head to an unknown path and clears it on /', () => {
    window.history.replaceState(null, '', '/nope')
    render(<Head route="search" />)

    expect(document.title).toBe('Page not found - TrialScope')
    expect(
      document.querySelector('meta[name="robots"]')?.getAttribute('content'),
    ).toBe('noindex,follow')

    navigate('/')

    expect(window.location.pathname).toBe('/')
    expect(document.title).toBe(
      'TrialScope - Search clinical trials and check eligibility',
    )
    expect(
      document.querySelector('meta[name="robots"]')?.getAttribute('content'),
    ).toBe('index,follow')
    expect(
      document.querySelector('link[rel="canonical"]')?.getAttribute('href'),
    ).toBe('https://trialscope.noblechicken.me/')
  })

  it('follows the back button', () => {
    render(<Head route="search" />)
    expect(document.title).toBe(
      'TrialScope - Search clinical trials and check eligibility',
    )

    window.history.replaceState(null, '', '/nope')
    window.dispatchEvent(new Event('popstate'))

    expect(document.title).toBe('Page not found - TrialScope')
  })
})
