import { describe, expect, it } from 'vitest'
import { exportFilename } from './export'

describe('exportFilename', () => {
  it('slugs the query and picks the extension of the format', () => {
    expect(exportFilename('Breast cancer / HER2+', 'csv')).toBe(
      'trialscope-breast-cancer-her2-csv.csv',
    )
    expect(exportFilename('diabetes', 'json')).toBe(
      'trialscope-diabetes-json.json',
    )
    expect(exportFilename('asthma', 'trec')).toBe('trialscope-asthma-trec.trec')
  })

  it('falls back to "search" for an empty or punctuation-only query', () => {
    expect(exportFilename('   ', 'csv')).toBe('trialscope-search-csv.csv')
    expect(exportFilename('???', 'json')).toBe('trialscope-search-json.json')
  })

  it('caps the query slug', () => {
    expect(exportFilename('x'.repeat(200), 'csv')).toBe(
      `trialscope-${'x'.repeat(40)}-csv.csv`,
    )
  })
})
