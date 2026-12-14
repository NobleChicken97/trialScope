import { describe, expect, it } from 'vitest'
import type { TermExplanation } from '../api'
import {
  contributionShare,
  expansions,
  fieldLabel,
  topContributions,
  topFieldContributions,
} from './explanation'

const diabetes: TermExplanation[] = [
  {
    term: 'diabetes',
    field: 'brief_title',
    idf: 1.829,
    tf: 1,
    contribution: 4.584245,
    weight: 1,
  },
  {
    term: 'diabetes',
    field: 'official_title',
    idf: 1.829,
    tf: 1,
    contribution: 5.0525146,
    weight: 1,
  },
  {
    term: 'diabetes',
    field: 'eligibility_text',
    idf: 1.829,
    tf: 3,
    contribution: 5.332141,
    weight: 1,
  },
]

describe('fieldLabel', () => {
  it('maps the documented API field names to reader-facing labels', () => {
    expect(fieldLabel('brief_title')).toBe('Title')
    expect(fieldLabel('official_title')).toBe('Official title')
    expect(fieldLabel('summary')).toBe('Summary')
    expect(fieldLabel('description')).toBe('Description')
    expect(fieldLabel('conditions')).toBe('Conditions')
    expect(fieldLabel('interventions')).toBe('Interventions')
    expect(fieldLabel('eligibility')).toBe('Eligibility')
    expect(fieldLabel('criteria')).toBe('Eligibility')
  })

  it('title-cases unknown fields instead of leaking index tokens', () => {
    expect(fieldLabel('mesh_conditions')).toBe('Mesh conditions')
    expect(fieldLabel('eligibility_text')).toBe('Eligibility text')
    expect(fieldLabel('some-new_field')).toBe('Some new field')
    expect(fieldLabel('  SUMMARY  ')).toBe('Summary')
  })

  it('never throws on missing or empty fields', () => {
    expect(() => fieldLabel(undefined)).not.toThrow()
    expect(() => fieldLabel(null)).not.toThrow()
    expect(fieldLabel('')).toBe('Field')
    expect(fieldLabel('   ')).toBe('Field')
    expect(fieldLabel('___')).toBe('Field')
  })
})

describe('contributionShare', () => {
  it('returns the contribution divided by a positive score', () => {
    expect(contributionShare(5, 20)).toBe(0.25)
    expect(contributionShare(20, 20)).toBe(1)
  })

  it('returns 0 for a zero or negative score, never NaN or Infinity', () => {
    expect(contributionShare(5, 0)).toBe(0)
    expect(contributionShare(5, -10)).toBe(0)
    expect(contributionShare(0, 0)).toBe(0)
    const zero = contributionShare(5, 0)
    expect(Number.isFinite(zero)).toBe(true)
    expect(Number.isNaN(zero)).toBe(false)
  })

  it('clamps to 0–1 and tolerates non-finite inputs', () => {
    expect(contributionShare(-2, 10)).toBe(0)
    expect(contributionShare(25, 10)).toBe(1)
    expect(contributionShare(Number.NaN, 10)).toBe(0)
    expect(contributionShare(5, Number.POSITIVE_INFINITY)).toBe(0)
  })
})

describe('topContributions', () => {
  const score = 28.825583

  it('collapses repeated terms to one entry, sums them and keeps the best field', () => {
    const result = topContributions(diabetes, score, 3)
    expect(result).toHaveLength(1)
    expect(result[0].term).toBe('diabetes')
    expect(result[0].field).toBe('eligibility_text')
    expect(result[0].contribution).toBeCloseTo(14.9689, 4)
    expect(result[0].share).toBeCloseTo(14.9689 / score, 6)
  })

  it('sorts distinct terms by contribution descending and respects count', () => {
    const terms: TermExplanation[] = [
      { term: 'breast', field: 'title', idf: 2, tf: 1, contribution: 1.2, weight: 1 },
      { term: 'cancer', field: 'summary', idf: 1.7, tf: 3, contribution: 0.9, weight: 1 },
      { term: 'breast', field: 'summary', idf: 2, tf: 2, contribution: 0.4, weight: 1 },
      { term: 'therapy', field: 'description', idf: 1.1, tf: 1, contribution: 0.3, weight: 1 },
    ]
    const result = topContributions(terms, 3.5, 2)
    expect(result.map((entry) => entry.term)).toEqual(['breast', 'cancer'])
    expect(result[0]).toMatchObject({
      term: 'breast',
      field: 'title',
      contribution: 1.6,
    })
    expect(result[0].share).toBeCloseTo(1.6 / 3.5, 6)
    expect(result[1].share).toBeCloseTo(0.9 / 3.5, 6)
    expect(topContributions(terms, 3.5, 0)).toEqual([])
    expect(topContributions(terms, 3.5, -1)).toEqual([])
  })

  it('keeps first-seen order on a contribution tie', () => {
    const terms: TermExplanation[] = [
      { term: 'b', field: 'title', idf: 1, contribution: 1, weight: 1 },
      { term: 'a', field: 'title', idf: 1, contribution: 1, weight: 1 },
    ]
    expect(topContributions(terms, 2, 2).map((entry) => entry.term)).toEqual([
      'b',
      'a',
    ])
  })

  it('handles empty terms and a zero score safely', () => {
    expect(topContributions([], 0, 3)).toEqual([])
    const result = topContributions(diabetes, 0, 1)
    expect(result).toHaveLength(1)
    expect(result[0].share).toBe(0)
    expect(Number.isFinite(result[0].share)).toBe(true)
  })

  it('defaults to three entries when count is omitted', () => {
    const terms: TermExplanation[] = ['a', 'b', 'c', 'd'].map((term, index) => ({
      term,
      field: 'summary',
      idf: 1,
      contribution: 4 - index,
      weight: 1,
    }))
    expect(topContributions(terms, 10)).toHaveLength(3)
  })
})

describe('expansions', () => {
  it('returns distinct terms whose weight is below 1', () => {
    const terms: TermExplanation[] = [
      { term: 'sugar', field: 'title', idf: 1, contribution: 1, weight: 0.5 },
      { term: 'diabetes', field: 'title', idf: 1, contribution: 2, weight: 1 },
      { term: 'sugar', field: 'summary', idf: 1, contribution: 0.6, weight: 0.5 },
      { term: 'glucose', field: 'summary', idf: 1, contribution: 0.4, weight: 0.5 },
    ]
    expect(expansions(terms)).toEqual(['sugar', 'glucose'])
  })

  it('returns an empty list when no expansion ran or weight is absent', () => {
    expect(expansions([])).toEqual([])
    expect(
      expansions([
        { term: 'a', field: 'title', idf: 1, contribution: 1, weight: 1 },
        { term: 'b', field: 'title', idf: 1, contribution: 1 },
      ]),
    ).toEqual([])
  })

  it('lists field-level contributions so one term does not swallow the summary', () => {
    const rows: TermExplanation[] = [
      { term: 'diabetes', field: 'brief_title', idf: 1.8, tf: 1, contribution: 4.5, weight: 1 },
      { term: 'diabetes', field: 'official_title', idf: 1.8, tf: 1, contribution: 5.05, weight: 1 },
      { term: 'diabetes', field: 'summary', idf: 1.8, tf: 2, contribution: 3.25, weight: 1 },
    ]
    const top = topFieldContributions(rows, 28.8, 2)
    expect(top).toHaveLength(2)
    expect(top[0]).toMatchObject({ term: 'diabetes', field: 'official_title' })
    expect(top[1]).toMatchObject({ term: 'diabetes', field: 'brief_title' })
    // 5.05/28.8 = 0.175, 4.5/28.8 = 0.156
    expect(top[0].share).toBeCloseTo(0.175, 3)
    expect(top[1].share).toBeCloseTo(0.156, 3)
    // Grouping by term is still available where a caller wants it.
    expect(topContributions(rows, 28.8, 3)).toHaveLength(1)
  })
})
