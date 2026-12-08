import { describe, expect, it } from 'vitest'
import { exportFilename } from './export'

describe('exportFilename', () => {
  it('slugs the query and picks the extension of the format', () => {
    expect(exportFilename('Breast cancer / HER2+', 'csv')).toBe(
      'browspriv-breast-cancer-her2-csv.csv',
    )
    expect(exportFilename('diabetes', 'json')).toBe(
      'browspriv-diabetes-json.json',
    )
    expect(exportFilename('asthma', 'trec')).toBe('browspriv-asthma-trec.trec')
  })

  it('falls back to "search" for an empty or punctuation-only query', () => {
    expect(exportFilename('   ', 'csv')).toBe('browspriv-search-csv.csv')
    expect(exportFilename('???', 'json')).toBe('browspriv-search-json.json')
  })

  it('caps the query slug', () => {
    expect(exportFilename('x'.repeat(200), 'csv')).toBe(
      `browspriv-${'x'.repeat(40)}-csv.csv`,
    )
  })
})
