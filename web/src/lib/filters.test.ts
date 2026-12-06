import { describe, expect, it } from 'vitest'
import {
  EMPTY_FILTERS,
  activeFilters,
  composeQuery,
  searchParams,
} from './filters'

describe('composeQuery', () => {
  it('returns the trimmed free-text query when no filter is selected', () => {
    expect(composeQuery('  diabetes  ', EMPTY_FILTERS)).toBe('diabetes')
  })

  it('appends one clause per filter in status, phase, country order', () => {
    expect(
      composeQuery('diabetes', {
        ...EMPTY_FILTERS,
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

  it('does not put age or sex in the query text', () => {
    expect(
      composeQuery('diabetes', {
        ...EMPTY_FILTERS,
        age: '40',
        sex: 'female',
      }),
    ).toBe('diabetes')
  })

  it('returns an empty string with no text and no filters', () => {
    expect(composeQuery('   ', EMPTY_FILTERS)).toBe('')
  })
})

describe('searchParams', () => {
  it('is empty with no parameter filters selected', () => {
    expect(searchParams(EMPTY_FILTERS)).toEqual({})
  })

  it('composes age in years and sex', () => {
    expect(searchParams({ ...EMPTY_FILTERS, age: '40', sex: 'female' })).toEqual({
      ageYears: 40,
      sex: 'female',
    })
  })

  it('keeps age 0', () => {
    expect(searchParams({ ...EMPTY_FILTERS, age: '0' })).toEqual({ ageYears: 0 })
  })

  it('leaves out an age that is not a whole number in range', () => {
    expect(searchParams({ ...EMPTY_FILTERS, age: '40.5' })).toEqual({})
    expect(searchParams({ ...EMPTY_FILTERS, age: '-1' })).toEqual({})
    expect(searchParams({ ...EMPTY_FILTERS, age: '121' })).toEqual({})
    expect(searchParams({ ...EMPTY_FILTERS, age: 'abc' })).toEqual({})
  })
})

describe('activeFilters', () => {
  it('lists selected filters with their display labels', () => {
    const active = activeFilters({
      ...EMPTY_FILTERS,
      status: 'RECRUITING',
      country: 'India',
    })
    expect(active.map((filter) => `${filter.label}: ${filter.optionLabel}`)).toEqual([
      'Status: Recruiting',
      'Country: India',
    ])
  })

  it('lists age and sex after the query filters', () => {
    const active = activeFilters({
      ...EMPTY_FILTERS,
      status: 'RECRUITING',
      age: '40',
      sex: 'male',
    })
    expect(active.map((filter) => `${filter.label}: ${filter.optionLabel}`)).toEqual([
      'Status: Recruiting',
      'Age: 40 years',
      'Sex: Male',
    ])
  })
})
