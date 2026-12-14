import { render, screen, within } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { afterEach, describe, expect, it, vi } from 'vitest'
import type { SearchResponse } from '../api'
import { expectNoA11yViolations } from '../test/a11y'
import {
  SAFETY,
  jsonResponse,
  mockApi,
  searchResponse,
  statsResponse,
} from '../test/helpers'
import { ResultCard } from './ResultCard'
import { SearchPage } from './SearchPage'
const result = searchResponse.results[0]
/** URL of the last search request among the fetch mock calls. */
function lastSearchUrl(fetchMock: ReturnType<typeof mockApi>): URL {
  const calls = fetchMock.mock.calls
    .map(([input]) => String(input))
    .filter((url) => url.includes('/api/v1/search'))
  return new URL(calls[calls.length - 1])
}
afterEach(() => {
  delete document.documentElement.dataset.theme
})
describe('ResultCard editorial entry', () => {
  it('renders the rank, NCT id, title, status chip, metadata and snippet', () => {
    const { container } = render(
      <ResultCard result={result} rank={3} onOpenTrial={vi.fn()} />,
    )
    const article = container.querySelector('article.result-card')
    expect(article).not.toBeNull()
    // The heading names the entry; the rank lives in the mono gutter.
    const heading = screen.getByRole('heading', { name: /example therapy/i })
    expect(article).toHaveAttribute('aria-labelledby', heading.id)
    expect(container.querySelector('.result-card__rank')).toHaveTextContent('03')
    expect(screen.getByText('Rank 3')).toHaveClass('visually-hidden')
    expect(screen.getByText('NCT01234567')).toHaveClass('nct-id')
    // Status carries its meaning in text and glyph, not colour alone.
    expect(container.querySelector('.status-badge')).toHaveTextContent(
      'Recruiting',
    )
    expect(container.querySelector('.status-glyph')).toBeTruthy()
    expect(screen.getByText(/Phase 2/)).toBeInTheDocument()
    expect(screen.getByText('Breast cancer')).toBeInTheDocument()
    expect(screen.getByText('breast cancer').tagName).toBe('MARK')
    expect(container.querySelector('.result-card__body .snippet')).not.toBeNull()
  })
  it('toggles the ranking explanation summary and table', async () => {
    const user = userEvent.setup()
    render(<ResultCard result={result} onOpenTrial={vi.fn()} />)
    expect(
      screen.getByRole('heading', { name: 'Ranking' }),
    ).toBeInTheDocument()
    const toggle = screen.getByRole('button', { name: 'Ranking detail' })
    expect(toggle).toHaveAttribute('aria-expanded', 'false')
    expect(screen.queryByRole('table')).not.toBeInTheDocument()
    await user.click(toggle)
    expect(toggle).toHaveAttribute('aria-expanded', 'true')
    const table = screen.getByRole('table', {
      name: 'Ranking contributions for NCT01234567',
    })
    expect(
      within(table).getByRole('columnheader', { name: 'Field' }),
    ).toBeInTheDocument()
    expect(
      within(table).getByRole('rowheader', { name: 'breast' }),
    ).toBeInTheDocument()
    expect(within(table).getByRole('cell', { name: 'Title' })).toBeInTheDocument()
    expect(
      within(table).getByRole('cell', { name: '1.20' }),
    ).toBeInTheDocument()
    await user.click(
      screen.getByRole('button', { name: 'Hide ranking detail' }),
    )
    expect(screen.queryByRole('table')).not.toBeInTheDocument()
  })
})
describe('SearchPage editorial layout', () => {
  it('sets the filters in a labelled rail before the results column', async () => {
    mockApi()
    const { container } = render(
      <main>
        <SearchPage onOpenTrial={vi.fn()} />
      </main>,
    )
    await screen.findByRole('heading', {
      level: 1,
      name: 'Search clinical trials',
    })
    const rail = screen.getByRole('region', { name: 'Search filters' })
    expect(within(rail).getByLabelText('Status')).toBeInTheDocument()
    expect(within(rail).getByLabelText('Age (years)')).toBeInTheDocument()
    expect(within(rail).getByLabelText('Sex')).toBeInTheDocument()
    expect(within(rail).getByText('Advanced options')).toBeInTheDocument()
    expect(within(rail).getByRole('button', { name: 'Copy link' })).toBeInTheDocument()
    const layout = container.querySelector('.search-layout')
    expect(layout?.children[0]).toBe(rail)
    expect(layout?.children[1]).toContainElement(
      container.querySelector('.results-header'),
    )
  })
  it('reads the result count, unit and latency as a mono stat strip', async () => {
    mockApi()
    const user = userEvent.setup()
    const { container } = render(
      <main>
        <SearchPage onOpenTrial={vi.fn()} />
      </main>,
    )
    await screen.findByRole('heading', {
      level: 1,
      name: 'Search clinical trials',
    })
    await user.type(
      screen.getByLabelText('Search clinical trials'),
      'breast cancer{Enter}',
    )
    await screen.findByRole('heading', { name: /example therapy/i })
    const header = container.querySelector('.results-header') as HTMLElement
    expect(within(header).getByText('Results')).toBeInTheDocument()
    expect(within(header).getByText('1')).toHaveClass(
      'results-header__count',
    )
    expect(within(header).getByText('trial')).toBeInTheDocument()
    expect(within(header).getByText('7 ms')).toBeInTheDocument()
    // The live region keeps the full sentence, count and latency included.
    expect(screen.getByText(/1 result for/)).toHaveTextContent(
      '1 result for “breast cancer” in 7 ms',
    )
  })
  it('removes a filter from its chip and re-searches without it', async () => {
    const fetchMock = mockApi()
    const user = userEvent.setup()
    render(
      <main>
        <SearchPage onOpenTrial={vi.fn()} />
      </main>,
    )
    await screen.findByRole('heading', {
      level: 1,
      name: 'Search clinical trials',
    })
    await user.type(screen.getByLabelText('Search clinical trials'), 'diabetes')
    await user.click(screen.getByRole('button', { name: 'Search' }))
    await user.selectOptions(screen.getByLabelText('Status'), 'RECRUITING')
    const chip = await screen.findByRole('button', {
      name: /remove filter: status: recruiting/i,
    })
    expect(screen.getByText('Status: Recruiting')).toBeInTheDocument()
    await user.click(chip)
    expect(screen.getByLabelText('Status')).toHaveValue('')
    expect(
      screen.queryByRole('button', { name: /remove filter: status/i }),
    ).not.toBeInTheDocument()
    expect(lastSearchUrl(fetchMock).searchParams.get('q')).toBe('diabetes')
  })
  it('shows card-shaped skeleton rows while the search is in flight', async () => {
    let release: (value: Response) => void = () => {}
    const pending = new Promise<Response>((resolve) => {
      release = resolve
    })
    vi.stubGlobal(
      'fetch',
      vi.fn((input: RequestInfo | URL) => {
        const url = String(input)
        if (url.includes('/api/v1/stats')) {
          return Promise.resolve(jsonResponse(statsResponse))
        }
        if (url.includes('/api/v1/suggest')) {
          return Promise.resolve(
            jsonResponse({ suggestions: [], took_ms: 0, safety: SAFETY }),
          )
        }
        if (url.includes('/api/v1/search')) return pending
        return Promise.resolve(
          jsonResponse({ error: `Unhandled request: ${url}` }, 404),
        )
      }),
    )
    const user = userEvent.setup()
    const { container } = render(
      <main>
        <SearchPage onOpenTrial={vi.fn()} />
      </main>,
    )
    await screen.findByRole('heading', {
      level: 1,
      name: 'Search clinical trials',
    })
    await user.type(
      screen.getByLabelText('Search clinical trials'),
      'breast',
    )
    await user.click(screen.getByRole('button', { name: 'Search' }))
    const skeleton = container.querySelector('.results--skeleton')
    expect(skeleton).toHaveAttribute('aria-hidden', 'true')
    expect(container.querySelectorAll('.result-card--skeleton')).toHaveLength(3)
    release(jsonResponse(searchResponse as SearchResponse))
    expect(
      await screen.findByRole('heading', { name: /example therapy/i }),
    ).toBeInTheDocument()
    expect(container.querySelector('.result-card--skeleton')).toBeNull()
  })
  it('renders the zero-result state in the same ruled language', async () => {
    mockApi({ search: { ...searchResponse, results: [] } })
    const user = userEvent.setup()
    const { container } = render(
      <main>
        <SearchPage onOpenTrial={vi.fn()} />
      </main>,
    )
    await screen.findByRole('heading', {
      level: 1,
      name: 'Search clinical trials',
    })
    await user.type(screen.getByLabelText('Search clinical trials'), 'zzz')
    await user.click(screen.getByRole('button', { name: 'Search' }))
    expect(await screen.findByText(/No trials matched/)).toBeInTheDocument()
    expect(container.querySelector('.results-empty')).not.toBeNull()
    expect(container.querySelector('.results')).toBeNull()
  })
})
describe.each(['dark', 'light'] as const)(
  'search page axe in the %s theme',
  (theme) => {
    it('passes axe with results, removable chips and the sort control', async () => {
      document.documentElement.dataset.theme = theme
      mockApi()
      const user = userEvent.setup()
      const { container } = render(
        <main>
          <SearchPage onOpenTrial={vi.fn()} />
        </main>,
      )
      await screen.findByRole('heading', {
      level: 1,
      name: 'Search clinical trials',
    })
      await user.type(
        screen.getByLabelText('Search clinical trials'),
        'breast cancer',
      )
      await user.click(screen.getByRole('button', { name: 'Search' }))
      await user.selectOptions(screen.getByLabelText('Status'), 'RECRUITING')
      await screen.findByRole('heading', { name: /example therapy/i })
      expect(document.documentElement.dataset.theme).toBe(theme)
      await expectNoA11yViolations(container)
    })
  },
)
