import { describe, expect, it } from 'vitest'
import { REFERENCE_TERMS, referenceById } from './referenceTerms'
import {
  findReferenceTerms,
  referenceHref,
  referenceTermsInTexts,
} from './reference'

/** Term ids in match order, for compact assertions. */
function ids(text: string): string[] {
  return findReferenceTerms(text).map((match) => match.term.id)
}

/** The exact source slices the matcher selected. */
function slices(text: string): string[] {
  return findReferenceTerms(text).map((match) =>
    text.slice(match.start, match.end),
  )
}

describe('findReferenceTerms', () => {
  it('matches a multi-word alias with the exact original offsets', () => {
    const text = 'Adults with type 2 diabetes.'
    const matches = findReferenceTerms(text)

    expect(matches).toHaveLength(1)
    expect(matches[0].term.id).toBe('diabetes')
    expect(matches[0].start).toBe(12)
    expect(matches[0].end).toBe(27)
    expect(text.slice(matches[0].start, matches[0].end)).toBe(
      'type 2 diabetes',
    )
  })

  it('does not match inside a larger word', () => {
    expect(ids('cancerous growth')).toEqual([])
    expect(ids('a cancerous lesion')).toEqual([])
    expect(ids('non-cancer care')).toEqual([])
    expect(ids('diabetes-related care')).toEqual([])
  })

  it('prefers the longest alias at one start and keeps matches disjoint', () => {
    expect(slices('type 2 diabetes')).toEqual(['type 2 diabetes'])
    expect(slices('hepatitis b')).toEqual(['hepatitis b'])
    expect(slices('HbA1c')).toEqual(['HbA1c'])
    expect(slices('blood thinners')).toEqual(['blood thinners'])
  })

  it('matches aliases case-insensitively but returns the original text', () => {
    const text = 'DIABETES and HBA1C'
    expect(slices(text)).toEqual(['DIABETES', 'HBA1C'])
    expect(ids(text)).toEqual(['diabetes', 'hba1c'])
  })

  it('handles the plurals and punctuation in the curated data', () => {
    expect(slices('(diabetes).')).toEqual(['diabetes'])
    expect(slices('steroids, anticoagulants and seizures')).toEqual([
      'steroids',
      'anticoagulants',
      'seizures',
    ])
    expect(slices('cancer, cancers and malignancy')).toEqual([
      'cancer',
      'cancers',
      'malignancy',
    ])
  })

  it('matches several different terms in start order', () => {
    const text = 'Prior chemotherapy or radiotherapy for breast cancer'
    const matches = findReferenceTerms(text)
    expect(matches.map((match) => match.term.id)).toEqual([
      'chemotherapy',
      'radiation-therapy',
      'cancer',
    ])
    for (let index = 1; index < matches.length; index += 1) {
      expect(matches[index].start).toBeGreaterThan(matches[index - 1].end)
    }
    expect(text.slice(matches[0].start, matches[0].end)).toBe('chemotherapy')
  })

  it('accepts a possessive as a word boundary', () => {
    expect(slices("the cancer's stage")).toEqual(['cancer'])
  })

  it('returns nothing for empty text or text without a curated term', () => {
    expect(findReferenceTerms('')).toEqual([])
    expect(findReferenceTerms('Adults aged 18 to 75 years')).toEqual([])
  })

  it('does not invent a term from a partial token', () => {
    expect(ids('stb test')).toEqual([])
    expect(ids('a1c')).toEqual(['hba1c'])
  })
})

describe('referenceTermsInTexts', () => {
  it('returns unique terms in first-seen order', () => {
    const terms = referenceTermsInTexts([
      'Type 2 diabetes and cancer',
      'Breast cancer',
      'Chronic kidney disease',
      'Diabetes',
    ])
    expect(terms.map((term) => term.id)).toEqual([
      'diabetes',
      'cancer',
      'chronic-kidney-disease',
    ])
  })

  it('returns an empty list when no text matches', () => {
    expect(referenceTermsInTexts(['Adults', '18 to 75 years'])).toEqual([])
  })
})

describe('referenceHref', () => {
  it('uses the label when the term has no search query', () => {
    expect(referenceHref(referenceById('diabetes')!)).toBe(
      '/search#q=Diabetes',
    )
  })

  it('uses the curated search query when it has one', () => {
    expect(referenceHref(referenceById('glucose-control-medications')!)).toBe(
      '/search#q=diabetes%20medications',
    )
  })
})

describe('curated vocabulary', () => {
  it('carries at least 60 unique entries with an https source and aliases', () => {
    expect(REFERENCE_TERMS.length).toBeGreaterThanOrEqual(60)
    const ids = new Set(REFERENCE_TERMS.map((term) => term.id))
    expect(ids.size).toBe(REFERENCE_TERMS.length)
    for (const term of REFERENCE_TERMS) {
      expect(term.url, term.id).toMatch(/^https:\/\//)
      expect(term.definition.length, term.id).toBeGreaterThan(20)
      expect(term.aliases.length, term.id).toBeGreaterThan(0)
      for (const alias of term.aliases) {
        expect(alias, term.id).toBe(alias.toLowerCase())
      }
    }
  })

  it('covers labs, conditions, treatments and trial terms in real criteria', () => {
    expect(ids('HbA1c 8.2% and eGFR 45')).toEqual(['hba1c', 'egfr'])
    expect(
      ids('Alanine aminotransferase and aspartate aminotransferase elevated'),
    ).toEqual(['alanine-aminotransferase', 'aspartate-aminotransferase'])
    expect(ids('Platelet count and total bilirubin')).toEqual([
      'platelets',
      'bilirubin',
    ])
    expect(ids('Creatinine clearance at least 60')).toEqual([
      'creatinine-clearance',
    ])
    expect(ids('History of asthma or COPD')).toEqual(['asthma', 'copd'])
    expect(ids('History of stroke or heart failure')).toEqual([
      'stroke',
      'heart-failure',
    ])
    expect(ids('Diagnosis of lupus or rheumatoid arthritis')).toEqual([
      'lupus',
      'rheumatoid-arthritis',
    ])
    expect(ids("Parkinson's disease and Alzheimer's disease")).toEqual([
      'parkinsons-disease',
      'alzheimers-disease',
    ])
    expect(ids('Depression, anxiety or bipolar disorder')).toEqual([
      'depression',
      'anxiety',
      'bipolar-disorder',
    ])
    expect(ids('Metformin, insulin and NSAIDs')).toEqual([
      'metformin',
      'insulin',
      'nsaids',
    ])
    expect(ids('Currently taking antibiotics or antivirals')).toEqual([
      'antibiotics',
      'antivirals',
    ])
    expect(ids('Prior surgery or biopsy')).toEqual(['surgery', 'biopsy'])
    expect(ids('MRI and CT scan')).toEqual(['mri', 'ct-scan'])
    expect(ids('Placebo, double-blind, randomized trial')).toEqual([
      'placebo',
      'double-blind',
      'randomized',
    ])
    expect(ids('ECOG performance status 0-1')).toEqual(['performance-status'])
  })

  it('does not match the ambiguous short forms ALT and AST', () => {
    expect(ids('ALT 55 U/L')).toEqual([])
    expect(ids('AST 40 U/L')).toEqual([])
    expect(ids('Alanine aminotransferase 55 U/L')).toEqual([
      'alanine-aminotransferase',
    ])
  })

  it('does not read ordinary prose as a breastfeeding term', () => {
    expect(ids('Lives in a nursing home')).toEqual([])
    expect(ids('Nursing care is provided')).toEqual([])
  })
})
