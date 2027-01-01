import { describe, expect, it } from 'vitest'
import { searchQueryParams, searchUrl, trialFhirUrl } from './api'

describe('searchQueryParams', () => {
  it('carries the query, page size and attribute filters', () => {
    const params = searchQueryParams('breast cancer', 25, {
      ageYears: 40,
      sex: 'female',
    })

    expect(params.get('q')).toBe('breast cancer')
    expect(params.get('k')).toBe('25')
    expect(params.get('age_years')).toBe('40')
    expect(params.get('sex')).toBe('female')
    // Omitted options keep the server defaults.
    expect(params.get('rerank')).toBeNull()
    expect(params.get('expand')).toBeNull()
    expect(params.get('sort')).toBeNull()
    expect(params.get('format')).toBeNull()
  })

  it('spells toggles on/off and passes sort and format through', () => {
    const params = searchQueryParams('diabetes', 10, {}, {
      rerank: true,
      expand: false,
      sort: 'start_date',
      format: 'csv',
    })

    expect(params.get('rerank')).toBe('on')
    expect(params.get('expand')).toBe('off')
    expect(params.get('sort')).toBe('start_date')
    expect(params.get('format')).toBe('csv')
  })
})

describe('searchUrl', () => {
  it('builds the export URL of the search endpoint', () => {
    const url = new URL(
      searchUrl('diabetes', 100, { ageYears: 60 }, {
        format: 'trec',
        sort: 'enrollment',
        rerank: false,
      }),
    )

    expect(url.pathname).toBe('/api/v1/search')
    expect(url.searchParams.get('q')).toBe('diabetes')
    expect(url.searchParams.get('k')).toBe('100')
    expect(url.searchParams.get('age_years')).toBe('60')
    expect(url.searchParams.get('format')).toBe('trec')
    expect(url.searchParams.get('sort')).toBe('enrollment')
    expect(url.searchParams.get('rerank')).toBe('off')
  })
})

describe('trialFhirUrl', () => {
  it('builds the FHIR export URL of one trial', () => {
    const url = new URL(trialFhirUrl('NCT01234567'))

    expect(url.pathname).toBe('/api/v1/trial/NCT01234567/fhir')
  })
})
