import { render, screen } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { describe, expect, it, vi } from 'vitest'
import { expectNoA11yViolations } from '../test/a11y'
import { mockApi } from '../test/helpers'
import { SearchPage } from './SearchPage'

describe('SearchPage', () => {
  it('renders the search form and statistics, and passes axe', async () => {
    mockApi()
    const { container } = render(
      <main>
        <SearchPage onOpenTrial={vi.fn()} />
      </main>,
    )

    expect(
      screen.getByRole('heading', { name: /find a clinical trial/i }),
    ).toBeInTheDocument()
    // Let the statistics request settle before scanning the rendered tree.
    expect(await screen.findByText('1,000')).toBeInTheDocument()

    await expectNoA11yViolations(container)
  })

  it('keeps a logical tab order and submits the query with Enter', async () => {
    mockApi()
    const user = userEvent.setup()
    render(
      <main>
        <SearchPage onOpenTrial={vi.fn()} />
      </main>,
    )
    await screen.findByText('1,000')

    // First tab stop: the search input. The disabled filters are skipped.
    await user.tab()
    const input = screen.getByLabelText('Search clinical trials')
    expect(input).toHaveFocus()

    // One character is below the debounce threshold, so the submit button is
    // enabled but no background search can race the assertions below.
    await user.type(input, 'b')
    await user.tab()
    const submit = screen.getByRole('button', { name: 'Search' })
    expect(submit).toHaveFocus()

    // Enter on the button submits the form and renders the result.
    await user.keyboard('{Enter}')
    expect(
      await screen.findByRole('heading', { name: /example therapy/i }),
    ).toBeInTheDocument()
  })
})
