import { render, screen, waitFor } from '@testing-library/react'
import { describe, expect, it } from 'vitest'
import { useRoute } from './router'

function RouteProbe() {
  return <p data-testid="route">{useRoute()}</p>
}

describe('useRoute history integration', () => {
  it('follows back and forward navigation through the hash', async () => {
    window.location.hash = '#/search'
    render(<RouteProbe />)
    expect(screen.getByTestId('route')).toHaveTextContent('search')

    window.location.hash = '#/match'
    await waitFor(() =>
      expect(screen.getByTestId('route')).toHaveTextContent('match'),
    )

    window.history.back()
    await waitFor(() =>
      expect(screen.getByTestId('route')).toHaveTextContent('search'),
    )

    window.history.forward()
    await waitFor(() =>
      expect(screen.getByTestId('route')).toHaveTextContent('match'),
    )
  })
})
