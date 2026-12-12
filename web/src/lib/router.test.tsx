import { act, render, screen, waitFor } from '@testing-library/react'
import { beforeEach, describe, expect, it } from 'vitest'
import { navigate, useRoute } from './router'

function RouteProbe() {
  return <p data-testid="route">{useRoute()}</p>
}

beforeEach(() => {
  window.history.replaceState(null, '', '/')
})

describe('useRoute history integration', () => {
  it('follows in-app navigation and back/forward', async () => {
    render(<RouteProbe />)
    expect(screen.getByTestId('route')).toHaveTextContent('search')
    expect(window.location.pathname).toBe('/')

    act(() => navigate('/match'))
    await waitFor(() =>
      expect(screen.getByTestId('route')).toHaveTextContent('match'),
    )
    expect(window.location.pathname).toBe('/match')

    act(() => navigate('/about'))
    await waitFor(() =>
      expect(screen.getByTestId('route')).toHaveTextContent('about'),
    )

    window.history.back()
    await waitFor(() =>
      expect(screen.getByTestId('route')).toHaveTextContent('match'),
    )

    window.history.forward()
    await waitFor(() =>
      expect(screen.getByTestId('route')).toHaveTextContent('about'),
    )
  })

  it('migrates a legacy hash route to the clean URL in place', async () => {
    window.history.replaceState(null, '', '/#/match?p=%7B%22a%22%3A45%7D')
    render(<RouteProbe />)

    expect(screen.getByTestId('route')).toHaveTextContent('match')
    await waitFor(() => expect(window.location.pathname).toBe('/match'))
    // The state survives the migration, now behind a clean fragment.
    expect(window.location.hash).toBe('#p=%7B%22a%22%3A45%7D')
  })

  it('does not remount or change route when the fragment only carries state', async () => {
    window.history.replaceState(null, '', '/match')
    render(<RouteProbe />)
    expect(screen.getByTestId('route')).toHaveTextContent('match')

    window.history.replaceState(null, '', '/match#p=%7B%22a%22%3A45%7D')
    act(() => {
      window.dispatchEvent(new HashChangeEvent('hashchange'))
    })

    expect(screen.getByTestId('route')).toHaveTextContent('match')
    expect(window.location.pathname).toBe('/match')
    expect(window.location.hash).toBe('#p=%7B%22a%22%3A45%7D')
  })
})
