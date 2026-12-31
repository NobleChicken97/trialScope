import { act, renderHook } from '@testing-library/react'
import { beforeEach, describe, expect, it, vi } from 'vitest'
import { EMPTY_FILTERS } from './filters'
import {
  MAX_SAVED_SEARCHES,
  SAVED_SEARCHES_KEY,
  clearSavedSearches,
  deleteSavedSearch,
  readSavedSearches,
  saveSavedSearch,
  stateFromSavedSearch,
  useSavedSearches,
} from './savedSearches'
import type { SavedSearch } from './savedSearches'
import { DEFAULT_SEARCH_K, searchStateToParams } from './urlstate'
import type { SearchUrlState } from './urlstate'

function stateWith(
  query: string,
  overrides: Partial<SearchUrlState> = {},
): SearchUrlState {
  return {
    query,
    filters: { ...EMPTY_FILTERS },
    compare: [],
    k: DEFAULT_SEARCH_K,
    rerank: false,
    expand: false,
    sort: 'relevance',
    ...overrides,
  }
}

/** Entries exactly as storage holds them (post-save). */
function storedEntries(): SavedSearch[] {
  const raw = window.localStorage.getItem(SAVED_SEARCHES_KEY)
  return raw === null ? [] : (JSON.parse(raw) as SavedSearch[])
}

describe('savedSearches storage', () => {
  beforeEach(() => {
    window.localStorage.clear()
    // Refresh the in-session snapshot from the cleared storage.
    readSavedSearches()
  })

  it('round-trips a saved search through storage', () => {
    const state = stateWith('diabetes', {
      filters: {
        status: 'RECRUITING',
        phase: 'PHASE3',
        country: 'India',
        age: '40',
        sex: 'female',
      },
      compare: ['NCT01234567', 'NCT02345678'],
      k: 25,
      rerank: true,
      expand: true,
      sort: 'enrollment',
    })

    const entry = saveSavedSearch(state)

    expect(entry).not.toBeNull()
    expect(entry?.name).toBe('diabetes')
    expect(entry?.params).toBe(searchStateToParams(state).toString())
    expect(typeof entry?.id).toBe('string')
    expect(entry?.id).not.toBe('')
    expect(entry?.savedAt).toBeGreaterThan(0)
    expect(readSavedSearches()).toEqual([entry])
    expect(storedEntries()).toEqual([entry])
    expect(stateFromSavedSearch(entry!)).toEqual(state)
  })

  it('reads corrupt or non-list storage as an empty list', () => {
    window.localStorage.setItem(SAVED_SEARCHES_KEY, '{not json')
    expect(readSavedSearches()).toEqual([])

    window.localStorage.setItem(SAVED_SEARCHES_KEY, '{"searches":[]}')
    expect(readSavedSearches()).toEqual([])

    window.localStorage.setItem(SAVED_SEARCHES_KEY, 'null')
    expect(readSavedSearches()).toEqual([])
  })

  it('drops malformed entries and normalizes params through the URL parsers', () => {
    window.localStorage.setItem(
      SAVED_SEARCHES_KEY,
      JSON.stringify([
        // Bad status is dropped by normalization; the rest survives.
        {
          id: 'a',
          name: 'diabetes',
          params: 'q=diabetes&status=BOGUS&phase=PHASE3',
          savedAt: 1,
        },
        // Nothing survives normalization: dropped entirely.
        { id: 'b', name: 'only bogus', params: 'status=BOGUS', savedAt: 2 },
        // Compare ids are validated and capped at three.
        {
          id: 'c',
          name: 'compare cap',
          params: 'q=asthma&c=NCT01234567,NCT02345678,NCT03456789,NCT04567890,nope',
          savedAt: 3,
        },
        // Non-string id, missing fields, non-objects: all dropped.
        { id: 42, name: 'bad id', params: 'q=x', savedAt: 4 },
        { name: 'no id', params: 'q=y', savedAt: 5 },
        { id: 'd', params: 'q=z', savedAt: 6 },
        { id: 'e', name: 'no params', savedAt: 7 },
        'string entry',
        null,
        // Duplicate of the first entry after normalization: first wins.
        {
          id: 'f',
          name: 'duplicate',
          params: 'q=diabetes&phase=PHASE3',
          savedAt: 8,
        },
      ]),
    )

    const read = readSavedSearches()

    expect(read.map((entry) => entry.id)).toEqual(['a', 'c'])
    expect(read[0].params).toBe('q=diabetes&phase=PHASE3')
    expect(read[1].params).toBe(
      'q=asthma&c=NCT01234567%2CNCT02345678%2CNCT03456789',
    )
  })

  it('dedupes by params: re-saving moves the entry to the front', () => {
    const first = saveSavedSearch(stateWith('diabetes'))
    saveSavedSearch(stateWith('asthma'))
    const again = saveSavedSearch(stateWith('diabetes'))

    const read = readSavedSearches()
    expect(read.map((entry) => entry.name)).toEqual(['diabetes', 'asthma'])
    expect(read).toHaveLength(2)
    expect(again?.id).toBe(first?.id)
    expect(again?.savedAt).toBeGreaterThanOrEqual(first?.savedAt ?? 0)
    expect(storedEntries()).toEqual(read)
  })

  it('evicts the oldest entry past the cap', () => {
    for (let index = 0; index < MAX_SAVED_SEARCHES + 1; index += 1) {
      saveSavedSearch(stateWith(`query${index}`))
    }

    const read = readSavedSearches()
    expect(read).toHaveLength(MAX_SAVED_SEARCHES)
    expect(read[0].name).toBe(`query${MAX_SAVED_SEARCHES}`)
    expect(read[read.length - 1].name).toBe('query1')
    expect(read.some((entry) => entry.name === 'query0')).toBe(false)
  })

  it('deletes by id and clears the whole list', () => {
    const diabetes = saveSavedSearch(stateWith('diabetes'))
    const asthma = saveSavedSearch(stateWith('asthma'))

    deleteSavedSearch(diabetes!.id)
    expect(readSavedSearches()).toEqual([asthma])

    deleteSavedSearch('no-such-id')
    expect(readSavedSearches()).toEqual([asthma])

    clearSavedSearches()
    expect(readSavedSearches()).toEqual([])
    expect(storedEntries()).toEqual([])
  })

  it('names entries from the query, capped, with a fallback', () => {
    const long = saveSavedSearch(stateWith('x'.repeat(60)))
    expect(long?.name).toBe('x'.repeat(48))

    const fallback = saveSavedSearch(
      stateWith('', { filters: { ...EMPTY_FILTERS, status: 'RECRUITING' } }),
    )
    expect(fallback?.name).toBe('Search')
    expect(fallback?.params).toBe('status=RECRUITING')
  })

  it('stores search state only: no profile, notes or medication keys', () => {
    saveSavedSearch(
      stateWith('diabetes', {
        filters: { ...EMPTY_FILTERS, sex: 'female', age: '40' },
      }),
    )

    const raw = window.localStorage.getItem(SAVED_SEARCHES_KEY) ?? ''
    const [stored] = storedEntries()
    expect(Object.keys(stored).sort()).toEqual([
      'id',
      'name',
      'params',
      'savedAt',
    ])
    expect(raw.toLowerCase()).not.toContain('profile')
    expect(raw.toLowerCase()).not.toContain('notes')
    expect(raw.toLowerCase()).not.toContain('medication')
    expect(raw.toLowerCase()).not.toContain('conditions')
  })

  it('keeps the in-session list when storage throws on read and write', () => {
    vi.spyOn(Storage.prototype, 'getItem').mockImplementation(() => {
      throw new Error('storage disabled')
    })
    vi.spyOn(Storage.prototype, 'setItem').mockImplementation(() => {
      throw new Error('storage disabled')
    })

    const { result } = renderHook(() => useSavedSearches())
    expect(result.current).toEqual([])

    let entry: SavedSearch | null = null
    act(() => {
      entry = saveSavedSearch(stateWith('diabetes'))
    })
    expect(entry).not.toBeNull()
    expect(result.current.map((saved) => saved.name)).toEqual(['diabetes'])
    // Even a fresh read reports the in-memory entry, not the refusal.
    expect(readSavedSearches().map((saved) => saved.name)).toEqual([
      'diabetes',
    ])

    act(() => {
      deleteSavedSearch(entry!.id)
    })
    expect(result.current).toEqual([])
  })
})
