import { describe, expect, it } from 'vitest'
import {
  DEFAULT_SEARCH_K,
  NOTES_URL_LIMIT,
  hashParams,
  matchStateFromParams,
  matchStateToParams,
  searchStateFromParams,
  searchStateToParams,
  writeHashParams,
} from './urlstate'
import { EMPTY_FILTERS } from './filters'

describe('hashParams', () => {
  it('reads the current state fragment (`#q=...`)', () => {
    const params = hashParams('#q=breast+cancer&k=5')
    expect(params.get('q')).toBe('breast cancer')
    expect(params.get('k')).toBe('5')
  })

  it('still reads the legacy route-plus-query hash', () => {
    const params = hashParams('#/search?q=breast+cancer&k=5')
    expect(params.get('q')).toBe('breast cancer')
    expect(params.get('k')).toBe('5')
  })

  it('returns an empty set for a hash without a query string', () => {
    expect(hashParams('#/match').toString()).toBe('')
    expect(hashParams('').toString()).toBe('')
  })
})

describe('writeHashParams', () => {
  it('writes the clean path and keeps state in the fragment', () => {
    window.history.replaceState(null, '', '/')

    writeHashParams('search', new URLSearchParams('q=diabetes'))
    expect(window.location.pathname).toBe('/search')
    expect(window.location.hash).toBe('#q=diabetes')

    writeHashParams('match', new URLSearchParams('p=%7B%22a%22%3A45%7D'))
    expect(window.location.pathname).toBe('/match')
    expect(window.location.hash).toBe('#p=%7B%22a%22%3A45%7D')

    writeHashParams('about', new URLSearchParams())
    expect(window.location.pathname).toBe('/about')
    expect(window.location.hash).toBe('')
  })

  it('keeps the canonical root when a search has no state', () => {
    window.history.replaceState(null, '', '/search#q=diabetes')

    writeHashParams('search', new URLSearchParams())

    expect(window.location.pathname).toBe('/')
    expect(window.location.hash).toBe('')
  })
})

describe('search URL state', () => {
  const fullState = {
    query: 'diabetes',
    filters: {
      status: 'RECRUITING',
      phase: 'PHASE3',
      country: 'United States',
      age: '40',
      sex: 'female',
    },
    compare: ['NCT01234567', 'NCT02345678'],
    k: 25,
    rerank: true,
    expand: true,
    sort: 'enrollment' as const,
  }

  it('round-trips the full search state', () => {
    const params = searchStateToParams(fullState)

    expect(params.get('q')).toBe('diabetes')
    expect(params.get('status')).toBe('RECRUITING')
    expect(params.get('phase')).toBe('PHASE3')
    expect(params.get('country')).toBe('United States')
    expect(params.get('age_years')).toBe('40')
    expect(params.get('sex')).toBe('female')
    expect(params.get('k')).toBe('25')
    expect(params.get('rerank')).toBe('1')
    expect(params.get('expand')).toBe('1')
    expect(params.get('sort')).toBe('enrollment')
    expect(params.get('c')).toBe('NCT01234567,NCT02345678')

    expect(searchStateFromParams(params)).toEqual(fullState)
  })

  it('round-trips the compare selection on its own', () => {
    const params = searchStateToParams({
      query: 'diabetes',
      filters: EMPTY_FILTERS,
      compare: ['NCT01234567'],
      k: DEFAULT_SEARCH_K,
      rerank: false,
      expand: false,
      sort: 'relevance',
    })
    expect(params.get('c')).toBe('NCT01234567')
    expect(searchStateFromParams(params).compare).toEqual(['NCT01234567'])
  })

  it('omits c when the compare selection is empty', () => {
    const params = searchStateToParams({
      query: 'diabetes',
      filters: EMPTY_FILTERS,
      compare: [],
      k: DEFAULT_SEARCH_K,
      rerank: false,
      expand: false,
      sort: 'relevance',
    })
    expect(params.has('c')).toBe(false)
    expect(searchStateFromParams(params).compare).toEqual([])
  })

  it('keeps only valid compare ids, deduped and capped at three', () => {
    const params = new URLSearchParams(
      'c=NCT01234567,NCT01234567,bogus,NCT1234567,NCT02345678,NCT03456789,NCT04567890',
    )
    expect(searchStateFromParams(params).compare).toEqual([
      'NCT01234567',
      'NCT02345678',
      'NCT03456789',
    ])
    // Serializing applies the same discipline to in-memory state.
    const messy = searchStateToParams({
      query: '',
      filters: EMPTY_FILTERS,
      compare: ['bogus', 'NCT01234567', 'NCT01234567', 'NCT02345678'],
      k: DEFAULT_SEARCH_K,
      rerank: false,
      expand: false,
      sort: 'relevance',
    })
    expect(messy.get('c')).toBe('NCT01234567,NCT02345678')
  })

  it('omits defaults from the URL', () => {
    const params = searchStateToParams({
      query: '',
      filters: EMPTY_FILTERS,
      compare: [],
      k: DEFAULT_SEARCH_K,
      rerank: false,
      expand: false,
      sort: 'relevance',
    })
    expect(params.toString()).toBe('')
  })

  it('trims the query and keeps a one-sided filter', () => {
    const params = searchStateToParams({
      query: '  asthma  ',
      filters: { ...EMPTY_FILTERS, country: 'India' },
      compare: [],
      k: DEFAULT_SEARCH_K,
      rerank: false,
      expand: false,
      sort: 'relevance',
    })
    expect(params.get('q')).toBe('asthma')
    expect(searchStateFromParams(params)).toEqual({
      query: 'asthma',
      filters: { ...EMPTY_FILTERS, country: 'India' },
      compare: [],
      k: DEFAULT_SEARCH_K,
      rerank: false,
      expand: false,
      sort: 'relevance',
    })
  })

  it('ignores unknown parameters and invalid values', () => {
    const params = new URLSearchParams(
      'q=diabetes&status=NOPE&phase=PHASE9&age_years=500&sex=robot&k=0&rerank=maybe&sort=sideways&utm_source=x',
    )
    expect(searchStateFromParams(params)).toEqual({
      query: 'diabetes',
      filters: { ...EMPTY_FILTERS },
      compare: [],
      k: DEFAULT_SEARCH_K,
      rerank: false,
      expand: false,
      sort: 'relevance',
    })
  })

  it('keeps each sort the server accepts and drops the rest', () => {
    expect(searchStateFromParams(new URLSearchParams('sort=start_date')).sort).toBe(
      'start_date',
    )
    expect(searchStateFromParams(new URLSearchParams('sort=enrollment')).sort).toBe(
      'enrollment',
    )
    expect(searchStateFromParams(new URLSearchParams('sort=bogus')).sort).toBe(
      'relevance',
    )
  })

  it('clamps k to the range the API accepts', () => {
    expect(searchStateFromParams(new URLSearchParams('k=100')).k).toBe(100)
    expect(searchStateFromParams(new URLSearchParams('k=101')).k).toBe(
      DEFAULT_SEARCH_K,
    )
    expect(searchStateFromParams(new URLSearchParams('k=-2')).k).toBe(
      DEFAULT_SEARCH_K,
    )
  })
})

describe('match URL state', () => {
  const profile = {
    age_years: 45,
    sex: 'female' as const,
    conditions: ['breast cancer'],
    medications: ['metformin'],
    biomarkers: ['EGFR T790M'],
    labs: [{ name: 'creatinine', value: 1.2, unit: 'mg/dL' }],
    performance_status: 1,
    pregnant: false,
    notes: 'Looking for trials near home',
  }

  it('round-trips a profile with compact keys', () => {
    const params = matchStateToParams({ profile, includeNotes: true })
    const raw = params.get('p') ?? ''

    expect(raw).toContain('"a":45')
    expect(raw).toContain('"ps":1')
    expect(raw).not.toContain('age_years')

    expect(matchStateFromParams(params)).toEqual({
      profile,
      includeNotes: true,
    })
  })

  it('round-trips biomarkers under the compact b key', () => {
    const params = matchStateToParams({
      profile: { biomarkers: ['EGFR T790M'] },
      includeNotes: false,
    })
    expect(params.get('p')).toContain('"b":["EGFR T790M"]')
    expect(matchStateFromParams(params).profile).toEqual({
      biomarkers: ['EGFR T790M'],
    })
  })

  it('drops invalid biomarkers and keeps the valid string entries', () => {
    const params = new URLSearchParams({
      p: JSON.stringify({ b: [1, 'EGFR T790M', ''] }),
    })
    expect(matchStateFromParams(params).profile).toEqual({
      biomarkers: ['EGFR T790M'],
    })

    const notAList = new URLSearchParams({
      p: JSON.stringify({ b: 'EGFR T790M' }),
    })
    expect(matchStateFromParams(notAList)).toEqual({
      profile: {},
      includeNotes: false,
    })
  })

  it('drops notes unless they are explicitly included', () => {
    const params = matchStateToParams({ profile, includeNotes: false })
    expect(params.get('p')).not.toContain('Looking')

    const state = matchStateFromParams(params)
    expect(state.includeNotes).toBe(false)
    expect(state.profile.notes).toBeUndefined()
    expect(state.profile.age_years).toBe(45)
  })

  it('caps shared notes at the URL limit', () => {
    const longNotes = 'x'.repeat(NOTES_URL_LIMIT + 500)
    const params = matchStateToParams({
      profile: { notes: longNotes },
      includeNotes: true,
    })
    expect(matchStateFromParams(params).profile.notes).toHaveLength(
      NOTES_URL_LIMIT,
    )
  })

  it('writes nothing for an empty profile', () => {
    expect(matchStateToParams({ profile: {}, includeNotes: true }).toString()).toBe(
      '',
    )
  })

  it('ignores malformed profile JSON', () => {
    expect(matchStateFromParams(new URLSearchParams({ p: '{oops' }))).toEqual({
      profile: {},
      includeNotes: false,
    })
    expect(matchStateFromParams(new URLSearchParams({ p: '"text"' }))).toEqual({
      profile: {},
      includeNotes: false,
    })
    expect(matchStateFromParams(new URLSearchParams({ p: 'null' }))).toEqual({
      profile: {},
      includeNotes: false,
    })
  })

  it('ignores invalid fields and keeps the valid ones', () => {
    const params = new URLSearchParams({
      p: JSON.stringify({
        a: 500,
        s: 'robot',
        ps: 9,
        pr: 'yes',
        c: [1, 'ok'],
        l: [{ n: '', v: 1, u: '' }],
      }),
    })
    expect(matchStateFromParams(params)).toEqual({
      profile: { conditions: ['ok'] },
      includeNotes: false,
    })
  })
})
