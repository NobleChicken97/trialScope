import { createElement } from 'react'
import { render } from '@testing-library/react'
import { describe, expect, it } from 'vitest'
import type { ResultBrief, TrialRecord } from '../api'
import {
  briefFromRecord,
  briefSentence,
  eligibilitySummary,
  factItems,
  formatAgeRange,
  formatDate,
  formatEnrollment,
  formatSex,
  formatStudyType,
  highlightText,
  matchedFields,
  outcomeItems,
} from './brief'

const brief: ResultBrief = {
  status: 'COMPLETED',
  phase: 'PHASE2',
  study_type: 'INTERVENTIONAL',
  start_date: '2019-08-26',
  completion_date: '2021-07',
  last_update_date: '2021-09-01',
  enrollment: 1234,
  countries: ['United States'],
  conditions: ['type 2 diabetes'],
  interventions: [{ name: 'Metformin', type: 'DRUG' }],
  summary: 'A registry summary.',
  criteria: { inclusion: 10, exclusion: 2, low_confidence: 1 },
  age_min_days: 6575,
  age_max_days: 23725,
  sex: 'ALL',
  healthy_volunteers: false,
  primary_outcomes: ['HbA1c change'],
}

const record: TrialRecord = {
  nct_id: 'NCT01234567',
  brief_title: 'A study of metformin',
  status: 'COMPLETED',
  phase: 'PHASE2',
  study_type: 'INTERVENTIONAL',
  start_date: '2019-08-26',
  completion_date: '2021-07',
  enrollment: 1234,
  countries: ['United States', 'Canada'],
  conditions: ['type 2 diabetes'],
  interventions: [
    { name: 'Metformin', type: 'DRUG' },
    { name: '', type: 'OTHER' },
  ],
  min_age: 6575,
  max_age: 23725,
  sex: 'ALL',
  healthy_volunteers: false,
  outcomes: [
    {
      kind: 'secondary',
      measure: 'Quality of life',
      time_frame: 'Week 52',
      description: 'A questionnaire.',
    },
    {
      kind: 'primary',
      measure: 'HbA1c change',
      time_frame: 'Week 24',
      description: 'Change from baseline.',
    },
    { kind: 'other', measure: 'Not collected' },
  ],
  eligible_criteria: [
    {
      id: 1,
      polarity: 'inclusion',
      kind: 'age',
      confidence: 0.9,
      text: 'Adults',
      span: [0, 6],
    },
    {
      id: 2,
      polarity: 'inclusion',
      kind: 'condition',
      confidence: 0.7,
      text: 'Diabetes',
      span: [7, 15],
    },
    {
      id: 3,
      polarity: 'exclusion',
      kind: 'condition',
      confidence: 0.6,
      text: 'Pregnancy',
      span: [16, 25],
    },
  ],
}

describe('formatDate', () => {
  it('formats ISO years, months and days deterministically', () => {
    expect(formatDate('2019', 'month')).toBe('2019')
    expect(formatDate('2019', 'day')).toBe('2019')
    expect(formatDate('2019-08', 'month')).toBe('Aug 2019')
    expect(formatDate('2019-08', 'day')).toBe('Aug 2019')
    expect(formatDate('2019-08-26', 'month')).toBe('Aug 2019')
    expect(formatDate('2019-08-26', 'day')).toBe('26 Aug 2019')
    expect(formatDate('2019-08-06', 'day')).toBe('6 Aug 2019')
  })

  it('returns missing values as Not reported and malformed values raw', () => {
    expect(formatDate(null, 'month')).toBe('Not reported')
    expect(formatDate(undefined, 'day')).toBe('Not reported')
    expect(formatDate('', 'month')).toBe('Not reported')
    expect(formatDate('not-a-date', 'month')).toBe('not-a-date')
    expect(formatDate('2019-13', 'month')).toBe('2019-13')
    expect(formatDate('2019-02-31', 'day')).toBe('2019-02-31')
    expect(formatDate('2019-8-1', 'day')).toBe('2019-8-1')
  })
})

describe('formatEnrollment', () => {
  it('groups thousands without a locale', () => {
    expect(formatEnrollment(1234)).toBe('1,234')
    expect(formatEnrollment(1234567)).toBe('1,234,567')
    expect(formatEnrollment(0)).toBe('0')
    expect(formatEnrollment(12)).toBe('12')
  })

  it('reports a missing count', () => {
    expect(formatEnrollment(null)).toBe('Not reported')
    expect(formatEnrollment(undefined)).toBe('Not reported')
    expect(formatEnrollment(Number.NaN)).toBe('Not reported')
  })
})

describe('registry value labels', () => {
  it('labels study types', () => {
    expect(formatStudyType('INTERVENTIONAL')).toBe('Interventional')
    expect(formatStudyType('OBSERVATIONAL')).toBe('Observational')
    expect(formatStudyType('EXPANDED_ACCESS')).toBe('Expanded access')
    expect(formatStudyType(null)).toBe('Not reported')
    expect(formatStudyType('DEVICE_FEASIBILITY')).toBe('Device feasibility')
  })

  it('labels sex values', () => {
    expect(formatSex('ALL')).toBe('All sexes')
    expect(formatSex('FEMALE')).toBe('Female')
    expect(formatSex('MALE')).toBe('Male')
    expect(formatSex(null)).toBe('Not reported')
  })

  it('formats age windows in whole years', () => {
    expect(formatAgeRange(6575, null)).toBe('18+')
    expect(formatAgeRange(6575, 23725)).toBe('18–65')
    expect(formatAgeRange(null, 23725)).toBe('Up to 65')
    expect(formatAgeRange(null, null)).toBe('Not reported')
  })
})

describe('factItems', () => {
  it('returns four facts for a complete brief', () => {
    expect(factItems({ brief })).toEqual([
      { label: 'Started', value: 'Aug 2019' },
      { label: 'Completed', value: 'Jul 2021' },
      { label: 'Enrollment', value: '1,234' },
      { label: 'Location', value: 'United States' },
    ])
  })

  it('falls back to the last update and a country count', () => {
    const items = factItems({
      brief: {
        ...brief,
        completion_date: null,
        last_update_date: '2021-09-01',
        countries: ['United States', 'Canada', 'France'],
      },
    })
    expect(items[1]).toEqual({ label: 'Last update', value: 'Sep 2021' })
    expect(items[3]).toEqual({ label: 'Location', value: '3 countries' })
  })

  it('reports every missing value and returns none without a brief', () => {
    const items = factItems({ brief: { ...brief, start_date: null } })
    expect(items[0].value).toBe('Not reported')
    expect(factItems({})).toEqual([])
    expect(factItems({ brief: null })).toEqual([])
  })
})

describe('briefSentence', () => {
  it('renders the template sentence for a complete brief', () => {
    expect(briefSentence({ brief })).toBe(
      'A completed phase 2 interventional trial for type 2 diabetes. ' +
        '1,234 participants; ran Aug 2019 to Jul 2021; United States.',
    )
  })

  it('omits missing clauses cleanly', () => {
    expect(
      briefSentence({
        brief: {
          ...brief,
          status: null,
          phase: null,
          study_type: null,
          enrollment: null,
          start_date: null,
          completion_date: null,
          countries: [],
          conditions: [],
        },
      }),
    ).toBe('A trial.')
    expect(
      briefSentence({
        brief: {
          ...brief,
          completion_date: null,
          countries: [],
          conditions: [],
          enrollment: 24,
        },
      }),
    ).toBe('A completed phase 2 interventional trial. 24 participants; started Aug 2019.')
  })

  it('never claims planned or actual enrollment', () => {
    const sentence = briefSentence({ brief })
    expect(sentence).not.toMatch(/planned|actual|enrolled/i)
    expect(sentence).toContain('1,234 participants')
  })

  it('stays under about 220 characters when conditions are long', () => {
    const long =
      'a very long condition name that keeps going past a sensible chip limit for a card'
    const sentence = briefSentence({
      brief: { ...brief, conditions: [long, long] },
    })
    expect(sentence.length).toBeLessThanOrEqual(220)
    expect(sentence).toContain('…')
  })

  it('returns an empty string without a brief', () => {
    expect(briefSentence({})).toBe('')
  })
})

describe('eligibilitySummary', () => {
  it('summarizes parsed criteria, confidence and the age/sex window', () => {
    expect(eligibilitySummary({ brief })).toEqual({
      total: 12,
      inclusion: 10,
      exclusion: 2,
      lowConfidence: 1,
      age: '18–65',
      sex: 'All sexes',
    })
  })

  it('returns null without a brief', () => {
    expect(eligibilitySummary({})).toBeNull()
  })
})

describe('highlightText', () => {
  function highlighted(text: string, query?: string): HTMLElement {
    const { container } = render(
      createElement('p', null, highlightText(text, query)),
    )
    return container.querySelector('p') as HTMLElement
  }

  it('marks every query term, case-insensitively, and keeps the text', () => {
    const text = 'Breast cancer and breast screening.'
    const node = highlighted(text, 'breast cancer')
    expect(node.textContent).toBe(text)
    const marks = Array.from(node.querySelectorAll('mark')).map(
      (mark) => mark.textContent,
    )
    expect(marks).toEqual(['Breast', 'cancer', 'breast'])
  })

  it('deduplicates terms and ignores one-character words and filters', () => {
    const node = highlighted('Diabetes study', 'diabetes DIABETES a status:RECRUITING')
    expect(node.querySelectorAll('mark')).toHaveLength(1)
    expect(node.textContent).toBe('Diabetes study')
  })

  it('treats regular-expression characters literally', () => {
    const text = 'The C++ (trial) [phase] a+b.'
    const node = highlighted(text, 'C++ (trial) [phase] a+b')
    expect(node.textContent).toBe(text)
    expect(node.querySelectorAll('mark')).toHaveLength(4)
  })

  it('leaves the text untouched without a query', () => {
    const node = highlighted('Plain text, punctuation kept.', undefined)
    expect(node.querySelectorAll('mark')).toHaveLength(0)
    expect(node.textContent).toBe('Plain text, punctuation kept.')
    expect(highlightText('Plain text')).toEqual(['Plain text'])
  })

  it('keeps HTML-looking text as text', () => {
    const text = '<img src=x onerror="alert(1)"> img'
    const node = highlighted(text, 'img')
    expect(node.querySelector('img')).toBeNull()
    expect(node.textContent).toBe(text)
    expect(node.querySelectorAll('mark')).toHaveLength(2)
  })
})

describe('matchedFields', () => {
  it('labels, ranks by contribution and caps at three fields', () => {
    expect(
      matchedFields({
        terms: [
          { term: 'a', field: 'brief_title', idf: 1, contribution: 1 },
          { term: 'a', field: 'title', idf: 1, contribution: 1 },
          { term: 'b', field: 'summary', idf: 1, contribution: 1 },
          { term: 'c', field: 'conditions', idf: 1, contribution: 1 },
          { term: 'd', field: 'eligibility', idf: 1, contribution: 1 },
          { term: 'e', field: 'mesh_terms', idf: 1, contribution: 1 },
        ],
      }),
    ).toBe('title, summary and conditions')
  })

  it('puts the strongest field first and translates index vocabulary', () => {
    expect(
      matchedFields({
        terms: [
          { term: 'a', field: 'mesh_conditions', idf: 1, contribution: 0.2 },
          { term: 'b', field: 'summary', idf: 1, contribution: 5 },
          { term: 'c', field: 'official_title', idf: 1, contribution: 2 },
        ],
      }),
    ).toBe('summary, title and MeSH conditions')
  })

  it('returns one label or none', () => {
    expect(
      matchedFields({
        terms: [{ term: 'a', field: 'summary', idf: 1, contribution: 1 }],
      }),
    ).toBe('summary')
    expect(matchedFields({ terms: [] })).toBe('')
  })
})

describe('outcomeItems', () => {
  it('returns primary rows first, then secondary, with details', () => {
    expect(outcomeItems(record)).toEqual([
      {
        kind: 'primary',
        measure: 'HbA1c change',
        timeFrame: 'Week 24',
        description: 'Change from baseline.',
      },
      {
        kind: 'secondary',
        measure: 'Quality of life',
        timeFrame: 'Week 52',
        description: 'A questionnaire.',
      },
    ])
  })

  it('skips other kinds and empty rows', () => {
    expect(outcomeItems({ nct_id: 'NCT1', outcomes: [] })).toEqual([])
    expect(
      outcomeItems({
        nct_id: 'NCT1',
        outcomes: [{ kind: 'primary' }, { kind: 'other', measure: 'X' }],
      }),
    ).toEqual([])
  })
})

describe('briefFromRecord', () => {
  it('builds counts, dates, chips and primary outcomes from a record', () => {
    const derived = briefFromRecord(record)
    expect(derived.criteria).toEqual({
      inclusion: 2,
      exclusion: 1,
      low_confidence: 0,
    })
    expect(derived.start_date).toBe('2019-08-26')
    expect(derived.completion_date).toBe('2021-07')
    expect(derived.countries).toEqual(['United States', 'Canada'])
    expect(derived.interventions).toEqual([
      { name: 'Metformin', type: 'DRUG' },
    ])
    expect(derived.primary_outcomes).toEqual(['HbA1c change'])
    expect(derived.age_min_days).toBe(6575)
    expect(derived.sex).toBe('ALL')
    expect(derived.healthy_volunteers).toBe(false)
  })

  it('counts criteria below the API low-confidence threshold', () => {
    const derived = briefFromRecord({
      nct_id: 'NCT00000001',
      eligible_criteria: [
        {
          id: 0,
          kind: 'condition',
          polarity: 'inclusion',
          confidence: 0.4,
          text: 'x',
          span: [0, 1],
        },
        {
          id: 1,
          kind: 'condition',
          polarity: 'inclusion',
          confidence: 0.5,
          text: 'x',
          span: [2, 3],
        },
        {
          id: 2,
          kind: 'medication',
          polarity: 'exclusion',
          confidence: 0.49,
          text: 'x',
          span: [4, 5],
        },
      ],
    })
    expect(derived.criteria).toEqual({
      inclusion: 2,
      exclusion: 1,
      low_confidence: 2,
    })
  })

  it('tolerates a minimal record', () => {
    const derived = briefFromRecord({ nct_id: 'NCT00000001' })
    expect(derived.criteria).toEqual({
      inclusion: 0,
      exclusion: 0,
      low_confidence: 0,
    })
    expect(derived.countries).toEqual([])
    expect(derived.interventions).toEqual([])
    expect(derived.primary_outcomes).toEqual([])
    expect(briefSentence({ brief: derived })).toBe('')
  })
})
