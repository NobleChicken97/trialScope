import { describe, expect, it } from 'vitest'
import { EMPTY_FILTERS, activeFilters, composeQuery } from './filters'

describe('composeQuery', () => {
  it('returns the trimmed free-text query when no filter is selected', () => {
    expect(composeQuery('  diabetes  ', EMPTY_FILTERS)).toBe('diabetes')
  })

  it('appends one clause per filter in status, phase, country order', () => {
    expect(
      composeQuery('diabetes', {
        status: 'RECRUITING',
        phase: 'PHASE3',
        country: 'India',
      }),
    ).toBe('diabetes status:RECRUITING phase:PHASE3 country:India')
  })

  it('quotes filter values that contain whitespace', () => {
    expect(
      composeQuery('', { ...EMPTY_FILTERS, country: 'United States' }),
    ).toBe('country:"United States"')
  })

  it('returns an empty string with no text and no filters', () => {
    expect(composeQuery('   ', EMPTY_FILTERS)).toBe('')
  })
})

describe('activeFilters', () => {
  it('lists selected filters with their display labels', () => {
    const active = activeFilters({
      status: 'RECRUITING',
      phase: '',
      country: 'India',
    })
    expect(active.map((filter) => `${filter.label}: ${filter.optionLabel}`)).toEqual([
      'Status: Recruiting',
      'Country: India',
    ])
  })
})
