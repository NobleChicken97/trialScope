import { render, screen, within } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { beforeEach, describe, expect, it } from 'vitest'
import App from './App'
import { mockApi } from './test/helpers'

beforeEach(() => {
  window.location.hash = ''
})

describe('App', () => {
  it('shows the safety banner', async () => {
    mockApi()
    render(<App />)

    expect(screen.getByRole('note', { name: 'Safety notice' })).toHaveTextContent(
      'Not a medical device and not medical advice',
    )
    // Let the stats request settle so the test ends without an act() warning.
    expect(await screen.findByText('1,000')).toBeInTheDocument()
  })

  it('submits a search with Enter and announces the result count', async () => {
    const fetchMock = mockApi()
    const user = userEvent.setup()
    render(<App />)

    await user.type(
      screen.getByLabelText('Search clinical trials'),
      'breast cancer{Enter}',
    )

    expect(
      await screen.findByRole('heading', { name: /example therapy/i }),
    ).toBeInTheDocument()

    const count = screen.getByText(/1 result for/)
    expect(count).toHaveTextContent('1 result for “breast cancer” in 7 ms')
    expect(count).toHaveAttribute('aria-live', 'polite')

    const searchCalls = fetchMock.mock.calls
      .map(([input]) => String(input))
      .filter((url) => url.includes('/api/v1/search'))
    expect(searchCalls.length).toBeGreaterThan(0)
    const lastSearch = searchCalls[searchCalls.length - 1]
    expect(lastSearch).toContain('q=breast+cancer')
    expect(lastSearch).toContain('k=10')
  })

  it('opens the trial detail dialog from a result', async () => {
    mockApi()
    const user = userEvent.setup()
    render(<App />)

    await user.type(
      screen.getByLabelText('Search clinical trials'),
      'breast cancer{Enter}',
    )
    await user.click(
      await screen.findByRole('button', { name: 'View trial details' }),
    )

    const dialog = await screen.findByRole('dialog')
    expect(dialog).toHaveAccessibleName(/example therapy/i)
    expect(
      await screen.findByText(/Inclusion Criteria: adults with breast cancer/),
    ).toBeInTheDocument()
  })

  it('navigates between search, match and about', async () => {
    mockApi()
    const user = userEvent.setup()
    render(<App />)

    const nav = screen.getByRole('navigation', { name: 'Main' })

    await user.click(within(nav).getByRole('link', { name: 'Match' }))
    expect(
      await screen.findByRole('heading', { name: /match a profile to trials/i }),
    ).toBeInTheDocument()
    expect(within(nav).getByRole('link', { name: 'Match' })).toHaveAttribute(
      'aria-current',
      'page',
    )

    await user.click(within(nav).getByRole('link', { name: 'About' }))
    expect(
      await screen.findByRole('heading', { name: /about browspriv/i }),
    ).toBeInTheDocument()

    await user.click(within(nav).getByRole('link', { name: 'Search' }))
    expect(
      await screen.findByRole('heading', { name: /find a clinical trial/i }),
    ).toBeInTheDocument()
  })
})
