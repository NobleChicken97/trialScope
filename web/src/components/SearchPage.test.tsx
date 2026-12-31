import {
  act,
  render,
  screen,
  waitFor,
  within,
} from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { expectNoA11yViolations } from '../test/a11y'
import { SAFETY, mockApi, searchResponse } from '../test/helpers'
import { navigate } from '../lib/router'
import { RESULT_VIEW_KEY } from '../lib/resultView'
import { SAVED_SEARCHES_KEY } from '../lib/savedSearches'
import { SearchPage } from './SearchPage'

describe('SearchPage', () => {
  it('renders the compact search hero and passes axe', async () => {
    mockApi()
    const { container } = render(
      <main>
        <SearchPage onOpenTrial={vi.fn()} />
      </main>,
    )

    expect(
      screen.getByRole('heading', {
        level: 1,
        name: 'Search clinical trials',
      }),
    ).toBeInTheDocument()
    expect(
      screen.getByLabelText('Search clinical trials'),
    ).toBeInTheDocument()

    // The editorial hero and the index statistics belong to /info now.
    expect(container.querySelector('.hero')).toBeNull()
    expect(container.querySelector('.stats-panel')).toBeNull()
    expect(screen.queryByText('FIG. 01 / QUERY PATH')).not.toBeInTheDocument()

    await expectNoA11yViolations(container)
  })

  it('runs a search when a Try chip is clicked', async () => {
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

    expect(screen.getByRole('button', { name: 'Search for breast cancer' })).toBeInTheDocument()
    expect(screen.getByRole('button', { name: 'Search for NCT02362607' })).toBeInTheDocument()
    expect(screen.getByRole('link', { name: 'Measured numbers' })).toHaveAttribute(
      'href',
      '/info',
    )

    await user.click(screen.getByRole('button', { name: 'Search for diabetes' }))

    expect(screen.getByLabelText('Search clinical trials')).toHaveValue(
      'diabetes',
    )
    expect(
      await screen.findByRole('heading', { name: /example therapy/i }),
    ).toBeInTheDocument()

    const searchCalls = fetchMock.mock.calls
      .map(([input]) => String(input))
      .filter((url) => url.includes('/api/v1/search'))
    expect(
      searchCalls.some(
        (url) => new URL(url).searchParams.get('q') === 'diabetes',
      ),
    ).toBe(true)
  })

  it('passes axe on the empty-results state', async () => {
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
    await expectNoA11yViolations(container)
  })

  it('offers a did-you-mean correction on a zero-result search and runs it on click', async () => {
    const fetchMock = mockApi({
      search: (url: string) => {
        const q = new URL(url).searchParams.get('q')
        if (q === 'hypertension') return searchResponse
        return {
          ...searchResponse,
          results: [],
          did_you_mean: {
            corrected_query: 'hypertension',
            corrections: [
              {
                from: 'hypertensoin',
                to: 'hypertension',
                distance: 2,
                doc_freq: 42,
              },
            ],
          },
        }
      },
    })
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
      'hypertensoin',
    )
    await user.click(screen.getByRole('button', { name: 'Search' }))

    const suggestion = await screen.findByRole('button', {
      name: 'Search for hypertension',
    })
    expect(screen.getByText(/Did you mean/)).toBeInTheDocument()
    expect(
      screen.queryByText(/Try a broader term or a condition name/),
    ).not.toBeInTheDocument()
    await expectNoA11yViolations(container)

    await user.click(suggestion)

    expect(
      await screen.findByRole('heading', { name: /example therapy/i }),
    ).toBeInTheDocument()
    await waitFor(() =>
      expect(screen.getByLabelText('Search clinical trials')).toHaveValue(
        'hypertension',
      ),
    )
    await waitFor(() => {
      const params = new URLSearchParams(window.location.hash.slice(1))
      expect(params.get('q')).toBe('hypertension')
    }, { timeout: 3000 })

    const searchCalls = fetchMock.mock.calls
      .map(([input]) => String(input))
      .filter((url) => url.includes('/api/v1/search'))
    expect(
      searchCalls.some(
        (url) => new URL(url).searchParams.get('q') === 'hypertensoin',
      ),
    ).toBe(true)
    expect(
      searchCalls.some(
        (url) => new URL(url).searchParams.get('q') === 'hypertension',
      ),
    ).toBe(true)
  })

  it('keeps the broader-term fallback when a zero-result search has no did_you_mean', async () => {
    mockApi({ search: { ...searchResponse, results: [] } })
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

    await user.type(screen.getByLabelText('Search clinical trials'), 'zzzqqx')
    await user.click(screen.getByRole('button', { name: 'Search' }))

    expect(await screen.findByText(/No trials matched/)).toBeInTheDocument()
    expect(
      screen.getByText(/Try a broader term or a condition name/),
    ).toBeInTheDocument()
    expect(screen.queryByText(/Did you mean/)).not.toBeInTheDocument()
  })

  it('shows no did-you-mean suggestion when the search returns results', async () => {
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

    await user.type(screen.getByLabelText('Search clinical trials'), 'diabetes')
    await user.click(screen.getByRole('button', { name: 'Search' }))

    expect(
      await screen.findByRole('heading', { name: /example therapy/i }),
    ).toBeInTheDocument()
    expect(screen.queryByText(/Did you mean/)).not.toBeInTheDocument()
    expect(
      screen.queryByText(/Try a broader term or a condition name/),
    ).not.toBeInTheDocument()
    expect(container.querySelector('.results-empty')).toBeNull()
  })

  it('keeps a logical tab order and submits the query with Enter', async () => {
    mockApi()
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

    // The search field is the first interactive content on the page: the
    // compact hero puts it directly below the lede, before every link.
    await user.tab()
    const input = screen.getByLabelText('Search clinical trials')
    expect(input).toHaveFocus()
    expect(screen.getByRole('link', { name: 'How it works' })).toHaveAttribute(
      'href',
      '/about',
    )
    expect(
      screen.getByRole('link', { name: 'Check eligibility' }),
    ).toHaveAttribute('href', '/match')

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

  it('composes selected filters into the q sent to the API', async () => {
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
    await user.selectOptions(screen.getByLabelText('Phase'), 'PHASE3')
    await user.selectOptions(screen.getByLabelText('Country'), 'United States')
    await user.type(screen.getByLabelText('Age (years)'), '40')
    await user.selectOptions(screen.getByLabelText('Sex'), 'female')

    const searchCalls = fetchMock.mock.calls
      .map(([input]) => String(input))
      .filter((url) => url.includes('/api/v1/search'))
    expect(searchCalls.length).toBeGreaterThanOrEqual(6)
    const last = new URL(searchCalls[searchCalls.length - 1])
    expect(last.searchParams.get('q')).toBe(
      'diabetes status:RECRUITING phase:PHASE3 country:"United States"',
    )
    expect(last.searchParams.get('age_years')).toBe('40')
    expect(last.searchParams.get('sex')).toBe('female')
  })

  it('waits for a text query before searching with filters alone', async () => {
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

    await user.selectOptions(screen.getByLabelText('Status'), 'RECRUITING')

    const searchCalls = fetchMock.mock.calls
      .map(([input]) => String(input))
      .filter((url) => url.includes('/api/v1/search'))
    // A query made only of field filters returns nothing from the endpoint.
    expect(searchCalls).toHaveLength(0)
  })

  it('clears every filter and re-searches with the text query', async () => {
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
    await user.type(screen.getByLabelText('Age (years)'), '40')
    await user.selectOptions(screen.getByLabelText('Sex'), 'female')
    expect(screen.getByText('Status: Recruiting')).toBeInTheDocument()

    await user.click(screen.getByRole('button', { name: 'Clear filters' }))

    const searchCalls = fetchMock.mock.calls
      .map(([input]) => String(input))
      .filter((url) => url.includes('/api/v1/search'))
    const last = new URL(searchCalls[searchCalls.length - 1])
    expect(last.searchParams.get('q')).toBe('diabetes')
    expect(last.searchParams.get('age_years')).toBeNull()
    expect(last.searchParams.get('sex')).toBeNull()
    expect(screen.getByLabelText('Status')).toHaveValue('')
    expect(screen.getByLabelText('Age (years)')).toHaveValue(null)
    expect(screen.getByLabelText('Sex')).toHaveValue('')
    expect(screen.queryByText(/Active filters:/)).not.toBeInTheDocument()
  })

  it('enables the age and sex controls', async () => {
    mockApi()
    render(
      <main>
        <SearchPage onOpenTrial={vi.fn()} />
      </main>,
    )
    await screen.findByRole('heading', {
      level: 1,
      name: 'Search clinical trials',
    })

    const age = screen.getByLabelText('Age (years)')
    const sex = screen.getByLabelText('Sex')
    expect(age).toBeEnabled()
    expect(sex).toBeEnabled()
    expect(age).not.toHaveAttribute('title')
    expect(sex).not.toHaveAttribute('title')
  })

  it('restores the query and filters from the URL and runs the search', async () => {
    window.location.hash =
      '#/search?q=diabetes&status=RECRUITING&age_years=40&sex=female&k=5&sort=enrollment'
    const fetchMock = mockApi()
    render(
      <main>
        <SearchPage onOpenTrial={vi.fn()} />
      </main>,
    )
    await screen.findByRole('heading', {
      level: 1,
      name: 'Search clinical trials',
    })

    expect(screen.getByLabelText('Search clinical trials')).toHaveValue(
      'diabetes',
    )
    expect(screen.getByLabelText('Status')).toHaveValue('RECRUITING')
    expect(screen.getByLabelText('Age (years)')).toHaveValue(40)
    expect(screen.getByLabelText('Sex')).toHaveValue('female')
    expect(screen.getByLabelText('Sort by')).toHaveValue('enrollment')

    const searchCalls = fetchMock.mock.calls
      .map(([input]) => String(input))
      .filter((url) => url.includes('/api/v1/search'))
    expect(searchCalls.length).toBeGreaterThan(0)
    const last = new URL(searchCalls[searchCalls.length - 1])
    expect(last.searchParams.get('q')).toBe('diabetes status:RECRUITING')
    expect(last.searchParams.get('age_years')).toBe('40')
    expect(last.searchParams.get('sex')).toBe('female')
    expect(last.searchParams.get('k')).toBe('5')
    expect(last.searchParams.get('sort')).toBe('enrollment')
  })

  it('restores the state on back and forward navigation', async () => {
    mockApi()
    window.history.replaceState(null, '', '#/search?q=first')
    render(
      <main>
        <SearchPage onOpenTrial={vi.fn()} />
      </main>,
    )
    await waitFor(() =>
      expect(screen.getByLabelText('Search clinical trials')).toHaveValue(
        'first',
      ),
    )

    window.location.hash = '#/search?q=second&phase=PHASE3'
    await waitFor(() =>
      expect(screen.getByLabelText('Search clinical trials')).toHaveValue(
        'second',
      ),
    )
    expect(screen.getByLabelText('Phase')).toHaveValue('PHASE3')

    window.history.back()
    await waitFor(() =>
      expect(screen.getByLabelText('Search clinical trials')).toHaveValue(
        'first',
      ),
    )

    window.history.forward()
    await waitFor(() =>
      expect(screen.getByLabelText('Search clinical trials')).toHaveValue(
        'second',
      ),
    )
  })

  it('restores state in place when a hashchange carries a new query', async () => {
    const fetchMock = mockApi()
    window.history.replaceState(null, '', '/search#q=diabetes')
    render(
      <main>
        <SearchPage onOpenTrial={vi.fn()} />
      </main>,
    )
    await screen.findByRole('heading', {
      level: 1,
      name: 'Search clinical trials',
    })
    await waitFor(() =>
      expect(screen.getByLabelText('Search clinical trials')).toHaveValue(
        'diabetes',
      ),
    )

    act(() => {
      window.history.replaceState(null, '', '/search#q=cancer')
      window.dispatchEvent(new HashChangeEvent('hashchange'))
    })

    await waitFor(() =>
      expect(screen.getByLabelText('Search clinical trials')).toHaveValue(
        'cancer',
      ),
    )
    await waitFor(() => {
      const searchCalls = fetchMock.mock.calls
        .map(([input]) => String(input))
        .filter((url) => url.includes('/api/v1/search'))
      expect(searchCalls.length).toBeGreaterThan(0)
      const last = new URL(searchCalls[searchCalls.length - 1])
      expect(last.searchParams.get('q')).toBe('cancer')
    })
  })

  it('keeps updating the URL after a restored rerank state is turned off', async () => {
    window.history.replaceState(null, '', '/search#q=breast&rerank=1')
    mockApi({
      search: { error: 'rerank=on requires a loaded reranker model' },
      searchStatus: 400,
    })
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
    expect(
      await screen.findByText('The reranker is not available on this server.'),
    ).toBeInTheDocument()
    expect(screen.getByLabelText('Rerank results')).not.toBeChecked()

    // The restored state no longer round-trips after rerank was turned off;
    // the URL sync must still run once the normalised state settles.
    await waitFor(() => expect(window.location.hash).toBe('#q=breast'), {
      timeout: 3000,
    })

    const input = screen.getByLabelText('Search clinical trials')
    await user.clear(input)
    await user.type(input, 'cancer{Enter}')

    await waitFor(() => expect(window.location.hash).toBe('#q=cancer'), {
      timeout: 3000,
    })
  })

  it('copies the current search link to the clipboard', async () => {
    mockApi()
    const user = userEvent.setup()
    const writeText = vi.fn<(text: string) => Promise<void>>(async () => {})
    Object.defineProperty(navigator, 'clipboard', {
      value: { writeText },
      configurable: true,
    })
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
    await user.click(screen.getByRole('button', { name: 'Copy link' }))

    expect(writeText).toHaveBeenCalledTimes(1)
    const copied = writeText.mock.calls[0][0] as string
    expect(copied).toContain('/search#q=diabetes')
    expect(copied).not.toContain('?q=')
    expect(await screen.findByText('Link copied.')).toBeInTheDocument()
  })

  it('keeps advanced options collapsed by default', async () => {
    mockApi()
    render(
      <main>
        <SearchPage onOpenTrial={vi.fn()} />
      </main>,
    )
    await screen.findByRole('heading', {
      level: 1,
      name: 'Search clinical trials',
    })

    const disclosure = screen.getByText('Advanced options').closest('details')
    expect(disclosure).not.toHaveAttribute('open')
  })

  it('focuses the search field with the / shortcut outside an input', async () => {
    mockApi()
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

    await user.keyboard('/')

    expect(screen.getByLabelText('Search clinical trials')).toHaveFocus()
  })

  it('does not steal a slash typed inside the search field', async () => {
    mockApi()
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

    const input = screen.getByLabelText('Search clinical trials')
    await user.click(input)
    await user.keyboard('/')

    expect(input).toHaveFocus()
    expect(input).toHaveValue('/')
  })

  it('composes the rerank, expand and sort controls into the request', async () => {
    const fetchMock = mockApi()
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

    await user.type(screen.getByLabelText('Search clinical trials'), 'diabetes')
    await user.click(screen.getByRole('button', { name: 'Search' }))

    await user.click(screen.getByLabelText('Rerank results'))
    await user.click(screen.getByLabelText('Expand query'))
    await user.selectOptions(screen.getByLabelText('Sort by'), 'start_date')

    const lastSearch = () => {
      const calls = fetchMock.mock.calls
        .map(([input]) => String(input))
        .filter((url) => url.includes('/api/v1/search'))
      return new URL(calls[calls.length - 1])
    }
    expect(lastSearch().searchParams.get('rerank')).toBe('on')
    expect(lastSearch().searchParams.get('expand')).toBe('on')
    expect(lastSearch().searchParams.get('sort')).toBe('start_date')

    await user.click(screen.getByLabelText('Rerank results'))
    expect(lastSearch().searchParams.get('rerank')).toBe('off')
    await expectNoA11yViolations(container)
  })

  it('sends the nearby point with the search, shows distances and offers distance order', async () => {
    window.localStorage.removeItem(RESULT_VIEW_KEY)
    const fetchMock = mockApi({
      // Distances come back only when the request carries a point, as the
      // server sends them.
      search: (url: string) =>
        new URL(url).searchParams.has('lat')
          ? {
              ...searchResponse,
              results: searchResponse.results.map((result) => ({
                ...result,
                distance_km: 0,
              })),
            }
          : searchResponse,
    })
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

    await user.type(screen.getByLabelText('Search clinical trials'), 'diabetes')
    await user.click(screen.getByRole('button', { name: 'Search' }))
    await screen.findByRole('heading', { name: /example therapy/i })

    const lastSearchParams = () => {
      const calls = fetchMock.mock.calls
        .map(([input]) => String(input))
        .filter((url) => url.includes('/api/v1/search'))
      return new URL(calls[calls.length - 1]).searchParams
    }

    // No point yet: no distances, and distance order is not offered.
    expect(screen.queryByText(/km away/)).not.toBeInTheDocument()
    const sortSelect = screen.getByLabelText('Sort by') as HTMLSelectElement
    expect([...sortSelect.options].map((option) => option.value)).not.toContain(
      'distance',
    )

    await user.type(screen.getByLabelText('Latitude'), '51.05')
    await user.type(screen.getByLabelText('Longitude'), '3.71667')
    await user.type(screen.getByLabelText('Within km'), '25')
    await user.click(screen.getByRole('button', { name: 'Apply nearby' }))

    await waitFor(() => {
      expect(lastSearchParams().get('lat')).toBe('51.05')
      expect(lastSearchParams().get('lon')).toBe('3.71667')
      expect(lastSearchParams().get('radius_km')).toBe('25')
    })
    expect(await screen.findByText('0.0 km away')).toBeInTheDocument()
    expect(
      screen.getByRole('button', {
        name: 'Remove nearby filter: Near 51.05, 3.71667 ± 25 km',
      }),
    ).toBeInTheDocument()
    expect([...sortSelect.options].map((option) => option.value)).toContain(
      'distance',
    )

    await user.selectOptions(sortSelect, 'distance')
    await waitFor(() =>
      expect(lastSearchParams().get('sort')).toBe('distance'),
    )
    await expectNoA11yViolations(container)
  })

  it('removes the nearby point with its chip and falls back from distance order', async () => {
    window.localStorage.removeItem(RESULT_VIEW_KEY)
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
    await screen.findByRole('heading', { name: /example therapy/i })

    const lastSearchParams = () => {
      const calls = fetchMock.mock.calls
        .map(([input]) => String(input))
        .filter((url) => url.includes('/api/v1/search'))
      return new URL(calls[calls.length - 1]).searchParams
    }

    await user.type(screen.getByLabelText('Latitude'), '51.05')
    await user.type(screen.getByLabelText('Longitude'), '3.71667')
    await user.click(screen.getByRole('button', { name: 'Apply nearby' }))
    await waitFor(() => {
      expect(lastSearchParams().get('lat')).toBe('51.05')
      expect(lastSearchParams().has('radius_km')).toBe(false)
    })

    const sortSelect = screen.getByLabelText('Sort by') as HTMLSelectElement
    await user.selectOptions(sortSelect, 'distance')
    await waitFor(() =>
      expect(lastSearchParams().get('sort')).toBe('distance'),
    )

    await user.click(
      screen.getByRole('button', {
        name: 'Remove nearby filter: Near 51.05, 3.71667',
      }),
    )

    await waitFor(() => {
      expect(lastSearchParams().has('lat')).toBe(false)
      expect(lastSearchParams().has('lon')).toBe(false)
      expect(lastSearchParams().has('radius_km')).toBe(false)
      expect(lastSearchParams().get('sort')).not.toBe('distance')
    })
    expect(sortSelect).toHaveValue('relevance')
    expect([...sortSelect.options].map((option) => option.value)).not.toContain(
      'distance',
    )
    expect(screen.getByLabelText('Latitude')).toHaveValue(null)
    expect(screen.getByLabelText('Longitude')).toHaveValue(null)
  })

  it('turns rerank off and explains when the server has no reranker', async () => {
    window.location.hash = '#/search?q=breast&rerank=1'
    mockApi({
      search: { error: 'rerank=on requires a loaded reranker model' },
      searchStatus: 400,
    })
    render(
      <main>
        <SearchPage onOpenTrial={vi.fn()} />
      </main>,
    )
    await screen.findByRole('heading', {
      level: 1,
      name: 'Search clinical trials',
    })

    expect(
      await screen.findByText('The reranker is not available on this server.'),
    ).toBeInTheDocument()
    expect(screen.getByLabelText('Rerank results')).not.toBeChecked()
  })

  it('focuses the search error alert when the search fails', async () => {
    window.location.hash = '#/search?q=diabetes'
    mockApi({
      search: { error: 'index unavailable', safety: SAFETY },
      searchStatus: 503,
    })
    render(
      <main>
        <SearchPage onOpenTrial={vi.fn()} />
      </main>,
    )
    await screen.findByRole('heading', {
      level: 1,
      name: 'Search clinical trials',
    })
    const alert = await screen.findByRole('alert')
    expect(alert).toHaveTextContent('Search failed')
    await waitFor(() => expect(alert).toHaveFocus())
  })

  it('exports the current results as a downloadable file', async () => {
    const fetchMock = mockApi()
    const user = userEvent.setup()
    Object.assign(URL, {
      createObjectURL: vi.fn(() => 'blob:mock'),
      revokeObjectURL: vi.fn(),
    })
    const downloads: string[] = []
    vi.spyOn(HTMLAnchorElement.prototype, 'click').mockImplementation(
      function (this: HTMLAnchorElement) {
        downloads.push(this.download)
      },
    )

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
    await user.click(screen.getByRole('button', { name: 'Export CSV' }))

    const exportCall = fetchMock.mock.calls
      .map(([input]) => String(input))
      .find((url) => url.includes('format=csv'))
    expect(exportCall).toBeDefined()
    expect(new URL(exportCall as string).searchParams.get('q')).toBe('diabetes')
    await waitFor(() =>
      expect(downloads).toEqual(['trialscope-diabetes-csv.csv']),
    )
  })

  it('opens on the compact search hero, not the /info hero', async () => {
    mockApi()
    const { container } = render(
      <main>
        <SearchPage onOpenTrial={vi.fn()} />
      </main>,
    )

    const heading = screen.getByRole('heading', {
      level: 1,
      name: 'Search clinical trials',
    })
    expect(heading).toHaveClass('search-hero__title')
    expect(screen.getByText(/CLINICALTRIALS\.GOV/)).toBeInTheDocument()
    expect(container.querySelector('.hero')).toBeNull()
    expect(
      screen.queryByRole('button', { name: 'Search trials' }),
    ).not.toBeInTheDocument()
    expect(
      screen.queryByRole('heading', { name: 'Index statistics' }),
    ).not.toBeInTheDocument()
  })

  it('starts with the filter rail open where matchMedia is unavailable', async () => {
    mockApi()
    render(
      <main>
        <SearchPage onOpenTrial={vi.fn()} />
      </main>,
    )
    await screen.findByRole('heading', {
      level: 1,
      name: 'Search clinical trials',
    })

    // jsdom has no matchMedia, which is read as "desktop": the rail body is
    // expanded, the toggle reflects that, and the controls are reachable.
    const toggle = screen.getByRole('button', {
      name: /^Filters No filters active$/,
    })
    expect(toggle).toHaveAttribute('aria-expanded', 'true')
    expect(toggle.closest('.filter-rail')).toHaveAttribute('data-open', 'true')
    expect(document.getElementById('filter-rail-body')).toContainElement(
      screen.getByLabelText('Status'),
    )
  })
})

describe('SearchPage result view', () => {
  it('starts on the brief cards and switches to the compact table', async () => {
    window.localStorage.clear()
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
    await screen.findByRole('heading', { name: /example therapy/i })

    const briefButton = screen.getByRole('button', { name: 'Brief' })
    const compactButton = screen.getByRole('button', { name: 'Compact' })
    expect(briefButton).toHaveAttribute('aria-pressed', 'true')
    expect(compactButton).toHaveAttribute('aria-pressed', 'false')
    expect(container.querySelector('.result-card')).not.toBeNull()

    await user.click(compactButton)

    expect(briefButton).toHaveAttribute('aria-pressed', 'false')
    expect(compactButton).toHaveAttribute('aria-pressed', 'true')
    expect(
      screen.getByRole('region', { name: 'Compact search results' }),
    ).toBeInTheDocument()
    expect(
      screen.getByRole('table', { name: /compact view/i }),
    ).toBeInTheDocument()
    expect(container.querySelector('.result-card')).toBeNull()
    expect(window.localStorage.getItem('trialscope-result-view')).toBe(
      'compact',
    )
  })

  it('restores the compact view from storage', async () => {
    window.localStorage.setItem('trialscope-result-view', 'compact')
    mockApi()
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
    await user.type(
      screen.getByLabelText('Search clinical trials'),
      'breast cancer',
    )
    await user.click(screen.getByRole('button', { name: 'Search' }))

    expect(
      await screen.findByRole('region', { name: 'Compact search results' }),
    ).toBeInTheDocument()
    expect(screen.getByRole('button', { name: 'Compact' })).toHaveAttribute(
      'aria-pressed',
      'true',
    )
  })

  it('switches with the keyboard and survives unavailable storage', async () => {
    vi.spyOn(Storage.prototype, 'getItem').mockImplementation(() => {
      throw new Error('storage disabled')
    })
    vi.spyOn(Storage.prototype, 'setItem').mockImplementation(() => {
      throw new Error('storage disabled')
    })
    mockApi()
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
    await user.type(
      screen.getByLabelText('Search clinical trials'),
      'breast cancer',
    )
    await user.click(screen.getByRole('button', { name: 'Search' }))
    await screen.findByRole('heading', { name: /example therapy/i })

    const compact = screen.getByRole('button', { name: 'Compact' })
    compact.focus()
    await user.keyboard('{Enter}')

    expect(compact).toHaveAttribute('aria-pressed', 'true')
    expect(
      screen.getByRole('region', { name: 'Compact search results' }),
    ).toBeInTheDocument()
  })

  it('shows a not-found view for a path the app does not serve', async () => {
    mockApi()
    window.history.replaceState(null, '', '/nope')
    const { container } = render(
      <main>
        <SearchPage onOpenTrial={vi.fn()} />
      </main>,
    )

    expect(
      screen.getByRole('heading', { level: 1, name: 'Page not found' }),
    ).toBeInTheDocument()
    expect(screen.getByText('/nope')).toBeInTheDocument()
    expect(
      screen.getByRole('link', { name: 'Search clinical trials' }),
    ).toHaveAttribute('href', '/')
    // The search page itself is not rendered under a path that does not exist.
    expect(
      screen.queryByLabelText('Search clinical trials'),
    ).not.toBeInTheDocument()
    await expectNoA11yViolations(container)
  })

  it('returns to the search page when the not-found path becomes /', async () => {
    mockApi()
    window.history.replaceState(null, '', '/nope')
    render(
      <main>
        <SearchPage onOpenTrial={vi.fn()} />
      </main>,
    )
    expect(
      screen.getByRole('heading', { level: 1, name: 'Page not found' }),
    ).toBeInTheDocument()

    act(() => navigate('/'))

    expect(
      await screen.findByRole('heading', {
        level: 1,
        name: 'Search clinical trials',
      }),
    ).toBeInTheDocument()
  })
})

describe('SearchPage trial comparison', () => {
  const baseResult = searchResponse.results[0]
  function compareFixture(nctId: string, title: string, enrollment: number) {
    return {
      ...baseResult,
      nct_id: nctId,
      title,
      brief: { ...baseResult.brief!, enrollment },
    }
  }
  const fourResults = [
    compareFixture('NCT01234567', 'First compare trial', 1234),
    compareFixture('NCT02345678', 'Second compare trial', 240),
    compareFixture('NCT03456789', 'Third compare trial', 80),
    compareFixture('NCT04567890', 'Fourth compare trial', 60),
  ]
  const fourResponse = { ...searchResponse, results: fourResults }

  const box = (nctId: string) =>
    screen.getByRole('checkbox', { name: `Compare ${nctId}` })
  const searchCallCount = (fetchMock: ReturnType<typeof mockApi>) =>
    fetchMock.mock.calls.filter(([input]) =>
      String(input).includes('/api/v1/search'),
    ).length

  /** Renders with the diabetes search already in the fragment, as a shared
   *  or restored visit would, and waits for the results to land. */
  async function renderRestored(
    onOpenTrial: (nctId: string) => void = vi.fn(),
  ) {
    const fetchMock = mockApi({ search: fourResponse })
    const user = userEvent.setup()
    const { container } = render(
      <main>
        <SearchPage onOpenTrial={onOpenTrial} />
      </main>,
    )
    await screen.findByRole('checkbox', { name: 'Compare NCT01234567' })
    return { fetchMock, user, onOpenTrial, container }
  }

  it('selects in the brief view and compares brief facts side by side', async () => {
    window.history.replaceState(null, '', '/search#q=diabetes')
    const { user, onOpenTrial } = await renderRestored()
    // The first result is selectable like every other.
    expect(box('NCT01234567')).not.toBeChecked()
    expect(screen.getByText('Compare (0/3)')).toBeInTheDocument()
    expect(screen.getByRole('button', { name: 'Compare trials' })).toBeDisabled()

    await user.click(box('NCT01234567'))
    await user.click(box('NCT02345678'))
    expect(screen.getByText('Compare (2/3)')).toBeInTheDocument()
    expect(screen.getByRole('button', { name: 'Compare trials' })).toBeEnabled()

    await user.click(screen.getByRole('button', { name: 'Compare trials' }))

    const region = screen.getByRole('region', { name: 'Trial comparison' })
    expect(
      within(region).getByRole('rowheader', { name: 'Enrollment' }),
    ).toBeInTheDocument()
    expect(within(region).getByText('1,234')).toBeInTheDocument()
    expect(within(region).getByText('240')).toBeInTheDocument()
    expect(
      within(region).getAllByText(
        '12 inclusion · 3 exclusion · 1 low confidence',
      ),
    ).toHaveLength(2)
    // No score, rank or winner column: facts only.
    expect(within(region).queryByText(/score/i)).toBeNull()
    expect(
      screen.getByRole('heading', { name: 'TrialScope trial comparison' }),
    ).toBeInTheDocument()

    // Each column keeps its trial-brief action.
    const briefButtons = screen.getAllByRole('button', {
      name: 'View trial brief',
    })
    expect(briefButtons).toHaveLength(2)

    await user.click(briefButtons[0])
    expect(onOpenTrial).toHaveBeenCalledWith('NCT01234567')

    await user.click(screen.getByRole('button', { name: 'Back to results' }))
    expect(box('NCT01234567')).toBeChecked()
    expect(screen.getByRole('button', { name: 'Compare trials' })).toHaveFocus()
  })

  it('passes axe on the comparison view', async () => {
    window.history.replaceState(null, '', '/search#q=diabetes')
    const { container, user } = await renderRestored()

    await user.click(box('NCT01234567'))
    await user.click(box('NCT02345678'))
    await user.click(screen.getByRole('button', { name: 'Compare trials' }))
    expect(
      screen.getByRole('region', { name: 'Trial comparison' }),
    ).toBeInTheDocument()

    await expectNoA11yViolations(container)
  })

  it('caps the selection at three and disables the remaining checkboxes', async () => {
    window.history.replaceState(null, '', '/search#q=diabetes')
    const { user } = await renderRestored()

    await user.click(box('NCT01234567'))
    await user.click(box('NCT02345678'))
    await user.click(box('NCT03456789'))

    expect(screen.getByText('Compare (3/3)')).toBeInTheDocument()
    expect(box('NCT04567890')).toBeDisabled()
    // A selected trial can still be unpicked at the cap.
    expect(box('NCT01234567')).toBeEnabled()

    await user.click(box('NCT01234567'))
    expect(screen.getByText('Compare (2/3)')).toBeInTheDocument()
    expect(box('NCT04567890')).toBeEnabled()
  })

  it('selects in the compact view too', async () => {
    window.history.replaceState(null, '', '/search#q=diabetes')
    const { user } = await renderRestored()

    await user.click(screen.getByRole('button', { name: 'Compact' }))
    const table = screen.getByRole('table', { name: /compact view/i })
    expect(
      within(table).getByRole('columnheader', { name: 'Compare' }),
    ).toBeInTheDocument()

    await user.click(box('NCT01234567'))
    await user.click(box('NCT03456789'))
    expect(screen.getByText('Compare (2/3)')).toBeInTheDocument()

    await user.click(screen.getByRole('button', { name: 'Compare trials' }))
    expect(
      screen.getByRole('region', { name: 'Trial comparison' }),
    ).toBeInTheDocument()

    await user.click(screen.getByRole('button', { name: 'Back to results' }))
    expect(
      screen.getByRole('region', { name: 'Compact search results' }),
    ).toBeInTheDocument()
    expect(box('NCT03456789')).toBeChecked()
  })

  it('writes the selection to the URL without another search request', async () => {
    window.history.replaceState(null, '', '/search#q=diabetes')
    const { fetchMock, user } = await renderRestored()
    const before = searchCallCount(fetchMock)
    expect(before).toBeGreaterThan(0)

    await user.click(box('NCT01234567'))
    await user.click(box('NCT02345678'))

    await waitFor(
      () => {
        const params = new URLSearchParams(window.location.hash.slice(1))
        expect(params.get('c')).toBe('NCT01234567,NCT02345678')
      },
      { timeout: 3000 },
    )
    // Past the URL-write debounce, toggling has caused no new search.
    await new Promise((resolve) => setTimeout(resolve, 400))
    expect(searchCallCount(fetchMock)).toBe(before)
  })

  it('removes single chips and clears the whole selection', async () => {
    window.history.replaceState(null, '', '/search#q=diabetes')
    const { user } = await renderRestored()

    await user.click(box('NCT01234567'))
    await user.click(box('NCT02345678'))
    await user.click(
      screen.getByRole('button', {
        name: 'Remove NCT01234567 from comparison',
      }),
    )
    expect(screen.getByText('Compare (1/3)')).toBeInTheDocument()
    expect(box('NCT01234567')).not.toBeChecked()
    expect(box('NCT02345678')).toBeChecked()

    await user.click(box('NCT01234567'))
    await user.click(screen.getByRole('button', { name: 'Clear' }))
    expect(screen.getByText('Compare (0/3)')).toBeInTheDocument()
    expect(box('NCT01234567')).not.toBeChecked()
    expect(box('NCT02345678')).not.toBeChecked()
    expect(screen.getByRole('button', { name: 'Compare trials' })).toBeDisabled()
    expect(screen.getByRole('button', { name: 'Clear' })).toBeDisabled()
  })

  it('restores a shared compare link once the search lands', async () => {
    window.history.replaceState(
      null,
      '',
      '/search#q=diabetes&c=NCT01234567,NCT02345678',
    )
    const { user } = await renderRestored()

    expect(screen.getByText('Compare (2/3)')).toBeInTheDocument()
    expect(box('NCT01234567')).toBeChecked()
    expect(box('NCT02345678')).toBeChecked()
    expect(
      screen.getByRole('button', {
        name: 'Remove NCT02345678 from comparison',
      }),
    ).toBeInTheDocument()

    await user.click(screen.getByRole('button', { name: 'Compare trials' }))
    expect(
      screen.getByRole('region', { name: 'Trial comparison' }),
    ).toBeInTheDocument()
  })

  it('keeps picks missing from new results as removable unavailable chips', async () => {
    window.history.replaceState(
      null,
      '',
      '/search#q=diabetes&c=NCT01234567,NCT09999999',
    )
    const { container, user } = await renderRestored()

    expect(container.textContent).toContain('unavailable in these results')
    expect(screen.getByText('Compare (2/3)')).toBeInTheDocument()
    // Only one pick resolves, so there is nothing to compare yet.
    expect(screen.getByRole('button', { name: 'Compare trials' })).toBeDisabled()

    await user.click(
      screen.getByRole('button', {
        name: 'Remove NCT09999999 from comparison',
      }),
    )
    expect(container.textContent).not.toContain('unavailable in these results')
    expect(screen.getByText('Compare (1/3)')).toBeInTheDocument()
  })
})

describe('SearchPage saved searches', () => {
  beforeEach(() => {
    // Clear everything, not just the saved-search key: an earlier test in
    // this file leaves the compact result view in storage, which renders
    // trial titles as table buttons instead of brief-card headings.
    window.localStorage.clear()
  })

  afterEach(() => {
    window.localStorage.removeItem(SAVED_SEARCHES_KEY)
  })

  const lastSearchParams = (fetchMock: ReturnType<typeof mockApi>) => {
    const calls = fetchMock.mock.calls
      .map(([input]) => String(input))
      .filter((url) => url.includes('/api/v1/search'))
    return new URL(calls[calls.length - 1]).searchParams
  }

  /** Opens the saved-searches disclosure, as a reader would. */
  async function openSavedSearches(
    user: ReturnType<typeof userEvent.setup>,
  ) {
    await user.click(screen.getByText(/Saved searches \(\d+\)/))
  }

  /** The saved-searches list element, for row-scoped queries. */
  function savedList(container: HTMLElement): HTMLElement {
    const list = container.querySelector('.saved-searches__list')
    expect(list).not.toBeNull()
    return list as HTMLElement
  }

  it('saves the current search to this device and lists it', async () => {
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

    await openSavedSearches(user)
    // No search has been run yet, so there is nothing to save.
    expect(
      screen.getByRole('button', { name: 'Save current search' }),
    ).toBeDisabled()
    expect(screen.getByText(/No saved searches yet/)).toBeInTheDocument()
    expect(
      screen.getByText(/Saved only in this browser on this device/),
    ).toBeInTheDocument()

    await user.type(screen.getByLabelText('Search clinical trials'), 'diabetes')
    await user.click(screen.getByRole('button', { name: 'Search' }))
    await screen.findByRole('heading', { name: /example therapy/i })

    const saveButton = screen.getByRole('button', {
      name: 'Save current search',
    })
    expect(saveButton).toBeEnabled()
    await user.click(saveButton)

    expect(screen.getByText(/Saved searches \(1\)/)).toBeInTheDocument()
    expect(screen.getByText('Saved search: diabetes')).toBeInTheDocument()
    const list = savedList(container)
    expect(within(list).getByText('diabetes')).toBeInTheDocument()
    expect(
      within(list).getByText(/No filters · Saved \d{4}-\d{2}-\d{2}/),
    ).toBeInTheDocument()
    expect(
      within(list).getByRole('button', { name: 'Restore diabetes' }),
    ).toBeInTheDocument()
    expect(
      within(list).getByRole('button', { name: 'Delete diabetes' }),
    ).toBeInTheDocument()

    const raw = window.localStorage.getItem(SAVED_SEARCHES_KEY) ?? ''
    const stored = JSON.parse(raw) as Array<Record<string, unknown>>
    expect(stored).toHaveLength(1)
    expect(Object.keys(stored[0]).sort()).toEqual([
      'id',
      'name',
      'params',
      'savedAt',
    ])
    expect(stored[0].params).toContain('q=diabetes')
    expect(raw.toLowerCase()).not.toContain('profile')
    expect(raw.toLowerCase()).not.toContain('notes')

    await expectNoA11yViolations(container)
  })

  it('restores the input, filters, request and hash of a saved search', async () => {
    const fetchMock = mockApi()
    const user = userEvent.setup()
    window.history.replaceState(
      null,
      '',
      '/search#q=diabetes&status=RECRUITING&age_years=40&sex=female',
    )
    render(
      <main>
        <SearchPage onOpenTrial={vi.fn()} />
      </main>,
    )
    await screen.findByRole('heading', { name: /example therapy/i })
    expect(screen.getByLabelText('Status')).toHaveValue('RECRUITING')

    await openSavedSearches(user)
    await user.click(
      screen.getByRole('button', { name: 'Save current search' }),
    )
    expect(screen.getByText(/Saved searches \(1\)/)).toBeInTheDocument()

    // Move away: clear every filter and search for something else.
    await user.selectOptions(screen.getByLabelText('Status'), '')
    await user.clear(screen.getByLabelText('Age (years)'))
    await user.selectOptions(screen.getByLabelText('Sex'), '')
    const input = screen.getByLabelText('Search clinical trials')
    await user.clear(input)
    await user.type(input, 'asthma')
    await user.click(screen.getByRole('button', { name: 'Search' }))
    await waitFor(() =>
      expect(lastSearchParams(fetchMock).get('q')).toContain('asthma'),
    )
    expect(screen.getByLabelText('Status')).toHaveValue('')
    expect(screen.getByLabelText('Age (years)')).toHaveValue(null)

    await user.click(
      screen.getByRole('button', { name: 'Restore diabetes' }),
    )

    await waitFor(() =>
      expect(screen.getByLabelText('Search clinical trials')).toHaveValue(
        'diabetes',
      ),
    )
    expect(screen.getByLabelText('Status')).toHaveValue('RECRUITING')
    expect(screen.getByLabelText('Age (years)')).toHaveValue(40)
    expect(screen.getByLabelText('Sex')).toHaveValue('female')

    await waitFor(() => {
      const params = lastSearchParams(fetchMock)
      expect(params.get('q')).toContain('diabetes')
      expect(params.get('q')).toContain('status:RECRUITING')
      expect(params.get('age_years')).toBe('40')
      expect(params.get('sex')).toBe('female')
    })

    // The debounced URL writer carries the restored state into the hash.
    await waitFor(
      () => {
        const params = new URLSearchParams(window.location.hash.slice(1))
        expect(params.get('q')).toBe('diabetes')
        expect(params.get('status')).toBe('RECRUITING')
        expect(params.get('age_years')).toBe('40')
        expect(params.get('sex')).toBe('female')
      },
      { timeout: 3000 },
    )
  })

  it('saves and restores the nearby point of a saved search', async () => {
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
    await screen.findByRole('heading', { name: /example therapy/i })

    await user.type(screen.getByLabelText('Latitude'), '51.05')
    await user.type(screen.getByLabelText('Longitude'), '3.71667')
    await user.type(screen.getByLabelText('Within km'), '25')
    await user.click(screen.getByRole('button', { name: 'Apply nearby' }))
    await waitFor(() =>
      expect(lastSearchParams(fetchMock).get('lat')).toBe('51.05'),
    )

    await openSavedSearches(user)
    await user.click(
      screen.getByRole('button', { name: 'Save current search' }),
    )
    expect(screen.getByText(/Saved searches \(1\)/)).toBeInTheDocument()

    // The stored params carry the compact geo point.
    const raw = window.localStorage.getItem(SAVED_SEARCHES_KEY) ?? ''
    const stored = JSON.parse(raw) as Array<{ params: string }>
    expect(new URLSearchParams(stored[0].params).get('geo')).toBe(
      '51.05,3.71667,25',
    )

    // Move away: remove the point with its chip, then restore the save.
    await user.click(
      screen.getByRole('button', {
        name: 'Remove nearby filter: Near 51.05, 3.71667 ± 25 km',
      }),
    )
    await waitFor(() =>
      expect(lastSearchParams(fetchMock).has('lat')).toBe(false),
    )

    await user.click(
      screen.getByRole('button', { name: 'Restore diabetes' }),
    )

    await waitFor(() => {
      const params = lastSearchParams(fetchMock)
      expect(params.get('lat')).toBe('51.05')
      expect(params.get('lon')).toBe('3.71667')
      expect(params.get('radius_km')).toBe('25')
    })
    expect(screen.getByLabelText('Latitude')).toHaveValue(51.05)
    expect(screen.getByLabelText('Longitude')).toHaveValue(3.71667)
    expect(screen.getByLabelText('Within km')).toHaveValue(25)
    expect(
      screen.getByRole('button', {
        name: 'Remove nearby filter: Near 51.05, 3.71667 ± 25 km',
      }),
    ).toBeInTheDocument()

    // The debounced URL writer carries the restored point into the hash.
    await waitFor(
      () => {
        const params = new URLSearchParams(window.location.hash.slice(1))
        expect(params.get('geo')).toBe('51.05,3.71667,25')
      },
      { timeout: 3000 },
    )
  })

  it('restores the compare picks of a saved search', async () => {
    const baseResult = searchResponse.results[0]
    const twoResponse = {
      ...searchResponse,
      results: [
        {
          ...baseResult,
          nct_id: 'NCT01234567',
          title: 'First saved compare trial',
        },
        {
          ...baseResult,
          nct_id: 'NCT02345678',
          title: 'Second saved compare trial',
        },
      ],
    }
    mockApi({ search: twoResponse })
    const user = userEvent.setup()
    window.history.replaceState(
      null,
      '',
      '/search#q=diabetes&c=NCT01234567,NCT02345678',
    )
    render(
      <main>
        <SearchPage onOpenTrial={vi.fn()} />
      </main>,
    )
    await screen.findByRole('checkbox', { name: 'Compare NCT01234567' })
    expect(screen.getByText('Compare (2/3)')).toBeInTheDocument()

    await openSavedSearches(user)
    await user.click(
      screen.getByRole('button', { name: 'Save current search' }),
    )

    const compareBar = screen.getByRole('group', {
      name: 'Compare selected trials',
    })
    await user.click(within(compareBar).getByRole('button', { name: 'Clear' }))
    expect(screen.getByText('Compare (0/3)')).toBeInTheDocument()

    const input = screen.getByLabelText('Search clinical trials')
    await user.clear(input)
    await user.type(input, 'asthma')
    await user.click(screen.getByRole('button', { name: 'Search' }))
    await screen.findByRole('heading', {
      name: 'First saved compare trial',
    })
    expect(screen.getByText('Compare (0/3)')).toBeInTheDocument()

    await user.click(
      screen.getByRole('button', { name: 'Restore diabetes' }),
    )

    await waitFor(() =>
      expect(screen.getByText('Compare (2/3)')).toBeInTheDocument(),
    )
    expect(
      screen.getByRole('checkbox', { name: 'Compare NCT01234567' }),
    ).toBeChecked()
    expect(
      screen.getByRole('checkbox', { name: 'Compare NCT02345678' }),
    ).toBeChecked()
  })

  it('deletes one saved search and clears the rest', async () => {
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

    await openSavedSearches(user)
    await user.type(screen.getByLabelText('Search clinical trials'), 'diabetes')
    await user.click(screen.getByRole('button', { name: 'Search' }))
    await screen.findByRole('heading', { name: /example therapy/i })
    await user.click(
      screen.getByRole('button', { name: 'Save current search' }),
    )

    const input = screen.getByLabelText('Search clinical trials')
    await user.clear(input)
    await user.type(input, 'asthma')
    await user.click(screen.getByRole('button', { name: 'Search' }))
    await user.click(
      screen.getByRole('button', { name: 'Save current search' }),
    )

    expect(screen.getByText(/Saved searches \(2\)/)).toBeInTheDocument()
    const rows = within(savedList(container)).getAllByRole('listitem')
    expect(rows).toHaveLength(2)
    // Newest first: the asthma search leads.
    expect(within(rows[0]).getByText('asthma')).toBeInTheDocument()
    expect(within(rows[1]).getByText('diabetes')).toBeInTheDocument()

    await user.click(
      screen.getByRole('button', { name: 'Delete asthma' }),
    )
    expect(screen.getByText(/Saved searches \(1\)/)).toBeInTheDocument()
    expect(
      screen.getByText('Deleted saved search: asthma'),
    ).toBeInTheDocument()
    expect(within(savedList(container)).getByText('diabetes')).toBeInTheDocument()
    expect(
      within(savedList(container)).queryByText('asthma'),
    ).not.toBeInTheDocument()

    await user.click(screen.getByRole('button', { name: 'Clear all' }))
    expect(screen.getByText(/Saved searches \(0\)/)).toBeInTheDocument()
    expect(screen.getByText(/No saved searches yet/)).toBeInTheDocument()
    expect(
      JSON.parse(window.localStorage.getItem(SAVED_SEARCHES_KEY) ?? '[]'),
    ).toEqual([])
  })

  it('still saves in-session when storage throws', async () => {
    vi.spyOn(Storage.prototype, 'getItem').mockImplementation(() => {
      throw new Error('storage disabled')
    })
    vi.spyOn(Storage.prototype, 'setItem').mockImplementation(() => {
      throw new Error('storage disabled')
    })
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
    await user.type(screen.getByLabelText('Search clinical trials'), 'diabetes')
    await user.click(screen.getByRole('button', { name: 'Search' }))
    await screen.findByRole('heading', { name: /example therapy/i })

    await openSavedSearches(user)
    await user.click(
      screen.getByRole('button', { name: 'Save current search' }),
    )

    expect(screen.getByText(/Saved searches \(1\)/)).toBeInTheDocument()
    expect(screen.getByText('Saved search: diabetes')).toBeInTheDocument()
    expect(
      within(savedList(container)).getByText('diabetes'),
    ).toBeInTheDocument()
  })
})
