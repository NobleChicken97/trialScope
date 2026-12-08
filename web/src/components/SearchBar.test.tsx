import { act, fireEvent, render, screen, waitFor, within } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { describe, expect, it, vi } from 'vitest'
import { SUGGEST_DEBOUNCE_MS } from '../lib/suggest'
import { expectNoA11yViolations } from '../test/a11y'
import { SAFETY, jsonResponse, mockApi } from '../test/helpers'
import { SearchBar } from './SearchBar'

/** One suggest suggestion, with defaults for the fields a test does not care about. */
function suggestion(
  term: string,
  source: 'concept' | 'index' = 'index',
  docFreq = 10,
) {
  return { term, source, doc_freq: docFreq }
}

/** URLs of the suggest requests among the fetch mock calls. */
function suggestCalls(fetchMock: ReturnType<typeof mockApi>): string[] {
  return fetchMock.mock.calls
    .map(([input]) => String(input))
    .filter((url) => url.includes('/api/v1/suggest'))
}

describe('SearchBar autocomplete', () => {
  it('debounces the suggest request and skips tokens shorter than two characters', async () => {
    vi.useFakeTimers()
    try {
      const fetchMock = mockApi({
        suggest: {
          suggestions: [suggestion('breast')],
          took_ms: 1,
          safety: SAFETY,
        },
      })
      render(<SearchBar onSearch={vi.fn()} />)
      const input = screen.getByLabelText('Search clinical trials')

      // One character: below the endpoint minimum, no request at all.
      fireEvent.change(input, { target: { value: 'b' } })
      await act(async () => {
        await vi.advanceTimersByTimeAsync(SUGGEST_DEBOUNCE_MS)
      })
      expect(suggestCalls(fetchMock)).toHaveLength(0)

      // Two characters: the request waits for the debounce to elapse.
      fireEvent.change(input, { target: { value: 'br' } })
      expect(suggestCalls(fetchMock)).toHaveLength(0)
      await act(async () => {
        await vi.advanceTimersByTimeAsync(SUGGEST_DEBOUNCE_MS - 1)
      })
      expect(suggestCalls(fetchMock)).toHaveLength(0)
      await act(async () => {
        await vi.advanceTimersByTimeAsync(1)
      })

      expect(suggestCalls(fetchMock)).toHaveLength(1)
      const url = new URL(suggestCalls(fetchMock)[0])
      expect(url.searchParams.get('q')).toBe('br')
      expect(url.searchParams.get('limit')).toBe('8')
    } finally {
      vi.useRealTimers()
    }
  })

  it('navigates the listbox with the keyboard and inserts the chosen term', async () => {
    mockApi({
      suggest: {
        suggestions: [
          suggestion('breast', 'concept', 120),
          suggestion('breast cancer', 'index', 45),
        ],
        took_ms: 1,
        safety: SAFETY,
      },
    })
    const user = userEvent.setup()
    const { container } = render(<SearchBar onSearch={vi.fn()} />)
    const input = screen.getByLabelText('Search clinical trials')

    await user.type(input, 'bre')
    const listbox = await screen.findByRole('listbox', { name: 'Suggestions' })
    const options = within(listbox).getAllByRole('option')
    expect(options).toHaveLength(2)
    // The source is a subtle chip; the frequency is on hover and for AT only.
    expect(options[0]).toHaveTextContent('concept')
    expect(options[0].getAttribute('title')).toContain('120')
    expect(options[0].getAttribute('aria-label')).toContain('120')

    await user.keyboard('{ArrowDown}')
    expect(options[0]).toHaveAttribute('aria-selected', 'true')
    expect(input).toHaveAttribute('aria-activedescendant', options[0].id)

    await user.keyboard('{ArrowDown}')
    expect(options[1]).toHaveAttribute('aria-selected', 'true')

    await user.keyboard('{ArrowUp}')
    expect(options[0]).toHaveAttribute('aria-selected', 'true')

    await expectNoA11yViolations(container)

    await user.keyboard('{Enter}')
    expect(input).toHaveValue('breast')
    expect(screen.queryByRole('listbox')).not.toBeInTheDocument()
  })

  it('replaces only the last token when a suggestion is picked', async () => {
    mockApi({
      suggest: { suggestions: [suggestion('diabetes')], took_ms: 1, safety: SAFETY },
    })
    const user = userEvent.setup()
    render(<SearchBar onSearch={vi.fn()} />)
    const input = screen.getByLabelText('Search clinical trials')

    await user.type(input, 'breast dia')
    await screen.findByRole('listbox')
    await user.keyboard('{ArrowDown}{Enter}')

    expect(input).toHaveValue('breast diabetes')
  })

  it('inserts a clicked suggestion', async () => {
    mockApi({
      suggest: { suggestions: [suggestion('breast')], took_ms: 1, safety: SAFETY },
    })
    const user = userEvent.setup()
    render(<SearchBar onSearch={vi.fn()} />)
    const input = screen.getByLabelText('Search clinical trials')

    await user.type(input, 'bre')
    const option = await screen.findByRole('option')
    await user.click(option)

    expect(input).toHaveValue('breast')
    expect(screen.queryByRole('listbox')).not.toBeInTheDocument()
  })

  it('closes the list with Escape and keeps the typed text', async () => {
    mockApi({
      suggest: { suggestions: [suggestion('breast')], took_ms: 1, safety: SAFETY },
    })
    const user = userEvent.setup()
    render(<SearchBar onSearch={vi.fn()} />)
    const input = screen.getByLabelText('Search clinical trials')

    await user.type(input, 'bre')
    await screen.findByRole('listbox')
    await user.keyboard('{Escape}')

    expect(screen.queryByRole('listbox')).not.toBeInTheDocument()
    expect(input).toHaveValue('bre')
  })

  it('aborts the in-flight request when the input changes', async () => {
    const signals: Array<AbortSignal | undefined> = []
    const fetchMock = vi.fn(
      async (_input: RequestInfo | URL, init?: RequestInit): Promise<Response> => {
        signals.push(init?.signal ?? undefined)
        // The first request never settles: only an abort can end it.
        if (signals.length === 1) return new Promise<Response>(() => {})
        return jsonResponse({
          suggestions: [suggestion('breathe')],
          took_ms: 1,
          safety: SAFETY,
        })
      },
    )
    vi.stubGlobal('fetch', fetchMock)
    const user = userEvent.setup()
    render(<SearchBar onSearch={vi.fn()} />)
    const input = screen.getByLabelText('Search clinical trials')

    await user.type(input, 'br')
    await waitFor(() => expect(signals).toHaveLength(1))
    await user.type(input, 'e')
    await waitFor(() => expect(signals).toHaveLength(2))

    expect(signals[0]?.aborted).toBe(true)
    expect(signals[1]?.aborted).toBe(false)
  })

  it('stays silent when the suggest endpoint fails', async () => {
    const fetchMock = vi.fn(async (): Promise<Response> => {
      throw new Error('network down')
    })
    vi.stubGlobal('fetch', fetchMock)
    const user = userEvent.setup()
    render(<SearchBar onSearch={vi.fn()} />)
    const input = screen.getByLabelText('Search clinical trials')

    await user.type(input, 'bre')
    await waitFor(() => expect(fetchMock).toHaveBeenCalled())
    // Let the rejection and the state updates it would cause settle.
    await act(async () => {
      for (let turn = 0; turn < 5; turn += 1) await Promise.resolve()
    })

    expect(screen.queryByRole('listbox')).not.toBeInTheDocument()
    expect(screen.queryByRole('alert')).not.toBeInTheDocument()
    expect(input).toHaveAttribute('aria-expanded', 'false')
  })
})
