import { render, screen, within } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { describe, expect, it, vi } from 'vitest'
import type { SearchResult } from '../api'
import { expectNoA11yViolations } from '../test/a11y'
import { searchResponse } from '../test/helpers'
import { CompactResults } from './CompactResults'

const result = searchResponse.results[0]

const manyConditions: SearchResult = {
  ...result,
  nct_id: 'NCT07654321',
  title: 'A study with many conditions',
  brief: {
    ...result.brief!,
    conditions: [
      'Breast cancer',
      'Type 2 diabetes',
      'Hypertension',
      'Asthma',
    ],
  },
}

describe('CompactResults', () => {
  it('renders a labelled, focusable scroll region around one table', () => {
    const { container } = render(
      <main>
        <h1>Search</h1>
        <CompactResults results={[result]} onOpenTrial={vi.fn()} />
      </main>,
    )

    const region = screen.getByRole('region', {
      name: 'Compact search results',
    })
    expect(region).toHaveAttribute('tabindex', '0')
    const table = within(region).getByRole('table', {
      name: /compact view/i,
    })
    expect(table).toBeInTheDocument()
    expect(container.querySelector('.compact-results')).toBe(region)
  })

  it('sets the rank, trial identity, status and brief facts', () => {
    render(
      <main>
        <h1>Search</h1>
        <CompactResults
          results={[result]}
          onOpenTrial={vi.fn()}
          query="breast cancer"
        />
      </main>,
    )

    const table = screen.getByRole('table', { name: /compact view/i })
    const headers = within(table)
      .getAllByRole('columnheader')
      .map((header) => header.textContent)
    expect(headers).toEqual([
      'Rank',
      'Trial',
      'Status',
      'Phase',
      'Start',
      'Enrollment',
      'Criteria',
    ])
    expect(within(table).getByRole('rowheader', { name: '01' })).toBeInTheDocument()
    expect(within(table).getByText('NCT01234567')).toBeInTheDocument()
    expect(within(table).getByText('Recruiting')).toBeInTheDocument()
    expect(within(table).getByText('Phase 2')).toBeInTheDocument()
    expect(within(table).getByText('Aug 2019')).toBeInTheDocument()
    expect(within(table).getByText('1,234')).toBeInTheDocument()
    expect(within(table).getByText('Breast cancer')).toBeInTheDocument()
    expect(within(table).getByRole('cell', { name: '15' })).toBeInTheDocument()

    // The title is highlighted with React nodes, never an HTML string.
    const marks = within(table).getAllByText(/breast/i)
    expect(marks.some((node) => node.tagName === 'MARK')).toBe(true)
  })

  it('adds a distance column when a result carries a distance', async () => {
    const { container } = render(
      <main>
        <h1>Search</h1>
        <CompactResults
          results={[
            { ...result, distance_km: 0 },
            { ...manyConditions, distance_km: 272.4 },
            { ...result, nct_id: 'NCT02345678', distance_km: undefined },
          ]}
          onOpenTrial={vi.fn()}
        />
      </main>,
    )

    const table = screen.getByRole('table', { name: /compact view/i })
    const headers = within(table)
      .getAllByRole('columnheader')
      .map((header) => header.textContent)
    expect(headers).toEqual([
      'Rank',
      'Trial',
      'Status',
      'Phase',
      'Start',
      'Enrollment',
      'Criteria',
      'Distance',
    ])
    expect(within(table).getByRole('cell', { name: '0.0 km' })).toBeInTheDocument()
    expect(within(table).getByRole('cell', { name: '272.4 km' })).toBeInTheDocument()
    await expectNoA11yViolations(container)
  })

  it('opens the trial from the title button', async () => {
    const onOpenTrial = vi.fn()
    const user = userEvent.setup()
    render(
      <main>
        <h1>Search</h1>
        <CompactResults results={[result]} onOpenTrial={onOpenTrial} />
      </main>,
    )

    await user.click(
      screen.getByRole('button', { name: /example therapy/i }),
    )
    expect(onOpenTrial).toHaveBeenCalledWith('NCT01234567')
  })

  it('counts hidden conditions and falls back without a brief', () => {
    render(
      <main>
        <h1>Search</h1>
        <CompactResults
          results={[manyConditions, { ...result, brief: null }]}
          onOpenTrial={vi.fn()}
        />
      </main>,
    )

    const table = screen.getByRole('table', { name: /compact view/i })
    expect(
      within(table).getByText('Breast cancer, Type 2 diabetes +2'),
    ).toBeInTheDocument()

    const rows = within(table).getAllByRole('row')
    // Header + two body rows; the second has no brief to format.
    expect(rows).toHaveLength(3)
    const fallback = within(rows[2])
    expect(fallback.getAllByText('Not reported').length).toBeGreaterThanOrEqual(3)
  })

  it('passes axe', async () => {
    const { container } = render(
      <main>
        <h1>Search</h1>
        <CompactResults results={[result]} onOpenTrial={vi.fn()} />
      </main>,
    )
    await expectNoA11yViolations(container)
  })
})
